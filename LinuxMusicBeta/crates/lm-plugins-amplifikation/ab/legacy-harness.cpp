/*
 * legacy-harness.cpp - runs the Amplifikation Lite A/B cases (cases.json) through the legacy C++ model
 * (legado/plugins/AmplifikationLite/AmpLiteDsp.cpp and the Convolver it uses, as they are) and writes the references.
 * The effect wrapper's resampling (AmplifikationLite.cpp: runModel, the FIFO, libsamplerate's medium sinc) and its
 * external cabinet (normalized impulse response, the convolver after the model) are copied here, line for line,
 * because that class needs the legacy program's Effect to be built.
 *
 * Built by build-references.sh. The signals are the same code as in tests/ab.rs.
 * This file is part of LinuxMusic - GPL-2.0-or-later.
 */
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

#include <samplerate.h>

#include "AmpLiteData.h"
#include "AmpLiteDsp.h"
#include "../AmpAndIr/Convolver.h"

using namespace lmms;

static uint64_t splitMix(uint64_t z)
{
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
	z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
	return z ^ (z >> 31);
}

static double noise(uint64_t& state)
{
	state += 0x9e3779b97f4a7c15ULL;
	return static_cast<double>(splitMix(state) >> 40) / 16777216.0 * 2.0 - 1.0;
}

//! The test signal: three decaying "notes" (an E2 chord's fundamentals and a high one) over a little noise, each
//! re-picked every 4096 samples, at the case's rate
static std::vector<float> signal(int length, double rate)
{
	std::vector<float> x(length);
	uint64_t state = 12345;
	const double freqs[4] = {82.41, 123.47, 164.81, 659.26};
	const double amps[4] = {0.5, 0.35, 0.25, 0.1};
	for (int n = 0; n < length; ++n)
	{
		const double env = std::exp(-static_cast<double>(n % 4096) / 3000.0);
		double v = 0;
		for (int k = 0; k < 4; ++k) { v += amps[k] * std::sin(2 * M_PI * freqs[k] * n / rate); }
		x[n] = static_cast<float>(0.8 * env * v + 0.02 * noise(state));
	}
	return x;
}

//! The contract tests' input (lm-plugin's `test_input`, channel 0): a saw, a sine and a little noise
static std::vector<float> contractSignal(int length, double rate)
{
	std::vector<float> x(length);
	for (int n = 0; n < length; ++n)
	{
		const double t = n / rate;
		const double f = 110.0;
		const double ft = t * f;
		const double saw = 2.0 * (ft - std::floor(ft)) - 1.0;
		const double sine = std::sin(t * f * 3.0 * 2 * M_PI);
		uint64_t z = static_cast<uint64_t>(n) * 0x9E3779B97F4A7C15ULL;
		z = (z ^ (z >> 31)) * 0xBF58476D1CE4E5B9ULL;
		const double noise = static_cast<double>(z >> 40) / 16777216.0 * 2.0 - 1.0;
		x[n] = static_cast<float>(0.3 * saw + 0.2 * sine + 0.02 * noise);
	}
	return x;
}

//! A small-signal chirp, 50 Hz to 18 kHz (log), 0.002 peak: the model's linear response
static std::vector<float> chirpSignal(int length, double rate)
{
	std::vector<float> x(length);
	const double f0 = 50.0, f1 = 18000.0, total = length / rate, r = f1 / f0;
	for (int n = 0; n < length; ++n)
	{
		const double phase = 2 * M_PI * f0 * total * (std::pow(r, static_cast<double>(n) / length) - 1.0) / std::log(r);
		x[n] = static_cast<float>(0.002 * std::sin(phase));
	}
	return x;
}

static std::vector<float> impulse(int length)
{
	std::vector<float> ir(length);
	uint64_t state = 777;
	for (int n = 0; n < length; ++n) { ir[n] = static_cast<float>(noise(state) * std::exp(-n / 120.0)); }
	double energy = 0;
	for (float v : ir) { energy += v * v; }
	const auto scale = static_cast<float>(1.0 / std::sqrt(energy));
	for (auto& v : ir) { v *= scale; }
	return ir;
}

static auto convert(SRC_STATE* state, double ratio, const float* in, long frames, float* out, long room) -> long
{
	auto data = SRC_DATA{};
	data.data_in = in;
	data.input_frames = frames;
	data.data_out = out;
	data.output_frames = room;
	data.src_ratio = ratio;
	auto produced = 0L;
	while (data.input_frames > 0)
	{
		if (src_process(state, &data) != 0) { break; }
		produced += data.output_frames_gen;
		data.data_in += data.input_frames_used;
		data.input_frames -= data.input_frames_used;
		data.data_out += data.output_frames_gen;
		data.output_frames -= data.output_frames_gen;
		if (data.input_frames_used == 0 && data.output_frames_gen == 0) { break; }
	}
	return produced;
}

// a tiny reader for cases.json: the fields this harness needs, found by key (the file is ours and flat)
static auto number(const std::string& s, const std::string& key, double fallback) -> double
{
	const auto at = s.find("\"" + key + "\"");
	if (at == std::string::npos) { return fallback; }
	return std::atof(s.c_str() + s.find(':', at) + 1);
}

int main(int argc, char** argv)
{
	if (argc < 3) { std::fprintf(stderr, "usage: legacy-harness cases.json outdir\n"); return 1; }
	std::ifstream in(argv[1]);
	std::stringstream buffer;
	buffer << in.rdbuf();
	const auto json = buffer.str();
	const int length = static_cast<int>(number(json, "length", 16384));
	const int irLength = static_cast<int>(number(json, "ir_length", 700));

	auto at = json.find("\"cases\"");
	while ((at = json.find("{\"name\"", at)) != std::string::npos)
	{
		const auto end = json.find("}}", at) + 2;
		const auto text = json.substr(at, end - at);
		at = end;
		const auto nameStart = text.find(':') + 3;
		const auto name = text.substr(nameStart, text.find('"', nameStart) - nameStart);
		const double rate = number(text, "rate", 48000);
		const int block = static_cast<int>(number(text, "block", 4096));
		amplite::AmpLiteDsp::Settings s;
		s.channel = static_cast<int>(number(text, "channel", 0));
		const auto cab = text.find("\"cabinet\": \"") + 12;
		const auto cabinet = text.substr(cab, text.find('"', cab) - cab);
		s.internalCabinet = cabinet == "int";
		const auto knobs = text.substr(text.find("\"knobs\""));
		s.input = static_cast<float>(number(knobs, "input", 0.2));
		s.gain = static_cast<float>(number(knobs, "gain", 0.5));
		s.bass = static_cast<float>(number(knobs, "bass", 0.5));
		s.middle = static_cast<float>(number(knobs, "middle", 0.5));
		s.treble = static_cast<float>(number(knobs, "treble", 0.5));
		s.presence = static_cast<float>(number(knobs, "presence", 0.5));
		s.volume = static_cast<float>(number(knobs, "volume", 0.5));

		amplite::AmpLiteDsp dsp;
		dsp.set(s);
		const bool chirp = text.find("\"chirp\"") != std::string::npos;
		auto io = chirp ? chirpSignal(length, rate)
			: text.find("\"contract\"") != std::string::npos ? contractSignal(length, rate) : signal(length, rate);
		std::unique_ptr<Convolver> ir;
		if (cabinet == "ext") { ir = std::make_unique<Convolver>(impulse(irLength)); }

		const bool resampling = std::abs(rate - amplite::ModelRate) > 0.5;
		const double ratio = amplite::ModelRate / rate;
		const int maxFrames = 4096;
		const long cushion = 256;
		SRC_STATE* up = nullptr;
		SRC_STATE* down = nullptr;
		std::vector<float> atModel, back, fifo;
		std::size_t fifoRead = 0, fifoFill = 0;
		if (resampling)
		{
			int error = 0;
			up = src_new(SRC_SINC_MEDIUM_QUALITY, 1, &error);
			down = src_new(SRC_SINC_MEDIUM_QUALITY, 1, &error);
			atModel.assign(static_cast<std::size_t>(std::ceil(maxFrames * ratio)) + 256, 0.f);
			back.assign(maxFrames + 256, 0.f);
			fifo.assign(4 * maxFrames + cushion, 0.f);
			fifoFill = cushion;
		}
		for (int pos = 0; pos < length; pos += block)
		{
			const int count = std::min(block, length - pos);
			float* p = io.data() + pos;
			if (!resampling) { dsp.process(p, count); }
			else
			{
				const auto made = convert(up, ratio, p, count, atModel.data(), static_cast<long>(atModel.size()));
				if (made > 0)
				{
					dsp.process(atModel.data(), static_cast<int>(made));
					const auto b = convert(down, 1.0 / ratio, atModel.data(), made, back.data(), static_cast<long>(back.size()));
					for (long f = 0; f < b && fifoFill < fifo.size(); ++f)
					{
						fifo[(fifoRead + fifoFill) % fifo.size()] = back[f];
						++fifoFill;
					}
				}
				for (int f = 0; f < count; ++f)
				{
					if (fifoFill == 0) { p[f] = 0.f; continue; }
					p[f] = fifo[fifoRead];
					fifoRead = (fifoRead + 1) % fifo.size();
					--fifoFill;
				}
			}
			if (ir) { ir->process(p, count); }
		}
		const auto path = std::string(argv[2]) + "/" + name + ".f32";
		std::ofstream out(path, std::ios::binary);
		out.write(reinterpret_cast<const char*>(io.data()), io.size() * sizeof(float));
		float peak = 0;
		for (float v : io) { peak = std::max(peak, std::abs(v)); }
		std::printf("%s: peak %.4f latency %d\n", name.c_str(), peak, dsp.latency());
	}
	return 0;
}

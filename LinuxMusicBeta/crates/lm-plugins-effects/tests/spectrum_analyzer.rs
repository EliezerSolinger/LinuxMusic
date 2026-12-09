//! Spectrum Analyzer: the contract, and the proof that the instrument colors nothing (docs/rack-sound.md, section 2).
//! What its frame shows of the signal (level, frequency, windows, blocks, average, peak, reference, mono, reset) is
//! tested next to the worker, in `src/spectrum_analyzer.rs`: the bench of these tests gives a plugin no window, so no
//! frame to read.

mod measure;

use measure::{Signal, render};

lm_plugin::contract_tests!(lm_plugins_effects::spectrum_analyzer::DESCRIPTOR, "spectrumanalyzer");

const D: &lm_plugin::Descriptor = &lm_plugins_effects::spectrum_analyzer::DESCRIPTOR;

/// What the bench feeds: `peak * sin(2 pi hz n / rate)` in double precision, rounded to `f32`
fn input(signal: Signal, n: usize) -> f32 {
    signal.peak * (n as f64 * f64::from(signal.hz) * std::f64::consts::TAU / f64::from(measure::RATE)).sin() as f32
}

/// Every switch on, the averaging at its most and the largest block: the analyzer at its busiest
const BUSY: &[(&str, f64)] = &[
    ("waterfall", 1.0),
    ("smooth", 1.0),
    ("stereo", 1.0),
    ("peakHold", 1.0),
    ("refFreeze", 1.0),
    ("averageWeight", 0.5),
    ("windowOverlap", 4.0),
    ("zeroPadding", 4.0),
    ("waterfallHeight", 1000.0),
];

#[test]
fn the_audio_passes_bit_for_bit_on_two_channels() {
    for params in [&[][..], BUSY, &[("pause", 1.0)]] {
        for signal in [Signal::nominal(1000.0), Signal::at(440.0, 20.0), Signal::at(15_000.0, -60.0)] {
            let out = render(D, 2, params, signal, 24_000);
            for (ch, x) in out.iter().enumerate() {
                for (n, v) in x.iter().enumerate() {
                    assert_eq!(v.to_bits(), input(signal, n).to_bits(), "channel {ch}, frame {n}");
                }
            }
        }
    }
}

#[test]
fn the_audio_passes_bit_for_bit_on_a_mono_channel() {
    let signal = Signal::at(1000.0, 0.0);
    let out = render(D, 1, BUSY, signal, 24_000);
    assert_eq!(out.len(), 1);
    for (n, v) in out[0].iter().enumerate() {
        assert_eq!(v.to_bits(), input(signal, n).to_bits(), "frame {n}");
    }
}

#[test]
fn silence_stays_silence_and_adds_no_noise() {
    for channels in [1, 2] {
        let out = render(D, channels, BUSY, Signal::SILENCE, 48_000);
        assert!(out.iter().all(|ch| ch.iter().all(|v| *v == 0.0)), "{channels} channels");
    }
}

#[test]
fn the_extremes_hold_on_one_and_two_channels() {
    let all_up: Vec<(&str, f64)> = BUSY.iter().copied().chain([("envelopeRes", 3.0), ("spectrumRes", 3.0), ("peakDecayFactor", 0.999), ("waterfallGamma", 1.0)]).collect();
    let all_down: Vec<(&str, f64)> = vec![("averageWeight", 0.01), ("windowOverlap", 1.0), ("zeroPadding", 0.0), ("waterfallHeight", 50.0), ("peakDecayFactor", 0.95)];
    for params in [&all_up[..], &all_down[..]] {
        for channels in [1, 2] {
            let out = render(D, channels, params, Signal::at(1000.0, 20.0), 48_000);
            assert!(measure::sane(&out), "{channels} channels");
            for (n, v) in out[0].iter().enumerate() {
                assert_eq!(v.to_bits(), input(Signal::at(1000.0, 20.0), n).to_bits());
            }
        }
    }
}

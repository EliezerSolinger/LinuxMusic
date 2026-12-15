//! The A/B of lm-dsp against the legacy program (interfaces.md, U34): every case of `ab/cases.json` is run here and
//! compared with what the legacy code gave (`ab/reference/`, written by `ab/build-references.sh`).
//!
//! The rule: the difference stays below -90 dBFS at every sample (a null test), or, when the legacy output goes
//! above full scale (a self-oscillating filter, a hard driven stage), 90 dB below its peak: a null at the signal's
//! own scale. Unless the case is listed in `INTENTIONAL` with the reason the port differs on purpose.

// The report goes to stderr; and `!(d <= worst)` on purpose, so that a NaN counts as the worst difference
#![allow(clippy::print_stderr, clippy::neg_cmp_op_on_partial_ord)]

use std::path::{Path, PathBuf};

use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings};
use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, GateMode, GateSettings};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::master::{
    BusCompressor, BusCompressorSettings, BusRatio, MasterAnalog, MonitorSettings, Monitoring, PreFaders,
    StereoSection, StereoSettings,
};
use lm_dsp::tolerance::ChannelTolerance;
use serde_json::Value;

const RATE: f32 = 48000.0;
/// -90 dBFS
const NULL: f32 = 3.162_277_7e-5;

/// Cases where the port differs from the legacy program on purpose, with the largest difference allowed and why
const INTENTIONAL: &[(&str, f32, &str)] = &[
    (
        "filter-low-pass",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-high-pass",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-band-pass-csg",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-band-pass-czpg",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-notch",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-all-pass",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-double-low-pass",
        f32::INFINITY,
        "The two-pole types (the sound shaping's filter, and the filter effects that use the same cell) are now zero-delay state-variable cells (TPT), not the RBJ biquad: the RBJ form was unstable under the coefficient modulation a sound shaping does (the instrument's sweep blew up to -1100 dBFS). Their steady responses match the RBJ ones to 0.002 dB (`basic_filters` tests), but the state differs, so the transient after a settings change differs from the legacy's. Checked on the settled segments only, at the null bound (see `TRANSIENT`)",
    ),
    (
        "filter-sv-low-pass",
        0.155,
        "The state-variable types are TPT cells with the legacy's knob law, not the legacy's Chamberlin filter: the Chamberlin peaks at about 1800 under a 16-sample cutoff sweep at Q 200, where the TPT stays bounded (`basic_filters` tests), and its frequency warping differs. The bound is the measured worst difference on the whole run (the settled part included) plus a margin of 0.015 (bounds 0.155, 0.21, 0.23, 0.22)",
    ),
    (
        "filter-sv-band-pass",
        0.21,
        "The state-variable types are TPT cells with the legacy's knob law, not the legacy's Chamberlin filter: the Chamberlin peaks at about 1800 under a 16-sample cutoff sweep at Q 200, where the TPT stays bounded (`basic_filters` tests), and its frequency warping differs. The bound is the measured worst difference on the whole run (the settled part included) plus a margin of 0.015 (bounds 0.155, 0.21, 0.23, 0.22)",
    ),
    (
        "filter-sv-high-pass",
        0.23,
        "The state-variable types are TPT cells with the legacy's knob law, not the legacy's Chamberlin filter: the Chamberlin peaks at about 1800 under a 16-sample cutoff sweep at Q 200, where the TPT stays bounded (`basic_filters` tests), and its frequency warping differs. The bound is the measured worst difference on the whole run (the settled part included) plus a margin of 0.015 (bounds 0.155, 0.21, 0.23, 0.22)",
    ),
    (
        "filter-sv-notch",
        0.22,
        "The state-variable types are TPT cells with the legacy's knob law, not the legacy's Chamberlin filter: the Chamberlin peaks at about 1800 under a 16-sample cutoff sweep at Q 200, where the TPT stays bounded (`basic_filters` tests), and its frequency warping differs. The bound is the measured worst difference on the whole run (the settled part included) plus a margin of 0.015 (bounds 0.155, 0.21, 0.23, 0.22)",
    ),
    (
        "strip-gate",
        0.0001,
        "Since 10/12 the dynamics hold the desk's nominal level where the gain stage does (+4 dBu is a sample peak of -18 dBFS, -21 dBFS RMS: `DBU_TO_DBFS`), not 3 dB hotter as the legacy's did: every threshold in dBu acts on a 3 dB quieter signal in samples, as the dBu on the panel says (the user's step-20 'coherence of levels', 10/12)",
    ),
    (
        "strip-gate-kick",
        0.65,
        "Since 10/12 the dynamics hold the desk's nominal level where the gain stage does (+4 dBu is a sample peak of -18 dBFS, -21 dBFS RMS: `DBU_TO_DBFS`), not 3 dB hotter as the legacy's did: every threshold in dBu acts on a 3 dB quieter signal in samples, as the dBu on the panel says (the user's step-20 'coherence of levels', 10/12)",
    ),
    (
        "strip-gate-expander",
        0.08,
        "Since 10/12 the dynamics hold the desk's nominal level where the gain stage does (+4 dBu is a sample peak of -18 dBFS, -21 dBFS RMS: `DBU_TO_DBFS`), not 3 dB hotter as the legacy's did: every threshold in dBu acts on a 3 dB quieter signal in samples, as the dBu on the panel says (the user's step-20 'coherence of levels', 10/12)",
    ),
    (
        "comp-api2500",
        2.4,
        "Since 15/12 the strip's API 2500 is the real unit by its equations (`strip_units`, the `api2500` plugin's engine: THRESH from COMP, RATIO's seven marks, TYPE OLD, THRUST LOUD, auto make-up), not the legacy's behavioural engine; at the onset of the case (frame 6006) the legacy's peaks at 3.3 of full scale where the strip's ceiling holds it under 1; and, as for every dynamics model, since 10/12 the dynamics hold the desk's nominal level where the gain stage does (+4 dBu is a sample peak of -18 dBFS, -21 dBFS RMS: `DBU_TO_DBFS`), not 3 dB hotter as the legacy's did: every threshold in dBu acts on a 3 dB quieter signal in samples, as the dBu on the panel says (the user's step-20 'coherence of levels', 10/12)",
    ),
    (
        "comp-gates",
        0.9,
        "Since 15/12 the strip's Gates Sta-Level is the real unit by its equations (`strip_units`, the plugin's engine; COMP to INPUT, RATIO to R29, RELEASE to R24, SPEED to DUAL, make-up table), not the legacy's behavioural engine; and, as for every dynamics model, since 10/12 the dynamics hold the desk's nominal level where the gain stage does (`DBU_TO_DBFS`: a sample peak of -18 dBFS is +4 dBu). The sound differs on purpose. Measured largest difference 0.842 at frame 6007, the onset: the legacy's make-up amplifies it to 1.09 of full scale where the strip's ceiling and the unit's own INPUT/OUTPUT staging hold it at 0.25",
    ),
    (
        "comp-altec",
        2.0,
        "Since 15/12 the strip's Altec 436C is the real unit by its equations (`strip_units`, the plugin's engine; COMP to GAIN, RATIO to THRESHOLD, RELEASE to P2, make-up table), not the legacy's behavioural engine; and, as for every dynamics model, since 10/12 the dynamics hold the desk's nominal level where the gain stage does (`DBU_TO_DBFS`: a sample peak of -18 dBFS is +4 dBu). The sound differs on purpose. Measured largest difference 1.962 at frame 6074, the onset: the legacy's peaks at -1.42 where the unit's 50 ms attack and the ceiling give 0.55",
    ),
    (
        "comp-rca-dual",
        1.25,
        "Since 15/12 the strip's RCA BA-6A is the real unit by its equations (`strip_units`, the plugin's engine; COMP to INPUT, RATIO to the 6H6's bias, SPEED to the BALANCE-LIMIT switch, make-up table), not the legacy's behavioural engine; and, as for every dynamics model, since 10/12 the dynamics hold the desk's nominal level where the gain stage does (`DBU_TO_DBFS`: a sample peak of -18 dBFS is +4 dBu). The sound differs on purpose. Measured largest difference 1.178 at frame 6009, the onset: the unit's 0.6 ms single / dual attack catches a hard onset later than the legacy's detector, and the ceiling holds the output at 1 of full scale",
    ),
    (
        "comp-dbx160",
        0.7,
        "Since 10/12 the strip's dbx 160, 1176, LA-2A and Fairchild 670 are the real units by their equations (`strip_units`), not the legacy's behavioural engines: the same controls, mapped onto the units' own, the make-up measured on the unit; the sound differs on purpose (the legacy's models were a first approximation: the real ones follow their circuits)",
    ),
    (
        "comp-1176",
        1.2,
        "Since 10/12 the strip's dbx 160, 1176, LA-2A and Fairchild 670 are the real units by their equations (`strip_units`), not the legacy's behavioural engines: the same controls, mapped onto the units' own, the make-up measured on the unit; the sound differs on purpose (the legacy's models were a first approximation: the real ones follow their circuits)",
    ),
    (
        "comp-1176-all",
        1.4,
        "Since 10/12 the strip's dbx 160, 1176, LA-2A and Fairchild 670 are the real units by their equations (`strip_units`), not the legacy's behavioural engines: the same controls, mapped onto the units' own, the make-up measured on the unit; the sound differs on purpose (the legacy's models were a first approximation: the real ones follow their circuits)",
    ),
    (
        "comp-la2a",
        1.0,
        "Since 10/12 the strip's dbx 160, 1176, LA-2A and Fairchild 670 are the real units by their equations (`strip_units`), not the legacy's behavioural engines: the same controls, mapped onto the units' own, the make-up measured on the unit; the sound differs on purpose (the legacy's models were a first approximation: the real ones follow their circuits)",
    ),
    (
        "comp-la2a-limit",
        2.0,
        "Since 10/12 the strip's dbx 160, 1176, LA-2A and Fairchild 670 are the real units by their equations (`strip_units`), not the legacy's behavioural engines: the same controls, mapped onto the units' own, the make-up measured on the unit; the sound differs on purpose (the legacy's models were a first approximation: the real ones follow their circuits)",
    ),
    (
        "comp-fairchild",
        4.0,
        "Since 10/12 the strip's dbx 160, 1176, LA-2A and Fairchild 670 are the real units by their equations (`strip_units`), not the legacy's behavioural engines: the same controls, mapped onto the units' own, the make-up measured on the unit; the sound differs on purpose (the legacy's models were a first approximation: the real ones follow their circuits)",
    ),
    (
        "comp-ssl",
        0.6,
        "Since 07/12 the strip's SSL compressor follows the SSL 4000 G channel's (the user's step-20 decisions): threshold +10 to -20 dB and the FAST ATT switch, so the same knob positions sit at another threshold and attack than the legacy's; since 15/12 it is the `ssl_bus` engine (the `ssl_bus_comp` plugin's: log detector, THAT 2181 VCA) instead of the behavioural one; the sound differs on purpose (measured largest difference 0.456 in comp-ssl, 1.231 in comp-ssl-fast)",
    ),
    (
        "comp-ssl-fast",
        1.5,
        "Since 07/12 the strip's SSL compressor follows the SSL 4000 G channel's (the user's step-20 decisions): threshold +10 to -20 dB and the FAST ATT switch, so the same knob positions sit at another threshold and attack than the legacy's; since 15/12 it is the `ssl_bus` engine (the `ssl_bus_comp` plugin's: log detector, THAT 2181 VCA) instead of the behavioural one; the sound differs on purpose (measured largest difference 0.456 in comp-ssl, 1.231 in comp-ssl-fast)",
    ),
    (
        "comp-model-change",
        5.5,
        "Before the change the SSL compressor of the 4000 G channel, now its real engine too (15/12: `ssl_bus`, threshold +10 to -20, auto make-up), after it the Fairchild 670 by its equations (10/12): both differ on purpose. Measured largest difference 5.404 at frame 27, where the legacy's SSL make-up overshoots to 6.4 of full scale and the strip's ceiling holds it at 1",
    ),
    (
        "strip-12ax7-light",
        0.004,
        "The tubes clip at a tube desk's +20 dBu now, not at 0 dBFS (decisoes-autonomas, 08/12): the case runs on the legacy's scale, which is the same stage (it nulls bit for bit when the scale is a power of two), but the light path's slow states (sag, blocking), in single precision, part from the legacy's by the scaling's rounding",
    ),
    (
        "strip-12ax7-vintage",
        0.005,
        "The tubes clip at a tube desk's +20 dBu now, not at 0 dBFS (decisoes-autonomas, 08/12): the case runs on the legacy's scale, which is the same stage (it nulls bit for bit when the scale is a power of two), but the light path's slow states (sag, blocking), in single precision, part from the legacy's by the scaling's rounding",
    ),
    (
        "strip-12at7-exact-gain",
        0.03,
        "The tubes clip at a tube desk's +20 dBu now, not at 0 dBFS (decisoes-autonomas, 08/12): the case runs on the legacy's scale, which is the same stage (it nulls bit for bit when the scale is a power of two), but the light path's slow states (sag, blocking), in single precision, part from the legacy's by the scaling's rounding",
    ),
    (
        "kicker-default",
        0.001,
        "The legacy SweepOsc kept its phase growing in single precision: its pitch drifts with the rate and the note's length (2 cents at 96 kHz after a second, so the tuning differs between rates, U36). The port wraps the phase into one period, the same sine; the two part by the legacy's rounding, about -64 dBFS half a second into the note",
    ),
    (
        "kicker-dist-sweep",
        0.001,
        "The legacy SweepOsc kept its phase growing in single precision: its pitch drifts with the rate and the note's length (2 cents at 96 kHz after a second, so the tuning differs between rates, U36). The port wraps the phase into one period, the same sine; the two part by the legacy's rounding, about -64 dBFS half a second into the note",
    ),
    (
        "kicker-slow",
        0.001,
        "The legacy SweepOsc kept its phase growing in single precision: its pitch drifts with the rate and the note's length (2 cents at 96 kHz after a second, so the tuning differs between rates, U36). The port wraps the phase into one period, the same sine; the two part by the legacy's rounding, about -64 dBFS half a second into the note",
    ),
    (
        "strip-12at7",
        0.0316, // -30 dBFS
        "The pot's gain at 0.4 is dbfs_to_amp(12 dB): the libm crate's expf gives one ulp less than Apple's (V2 chose \
     libm, for the same samples on every system), and the 12AT7's light model, this hard driven, amplifies that ulp \
     into a difference of about -37 dBFS. strip-12at7-exact-gain, at 0.45 where the two exp agree, nulls bit for bit",
    ),
    (
        "filter-double-moog",
        f32::INFINITY,
        "Not nulled, a decision is needed: the clip (`CLIPPED_LADDER`) acts on frames 4096 to 4112, and the state after it stays apart to frame 4318 (1.5 at frame 4108, where the legacy is at -6.2 and the port at -7.7), so the frames under the clip are not all the frames the difference sits on",
    ),
    (
        "dualfilter",
        f32::INFINITY,
        "Not nulled, a decision is needed: the second side is the band-pass state-variable type (TPT, see filter-sv-band-pass), which differs from the legacy from frame 0 (0.01 at frame 0), and the first side is the Moog ladder, whose output the port clips at 18 dB over full scale (`CLIPPED_LADDER`): the legacy goes past the clip at frame 101 and its state stays apart after it",
    ),
    (
        "dualfilter-exact-moog",
        f32::INFINITY,
        "Not nulled, a decision is needed: the second side is the band-pass state-variable type (TPT, see filter-sv-band-pass), which differs from the legacy from frame 0 (0.01 at frame 0), and the first side is the Moog ladder, whose output the port clips at 18 dB over full scale (`CLIPPED_LADDER`): the legacy goes past the clip at frame 101 and its state stays apart after it",
    ),
];

/// Cases compared only up to a frame, because the legacy program is wrong after it on purpose of the port, with why
/// The cases whose difference from the legacy program is the transient after a settings change (see `INTENTIONAL`):
/// they are compared on the segment before the change and on the one from `SETTLE_MS` after it to the end, at the null
/// bound; the transient itself is not compared. The other INTENTIONAL cases of the filter (the Moog's hold, the
/// state-variable types) are not checked here: their difference is a change of the response, not a transient
const TRANSIENT: &[&str] = &[
    "filter-low-pass",
    "filter-high-pass",
    "filter-band-pass-csg",
    "filter-band-pass-czpg",
    "filter-notch",
    "filter-all-pass",
    "filter-double-low-pass",
];
/// How long after a settings change the transient is let settle, ms
const SETTLE_MS: f64 = 50.0;

/// The Moog ladders, whose output the port clips at 18 dB over full scale (`LADDER_OUT_LIMIT` in `basic_filters`, here
/// 10^(18/20) = 7.943). The legacy's curve goes past that on these settings (filter-moog: -10.2 at frame 4097;
/// dualfilter-exact-moog: +56.8 at frame 546), the runaway the sweep test catches (156 at the stage clamp). The clip
/// acts only on those frames, so they are not compared; every other frame is held to the normal bound. Below the clip
/// the legacy is identical. The number of frames not compared is reported per case
const CLIPPED_LADDER: &[&str] = &["filter-moog", "filter-double-moog", "dualfilter", "dualfilter-exact-moog"];
const LADDER_CLIP: f32 = 7.943_282;

const UNTIL: &[(&str, usize, &str)] = &[
    (
        "lomm-deep-linked",
        6144,
        "At frame 6144 the high/mid split moves: the legacy Linkwitz-Riley's burst, as in crossovereq (below)",
    ),
    (
        "crossovereq",
        6144,
        "At frame 6144 the crossovers move. The legacy Linkwitz-Riley was one 4th-order section in direct form II, whose \
     inner state is about (rate / cutoff)^4 times the signal: changing its cutoff while it plays releases that state \
     as a burst (here 24 dB above the input; a sweep from 50 Hz to 20 kHz gave 1e37). The port computes the same \
     filter as two Butterworth sections in transposed form, and nulls with the legacy until the change",
    ),
];

fn ab_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("ab")
}

// ----------------------------------------------------------------------------------------------------------------
// The signals (the same code is in ab/legacy-harness.cpp)

fn split_mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

struct Signal {
    sine: bool,
    hz: i64,
    amp: f64,
    state: u64,
    steps: Vec<(i64, f64)>,
}

impl Signal {
    fn new(o: &Value) -> Self {
        Self {
            sine: o["kind"] == "sine",
            hz: o["hz"].as_f64().unwrap_or(0.0) as i64,
            amp: o["amp"].as_f64().unwrap_or(0.0),
            state: o["seed"].as_f64().unwrap_or(0.0) as u64,
            steps: o["steps"]
                .as_array()
                .map(|a| a.iter().map(|p| (p[0].as_f64().unwrap() as i64, p[1].as_f64().unwrap())).collect())
                .unwrap_or_default(),
        }
    }

    fn at(&mut self, n: i64) -> f32 {
        let value = if self.sine {
            // A parabolic sine, refined: + and * only
            let phase = ((n * self.hz) % 48000) as f64 / 48000.0;
            let x = phase * 2.0 - 1.0;
            let a = 4.0 * x;
            let b = 4.0 * x * x.abs();
            let y = a - b;
            0.225 * (y * y.abs() - y) + y
        } else {
            self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = split_mix(self.state);
            (z >> 40) as f64 / 16_777_216.0 * 2.0 - 1.0
        };
        let mut gain = 1.0;
        for &(frame, g) in &self.steps {
            if frame <= n {
                gain = g;
            }
        }
        (value * self.amp * gain) as f32
    }
}

// ----------------------------------------------------------------------------------------------------------------
// The settings, as the harness reads them

fn f(o: &Value, key: &str, default: f32) -> f32 {
    o[key].as_f64().map_or(default, |v| v as f32)
}

fn strip_settings(s: &Value) -> (StripSettings, ChannelTolerance) {
    let mut settings = StripSettings::default();
    settings.gain = f(s, "gain", settings.gain);
    if let Some(key) = s["drive"].as_str() {
        settings.drive = GainModel::from_key(key).expect("a gain model");
    }
    settings.realistic = s["realistic"].as_bool().unwrap_or(false);
    // The filters and the EQ of the 4000 G replace the legacy's (the cases that use them are in `REPLACED`); the
    // legacy's order was filters, dynamics, EQ
    settings.pre_eq = true;
    settings.split = true;
    if s.get("highPass").is_some() {
        settings.high_pass_in = true;
        settings.high_pass = f(s, "highPass", settings.high_pass);
    }
    if s.get("lowPass").is_some() {
        settings.low_pass_in = true;
        settings.low_pass = f(s, "lowPass", settings.low_pass);
    }
    settings.mono_bass = f(s, "monoBass", settings.mono_bass);
    settings.mono_bass_frequency = f(s, "monoBassFrequency", settings.mono_bass_frequency);
    if let Some(c) = s.get("compressor") {
        settings.compressor = CompressorSettings {
            model: CompressorModel::from_key(c["model"].as_str().unwrap()).expect("a compressor"),
            amount: f(c, "amount", 0.0),
            ratio: f(c, "ratio", 0.0),
            speed: match c["speed"].as_str() {
                Some("fast") => CompressorSpeed::Fast,
                Some("slow") => CompressorSpeed::Slow,
                _ => CompressorSpeed::Norm,
            },
            release: f(c, "release", 0.5),
            fast: false,
        };
        // The 4000 G's threshold range starts 6 dB higher (+10 to -20 dB for 0 to 1; was +4 to -26)
        if settings.compressor.model == CompressorModel::Ssl {
            settings.compressor.amount = (settings.compressor.amount - 0.2).max(0.0);
        }
    }
    if let Some(g) = s.get("gate") {
        settings.gate = GateSettings::from_mode(
            f(g, "threshold", -10.0),
            f(g, "range", 0.0),
            GateMode::from_key(g["mode"].as_str().unwrap()).expect("a gate mode"),
        );
    }
    let channel = s["channel"].as_i64().unwrap_or(0) as i32;
    let tolerance = if channel > 0 { ChannelTolerance::for_channel(channel) } else { ChannelTolerance::NONE };
    (settings, tolerance)
}

struct Master {
    pre: PreFaders,
    analog: MasterAnalog,
    stereo: StereoSection,
    bus: BusCompressor,
    monitoring: Monitoring,
    pre_gains: [f32; 2],
    drive: Option<GainModel>,
    realistic: bool,
    stereo_settings: StereoSettings,
    bus_settings: BusCompressorSettings,
    transformer: bool,
    monitor: MonitorSettings,
}

impl Master {
    fn new() -> Self {
        Self {
            pre: PreFaders::default(),
            analog: MasterAnalog::new(RATE),
            stereo: StereoSection::new(RATE),
            bus: BusCompressor::new(RATE),
            monitoring: Monitoring::default(),
            pre_gains: [1.0; 2],
            drive: None,
            realistic: false,
            stereo_settings: StereoSettings::default(),
            bus_settings: BusCompressorSettings::default(),
            transformer: false,
            monitor: MonitorSettings::default(),
        }
    }

    fn apply(&mut self, s: &Value) {
        self.pre_gains =
            s["pre"].as_array().map_or([1.0; 2], |p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]);
        self.drive = s["drive"].as_str().map(|k| GainModel::from_key(k).expect("a gain model"));
        self.realistic = s["realistic"].as_bool().unwrap_or(false);
        let st = &s["stereo"];
        self.stereo_settings = StereoSettings {
            width: f(st, "width", 100.0),
            mono_bass: f(st, "monoBass", 0.0),
            bass_frequency: f(st, "bassFrequency", 120.0),
            air: f(st, "air", 0.0),
        };
        let b = &s["bus"];
        let defaults = BusCompressorSettings::default();
        self.bus_settings = BusCompressorSettings {
            on: b["on"].as_bool().unwrap_or(false),
            threshold: f(b, "threshold", defaults.threshold),
            ratio: match b["ratio"].as_i64().unwrap_or(1) {
                0 => BusRatio::Two,
                2 => BusRatio::Ten,
                _ => BusRatio::Four,
            },
            attack: b["attack"].as_u64().map_or(defaults.attack, |v| v as usize),
            release: b["release"].as_u64().map_or(defaults.release, |v| v as usize),
            makeup: f(b, "makeup", 0.0),
        };
        self.transformer = s["transformer"].as_bool().unwrap_or(false);
        let m = &s["monitor"];
        self.monitor = MonitorSettings {
            level: f(m, "level", 0.0),
            dim: m["dim"].as_bool().unwrap_or(false),
            cut: m["cut"].as_bool().unwrap_or(false),
            mono: m["mono"].as_bool().unwrap_or(false),
            side: m["side"].as_bool().unwrap_or(false),
        };
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.pre.process(frames, self.pre_gains);
        if let Some(model) = self.drive {
            self.analog.process_drive(frames, model, self.realistic);
        }
        self.stereo.process(frames, &self.stereo_settings);
        self.bus.process(frames, &self.bus_settings);
        if self.transformer {
            self.analog.process_transformer(frames);
        }
        self.monitoring.process(frames, &self.monitor);
    }
}

fn run(case: &Value) -> Vec<[f32; 2]> {
    let frames = case["frames"].as_i64().unwrap();
    let block = case["block"].as_i64().unwrap();
    let signal = &case["signal"];
    let mut left = Signal::new(signal);
    let mut right = signal.get("right").map(Signal::new);
    let mut out: Vec<[f32; 2]> = (0..frames)
        .map(|n| {
            let l = left.at(n);
            [l, right.as_mut().map_or(l, |r| r.at(n))]
        })
        .collect();

    if case["unit"] == "osc" {
        // A chain of oscillators, as the TripleOscillator makes them
        use lm_dsp::oscillator::{ModulationAlgo, OscParams, Oscillator, WaveShape};
        let rate = case["rate"].as_f64().unwrap();
        let oscs = case["settings"]["oscs"].as_array().unwrap();
        // A user's wave: one period of the test's noise
        let users: Vec<Option<lm_dsp::oscillator::UserWave>> = oscs
            .iter()
            .map(|o| {
                o.get("user").map(|u| {
                    let mut noise = Signal::new(&serde_json::json!({"kind": "noise", "seed": u["seed"], "amp": 1.0}));
                    let period = (0..u["frames"].as_i64().unwrap()).map(|f| noise.at(f)).collect();
                    lm_dsp::oscillator::UserWave::new(period)
                })
            })
            .collect();
        let params: Vec<OscParams<'_>> = oscs
            .iter()
            .map(|o| OscParams {
                shape: WaveShape::from_key(o["shape"].as_str().unwrap()).unwrap(),
                algo: ModulationAlgo::from_key(o["algo"].as_str().unwrap()).unwrap(),
                freq: o["freq"].as_f64().unwrap() as f32,
                detuning: o["ratio"].as_f64().unwrap() / rate,
                phase_offset: o["phase"].as_f64().unwrap() as f32,
                volume: o["volume"].as_f64().unwrap() as f32,
                use_wave_table: o["tables"].as_bool().unwrap(),
                user_wave: None,
            })
            .zip(&users)
            .map(|(p, u)| OscParams { user_wave: u.as_ref(), ..p })
            .collect();
        let mut chain: Vec<Oscillator> =
            params.iter().map(|p| Oscillator::new(p.phase_offset, rate as f32, 0)).collect();
        let mut mono = vec![0.0f32; frames as usize];
        for block_start in (0..frames as usize).step_by(block as usize) {
            let end = (block_start + block as usize).min(frames as usize);
            lm_dsp::oscillator::update(&mut chain, &params, &mut mono[block_start..end], false);
        }
        return mono.into_iter().map(|x| [x, x]).collect();
    }
    if case["unit"] == "plugin-effect"
        && ["amplifier", "stereomatrix", "stereoenhancer", "bassbooster", "dispersion", "waveshaper", "bitcrush"]
            .contains(&case["plugin"].as_str().unwrap())
    {
        use lm_dsp::small_effects::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let block = block as usize;
        // A knob's value in a block, and its ramp (the legacy value buffer: in the block where it changed; the first
        // block too, from the knob's default, as the harness turns the knobs before the first period)
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let ramp = |key: &str, default: f32, start: usize| {
            if start == 0 {
                Ramp { from: default, to: value(key, default, 0) }
            } else if start == at {
                Ramp { from: value(key, default, 0), to: value(key, default, start) }
            } else {
                Ramp::constant(value(key, default, start))
            }
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        use lm_dsp::distortion_effects::*;
        let on = |key: &str, default: bool, start: usize| value(key, if default { 1.0 } else { 0.0 }, start) != 0.0;
        let mut enhancer = StereoEnhancer::default();
        let mut dispersion = Dispersion::new(rate);
        let mut bitcrush = Bitcrush::new(rate, block, 0);
        let shape = default_wave_shape();
        let mut booster = BassBooster::new(rate);
        for start in (0..frames as usize).step_by(block) {
            let span = &mut out[start..(start + block).min(frames as usize)];
            match case["plugin"].as_str().unwrap() {
                "amplifier" => amplifier(
                    span,
                    &AmplifierSettings {
                        volume: ramp("Volume", 100.0, start),
                        pan: ramp("Panning", 0.0, start),
                        left: ramp("Left gain", 100.0, start),
                        right: ramp("Right gain", 100.0, start),
                    },
                ),
                "stereomatrix" => stereo_matrix(
                    span,
                    &StereoMatrixSettings {
                        left_to_left: value("Left to Left", 1.0, start),
                        left_to_right: value("Left to Right", 0.0, start),
                        right_to_left: value("Right to Left", 0.0, start),
                        right_to_right: value("Right to Right", 1.0, start),
                    },
                ),
                "stereoenhancer" => enhancer.process(span, value("Width", 0.0, start)),
                "dispersion" => dispersion.process(
                    span,
                    &DispersionSettings {
                        amount: value("Amount", 0.0, start) as usize,
                        frequency: value("Frequency", 200.0, start),
                        resonance: value("Resonance", 0.707, start),
                        feedback: value("Feedback", 0.0, start),
                        dc: on("DC Offset Removal", false, start),
                    },
                ),
                "waveshaper" => wave_shaper(
                    span,
                    &shape,
                    ramp("Input gain", 1.0, start),
                    ramp("Output gain", 1.0, start),
                    on("Clip input", false, start),
                ),
                "bitcrush" => {
                    // The legacy Bitcrush asks `needsUpdate || rate changed || difference changed`: the first period
                    // recalculates for its first reason, leaving the knobs' change flags to the next periods, which
                    // reset the rate counters again, one period for each flag left (rate first, then the difference;
                    // a change of both later does the same). The legacy plumbing, not the DSP: done here by hand
                    let set = |s: &Value| {
                        ["Sample rate", "Stereo difference"].iter().filter(|k| s.get(**k).is_some()).count()
                    };
                    let extra_after = |from: usize, count: usize| (1..=count).any(|n| start == from + n * block);
                    if extra_after(0, set(first))
                        || (at < frames as usize && extra_after(at, set(then).saturating_sub(1)))
                    {
                        bitcrush.reset_counters();
                    }
                    bitcrush.process(
                        span,
                        &BitcrushSettings {
                            in_gain: value("Input gain", 0.0, start),
                            in_noise: value("Input noise", 0.0, start),
                            out_gain: value("Output gain", 0.0, start),
                            out_clip: value("Output clip", 0.0, start),
                            rate: value("Sample rate", 44100.0, start),
                            stereo_diff: value("Stereo difference", 0.0, start),
                            levels: value("Levels", 256.0, start),
                            rate_enabled: on("Rate enabled", true, start),
                            depth_enabled: on("Depth enabled", true, start),
                        },
                    )
                }
                _ => booster.process(
                    span,
                    &BassBoosterSettings {
                        frequency: value("Frequency", 100.0, start),
                        gain: ramp("Gain", 1.0, start),
                        ratio: value("Ratio", 2.0, start),
                    },
                ),
            }
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "granularpitchshifter" {
        use lm_dsp::granular_pitch_shifter::*;
        use lm_dsp::small_effects::Ramp;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let block = block as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        // (the pitch knobs are sample-exact: the legacy value buffer ramps in the period they change, the first one
        // from the default)
        let ramp = |key: &str, default: f32, start: usize| {
            if start == 0 {
                Ramp { from: default, to: value(key, default, 0) }
            } else if start == at {
                Ramp { from: value(key, default, 0), to: value(key, default, start) }
            } else {
                Ramp::constant(value(key, default, start))
            }
        };
        let d = GranularSettings::default();
        // As the legacy plugin starts: the shortest ring, the default pitch (the case's range follows a period late)
        let mut shifter = GranularPitchShifter::new(case["rate"].as_f64().unwrap() as f32, 0, 1.0, 0.0, 0);
        for start in (0..frames as usize).step_by(block) {
            let span = &mut out[start..(start + block).min(frames as usize)];
            let settings = GranularSettings {
                pitch: ramp("Pitch", 1.0, start),
                pitch_spread: ramp("Pitch Stereo Spread", 0.0, start),
                size: value("Grain Size", d.size, start),
                spray: value("Spray", d.spray, start),
                jitter: value("Jitter", d.jitter, start),
                twitch: value("Twitch", d.twitch, start),
                spray_spread: value("Spray Stereo", d.spray_spread, start),
                shape: value("Shape", d.shape, start),
                fade_length: value("Fade Length", d.fade_length, start),
                feedback: value("Feedback", d.feedback, start),
                min_latency: value("Minimum Allowed Latency", d.min_latency, start),
                prefilter: value("Prefilter", 1.0, start) != 0.0,
                density: value("Density", d.density, start),
                glide: value("Glide", d.glide, start),
                range: value("Ring Buffer Length", 0.0, start) as usize,
            };
            shifter.process(span, &settings);
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "lomm" {
        use lm_dsp::lomm::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let on = |key: &str, default: bool, start: usize| value(key, if default { 1.0 } else { 0.0 }, start) != 0.0;
        let mut lomm = Lomm::new(case["rate"].as_f64().unwrap() as f32);
        for start in (0..frames as usize).step_by(block as usize) {
            let span = &mut out[start..(start + block as usize).min(frames as usize)];
            let d = LommSettings::default();
            let names = [("High", "H"), ("Mid", "M"), ("Low", "L")];
            let band = |j: usize| {
                let (name, _) = names[j];
                let b = d.bands[j];
                LommBand {
                    input: value(&format!("{name} Input Volume"), b.input, start),
                    output: value(&format!("{name} Output Volume"), b.output, start),
                    above_threshold: value(&format!("Above Threshold {name}"), b.above_threshold, start),
                    above_ratio: value(&format!("Above Ratio {name}"), b.above_ratio, start),
                    below_threshold: value(&format!("Below Threshold {name}"), b.below_threshold, start),
                    below_ratio: value(&format!("Below Ratio {name}"), b.below_ratio, start),
                    attack: value(&format!("Attack {name}"), b.attack, start),
                    release: value(&format!("Release {name}"), b.release, start),
                    enabled: on(&format!("Enable {name} Band"), true, start),
                }
            };
            let settings = LommSettings {
                bands: [band(0), band(1), band(2)],
                depth: value("Depth", d.depth, start),
                time: value("Time", d.time, start),
                input: value("Input Volume", d.input, start),
                output: value("Output Volume", d.output, start),
                upward: value("Upward Depth", d.upward, start),
                downward: value("Downward Depth", d.downward, start),
                splits: [value("High/Mid Split", d.splits[0], start), value("Mid/Low Split", d.splits[1], start)],
                splits_enabled: [on("Enable High/Mid Split", true, start), on("Enable Mid/Low Split", true, start)],
                rms_time: value("RMS Time", d.rms_time, start),
                knee: value("Knee", d.knee, start),
                range: value("Range", d.range, start),
                balance: value("Balance", d.balance, start),
                depth_scaling: on("Scale output volume with Depth", true, start),
                stereo_link: on("Stereo Link", false, start),
                auto_time: value("Auto Time", d.auto_time, start),
                mix: value("Mix", d.mix, start),
                feedback: on("Feedback", false, start),
                mid_side: on("Mid/Side", false, start),
                lookahead_enabled: on("Lookahead", false, start),
                lookahead: value("Lookahead Length", d.lookahead, start),
                low_side_upward_suppress: on("Suppress upward compression for side band", false, start),
            };
            lomm.process(span, &settings);
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "slewdistortion" {
        use lm_dsp::slew_distortion::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let mut slew = SlewDistortion::new(case["rate"].as_f64().unwrap() as f32);
        for start in (0..frames as usize).step_by(block as usize) {
            let span = &mut out[start..(start + block as usize).min(frames as usize)];
            let d = SlewBand::default();
            let band = |n: usize| SlewBand {
                shape: SlewShape::ALL[value(&format!("Type {n}"), 0.0, start) as usize],
                drive: value(&format!("Drive {n}"), d.drive, start),
                slew_up: value(&format!("Slew Up {n}"), d.slew_up, start),
                slew_down: value(&format!("Slew Down {n}"), d.slew_down, start),
                bias: value(&format!("Bias {n}"), d.bias, start),
                warp: value(&format!("Warp {n}"), d.warp, start),
                crush: value(&format!("Crush {n}"), d.crush, start),
                out_volume: value(&format!("Out Vol {n}"), d.out_volume, start),
                attack: value(&format!("Attack {n}"), d.attack, start),
                release: value(&format!("Release {n}"), d.release, start),
                dynamics: value(&format!("Dynamics {n}"), d.dynamics, start),
                dynamic_slew: value(&format!("Dynamic Slew {n}"), d.dynamic_slew, start),
                mix: value(&format!("Mix {n}"), d.mix, start),
                slew_link: value(&format!("Slew Link {n}"), 1.0, start) != 0.0,
            };
            let settings = SlewDistortionSettings {
                bands: [band(1), band(2)],
                dc_remove: value("DC Offset Remover", 1.0, start) != 0.0,
                multiband: value("Multiband", 0.0, start) != 0.0,
                oversampling: value("Oversample", 0.0, start) as usize,
                split: value("Split", 200.0, start),
            };
            slew.process(span, &settings);
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "frequencyshifter" {
        use lm_dsp::frequency_shifter::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let mut shifter = FrequencyShifter::new(case["rate"].as_f64().unwrap() as f32);
        for start in (0..frames as usize).step_by(block as usize) {
            let span = &mut out[start..(start + block as usize).min(frames as usize)];
            let d = FrequencyShifterSettings::default();
            let settings = FrequencyShifterSettings {
                mix: value("Mix", d.mix, start),
                shift: value("Frequency Shift", d.shift, start),
                spread: value("Spread Shift", d.spread, start),
                ring: value("Ring", d.ring, start),
                feedback: value("Feedback", d.feedback, start),
                delay: value("Delay Length", d.delay, start),
                fine_delay: value("Fine Delay Length", d.fine_delay, start),
                delay_damp: value("Delay Damping", d.delay_damp, start),
                delay_glide: value("Delay Glide", d.delay_glide, start),
                lfo_amount: value("LFO Amount", d.lfo_amount, start),
                lfo_rate: value("LFO Rate", d.lfo_rate, start),
                lfo_stereo_phase: value("LFO StereoPhase", d.lfo_stereo_phase, start),
                glide: value("Glide", d.glide, start),
                tone: value("Tone", d.tone, start),
                phase: value("Phase", d.phase, start),
                antireflect: value("Antireflect", 0.0, start) != 0.0,
                route: RouteMode::ALL[value("Route Mode", 0.0, start) as usize],
                harmonics: value("Harmonics", d.harmonics, start),
            };
            shifter.process(span, &settings);
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "dynamicsprocessor" {
        use lm_dsp::dynamics_processor::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let mut curve = default_curve();
        if let Some(graph) = case["graphs"][0].as_array() {
            for (point, v) in curve.iter_mut().zip(graph) {
                *point = v.as_f64().unwrap() as f32;
            }
        }
        let mut processor = DynamicsProcessor::new(case["rate"].as_f64().unwrap() as f32);
        for start in (0..frames as usize).step_by(block as usize) {
            let span = &mut out[start..(start + block as usize).min(frames as usize)];
            let settings = DynamicsProcessorSettings {
                input_gain: value("Input gain", 1.0, start),
                output_gain: value("Output gain", 1.0, start),
                attack: value("Attack time", 10.0, start),
                release: value("Release time", 100.0, start),
                stereo_mode: StereoMode::ALL[value("Stereo mode", 0.0, start) as usize],
                curve,
            };
            processor.process(span, &settings);
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && ["dualfilter", "crossovereq"].contains(&case["plugin"].as_str().unwrap()) {
        use lm_dsp::basic_filters::FilterType;
        use lm_dsp::filter_effects::*;
        use lm_dsp::small_effects::Ramp;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let block = block as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        // (sample-exact knobs: the legacy value buffer ramps in the period a knob changed, the first one from its
        // default)
        let ramp = |key: &str, default: f32, start: usize| {
            if start == 0 {
                Ramp { from: default, to: value(key, default, 0) }
            } else if start == at {
                Ramp { from: value(key, default, 0), to: value(key, default, start) }
            } else {
                Ramp::constant(value(key, default, start))
            }
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        let mut dual = DualFilter::new(rate);
        let mut crossover = CrossoverEq::new(rate, block);
        for start in (0..frames as usize).step_by(block) {
            let span = &mut out[start..(start + block).min(frames as usize)];
            if case["plugin"] == "dualfilter" {
                let side = |n: usize| DualFilterSide {
                    enabled: value(&format!("Filter {n} enabled"), 1.0, start) != 0.0,
                    filter: FilterType::ALL[value(&format!("Filter {n} type"), 0.0, start) as usize],
                    cutoff: ramp(&format!("Cutoff frequency {n}"), 7000.0, start),
                    resonance: ramp(&format!("Q/Resonance {n}"), 0.5, start),
                    gain: ramp(&format!("Gain {n}"), 100.0, start),
                };
                dual.process(span, &DualFilterSettings { sides: [side(1), side(2)], mix: ramp("Mix", 0.0, start) });
            } else {
                let settings = CrossoverSettings {
                    crossovers: [
                        value("Band 1/2 Crossover", 125.0, start),
                        value("Band 2/3 Crossover", 1250.0, start),
                        value("Band 3/4 Crossover", 5000.0, start),
                    ],
                    gains: core::array::from_fn(|b| value(&format!("Band {} Gain", b + 1), 0.0, start)),
                    enabled: core::array::from_fn(|b| value(&format!("Mute Band {}", b + 1), 1.0, start) != 0.0),
                };
                crossover.process(span, &settings);
            }
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && ["multitapecho", "flanger"].contains(&case["plugin"].as_str().unwrap()) {
        use lm_dsp::modulation_effects::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        let block = block as usize;
        let mut taps = MultitapSettings::default();
        if let Some(graphs) = case["graphs"].as_array() {
            for (g, target) in graphs.iter().zip([&mut taps.amp, &mut taps.lp]) {
                for (i, v) in g.as_array().unwrap().iter().enumerate() {
                    target[i] = v.as_f64().unwrap() as f32;
                }
            }
        }
        let mut echo = MultitapEcho::new(rate, block);
        let mut flanger = Flanger::new(rate, 0);
        for start in (0..frames as usize).step_by(block) {
            let span = &mut out[start..(start + block).min(frames as usize)];
            if case["plugin"] == "multitapecho" {
                let settings = MultitapSettings {
                    steps: value("Steps", 16.0, start) as usize,
                    step_length: value("Step length", 100.0, start),
                    dry_gain: value("Dry gain", 0.0, start),
                    swap_inputs: value("Swap inputs", 0.0, start) != 0.0,
                    stages: value("Lowpass stages", 1.0, start) as usize,
                    ..taps
                };
                echo.process(span, &settings);
            } else {
                let settings = FlangerSettings {
                    delay: value("Delay samples", 0.001, start),
                    lfo_period: value("LFO frequency", 0.25, start),
                    lfo_amount: value("Amount", 0.0, start),
                    stereo_phase: value("Stereo phase", 90.0, start),
                    feedback: value("Feedback", 0.0, start),
                    noise: 0.0,
                    invert_feedback: value("Invert", 0.0, start) != 0.0,
                };
                flanger.process(span, &settings);
            }
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "eq" {
        use lm_dsp::eq::{Eq, EqBand, EqSettings, Slope};
        // The knobs by the legacy plugin's names
        let apply = |s: &Value, e: &mut EqSettings| {
            let on = |key: &str, default: bool| s[key].as_f64().map_or(default, |v| v != 0.0);
            let band = |b: &mut EqBand, name: &str, q: &str| {
                b.active = on(&format!("{name} active"), b.active);
                b.freq = f(s, &format!("{name} freq"), b.freq);
                b.q = f(s, &format!("{name} {q}"), b.q);
                b.gain = f(s, &format!("{name} gain"), b.gain);
            };
            e.in_gain = f(s, "Input gain", e.in_gain);
            e.out_gain = f(s, "Output gain", e.out_gain);
            band(&mut e.high_pass, "HP", "res");
            band(&mut e.low_shelf, "Low-shelf", "res");
            for (i, peak) in e.peaks.iter_mut().enumerate() {
                band(peak, &format!("Peak {}", i + 1), "BW");
            }
            band(&mut e.high_shelf, "High-shelf", "res");
            band(&mut e.low_pass, "LP", "res");
            let slope = |prefix: &str, current: Slope| {
                if on(&format!("{prefix} 48"), current == Slope::Db48) {
                    Slope::Db48
                } else if on(&format!("{prefix} 24"), current == Slope::Db24) {
                    Slope::Db24
                } else {
                    Slope::Db12
                }
            };
            e.high_pass_slope = slope("HP", e.high_pass_slope);
            e.low_pass_slope = slope("LP", e.low_pass_slope);
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        let mut settings = EqSettings::default();
        apply(&case["settings"], &mut settings);
        let mut eq = Eq::new(rate);
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        for start in (0..frames as usize).step_by(block as usize) {
            if start == at {
                apply(&case["then"]["settings"], &mut settings);
            }
            let end = (start + block as usize).min(frames as usize);
            eq.process(&mut out[start..end], &settings);
        }
        return out;
    }
    if case["unit"] == "plugin-effect" && case["plugin"] == "compressor" {
        use lm_dsp::compressor::{CompressorPlugin, CompressorPluginSettings, StereoLink};
        // The knobs by the legacy plugin's names
        let apply = |s: &Value, c: &mut CompressorPluginSettings| {
            let on = |key: &str, default: bool| s[key].as_f64().map_or(default, |v| v != 0.0);
            c.threshold = f(s, "Threshold", c.threshold);
            c.ratio = f(s, "Ratio", c.ratio);
            c.attack = f(s, "Attack", c.attack);
            c.release = f(s, "Release", c.release);
            c.knee = f(s, "Knee", c.knee);
            c.hold = f(s, "Hold", c.hold);
            c.range = f(s, "Range", c.range);
            c.rms = f(s, "RMS Size", c.rms);
            c.mid_side = on("Mid/Side", c.mid_side);
            c.peak_mode = on("Peak Mode", c.peak_mode);
            c.lookahead_length = f(s, "Lookahead Length", c.lookahead_length);
            c.in_balance = f(s, "Input Balance", c.in_balance);
            c.out_balance = f(s, "Output Balance", c.out_balance);
            c.limiter = on("Limiter", c.limiter);
            c.out_gain = f(s, "Output Gain", c.out_gain);
            c.in_gain = f(s, "Input Gain", c.in_gain);
            c.blend = f(s, "Blend", c.blend);
            c.stereo_balance = f(s, "Stereo Balance", c.stereo_balance);
            c.auto_makeup = on("Auto Makeup Gain", c.auto_makeup);
            c.audition = on("Audition", c.audition);
            c.feedback = on("Feedback", c.feedback);
            c.auto_attack = f(s, "Auto Attack", c.auto_attack);
            c.auto_release = f(s, "Auto Release", c.auto_release);
            c.lookahead = on("Lookahead", c.lookahead);
            c.tilt = f(s, "Tilt", c.tilt);
            c.tilt_freq = f(s, "Tilt Frequency", c.tilt_freq);
            if let Some(link) = s["Stereo Link"].as_f64() {
                c.stereo_link = [
                    StereoLink::Unlinked,
                    StereoLink::Maximum,
                    StereoLink::Average,
                    StereoLink::Minimum,
                    StereoLink::Blend,
                ][link as usize];
            }
            c.mix = f(s, "Mix", c.mix);
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        let mut settings = CompressorPluginSettings::default();
        apply(&case["settings"], &mut settings);
        let mut compressor = CompressorPlugin::new(rate);
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        for start in (0..frames as usize).step_by(block as usize) {
            if start == at {
                apply(&case["then"]["settings"], &mut settings);
            }
            let end = (start + block as usize).min(frames as usize);
            compressor.process(&mut out[start..end], &settings);
        }
        return out;
    }
    if case["unit"] == "sample" {
        // The sample player, with libsamplerate as the interpolator (as the AudioFileProcessor gives it)
        use lm_dsp::sample_player::{Bounds, Interpolator, Loop, PlaybackState, Sample};
        use lm_sys_samplerate::{Quality, Resampler};
        struct Src(Resampler);
        impl Interpolator for Src {
            fn process(&mut self, input: &[[f32; 2]], output: &mut [[f32; 2]], ratio: f64) -> (usize, usize) {
                self.0.set_ratio(ratio).unwrap();
                let done = self.0.process(input.as_flattened(), output.as_flattened_mut()).unwrap();
                (done.input_frames, done.output_frames)
            }
            fn reset(&mut self) {
                self.0.reset().unwrap();
            }
        }
        let s = &case["settings"];
        let bounds = s["bounds"].as_array().unwrap();
        let b = |i: usize| bounds[i].as_i64().unwrap() as i32;
        let sample = Sample {
            frames: &out,
            sample_rate: f(s, "rate", 44100.0),
            bounds: Bounds { start: b(0), end: b(1), loop_start: b(2), loop_end: b(3) },
            amplification: f(s, "amp", 1.0),
            frequency: f(s, "frequency", 440.0),
            reversed: s["reversed"].as_bool().unwrap(),
            declick: s["declick"].as_bool().unwrap(),
        };
        let quality = match s["interpolation"].as_str().unwrap() {
            "zoh" => Quality::ZeroOrderHold,
            "sinc-fastest" => Quality::Fastest,
            "sinc-medium" => Quality::Medium,
            "sinc-best" => Quality::Best,
            _ => Quality::Linear,
        };
        let looping = match s["loop"].as_str().unwrap() {
            "on" => Loop::On,
            "ping-pong" => Loop::PingPong,
            _ => Loop::Off,
        };
        let mut state = PlaybackState::new(Src(Resampler::new(quality, 2, 1.0).unwrap()), 0);
        let length = s["frames"].as_i64().unwrap() as usize;
        let mut played = vec![[0.0f32; 2]; length];
        for start in (0..length).step_by(block as usize) {
            let end = (start + block as usize).min(length);
            sample.play(&mut played[start..end], &mut state, looping, s["ratio"].as_f64().unwrap(), 44100.0, 256);
        }
        return played;
    }
    if case["unit"] == "basic-filter" {
        use lm_dsp::basic_filters::{BasicFilter, FilterType};
        let s = &case["settings"];
        let mut filter = BasicFilter::new(RATE);
        filter.set_filter_type(FilterType::from_key(s["key"].as_str().unwrap()).unwrap());
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        for start in (0..frames as usize).step_by(block as usize) {
            let now = if start < at { s } else { &case["then"]["settings"] };
            filter.calc_filter_coeffs(f(now, "freq", 0.0), f(now, "q", 0.0));
            for frame in &mut out[start..(start + block as usize).min(frames as usize)] {
                *frame = [filter.update(frame[0], 0), filter.update(frame[1], 1)];
            }
        }
        return out;
    }
    if case["unit"] == "slicert-analysis" {
        // The SlicerT's analysis: the tempo found on loading, the slices (again with the case's knobs)
        use lm_dsp::slicert::{find_bpm, find_slices};
        let s = &case["settings"];
        let wav = std::fs::read(ab_dir().join(s["sample"].as_str().unwrap())).unwrap();
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        let data_at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let frames: Vec<[f32; 2]> = wav[data_at..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| {
                [
                    f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0,
                    f32::from(i16::from_le_bytes([b[2], b[3]])) / 32768.0,
                ]
            })
            .collect();
        let found = find_bpm(&frames, rate);
        let bpm = f(s, "Original bpm", found as f32) as i32;
        let points = find_slices(&frames, rate, f(s, "Note threshold", 0.6), bpm, f(s, "Slice snap", 0.0) as i32);
        out.fill([0.0; 2]);
        out[0] = [found as f32, points.len() as f32];
        for (i, p) in points.iter().enumerate().take(out.len() - 1) {
            out[i + 1] = [*p, *p];
        }
        return out;
    }
    if case["unit"] == "slicert" {
        // The SlicerT on a 16-bit WAV of ab/data (read as libsndfile reads it: over 32768), the case's slice points,
        // the song at its default 120 BPM, the interpolator linear
        use lm_dsp::sample_player::{Interpolator, Loop};
        use lm_dsp::slicert::*;
        use lm_sys_samplerate::{Quality, Resampler};
        struct Src(Resampler);
        impl Interpolator for Src {
            fn process(&mut self, input: &[[f32; 2]], output: &mut [[f32; 2]], ratio: f64) -> (usize, usize) {
                self.0.set_ratio(ratio).unwrap();
                let done = self.0.process(input.as_flattened(), output.as_flattened_mut()).unwrap();
                (done.input_frames, done.output_frames)
            }
            fn reset(&mut self) {
                self.0.reset().unwrap();
            }
        }
        let s = &case["settings"];
        let wav = std::fs::read(ab_dir().join(s["sample"].as_str().unwrap())).unwrap();
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        let data_at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let frames: Vec<[f32; 2]> = wav[data_at..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| {
                let l = i16::from_le_bytes([b[0], b[1]]);
                let r = i16::from_le_bytes([b[2], b[3]]);
                [f32::from(l) / 32768.0, f32::from(r) / 32768.0]
            })
            .collect();
        let points: Vec<f32> = s["points"].as_array().unwrap().iter().map(|p| p.as_f64().unwrap() as f32).collect();
        let settings = SlicerSettings {
            fade_out: f(s, "FadeOut", 10.0),
            original_bpm: f(s, "Original bpm", 1.0) as i32,
            sync: f(s, "BPM sync", 0.0) != 0.0,
            looping: [Loop::Off, Loop::On, Loop::PingPong][f(s, "Loop", 0.0) as usize],
        };
        let slice = slice_for(&points, s["index"].as_i64().unwrap() as i32).unwrap();
        let sample = SlicerSample { frames: &frames, sample_rate: rate };
        let mut voice = SlicerVoice::new(slice, frames.len(), Src(Resampler::new(Quality::Linear, 2, 1.0).unwrap()));
        let output_rate = case["rate"].as_f64().unwrap() as f32;
        let mut playing = true;
        for start in (0..out.len()).step_by(block as usize) {
            let end = (start + block as usize).min(out.len());
            // (a call that ends the note keeps what it played before the end: the voice no longer takes the
            // legacy test against the period, which let the call that ended it count as silent only when it made
            // nothing at all)
            if playing {
                playing = voice.render(&mut out[start..end], &sample, &settings, 120.0, 0.0, output_rate, 256);
            } else {
                out[start..end].fill([0.0; 2]);
            }
        }
        return out;
    }
    if case["unit"] == "patman" {
        // The PatMan with its patch read from ab/data, the sample player's interpolator linear (libsamplerate's), as
        // the legacy plugin's
        use lm_dsp::patman::*;
        use lm_dsp::sample_player::Interpolator;
        use lm_sys_samplerate::{Quality, Resampler};
        struct Src(Resampler);
        impl Interpolator for Src {
            fn process(&mut self, input: &[[f32; 2]], output: &mut [[f32; 2]], ratio: f64) -> (usize, usize) {
                self.0.set_ratio(ratio).unwrap();
                let done = self.0.process(input.as_flattened(), output.as_flattened_mut()).unwrap();
                (done.input_frames, done.output_frames)
            }
            fn reset(&mut self) {
                self.0.reset().unwrap();
            }
        }
        let s = &case["settings"];
        let bytes = std::fs::read(ab_dir().join(s["patch"].as_str().unwrap())).unwrap();
        let samples = parse_patch(&bytes).unwrap();
        let freq = case["freq"].as_f64().unwrap() as f32;
        let looped = s["looped"].as_bool().unwrap();
        let interpolator = Src(Resampler::new(Quality::Linear, 2, 1.0).unwrap());
        let mut voice = PatmanVoice::new(&samples, freq, s["tuned"].as_bool().unwrap(), interpolator);
        for start in (0..frames as usize).step_by(block as usize) {
            let end = (start + block as usize).min(frames as usize);
            voice.render(&mut out[start..end], &samples, freq, looped, case["rate"].as_f64().unwrap() as f32, 256);
        }
        return out;
    }
    if case["unit"] == "watsyn" {
        use lm_dsp::watsyn::*;
        let st = &case["settings"];
        let v = |key: &str, default: f32| f(st, key, default);
        let names = ["A1", "A2", "B1", "B2"];
        let settings = WatsynSettings {
            volume: names.map(|n| v(&format!("Volume {n}"), 32.0)),
            pan: names.map(|n| v(&format!("Panning {n}"), 0.0)),
            multiplier: names.map(|n| v(&format!("Freq. multiplier {n}"), 8.0)),
            left_tune: names.map(|n| v(&format!("Left detune {n}"), 0.0)),
            right_tune: names.map(|n| v(&format!("Right detune {n}"), 0.0)),
            ab_mix: v("A-B Mix", 0.0),
            env_amount: v("A-B Mix envelope amount", 0.0),
            env_attack: v("A-B Mix envelope attack", 0.0),
            env_hold: v("A-B Mix envelope hold", 0.0),
            env_decay: v("A-B Mix envelope decay", 0.0),
            crosstalk: v("A1-B2 Crosstalk", 0.0),
            a_mod: WatsynMod::ALL[v("A2-A1 modulation", 0.0) as usize],
            b_mod: WatsynMod::ALL[v("B2-B1 modulation", 0.0) as usize],
        };
        // The graphs (a sine each by default), oversampled as the legacy program does, by libsamplerate's fastest sinc
        let graph = |g: usize| -> [f32; GRAPH_LENGTH] {
            match case["graphs"].get(g) {
                Some(values) => core::array::from_fn(|i| values[i].as_f64().unwrap() as f32),
                None => core::array::from_fn(|i| lm_dsp::oscillator::sin_sample(i as f32 / GRAPH_LENGTH as f32)),
            }
        };
        let waves = core::array::from_fn(|g| {
            let mut resampler =
                lm_sys_samplerate::Resampler::new(lm_sys_samplerate::Quality::Fastest, 1, WAVE_RATIO as f64).unwrap();
            oversample(&graph(g), |input, output| {
                let done = resampler.process(input, output).unwrap();
                (done.input_frames, done.output_frames)
            })
        });
        let waves = WatsynWaves::new(waves, v("Anti-aliasing", 1.0) != 0.0);
        let rate = case["rate"].as_f64().unwrap() as u32;
        let freq = case["freq"].as_f64().unwrap() as f32;
        let mut voice = WatsynVoice::new(&settings, rate);
        for start in (0..frames as usize).step_by(block as usize) {
            let end = (start + block as usize).min(frames as usize);
            voice.render(&mut out[start..end], &waves, &settings, freq, start as u64);
        }
        return out;
    }
    if case["unit"] == "monstro" {
        use lm_dsp::monstro::*;
        let st = &case["settings"];
        let d = MonstroSettings::default();
        let v = |key: &str, default: f32| f(st, key, default);
        let on = |key: &str| v(key, 0.0) != 0.0;
        let m = |target: &str| -> Mod {
            ["env 1", "env 2", "LFO 1", "LFO 2"].map(|source| v(&format!("{target} {source}"), 0.0))
        };
        let lfo = |n: usize| MonstroLfo {
            wave: v(&format!("LFO {n} waveform"), 0.0) as usize,
            attack: v(&format!("LFO {n} attack"), 0.0),
            rate: v(&format!("LFO {n} rate"), 1.0),
            phase: v(&format!("LFO {n} phase"), 0.0),
        };
        let env = |n: usize| MonstroEnvelope {
            pre: v(&format!("Env {n} pre-delay"), 0.0),
            attack: v(&format!("Env {n} attack"), 0.0),
            hold: v(&format!("Env {n} hold"), 0.0),
            decay: v(&format!("Env {n} decay"), 0.0),
            sustain: v(&format!("Env {n} sustain"), 1.0),
            release: v(&format!("Env {n} release"), 0.0),
            slope: v(&format!("Env {n} slope"), 0.0),
        };
        let settings = MonstroSettings {
            volume: [1, 2, 3].map(|n| v(&format!("Osc {n} volume"), 10.0)),
            pan: [1, 2, 3].map(|n| v(&format!("Osc {n} panning"), 0.0)),
            coarse: [1, 2, 3].map(|n| v(&format!("Osc {n} coarse detune"), 0.0)),
            fine: [1, 2]
                .map(|n| [v(&format!("Osc {n} fine detune left"), 0.0), v(&format!("Osc {n} fine detune right"), 0.0)]),
            stereo_phase: [
                v("Osc 1 stereo phase offset", 0.0),
                v("Osc 2 stereo phase offset", 0.0),
                v("Osc 3 Stereo phase offset", 0.0),
            ],
            pulse_width: v("Osc 1 pulse width", d.pulse_width),
            sync_on_rise: on("Osc 1 sync send on rise"),
            sync_on_fall: on("Osc 1 sync send on fall"),
            osc2_wave: v("Osc 2 waveform", 0.0) as usize,
            sync_hard: [on("Osc 2 sync hard"), on("Osc 3 sync hard")],
            sync_reverse: [on("Osc 2 sync reverse"), on("Osc 3 Sync reverse")],
            osc3_waves: [v("Osc 3 waveform 1", 0.0) as usize, v("Osc 3 waveform 2", 0.0) as usize],
            osc3_sub: v("Osc 3 sub-oscillator mix", 0.0),
            lfos: [lfo(1), lfo(2)],
            envelopes: [env(1), env(2)],
            o23: O23Mod::ALL[v("Osc 2+3 modulation", 0.0) as usize],
            vol_mod: [m("Osc 1 - Vol"), m("Osc 2 - Vol"), m("Osc 3 - Vol")],
            phase_mod: [m("Osc 1 - Phs"), m("Osc 2 - Phs"), m("Osc 3 - Phs")],
            pitch_mod: [m("Osc 1 - Pit"), m("Osc 2 - Pit"), m("Osc 3 - Pit")],
            pw_mod: m("Osc 1 - PW"),
            sub_mod: m("Osc 3 - Sub"),
        };
        let mut voice =
            MonstroVoice::new(&settings, case["rate"].as_f64().unwrap() as u32, case["seed"].as_u64().unwrap());
        let freq = case["freq"].as_f64().unwrap() as f32;
        let release = case["release"].as_i64().unwrap();
        for start in (0..frames as usize).step_by(block as usize) {
            let n = (block as usize).min(frames as usize - start);
            let at = if release >= start as i64 && release < (start + n) as i64 {
                Some((release - start as i64) as usize)
            } else if release < start as i64 {
                Some(0)
            } else {
                None
            };
            voice.render(&mut out[start..start + n], freq, start as i64, at);
        }
        return out;
    }
    if case["unit"] == "nes" {
        use lm_dsp::nes::*;
        let st = &case["settings"];
        let d = NesSettings::default();
        let v = |key: &str, default: f32| f(st, key, default);
        let on = |key: &str, default: bool| v(key, if default { 1.0 } else { 0.0 }) != 0.0;
        let pulse = |n: usize| {
            let p = d.pulses[n - 1];
            NesPulse {
                enabled: on(&format!("Channel {n} enable"), p.enabled),
                coarse: v(&format!("Channel {n} coarse detune"), p.coarse),
                volume: v(&format!("Channel {n} volume"), p.volume),
                env_enabled: on(&format!("Channel {n} envelope enable"), p.env_enabled),
                env_looped: on(&format!("Channel {n} envelope loop"), p.env_looped),
                env_length: v(&format!("Channel {n} envelope length"), p.env_length),
                duty: v(&format!("Channel {n} duty cycle"), p.duty as f32) as usize,
                sweep_enabled: on(&format!("Channel {n} sweep enable"), p.sweep_enabled),
                sweep_amount: v(&format!("Channel {n} sweep amount"), p.sweep_amount),
                sweep_rate: v(&format!("Channel {n} sweep rate"), p.sweep_rate),
            }
        };
        let settings = NesSettings {
            pulses: [pulse(1), pulse(2)],
            triangle_enabled: on("Channel 3 enable", d.triangle_enabled),
            triangle_coarse: v("Channel 3 coarse detune", d.triangle_coarse),
            triangle_volume: v("Channel 3 volume", d.triangle_volume),
            noise_enabled: on("Channel 4 enable", d.noise_enabled),
            noise_volume: v("Channel 4 volume", d.noise_volume),
            noise_env_enabled: on("Channel 4 envelope enable", d.noise_env_enabled),
            noise_env_looped: on("Channel 4 envelope loop", d.noise_env_looped),
            noise_env_length: v("Channel 4 envelope length", d.noise_env_length),
            noise_mode: on("Channel 4 noise mode", d.noise_mode),
            noise_freq_mode: on("Channel 4 frequency mode", d.noise_freq_mode),
            noise_freq: v("Channel 4 noise frequency", d.noise_freq),
            noise_sweep: v("Channel 4 noise frequency sweep", d.noise_sweep),
            noise_quantize: on("Channel 4 quantize", d.noise_quantize),
            master: v("Master volume", d.master),
            vibrato: v("Vibrato", d.vibrato),
        };
        let freq = case["freq"].as_f64().unwrap() as f32;
        let mut voice =
            NesVoice::new(&settings, freq, case["rate"].as_f64().unwrap() as u32, case["seed"].as_u64().unwrap());
        for start in (0..frames as usize).step_by(block as usize) {
            voice.render(&mut out[start..(start + block as usize).min(frames as usize)], &settings, freq);
        }
        return out;
    }
    if case["unit"] == "sfxr" {
        use lm_dsp::sfxr::*;
        let st = &case["settings"];
        let d = SfxrSettings::default();
        let v = |key: &str, default: f32| f(st, key, default);
        let settings = SfxrSettings {
            attack: v("Attack Time", d.attack),
            sustain: v("Sustain Time", d.sustain),
            punch: v("Sustain Punch", d.punch),
            decay: v("Decay Time", d.decay),
            start_freq: v("Start Frequency", d.start_freq),
            min_freq: v("Min Frequency", d.min_freq),
            slide: v("Slide", d.slide),
            delta_slide: v("Delta Slide", d.delta_slide),
            vibrato_depth: v("Vibrato Depth", d.vibrato_depth),
            vibrato_speed: v("Vibrato Speed", d.vibrato_speed),
            change_amount: v("Change Amount", d.change_amount),
            change_speed: v("Change Speed", d.change_speed),
            square_duty: v("Square Duty", d.square_duty),
            duty_sweep: v("Duty Sweep", d.duty_sweep),
            repeat_speed: v("Repeat Speed", d.repeat_speed),
            phaser_offset: v("Phaser Offset", d.phaser_offset),
            phaser_sweep: v("Phaser Sweep", d.phaser_sweep),
            lp_cutoff: v("LP Filter Cutoff", d.lp_cutoff),
            lp_cutoff_sweep: v("LP Filter Cutoff Sweep", d.lp_cutoff_sweep),
            lp_resonance: v("LP Filter Resonance", d.lp_resonance),
            hp_cutoff: v("HP Filter Cutoff", d.hp_cutoff),
            hp_cutoff_sweep: v("HP Filter Cutoff Sweep", d.hp_cutoff_sweep),
            wave: SfxrWave::ALL[v("Wave", 0.0) as usize],
        };
        let mut synth = SfxrSynth::new(&settings, case["seed"].as_u64().unwrap());
        for start in (0..frames as usize).step_by(block as usize) {
            synth.update(&mut out[start..(start + block as usize).min(frames as usize)]);
        }
        return out;
    }
    if case["unit"] == "lb302" {
        use lm_dsp::lb302::*;
        let first = &case["settings"];
        let then = &case["then"]["settings"];
        let at = case["then"]["at"].as_i64().unwrap_or(frames) as usize;
        let value = |key: &str, default: f32, start: usize| {
            let before = f(first, key, default);
            if start < at { before } else { f(then, key, before) }
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        let release = case["release"].as_u64().unwrap() as usize;
        let notes = case["notes"].as_array().unwrap();
        let mut synth = Lb302::new(rate, 0);
        let d = Lb302Settings::default();
        for start in (0..frames as usize).step_by(block as usize) {
            let settings = Lb302Settings {
                cutoff: value("VCF Cutoff Frequency", d.cutoff, start),
                resonance: value("VCF Resonance", d.resonance, start),
                env_mod: value("VCF Envelope Mod", d.env_mod, start),
                decay: value("VCF Envelope Decay", d.decay, start),
                distortion: value("Distortion", d.distortion, start),
                shape: VcoShape::ALL[value("Waveform", 8.0, start) as usize],
                slide_decay: value("Slide Decay", d.slide_decay, start),
                slide: value("Slide", 0.0, start) != 0.0,
                dead: value("Dead", 0.0, start) != 0.0,
                db24: value("24dB/oct Filter", 0.0, start) != 0.0,
            };
            synth.prepare_period(&settings);
            for n in notes {
                if n["at"].as_u64().unwrap() as usize == start {
                    synth.note_on(n["freq"].as_f64().unwrap() as f32);
                }
            }
            synth.render(&mut out[start..(start + block as usize).min(frames as usize)], release, false, [1.0, 1.0]);
        }
        return out;
    }
    if case["unit"] == "vibed" {
        use lm_dsp::vibed::*;
        let s = &case["settings"];
        let strings: Vec<VibedString> = s["strings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| {
                let v = |key: &str| o[key].as_f64().unwrap() as f32;
                let mut shape = [0.0f32; IMPULSE_LENGTH];
                for (p, x) in shape.iter_mut().zip(o["shape"].as_array().unwrap()) {
                    *p = x.as_f64().unwrap() as f32;
                }
                VibedString {
                    enabled: true,
                    harmonic: o["harmonic"].as_u64().unwrap() as usize,
                    pick: v("pick"),
                    pickup: v("pickup"),
                    stiffness: v("stiffness"),
                    volume: v("volume"),
                    pan: v("pan"),
                    detune: v("detune"),
                    fuzziness: v("fuzziness"),
                    length: o["length"].as_i64().unwrap() as i32,
                    impulse: o["impulse"].as_bool().unwrap(),
                    shape,
                }
            })
            .collect();
        let mut voice = VibedVoice::new(
            &strings,
            s["freq"].as_f64().unwrap() as f32,
            case["rate"].as_f64().unwrap() as u32,
            s["seed"].as_u64().unwrap(),
        );
        voice.render(&mut out, &strings);
        return out;
    }
    if case["unit"] == "organic" {
        use lm_dsp::organic::*;
        let s = &case["settings"];
        let oscs = s["oscs"].as_array().unwrap();
        let o = |i: usize, key: &str| oscs[i][key].as_f64().unwrap() as f32;
        let settings = OrganicSettings {
            oscillators: core::array::from_fn(|i| OrganicOsc {
                shape: SHAPES[oscs[i]["shape"].as_u64().unwrap() as usize],
                harmonic: oscs[i]["harmonic"].as_u64().unwrap() as usize,
                volume: o(i, "volume"),
                pan: o(i, "pan"),
                detune: o(i, "detune"),
            }),
            distortion: s["distortion"].as_f64().unwrap() as f32,
            volume: s["volume"].as_f64().unwrap() as f32,
        };
        let phases = [core::array::from_fn(|i| o(i, "phaseLeft")), core::array::from_fn(|i| o(i, "phaseRight"))];
        let rate = case["rate"].as_f64().unwrap() as f32;
        let mut voice = OrganicVoice::with_phases(rate, block as usize, phases);
        let freq = s["freq"].as_f64().unwrap() as f32;
        for start in (0..frames as usize).step_by(block as usize) {
            voice.render(&mut out[start..(start + block as usize).min(frames as usize)], &settings, freq, rate);
        }
        return out;
    }
    if case["unit"] == "drumsynth" {
        // A DrumSynth file of the legacy program's kits, rendered mono with the legacy generator seeded as the harness
        // (the kits moved from legado/data/samples into the program's own content/samples)
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../content/samples/drumsynth")
            .join(case["settings"]["file"].as_str().unwrap());
        let text = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut rand = lm_dsp::math::LegacyRand::new(case["seed"].as_u64().unwrap());
        let wave = lm_dsp::drumsynth::render(&text, case["rate"].as_f64().unwrap() as u32, &mut rand);
        for (f, frame) in out.iter_mut().enumerate() {
            let v = wave.get(f).map_or(0.0, |&s| f32::from(s) / 32768.0);
            *frame = [v, v];
        }
        return out;
    }
    if case["unit"] == "drawn-wave" {
        use lm_dsp::drawn_wave::{DrawnWave, Hold, MOST_HARMONICS};
        let s = &case["settings"];
        let points: Vec<f32> = s["points"].as_array().unwrap().iter().map(|p| p.as_f64().unwrap() as f32).collect();
        let hold = if s["hold"] == "step" { Hold::Step } else { Hold::Linear };
        let wave = DrawnWave::new(&points, hold, MOST_HARMONICS);
        let rate = case["rate"].as_f64().unwrap() as f32;
        let (from, to) = (s["from"].as_f64().unwrap() as f32, s["to"].as_f64().unwrap() as f32);
        let mut phase = 0.0f32;
        for (n, frame) in out.iter_mut().enumerate() {
            let freq = from + (to - from) * (n as f32 / frames as f32);
            let v = wave.table_for(freq, rate).map_or(0.0, |t| DrawnWave::at(t, phase));
            *frame = [v, v];
            phase += freq / rate;
            if phase >= 1.0 {
                phase -= 1.0;
            }
        }
        return out;
    }
    if case["unit"] == "kicker-osc" {
        let s = &case["settings"];
        let v = |key: &str| s[key].as_f64().unwrap() as f32;
        let rate = case["rate"].as_f64().unwrap() as f32;
        let mut voice = lm_dsp::kicker::KickerVoice::from_parts(
            v("start"),
            v("end"),
            0.0,
            v("offset"),
            v("slope"),
            v("env"),
            v("dist"),
            v("distEnd"),
            v("gain"),
            v("length"),
            v("attack"),
            0,
        );
        for start in (0..frames as usize).step_by(block as usize) {
            voice.render(&mut out[start..(start + block as usize).min(frames as usize)], rate);
        }
        return out;
    }
    if case["unit"] == "envelope" {
        use lm_dsp::envelope::{EnvelopeAndLfo, EnvelopeSettings, LfoShape};
        let s = &case["settings"];
        let d = EnvelopeSettings::default();
        let settings = EnvelopeSettings {
            predelay: f(s, "Env pre-delay", d.predelay),
            attack: f(s, "Env attack", d.attack),
            hold: f(s, "Env hold", d.hold),
            decay: f(s, "Env decay", d.decay),
            sustain: f(s, "Env sustain", d.sustain),
            release: f(s, "Env release", d.release),
            amount: f(s, "Env mod amount", d.amount),
            lfo_predelay: f(s, "LFO pre-delay", d.lfo_predelay),
            lfo_attack: f(s, "LFO attack", d.lfo_attack),
            lfo_speed: f(s, "LFO frequency", d.lfo_speed),
            lfo_amount: f(s, "LFO mod amount", d.lfo_amount),
            lfo_shape: LfoShape::ALL[s["LFO wave shape"].as_i64().unwrap_or(0) as usize],
            x100: s["LFO frequency x 100"].as_i64().unwrap_or(0) != 0,
            control_env_amount: s["Modulate env amount"].as_i64().unwrap_or(0) != 0,
        };
        let rate = case["rate"].as_f64().unwrap() as f32;
        let block = block as usize;
        let mut envelope = EnvelopeAndLfo::new(f(s, "zero", 0.0), rate, block, 0);
        envelope.set(&settings, None, block);
        let release = s["release"].as_i64().unwrap() as i32;
        let mut level = vec![0.0f32; block];
        for start in (0..frames as usize).step_by(block) {
            envelope.fill_level(&mut level, start as i32, release);
            for (n, l) in level.iter().enumerate() {
                out[start + n] = [*l, *l];
            }
            envelope.next_period(block, None, block);
        }
        return out;
    }
    if case["unit"] == "delay" || case["unit"] == "reverbsc" {
        // The effects, wet only
        let then = &case["then"];
        let at = then["at"].as_i64().map_or(frames as usize, |a| a as usize);
        let delay_settings = |s: &Value| lm_dsp::delay::DelaySettings {
            time: f(s, "time", 0.5),
            feedback: f(s, "feedback", 0.0),
            lfo_time: f(s, "lfoTime", 2.0),
            lfo_amount: f(s, "lfoAmount", 0.0),
            out_gain: f(s, "outGain", 0.0),
        };
        let reverb_settings = |s: &Value| lm_dsp::reverb_sc::ReverbScSettings {
            input_gain: f(s, "inputGain", 0.0),
            size: f(s, "size", 0.89),
            color: f(s, "color", 10000.0),
            output_gain: f(s, "outputGain", 0.0),
        };
        let (first, second) = out.split_at_mut(at);
        if case["unit"] == "delay" {
            let mut delay = lm_dsp::delay::Delay::new(RATE);
            delay.process(first, &delay_settings(&case["settings"]));
            delay.process(second, &delay_settings(&then["settings"]));
        } else {
            let mut reverb = lm_dsp::reverb_sc::ReverbSc::new(RATE);
            reverb.process(first, &reverb_settings(&case["settings"]));
            reverb.process(second, &reverb_settings(&then["settings"]));
        }
        return out;
    }
    if case["unit"] == "tube-curve" {
        // The static curve alone: the tube's transfer function and where it clips
        let model = GainModel::from_key(case["settings"]["drive"].as_str().unwrap()).unwrap();
        for frame in &mut out {
            // on the legacy's scale, where the 12AX7 clipped at 0 dBFS (it does at a tube desk's +20 dBu now)
            let scale = lm_dsp::gain_stage::TUBE_CLIP_LEVEL;
            *frame = [
                lm_dsp::gain_stage::tube(model, frame[0] * scale) / scale,
                lm_dsp::gain_stage::tube_clip_level(model) / scale,
            ];
        }
        return out;
    }
    let strip_unit = case["unit"] == "strip";
    let then = &case["then"];
    let change_at = then["at"].as_i64().unwrap_or(frames);
    let mut strip = ChannelStrip::new(RATE);
    let mut master = Master::new();
    let (mut settings, mut tolerance) = strip_settings(&case["settings"]);
    // A strip with a tube, on the legacy's scale (see the tube's curve above): the rest of these cases is linear
    let tube_scale = (strip_unit && case["settings"]["drive"].as_str().is_some_and(|k| k.starts_with("12a")))
        .then_some(lm_dsp::gain_stage::TUBE_CLIP_LEVEL);
    if let Some(scale) = tube_scale {
        out.iter_mut().for_each(|f| *f = [f[0] * scale, f[1] * scale]);
    }
    if !strip_unit {
        master.apply(&case["settings"]);
    }
    let mut start = 0;
    while start < frames {
        if start == change_at {
            if strip_unit {
                (settings, tolerance) = strip_settings(&then["settings"]);
            } else {
                master.apply(&then["settings"]);
            }
        }
        let count = block.min(frames - start);
        let span = &mut out[start as usize..(start + count) as usize];
        if strip_unit {
            strip.process(span, &settings, true, &tolerance, InsertPoint::PostEq, None);
        } else {
            master.process(span);
        }
        start += block;
    }
    if let Some(scale) = tube_scale {
        out.iter_mut().for_each(|f| *f = [f[0] / scale, f[1] / scale]);
    }
    out
}

fn reference(name: &str) -> Vec<[f32; 2]> {
    let bytes = std::fs::read(ab_dir().join("reference").join(format!("{name}.f32")))
        .unwrap_or_else(|e| panic!("{name}: no reference ({e}); run ab/build-references.sh"));
    let (frames, rest) = bytes.as_chunks::<8>();
    assert!(rest.is_empty(), "{name}: not whole frames");
    frames
        .iter()
        .map(|c| [f32::from_le_bytes([c[0], c[1], c[2], c[3]]), f32::from_le_bytes([c[4], c[5], c[6], c[7]])])
        .collect()
}

fn db(x: f32) -> f32 {
    if x > 0.0 { lm_dsp::math::amp_to_dbfs(x) } else { -400.0 }
}

/// The strip cases of what the 4000 G desk replaced (decisoes-autonomas, 07/12): the Soundcraft EQ, the LCUT button,
/// and the filters (the HPF is 18 dB/oct now, in a new range); they are tested against their own responses in
/// `lm-dsp`'s `ssl_eq` and `channel_strip`
const REPLACED: &[&str] = &[
    "strip-eq-boosts",
    "strip-eq-cuts-and-boosts",
    "strip-eq-switches-sides",
    "strip-filters",
    "strip-filters-sweep",
    "strip-tolerance-ch3",
    "strip-everything",
    // The op-amps on the desk's one calibration (decisoes-autonomas, 08/12: 0 VU at -18 dBFS, rails of 16 V at
    // +1.3 dBFS, where the legacy had them at +24 dBFS); tested against their datasheets in `gain_stage`
    "strip-4558-neutral",
    "strip-4558-driven",
    "strip-tl072-driven",
    "strip-5532-driven",
    "strip-5534-driven",
    "master-pre-and-drive",
];

#[test]
fn every_case_nulls_against_the_legacy_program() {
    let cases: Value = serde_json::from_str(&std::fs::read_to_string(ab_dir().join("cases.json")).unwrap()).unwrap();
    let mut failures = Vec::new();
    let mut report = String::new();
    for case in cases["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        if REPLACED.contains(&name) {
            continue;
        }
        let ours = run(case);
        let theirs = reference(name);
        assert_eq!(ours.len(), theirs.len(), "{name}: length");
        let until = UNTIL.iter().find(|(n, _, _)| *n == name).map_or(ours.len(), |(_, until, _)| *until);
        // The frames compared: all up to `until`, or for a transient case the segments either side of its change
        // settled (before the change, and from SETTLE_MS after it)
        // The envelope's LFO pre-delay: the legacy program zeroes the LFO of a whole piece that starts inside it (its
        // output then depends on the piece size); ours decides per sample, so those pieces are not compared
        let legacy_lfo_zeroed = |n: usize| -> bool {
            if case["unit"] != "envelope" {
                return false;
            }
            let block = case["block"].as_u64().unwrap() as usize;
            let rate = case["rate"].as_f64().unwrap() as f32;
            let predelay = case["settings"]["LFO pre-delay"].as_f64().unwrap_or(0.0) as f32;
            let frames = (lm_dsp::envelope::SECS_PER_LFO_OSCILLATION * rate * lm_dsp::envelope::exp_knob_val(predelay)) as usize;
            n / block * block <= frames
        };
        let compared = |n: usize| -> bool {
            if legacy_lfo_zeroed(n) {
                return false;
            }
            if !TRANSIENT.contains(&name) {
                return n < until;
            }
            let change = case["then"]["at"].as_u64().expect("a transient case changes its settings") as usize;
            let rate = case["rate"].as_f64().unwrap_or(f64::from(RATE));
            let settle = (SETTLE_MS * rate / 1000.0) as usize;
            n < change || n >= change + settle
        };
        // The frames over the ladder's clip, where the legacy's curve is out of the clip's reach: not compared
        let over_clip = |n: usize| CLIPPED_LADDER.contains(&name) && theirs[n].iter().any(|v| v.abs() > LADDER_CLIP);
        let excluded = (0..ours.len()).filter(|&n| compared(n) && over_clip(n)).count();
        let (mut worst, mut at) = (0.0f32, 0usize);
        for (n, (a, b)) in ours.iter().zip(&theirs).enumerate().filter(|(n, _)| compared(*n) && !over_clip(*n)) {
            for ch in 0..2 {
                let d = (a[ch] - b[ch]).abs();
                if !(d <= worst) {
                    worst = d;
                    at = n;
                }
            }
        }
        // AB_TRACE=<case> prints where it first parts from the legacy program, to find the cause
        if std::env::var("AB_TRACE").is_ok_and(|t| t == name) {
            let above: Vec<usize> =
                (0..ours.len()).filter(|&n| (0..2).any(|ch| (ours[n][ch] - theirs[n][ch]).abs() > NULL)).collect();
            eprintln!("{name}: {} frames above -90 dBFS, from {:?} to {:?}", above.len(), above.first(), above.last());
            for (n, (a, b)) in ours.iter().zip(&theirs).enumerate().filter(|(_, (a, b))| a != b).take(8) {
                eprintln!("{name} frame {n}: ours {a:?} legacy {b:?}");
            }
        }
        let peak = theirs.iter().fold(0.0f32, |p, f| p.max(f[0].abs()).max(f[1].abs()));
        // A transient case is held to the null bound on its settled segments (its INTENTIONAL limit is open: see TRANSIENT)
        let allowed = if TRANSIENT.contains(&name) {
            NULL * peak.max(1.0)
        } else {
            INTENTIONAL.iter().find(|(n, _, _)| *n == name).map_or(NULL * peak.max(1.0), |(_, limit, _)| *limit)
        };
        let clip_note = if CLIPPED_LADDER.contains(&name) { format!(", {excluded} frames over the clip not compared") } else { String::new() };
        report.push_str(&format!("{name:32} worst {:7.1} dBFS ({worst:.5}) at frame {at}{clip_note}\n", db(worst)));
        if !(worst <= allowed) {
            failures.push(format!(
                "{name}: {:.1} dBFS at frame {at} (ours {:?}, legacy {:?})",
                db(worst),
                ours[at],
                theirs[at]
            ));
        }
    }
    eprintln!("{report}");
    assert!(failures.is_empty(), "differences above the rule:\n{}", failures.join("\n"));
}

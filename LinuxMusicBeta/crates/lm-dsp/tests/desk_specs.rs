//! The desk's channel strip against what its units' manuals specify and what an analog desk does: the filters' corners
//! and slopes (4000 G: high-pass 18 dB/oct 16 to 350 Hz, low-pass 12 dB/oct 3 to 22 kHz), the EQ's gains and shapes (G
//! circuit: shelves and bells, symmetrical boost and cut), the strip neutral when nothing is set.
//! What the manuals do not state (no schematic of the G's EQ is published) is not asserted.
#![allow(clippy::print_stderr)]

use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::math::{log10, sin};
use lm_dsp::ssl_eq::{EqSettings, Series};
use lm_dsp::tolerance::ChannelTolerance;

const RATE: f32 = 48000.0;

/// The strip's gain (dB) at @p hz, a sine of -30 dBFS (the flat gain stage: no distortion to speak of)
fn gain_at(settings: &StripSettings, hz: f64) -> f64 {
    let mut strip = ChannelStrip::new(RATE);
    let n = (RATE as usize) * 2;
    let mut frames = vec![[0.0f32; 2]; n];
    let a = 0.0316f64;
    for (i, f) in frames.iter_mut().enumerate() {
        let x = (a * sin(2.0 * std::f64::consts::PI * hz * i as f64 / f64::from(RATE))) as f32;
        *f = [x, x];
    }
    // (in the host's blocks: the strip glides to a new setting over a block)
    for block in frames.chunks_mut(256) {
        strip.process(block, settings, true, &ChannelTolerance::NONE, InsertPoint::PrePan, None);
    }
    let tail = &frames[n / 2..];
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (k, f) in tail.iter().enumerate() {
        let ph = 2.0 * std::f64::consts::PI * hz * (k + n / 2) as f64 / f64::from(RATE);
        s += f64::from(f[0]) * sin(ph);
        c += f64::from(f[0]) * lm_dsp::math::cos(ph);
    }
    let amplitude = 2.0 * (s * s + c * c).sqrt() / tail.len() as f64;
    20.0 * log10(amplitude / a)
}

fn flat() -> StripSettings {
    StripSettings { drive: GainModel::Flat, ..StripSettings::default() }
}

#[test]
fn the_neutral_strip_is_flat() {
    for hz in [30.0, 100.0, 1000.0, 10000.0, 18000.0] {
        let g = gain_at(&flat(), hz);
        assert!(g.abs() < 0.2, "{hz} Hz: {g}");
    }
}

/// The high-pass: 18 dB/oct, -3 dB at its knob
#[test]
fn the_high_pass_is_18_db_an_octave() {
    for corner in [40.0f32, 100.0, 250.0] {
        let s = StripSettings { high_pass: corner, high_pass_in: true, ..flat() };
        let at = gain_at(&s, f64::from(corner));
        let octave_below = gain_at(&s, f64::from(corner) / 2.0);
        let octave_above = gain_at(&s, f64::from(corner) * 2.0);
        eprintln!(
            "HPF {corner} Hz: {at:.2} dB at the corner, {octave_below:.1} an octave under, {octave_above:.2} over"
        );
        assert!((at + 3.0).abs() < 0.7, "{corner}: {at}");
        // (a third order Butterworth: -18.1 dB at half the corner, -0.14 at twice)
        assert!((octave_below + 18.1).abs() < 1.5, "{corner}: {octave_below}");
        assert!(octave_above > -0.6, "{corner}: {octave_above}");
    }
}

/// The low-pass: 12 dB/oct, -3 dB at its knob
#[test]
fn the_low_pass_is_12_db_an_octave() {
    for corner in [3000.0f32, 6000.0, 12000.0] {
        let s = StripSettings { low_pass: corner, low_pass_in: true, ..flat() };
        let at = gain_at(&s, f64::from(corner));
        let octave_above = gain_at(&s, f64::from(corner) * 1.6);
        eprintln!("LPF {corner} Hz: {at:.2} dB at the corner, {octave_above:.1} dB at 1.6 times");
        assert!((at + 3.0).abs() < 0.7, "{corner}: {at}");
        // (a second order Butterworth: -8.2 dB at 1.6 times its corner)
        assert!((octave_above + 8.2).abs() < 1.5, "{corner}: {octave_above}");
    }
}

fn eq(f: impl FnOnce(&mut EqSettings)) -> StripSettings {
    let mut e = EqSettings { series: Series::G, ..EqSettings::default() };
    f(&mut e);
    StripSettings { eq: e, ..flat() }
}

/// A bell (HMF at 1 kHz, Q 1): +18 dB at its centre, and a cut is the boost's mirror (the G's constant Q)
#[test]
fn a_bell_boosts_and_cuts_symmetrically() {
    for q in [0.7f32, 1.0, 2.0] {
        let boost = eq(|e| e.hmf = (18.0, 1000.0, q, false));
        let cut = eq(|e| e.hmf = (-18.0, 1000.0, q, false));
        for hz in [300.0, 700.0, 1000.0, 1400.0, 3000.0] {
            let (b, c) = (gain_at(&boost, hz), gain_at(&cut, hz));
            assert!((b + c).abs() < 0.3, "Q {q} at {hz} Hz: +18 gives {b:.2}, -18 gives {c:.2}");
        }
        let centre = gain_at(&boost, 1000.0);
        assert!((centre - 18.0).abs() < 0.5, "Q {q}: {centre}");
    }
}

/// The shelves: the full gain well inside them, none well outside, the half gain near the knob's frequency
#[test]
fn the_shelves_reach_their_gain() {
    let low = eq(|e| e.lf = (15.0, 100.0, false));
    let (deep, at, high) = (gain_at(&low, 25.0), gain_at(&low, 100.0), gain_at(&low, 2000.0));
    eprintln!("LF +15 at 100 Hz: {deep:.1} dB at 25 Hz, {at:.1} at 100, {high:.2} at 2 kHz");
    assert!((deep - 15.0).abs() < 1.0 && at > 5.0 && at < 11.0 && high.abs() < 0.5, "{deep} {at} {high}");
    let top = eq(|e| e.hf = (15.0, 8000.0, false));
    let (deep, at, low) = (gain_at(&top, 17000.0), gain_at(&top, 8000.0), gain_at(&top, 500.0));
    eprintln!("HF +15 at 8 kHz: {deep:.1} dB at 17 kHz, {at:.1} at 8 kHz, {low:.2} at 500 Hz");
    assert!((deep - 15.0).abs() < 1.5 && at > 5.0 && at < 11.0 && low.abs() < 0.5, "{deep} {at} {low}");
}

/// The mid bands' frequency switches: HMF x3 moves the bell to three times, LMF /3 to a third
#[test]
fn the_frequency_switches_move_the_bells() {
    let x3 = eq(|e| e.hmf = (12.0, 1500.0, 1.0, true));
    assert!(gain_at(&x3, 4500.0) > 11.0 && gain_at(&x3, 1500.0) < 3.0);
    let div3 = eq(|e| e.lmf = (12.0, 900.0, 1.0, true));
    assert!(gain_at(&div3, 300.0) > 11.0 && gain_at(&div3, 900.0) < 3.0);
}

use lm_dsp::dynamics::{
    ChannelCompressor, ChannelGate, CompressorModel, CompressorSettings, CompressorSpeed, DBU_TO_DBFS, GateMode,
    GateSettings,
};
use lm_dsp::math::pow;

/// The SSL compressor's output level (dB against its input) for a sine @p over dB above its threshold, settled
fn ssl_gain(amount: f32, ratio: f32, over: f64) -> f64 {
    let threshold_dbu = f64::from(CompressorModel::Ssl.threshold_for(amount));
    let dbfs_rms = threshold_dbu + f64::from(DBU_TO_DBFS) + over;
    let mut c = ChannelCompressor::new(RATE);
    c.begin(CompressorSettings {
        model: CompressorModel::Ssl,
        amount,
        ratio,
        speed: CompressorSpeed::Norm,
        release: 0.5,
        fast: false,
    });
    let peak = pow(10.0, (dbfs_rms + 3.0103) / 20.0) as f32;
    let n = (RATE as usize) * 3;
    let (mut i2, mut o2) = (0.0f64, 0.0f64);
    for i in 0..n {
        let x = peak * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
        let (mut l, mut r) = (x, x);
        c.process(&mut l, &mut r);
        if i >= n - 9600 {
            i2 += f64::from(x * x);
            o2 += f64::from(l * l);
        }
    }
    10.0 * log10(o2 / i2)
}

/// "Compressor threshold +10 dB to -20 dB, ratio 1 to infinity": under the threshold the compressor leaves the signal
/// (its make-up aside), well over it at the top ratio it takes nearly everything over the threshold off
#[test]
fn the_ssl_compressor_has_its_threshold_and_its_ratio() {
    for amount in [0.0f32, 0.5, 1.0] {
        let makeup_at_zero_over = ssl_gain(amount, 1.0, 0.0);
        let under = ssl_gain(amount, 1.0, -15.0);
        let over10 = ssl_gain(amount, 1.0, 10.0) - 10.0;
        let over20 = ssl_gain(amount, 1.0, 20.0) - 20.0;
        eprintln!(
            "SSL amount {amount}: gain {under:.1} dB 15 under, {makeup_at_zero_over:.1} at, {over10:.1} / {over20:.1} dB for 10 / 20 over"
        );
        // (infinity: 10 dB more input comes out about the same: the gain falls by 10 for every 10 over, less the knee)
        assert!(over20 < under - 14.0, "amount {amount}: {over20} against {under}");
    }
    // ratio 1 (at its lowest knob) does nothing
    let none = ssl_gain(0.5, 0.0, 15.0);
    assert!(none.abs() < 1.5 + ssl_gain(0.5, 0.0, -15.0), "{none}");
}

/// The SSL compressor's release: 0.1 to 4 s (the time the gain takes to come back 90 % of the way: its fast part
/// goes in tens of ms whatever the knob, the slow one is the knob's)
#[test]
fn the_ssl_compressor_releases_in_its_range() {
    for (release, lo, hi) in [(0.0f32, 0.05, 1.0), (1.0, 1.0, 20.0)] {
        let mut c = ChannelCompressor::new(RATE);
        c.begin(CompressorSettings {
            model: CompressorModel::Ssl,
            amount: 1.0,
            ratio: 1.0,
            speed: CompressorSpeed::Norm,
            release,
            fast: false,
        });
        let loud = pow(10.0, (4.0 + f64::from(DBU_TO_DBFS) + 20.0 + 3.0) / 20.0) as f32;
        for i in 0..(RATE as usize) * 2 {
            let x = loud * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
            let (mut l, mut r) = (x, x);
            c.process(&mut l, &mut r);
        }
        // The gain the signal gets (the meter shows only the fast part of the SSL's reduction), in 10 ms windows
        let quiet = 0.0005f32;
        let window = (RATE as usize) / 100;
        let mut gains = Vec::new();
        let mut meter = Vec::new();
        let (mut i2, mut o2) = (0.0f64, 0.0f64);
        for i in 0..(RATE as usize) * 20 {
            let x = quiet * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
            let (mut l, mut r) = (x, x);
            c.process(&mut l, &mut r);
            i2 += f64::from(x * x);
            o2 += f64::from(l * l);
            if (i + 1) % window == 0 {
                gains.push(10.0 * log10(o2 / i2));
                meter.push(f64::from(c.reduction()));
                (i2, o2) = (0.0, 0.0);
            }
        }
        let (start, end) = (gains[0], *gains.last().unwrap());
        let held = end - start;
        // The meter shows what the gain takes, the slow part of the SSL's reduction too: a second into the release it
        // reads the dB the gain is still short of its end, to within 3 dB
        let short = end - gains[99];
        assert!(
            (meter[99] - short).abs() < 3.0,
            "{release}: the meter reads {:.1} dB, the gain is {short:.1} short",
            meter[99]
        );
        let t = gains.iter().position(|g| *g > end - 0.1 * held).map(|k| (k + 1) as f64 * 0.01);
        let t = t.expect("it releases");
        eprintln!("SSL release knob {release}: {held:.1} dB to come back, 90 % of it in {t:.2} s");
        assert!(t > lo && t < hi, "{release}: {t}");
    }
}

/// The expander/gate: 0 to 40 dB of range, the gate closing a signal under its threshold by the range, leaving one
/// over it alone
#[test]
fn the_gate_closes_by_its_range() {
    for range in [20.0f32, 40.0] {
        let mut g = ChannelGate::new(RATE);
        g.begin(GateSettings {
            threshold: -10.0,
            range,
            mode: GateMode::Std,
            release: 0.2,
            fast: false,
            expander: false,
        });
        let quiet = pow(10.0, f64::from(-50.0 + DBU_TO_DBFS) / 20.0) as f32;
        let mut gain = 1.0f32;
        for i in 0..(RATE as usize) * 4 {
            let x = quiet * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
            gain = g.gain(x, x);
        }
        let closed = 20.0 * log10(f64::from(gain));
        let loud = pow(10.0, f64::from(10.0 + DBU_TO_DBFS) / 20.0) as f32;
        for i in 0..(RATE as usize) {
            let x = loud * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
            gain = g.gain(x, x);
        }
        let open = 20.0 * log10(f64::from(gain));
        eprintln!("gate range {range}: closed {closed:.1} dB, open {open:.2} dB");
        assert!((closed + f64::from(range)).abs() < 1.5, "{range}: {closed}");
        assert!(open.abs() < 0.5, "{range}: {open}");
    }
}

/// The input's PAD: 20 dB off in front of the gain stage, on a tone at any frequency, gliding in (no click)
#[test]
fn the_pad_takes_20_db_off() {
    for hz in [100.0, 1000.0, 8000.0] {
        let off = gain_at(&flat(), hz);
        let on = gain_at(&StripSettings { pad: true, ..flat() }, hz);
        assert!((off - on - 20.0).abs() < 0.2, "{hz} Hz: {off:.2} against {on:.2}");
    }
}

//! The loop's rail read is a whole-sample tap and a first-order allpass (`resonate::rail_read`): its coefficient follows
//! the delay sample by sample during a glide, and the whole-sample part steps by one where the allpass's delay passes
//! 1.5 samples. No step of the output beyond the string's own may come of it: a fast slide and a vibrato on a ringing
//! string, the largest sample-to-sample step of the bridge force while it moves against the largest the same string
//! makes ringing undisturbed over the same time (the limit is 1.5 times it). Held at 44.1, 96 and 192 kHz, on a low and
//! a high string, with one plane and with two (the second plane has its own reads), and each case first shows that the
//! delay moves by more than the 1.5 samples a whole-sample step needs (from the design's own read delays), so that the
//! step really happens in the window.

use lm_modeling::SampleRate;
use lm_modeling::resonate::{PolarisationParams, StringParams, TuningGrid, Waveguide, design_loop_biquad};
use lm_modeling::stage::{Resonator, Stage};

const RATES: [f32; 3] = [44_100.0, 96_000.0, 192_000.0];

fn params(hz: f32, glide_s: f32, planes: bool) -> StringParams {
    StringParams {
        pitch_hz: hz,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.864,
        min_pitch_hz: 30.0,
        glide_s,
        tuning: TuningGrid::equal(440.0),
        polarisation: if planes { PolarisationParams::BASS } else { PolarisationParams::OFF },
        ..StringParams::default()
    }
}

fn max_step(y: &[f32]) -> f32 {
    y.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// How far the rails' read delay (samples) moves between two pitches: from the design's own `read_delay`.
fn delay_travel(p: &StringParams, fs: f32, hz_a: f32, hz_b: f32) -> f64 {
    let d = |hz: f32| {
        design_loop_biquad(f64::from(fs), f64::from(hz), f64::from(p.inharmonicity), 16, &p.t60, &[0.0, 1.0]).read_delay
    };
    let (a, b) = (d(hz_a), d(hz_b));
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

/// `(max step while moving, max step ringing undisturbed over as long)` of the bridge force and of the motion.
fn steps(p: &StringParams, fs: f32, mut mover: impl FnMut(&mut Waveguide, usize), frames: usize) -> [(f32, f32); 2] {
    let mut run = |move_it: bool| -> (Vec<f32>, Vec<f32>) {
        let mut w = Waveguide::new(p, SampleRate::new(fs));
        let lead = (0.125 * fs) as usize;
        let (mut f, mut m) = (Vec::new(), Vec::new());
        for i in 0..lead + frames {
            if i >= lead && move_it {
                mover(&mut w, i - lead);
            }
            let o = w.tick(if i == 0 { 1.0 } else { 0.0 });
            if i >= lead {
                f.push(o.bridge_force);
                m.push(o.motion);
            }
        }
        (f, m)
    };
    let (mf, mm) = run(true);
    let (rf, rm) = run(false);
    // the first millisecond of the window is left out: the largest step of a decaying string is the pluck's, which the
    // two runs share and which would hide everything after it
    let skip = (0.02 * fs) as usize;
    [(max_step(&mf[skip..]), max_step(&rf[skip..])), (max_step(&mm[skip..]), max_step(&rm[skip..]))]
}

fn check(what: &str, r: [(f32, f32); 2]) {
    for (name, (moving, own)) in ["bridge force", "motion"].iter().zip(r) {
        println!("{what}, {name}: moving {moving:.5}, ringing {own:.5} ({:.2}x)", moving / own);
        assert!(moving <= 1.5 * own, "{what}, {name}: step {moving} against the string's own {own}");
    }
}

#[test]
fn a_fast_slide_makes_no_step_beyond_the_strings_own() {
    // two semitones up over 50 ms, the pitch re-set every 8 ms along the slide
    for &fs in &RATES {
        for &hz in &[55.0f32, 220.0] {
            for planes in [false, true] {
                let p = params(hz, 0.008, planes);
                let up = hz * 2f32.powf(2.0 / 12.0);
                let travel = delay_travel(&p, fs, hz, up);
                assert!(
                    travel > 1.5,
                    "{hz} Hz at {fs}: the slide moves the delay only {travel} samples: no whole-sample step"
                );
                let every = (0.008 * fs) as usize;
                let total = (0.05 * fs) as f32;
                let r = steps(
                    &p,
                    fs,
                    |w, i| {
                        if i % every == 0 {
                            let u = (i as f32 / total).min(1.0);
                            w.set_pitch(hz * 2f32.powf(2.0 * u / 12.0));
                        }
                    },
                    (0.1 * fs) as usize,
                );
                check(&format!("slide {hz} Hz at {fs}, planes {planes}, delay moves {travel:.1} samples"), r);
            }
        }
    }
}

#[test]
fn a_vibrato_makes_no_step_beyond_the_strings_own() {
    // +-35 cents at 5.5 Hz, the pitch re-set every 4 ms, a short glide each time
    for &fs in &RATES {
        for &hz in &[55.0f32, 196.0] {
            for planes in [false, true] {
                let p = params(hz, 0.004, planes);
                let travel = delay_travel(&p, fs, hz * 2f32.powf(-35.0 / 1200.0), hz * 2f32.powf(35.0 / 1200.0));
                assert!(
                    travel > 1.5,
                    "{hz} Hz at {fs}: the vibrato moves the delay only {travel} samples: no whole-sample step"
                );
                let every = (0.004 * fs) as usize;
                let r = steps(
                    &p,
                    fs,
                    |w, i| {
                        if i % every == 0 {
                            let ph = core::f32::consts::TAU * 5.5 * i as f32 / fs;
                            w.set_pitch(hz * 2f32.powf(35.0 * ph.sin() / 1200.0));
                        }
                    },
                    (0.4 * fs) as usize,
                );
                check(&format!("vibrato {hz} Hz at {fs}, planes {planes}, delay moves {travel:.1} samples"), r);
            }
        }
    }
}

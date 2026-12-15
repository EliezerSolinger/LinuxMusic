//! The loop's rail read is a whole-sample tap and a first-order allpass (`resonate::rail_read`): its coefficient follows
//! the delay sample by sample during a glide, and the whole-sample part steps by one where the allpass's delay passes
//! 1.5 samples. No step of the output beyond the string's own may come of it: a fast slide and a vibrato on a ringing
//! string, the largest sample-to-sample step of the bridge force while it moves against the largest the same string
//! makes ringing undisturbed over the same time (the limit is 1.5 times it).

use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::stage::{Resonator, Stage};
use lm_modeling::SampleRate;

const FS: f32 = 48_000.0;

fn string(hz: f32, glide_s: f32) -> Waveguide {
    let p = StringParams {
        pitch_hz: hz,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.864,
        min_pitch_hz: 30.0,
        glide_s,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    Waveguide::new(&p, SampleRate::new(FS))
}

fn max_step(y: &[f32]) -> f32 {
    y.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// `(max step while moving, max step ringing undisturbed over as long)` of the bridge force and of the motion.
fn steps(hz: f32, glide_s: f32, mut mover: impl FnMut(&mut Waveguide, usize), frames: usize) -> [(f32, f32); 2] {
    let mut run = |move_it: bool| -> (Vec<f32>, Vec<f32>) {
        let mut w = string(hz, glide_s);
        let (mut f, mut m) = (Vec::new(), Vec::new());
        for i in 0..6_000 + frames {
            if i >= 6_000 && move_it {
                mover(&mut w, i - 6_000);
            }
            let o = w.tick(if i == 0 { 1.0 } else { 0.0 });
            if i >= 6_000 {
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
    let skip = 960;
    [(max_step(&mf[skip..]), max_step(&rf[skip..])), (max_step(&mm[skip..]), max_step(&rm[skip..]))]
}

#[test]
fn a_fast_slide_makes_no_step_beyond_the_strings_own() {
    // two semitones up over 50 ms on a string at 110 Hz, the pitch re-set every 8 ms along the slide
    let hz = 110.0f32;
    let r = steps(
        hz,
        0.008,
        |w, i| {
            if i % 384 == 0 {
                let u = (i as f32 / 2_400.0).min(1.0);
                w.set_pitch(hz * 2f32.powf(2.0 * u / 12.0));
            }
        },
        4_800,
    );
    for (name, (moving, own)) in ["bridge force", "motion"].iter().zip(r) {
        println!("slide, {name}: moving {moving:.5}, ringing {own:.5} ({:.2}x)", moving / own);
        assert!(moving <= 1.5 * own, "{name}: step {moving} against the string's own {own}");
    }
}

#[test]
fn a_vibrato_makes_no_step_beyond_the_strings_own() {
    // +-35 cents at 5.5 Hz, the pitch re-set every 4 ms, a short glide each time
    let hz = 196.0f32;
    let r = steps(
        hz,
        0.004,
        |w, i| {
            if i % 192 == 0 {
                let ph = core::f32::consts::TAU * 5.5 * i as f32 / FS;
                w.set_pitch(hz * 2f32.powf(35.0 * ph.sin() / 1200.0));
            }
        },
        24_000,
    );
    for (name, (moving, own)) in ["bridge force", "motion"].iter().zip(r) {
        println!("vibrato, {name}: moving {moving:.5}, ringing {own:.5} ({:.2}x)", moving / own);
        assert!(moving <= 1.5 * own, "{name}: step {moving} against the string's own {own}");
    }
}

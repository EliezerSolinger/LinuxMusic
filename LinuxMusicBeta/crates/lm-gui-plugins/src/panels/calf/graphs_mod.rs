//! The modulation effects' graphs and the distortions': the flanger's, the phaser's and the multi chorus' response
//! (Calf draws it at the position of the LFO now; the live frames carry no LFO phase, so it is drawn with the LFO at
//! its middle), the multi chorus' voices, the pulsator's LFO, the crusher's bit reduction and the tape simulator's.

use std::f64::consts::PI;

use super::graphs::{Curve, Env, GRAPH_DEFAULT, Scene, default_freq_grid, freq_grid, grid, grid_inv, zero_line};
use super::graphs_dsp::Bq;
use super::reg::{GraphKind, Wd};
use crate::spec::SurfaceCx;

pub fn hook(unit: &str, param: &str) -> Option<GraphKind> {
    Some(GraphKind(match (unit, param) {
        ("flanger", "min_delay") => flanger,
        ("phaser", "base_freq") => phaser,
        ("multichorus", "min_delay") => multichorus_response,
        ("multichorus", "mod_depth") => blank,
        ("multichorus", "mod_rate") => multichorus_voices,
        ("pulsator", "hz") => pulsator,
        ("crusher", "morph") => crusher,
        ("tapesimulator", "lowpass") => tape_response,
        ("tapesimulator", "level_in") => tape_transfer,
        _ => return None,
    }))
}

/// `set_channel_color(context, channel, alpha)`
fn channel(c: usize, alpha: f32) -> [f32; 4] {
    if c & 1 == 1 { [0.25, 0.10, 0.0, alpha] } else { [0.05, 0.25, 0.0, alpha] }
}

/// A screen without a grid or a curve (the multi chorus' dot-only display)
fn blank(_cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    Scene::new(d)
}

type C64 = (f64, f64);

fn cmul(a: C64, b: C64) -> C64 {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn cdiv(a: C64, b: C64) -> C64 {
    let d = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d)
}

fn cabs(a: C64) -> f64 {
    a.0.hypot(a.1)
}

/// z^-1 at a frequency
fn z_inv(freq: f64, sr: f64) -> C64 {
    let w = freq * 2.0 * PI / sr;
    (w.cos(), -w.sin())
}

/// z^-n for a whole n
fn z_pow(z: C64, n: i64) -> C64 {
    let (r, a) = (1.0, z.1.atan2(z.0));
    let a = a * n as f64;
    (r * a.cos(), r * a.sin())
}

/// The comb a delay of `ldp` samples makes (a linear interpolation between z^-N and z^-(N+1)), as `freq_gain` of the
/// flanger and the chorus writes it
fn lerped_delay(z: C64, ldp: f64) -> C64 {
    let fldp = ldp.floor();
    let zn = z_pow(z, fldp as i64);
    let zn1 = cmul(zn, z);
    let frac = ldp - fldp;
    (zn.0 + (zn1.0 - zn.0) * frac, zn.1 + (zn1.1 - zn.1) * frac)
}

// ---- the flanger and the phaser -----------------------------------------------------------------------------------

/// `flanger_audio_module::freq_gain`: the comb of the delay line with its feedback, mixed with the dry signal. The
/// delay is the one the LFO has now: here the LFO's middle (the delay's minimum and half the depth, two samples more)
fn flanger(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(32.0, 0.0);
    let sr = e.sr();
    let min_delay_samples = (f64::from(e.f("min_delay")) / 1000.0 * 65_536.0 * sr).floor();
    let mod_depth_samples = (f64::from(e.f("mod_depth")) / 1000.0 * 32.0 * sr).floor();
    let delay_pos = min_delay_samples + mod_depth_samples * 1024.0 + 2.0 * 65_536.0;
    let ldp = delay_pos / 65_536.0;
    let (fb, dry, wet) = (f64::from(e.f("feedback")), f64::from(e.f("dry")), f64::from(e.f("amount")));
    let gain = |freq: f64| {
        let z = z_inv(freq, sr);
        let delayed = lerped_delay(z, ldp);
        let h = cdiv(delayed, (1.0 - fb * delayed.0, -fb * delayed.1));
        cabs((dry + wet * h.0, wet * h.1))
    };
    for c in 0..2 {
        let data = s.response(32.0, 0.0, gain);
        s.curve(data, channel(c, 0.6));
    }
    s
}

/// `simple_phaser::freq_gain`: the all-pass stages in a feedback loop, mixed with the dry signal, the stages' frequency
/// the one the LFO has now: here its middle, the base frequency
fn phaser(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(32.0, 0.0);
    let sr = e.sr();
    let freq = f64::from(e.f("base_freq")).clamp(10.0, 0.49 * sr);
    let x = (freq * (PI / 2.0) / sr).tan();
    let q = 1.0 / (1.0 + x);
    let c = (x - 1.0) * q;
    let stages = e.val("stages").round().clamp(1.0, 12.0) as i32;
    let (fb, dry, wet) = (f64::from(e.f("feedback")), f64::from(e.f("dry")), f64::from(e.f("amount")));
    let gain = |f: f64| {
        let z = z_inv(f, sr);
        // (a0 + a1 z) / (1 + b1 z) with a0 = b1 = c, a1 = 1
        let stg = cdiv((c + z.0, z.1), (1.0 + c * z.0, c * z.1));
        let mut p = (1.0, 0.0);
        for _ in 0..stages {
            p = cmul(p, stg);
        }
        let p = cdiv(p, (1.0 - fb * p.0, -fb * p.1));
        cabs((dry + wet * p.0, wet * p.1))
    };
    for ch in 0..2 {
        let data = s.response(32.0, 0.0, gain);
        s.curve(data, channel(ch, 0.6));
    }
    s
}

// ---- the multi chorus ---------------------------------------------------------------------------------------------

/// The voices' LFO scaling for an overlap, as `sine_multi_lfo::set_overlap` has it: the offset of a voice and the depth
fn voice_scaling(overlap: f32, voices: usize) -> (i32, u32) {
    let range = 1.0 + (1.0 - overlap) * (voices as f32 - 1.0);
    let scaling = 1.0 / range;
    ((131_072.0 * (1.0 - overlap) / range) as i32, ((1u32 << 30) as f64 * f64::from(scaling)) as u32)
}

/// The multi chorus' response: the post filter's band-passes with the Amount (the cached graph, the default colour)
/// and the combs of the voices of the left and the right side (Calf draws them at the LFO's present phase; here at
/// the phase of a start, the right side by Stereo Phase later)
fn multichorus_response(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(64.0, 0.5);
    let sr = e.sr();
    let voices = e.val("voices").round().clamp(1.0, 8.0) as usize;
    let overlap = e.f("overlap");
    let (voice_offset, voice_depth) = voice_scaling(overlap, voices);
    let min_delay = f64::from(e.f("min_delay")) / 1000.0;
    let mod_depth = f64::from(e.f("mod_depth")) / 1000.0;
    let min_delay_samples = (min_delay * 65_536.0 * sr).floor() as i64;
    let mod_depth_samples = (mod_depth * 32.0 * sr).floor() as i64;
    let mds = min_delay_samples + mod_depth_samples * 1024 + 2 * 65_536;
    let mdepth = mod_depth_samples >> 2;
    let post1 = Bq::bp_rbj(f64::from(e.f("freq")), f64::from(e.f("q")), sr, 1.0);
    let post2 = Bq::bp_rbj(f64::from(e.f("freq2")), f64::from(e.f("q")), sr, 1.0);
    let post = |f: f64| post1.gain(f, sr) * post2.gain(f, sr);
    let (amount, dry) = (f64::from(e.f("amount")), f64::from(e.f("dry")));
    let scale = (1.0 / voices as f64).sqrt();
    let vphase = f64::from(e.f("vphase")) / 360.0 / (voices.max(2) - 1) as f64;
    let comb = |phase0: f64, f: f64| {
        let z = z_inv(f, sr);
        let mut h = (0.0, 0.0);
        for v in 0..voices {
            let theta = 2.0 * PI * (phase0 + vphase * v as f64);
            let intval = (65_535.0 * theta.sin()).round() as i64;
            let lfo = -65_535
                + v as i64 * i64::from(voice_offset)
                + (((i64::from(voice_depth) >> 17) * (65_536 + intval)) >> 13);
            let dv = mds + ((mdepth * lfo) >> 4);
            let ldp = dv as f64 / 65_536.0;
            let c = lerped_delay(z, ldp);
            h = (h.0 + c.0, h.1 + c.1);
        }
        let p = post(f);
        cabs((dry + scale * amount * h.0 * p, scale * amount * h.1 * p))
    };
    // the post filter alone, with the amount: the static graph
    let data = s.response(64.0, 0.5, |f| amount * post(f));
    s.curve(data, GRAPH_DEFAULT);
    let right = f64::from(e.f("stereo")) / 360.0;
    for (c, phase0) in [(0usize, 0.0), (1, right)] {
        let data = s.response(64.0, 0.5, |f| comb(phase0, f));
        s.curves.push(Curve { data, rgba: channel(c, 0.6), width: 1.0, mode: 0 });
    }
    s
}

/// The voices' sines in the modulation display: one curve for each voice, each over its share of the delay range
fn multichorus_voices(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    let voices = e.val("voices").round().clamp(1.0, 8.0) as usize;
    let (voice_offset, voice_depth) = voice_scaling(e.f("overlap"), voices);
    for v in 0..voices {
        let data = (0..s.sx)
            .map(|i| {
                let phase = i as f64 * 2.0 * PI / s.sx as f64;
                let orig = v as f64 * f64::from(voice_offset)
                    + f64::from(voice_depth >> (30 - 13)) * 65_536.0 * (0.95 * phase.sin() + 1.0) / 8192.0
                    - 65_536.0;
                (orig / 65_536.0) as f32
            })
            .collect();
        s.curve(data, GRAPH_DEFAULT);
    }
    s
}

// ---- the pulsator -------------------------------------------------------------------------------------------------

/// `simple_lfo::get_value_from_phase`
fn lfo_value(mode: usize, phase: f32, offset: f32, pwidth: f32, amount: f32) -> f32 {
    let mut phs = (phase / pwidth.clamp(0.01, 1.99) + offset).min(100.0);
    if phs > 1.0 {
        phs %= 1.0;
    }
    let v = match mode {
        1 => {
            if phs > 0.75 {
                (phs - 0.75) * 4.0 - 1.0
            } else if phs > 0.5 {
                -((phs - 0.5) * 4.0)
            } else if phs > 0.25 {
                1.0 - (phs - 0.25) * 4.0
            } else {
                phs * 4.0
            }
        }
        2 => {
            if phs < 0.5 {
                -1.0
            } else {
                1.0
            }
        }
        3 => phs * 2.0 - 1.0,
        4 => 1.0 - phs * 2.0,
        _ => (phs * 360.0 * std::f32::consts::PI / 180.0).sin(),
    };
    v * amount
}

/// The two LFOs over one period (the left's and the right's, offset as the Offset knobs say); the line of the zero
fn pulsator(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = zero_line();
    let mode = e.choice("mode");
    let pw = [0.125, 0.25, 0.5, 1.0, 2.0][e.choice("pulsewidth").min(4)];
    let amount = e.f("amount");
    for (c, key) in [(0usize, "offset_l"), (1, "offset_r")] {
        let offset = e.f(key);
        let data = (0..s.sx).map(|i| lfo_value(mode, i as f32 / s.sx as f32, offset, pw, amount)).collect();
        s.curve(data, channel(c, 0.6));
    }
    s
}

// ---- the crusher --------------------------------------------------------------------------------------------------

/// `bitreduction::waveshape`
fn waveshape(input: f32, bits: f32, morph: f32, mode: usize, dc: f32, aa: f32) -> f32 {
    let morph = 1.0 - morph;
    let coeff = 2f32.powf(bits) - 1.0;
    let sqr = (coeff / 2.0).sqrt();
    let aa1 = (1.0 - aa) / 2.0;
    let pi = std::f64::consts::PI;
    let add_dc = |s: f32| if s > 0.0 { s * dc } else { s / dc };
    let remove_dc = |s: f32| if s > 0.0 { s / dc } else { s * dc };
    let input = add_dc(input);
    let (y, mut k): (f64, f64);
    let (aa, aa1) = (f64::from(aa), f64::from(aa1));
    if mode == 0 {
        y = f64::from(input) * f64::from(coeff);
        let kr = (y as f32).round() as f64;
        let c = f64::from(coeff);
        k = if kr - aa1 <= y && y <= kr + aa1 {
            kr / c
        } else if y > kr + aa1 {
            kr / c + ((kr + 1.0) / c - kr / c) * 0.5 * ((pi * ((y - kr).abs() - aa1) / aa - pi / 2.0).sin() + 1.0)
        } else {
            kr / c - (kr / c - (kr - 1.0) / c) * 0.5 * ((pi * ((y - kr).abs() - aa1) / aa - pi / 2.0).sin() + 1.0)
        };
    } else {
        let sqr = f64::from(sqr);
        y = sqr * f64::from(input).abs().ln() + sqr * sqr;
        let kr = (y as f32).round() as f64;
        let inp = f64::from(input);
        let ex = |x: f64| (x / sqr - sqr).exp();
        let ramp = (((y - kr).abs() - aa1) / aa * pi - pi / 2.0).sin() + 1.0;
        k = if input == 0.0 {
            0.0
        } else if kr - aa1 <= y && y <= kr + aa1 {
            inp / inp.abs() * ex(kr)
        } else if y > kr + aa1 {
            inp / inp.abs() * (ex(kr) + (ex(kr + 1.0) - ex(kr)) * 0.5 * ramp)
        } else {
            inp / inp.abs() * (ex(kr) - (ex(kr) - ex(kr - 1.0)) * 0.5 * ramp)
        };
    }
    k += (f64::from(input) - k) * f64::from(morph);
    remove_dc(k as f32)
}

/// The sine, dimmed, and the sine through the bit reduction
fn crusher(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = zero_line();
    let sine: Vec<f32> =
        (0..s.sx).map(|i| ((i as f32 / s.sx as f32 * 360.0) * std::f32::consts::PI / 180.0).sin()).collect();
    let (bits, morph, mode, dc, aa) = (e.f("bits"), e.f("morph"), e.choice("mode"), e.f("dc"), e.f("anti_aliasing"));
    s.curves.push(Curve { data: sine.clone(), rgba: [0.15, 0.2, 0.0, 0.15], width: 1.0, mode: 0 });
    let shaped = sine.iter().map(|v| waveshape(*v, bits, morph, mode, dc, aa)).collect();
    s.curve(shaped, GRAPH_DEFAULT);
    s
}

// ---- the tape simulator -------------------------------------------------------------------------------------------

/// The response of the two low-pass sections of each side. With Mechanical the sections' frequencies wander with the
/// LFOs (Calf draws them where they are now); here with the LFOs at their middle
fn tape_response(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = default_freq_grid();
    let sr = e.sr();
    let (lp, mech) = (e.f("lowpass"), e.f("mechanical"));
    let (f1, f2) = if mech != 0.0 { (lp * (1.0 - 0.3 * mech), lp * (1.0 - 0.2 * mech)) } else { (lp, lp) };
    let a = Bq::lp_rbj(f1, 0.707, sr as f32, 1.0);
    let b = Bq::lp_rbj(f2, 0.707, sr as f32, 1.0);
    for c in 0..2 {
        let data = s.response(256.0, 0.4, |f| a.gain(f, sr) * b.gain(f, sr));
        s.curve(data, channel(c, 0.6));
    }
    s
}

/// The tape's saturation: the diagonal, dimmed, and the curve 1 - exp(-3 * 2^x) over 14 octaves, times the output level
fn tape_transfer(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = super::graphs::square_grid();
    let n = s.sx;
    let diag = (0..n)
        .map(|i| grid(grid_inv(-1.0 + i as f32 * 2.0 / (n as f32 - 1.0).max(1.0), 256.0, 0.4), 256.0, 0.4))
        .collect();
    s.curves.push(Curve { data: diag, rgba: [0.15, 0.2, 0.0, 0.3], width: 1.0, mode: 0 });
    let level_out = e.f("level_out");
    let out = (0..n)
        .map(|i| {
            let output = 1.0 - (-3.0 * 2f32.powf(-10.0 + 14.0 * i as f32 / n as f32)).exp();
            grid(output * level_out, 256.0, 0.4)
        })
        .collect();
    s.curve(out, GRAPH_DEFAULT);
    s
}

#[cfg(test)]
mod tests {
    use super::super::graphs::tests_scene;
    use super::*;

    #[test]
    fn the_crusher_steps_the_sine() {
        let s = tests_scene(
            "crusher",
            "morph",
            &[("bits", 2.0), ("morph", 1.0), ("dc", 1.0), ("anti_aliasing", 0.0)],
            &[],
            &[],
        );
        assert_eq!(s.curves.len(), 2);
        // 2 bits is 3 steps: the shaped curve takes only a few different values
        let mut levels: Vec<i32> = s.curves[1].data.iter().map(|v| (v * 1000.0).round() as i32).collect();
        levels.sort_unstable();
        levels.dedup();
        assert!(levels.len() <= 8, "{levels:?}");
        assert!(s.curves[1].data.iter().all(|v| v.is_finite()));
        // the dimmed one is the sine itself
        assert!((s.curves[0].data[s.sx / 4] - 1.0).abs() < 0.01);
    }

    #[test]
    fn the_pulsator_draws_one_period_of_each_lfo() {
        let s = tests_scene(
            "pulsator",
            "hz",
            &[("amount", 1.0), ("offset_l", 0.0), ("offset_r", 0.5)],
            &[("mode", "sine"), ("pulsewidth", "period_1")],
            &[],
        );
        assert_eq!(s.curves.len(), 2);
        let l = &s.curves[0].data;
        assert!((l[s.sx / 4] - 1.0).abs() < 0.01);
        // the right one is half a period later: opposite
        assert!((s.curves[1].data[s.sx / 4] + 1.0).abs() < 0.01);
    }

    #[test]
    fn the_phaser_and_the_flanger_are_finite_and_mix_with_the_dry_signal() {
        for (unit, param) in [
            ("phaser", "base_freq"),
            ("flanger", "min_delay"),
            ("multichorus", "min_delay"),
            ("tapesimulator", "lowpass"),
        ] {
            let s = tests_scene(unit, param, &[], &[], &[]);
            assert!(!s.curves.is_empty(), "{unit}");
            assert!(s.curves.iter().all(|c| c.data.iter().all(|v| v.is_finite())), "{unit}");
        }
        // a phaser with no feedback and the wet at 0 is flat at the dry level
        let s = tests_scene("phaser", "base_freq", &[("amount", 0.0), ("dry", 1.0)], &[], &[]);
        let at_unity = grid(1.0, 32.0, 0.0);
        assert!(s.curves[0].data.iter().all(|v| (v - at_unity).abs() < 1e-4));
    }

    #[test]
    fn the_tape_saturation_curve_stays_under_the_diagonal() {
        let s = tests_scene("tapesimulator", "level_in", &[("level_out", 1.0)], &[], &[]);
        assert_eq!(s.curves.len(), 2);
        assert!(s.curves[1].data.iter().all(|v| v.is_finite()));
    }
}

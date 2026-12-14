//! The eight effects: invariance, no allocation, behaviour, glide, and a converted preset with effects.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_dsp::fft::{Complex, RealFft};
use lm_zyn::fx::{Effect, EffectChain, EffectParams};
use lm_zyn::xiz::{read_effects, read_instrument};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: f32 = 48_000.0;

fn noise(n: usize, seed: u32, amp: f32) -> Vec<f32> {
    let mut r = lm_zyn::Rng::new(seed);
    (0..n).map(|_| (r.next_f32() * 2.0 - 1.0) * amp).collect()
}

fn sine(n: usize, f: f32, amp: f32) -> Vec<f32> {
    (0..n).map(|i| amp * (2.0 * core::f32::consts::PI * f * i as f32 / SR).sin()).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}

/// Runs the signal through `fx` in blocks of `block`
fn run(fx: &mut Effect, l: &[f32], r: &[f32], block: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut a, mut b) = (l.to_vec(), r.to_vec());
    let mut p = 0;
    while p < a.len() {
        let e = (p + block).min(a.len());
        fx.process(&mut a[p..e], &mut b[p..e]);
        p = e;
    }
    (a, b)
}

fn preset(kind: u8, n: u8) -> EffectParams {
    EffectParams::from_preset(kind, n, true)
}

fn all_presets() -> Vec<(u8, u8)> {
    let counts = [(1u8, 13u8), (2, 9), (3, 10), (4, 12), (5, 4), (6, 6), (7, 2), (8, 5)];
    counts.iter().flat_map(|(k, n)| (0..*n).map(move |p| (*k, p))).collect()
}

#[test]
fn every_preset_is_finite_and_block_invariant() {
    let l = noise(9_000, 1, 0.3);
    let r = noise(9_000, 2, 0.3);
    for (k, p) in all_presets() {
        let params = preset(k, p);
        let mut reference = Effect::new(&params, SR, 5, true);
        let ref_out = run(&mut reference, &l, &r, 64);
        assert!(ref_out.0.iter().chain(&ref_out.1).all(|v| v.is_finite()), "effect {k} preset {p} finite");
        assert!(rms(&ref_out.0) > 1e-5, "effect {k} preset {p} sounds ({})", rms(&ref_out.0));
        assert!(ref_out.0.iter().chain(&ref_out.1).all(|v| v.abs() < 20.0), "effect {k} preset {p} level");
        for block in [1usize, 16, 32, 100, 441, 1024] {
            let mut fx = Effect::new(&params, SR, 5, true);
            let got = run(&mut fx, &l, &r, block);
            assert!(got == ref_out, "effect {k} preset {p} block {block} differs");
        }
    }
}

#[test]
fn effects_do_not_allocate_while_running() {
    let l = noise(4096, 3, 0.3);
    let r = noise(4096, 4, 0.3);
    let mut built: Vec<Effect> = all_presets().into_iter().map(|(k, p)| Effect::new(&preset(k, p), SR, 9, true)).collect();
    let (mut a, mut b) = (l.clone(), r.clone());
    assert_no_alloc(|| {
        for fx in built.iter_mut() {
            for c in 0..8 {
                let s = c * 512;
                fx.process(&mut a[s..s + 512], &mut b[s..s + 512]);
            }
            // live parameter changes
            fx.set_par(0, 100);
            fx.set_par(1, 20);
            fx.set_par(2, 90);
            fx.process(&mut a[..300], &mut b[..300]);
        }
    });
}

#[test]
fn echo_repeats_at_the_delay_and_decays() {
    // preset "simple echo": delay 44/127 * 1.5 s; no cross feedback; feedback 59/128
    let mut p = preset(2, 3);
    p.par[0] = 127; // fully wet (a wet-only mix, squared)
    p.par[3] = 64; // no left-right offset
    p.par[1] = 64;
    p.par[6] = 0; // full-band feedback
    let mut fx = Effect::new(&p, SR, 1, true);
    let mut l = vec![0.0f32; 96_000];
    l[0] = 1.0;
    let r = l.clone();
    let (o, _) = run(&mut fx, &l, &r, 256);
    let want = (44.0f32 / 127.0 * 1.5 * SR) as usize;
    let peak = |lo: usize, hi: usize| (lo..hi).max_by(|a, b| o[*a].abs().total_cmp(&o[*b].abs())).unwrap();
    let first = peak(want - 50, want + 50);
    assert!((first as i64 - want as i64).abs() <= 2, "first echo at {first}, wanted {want}");
    assert!(o[first].abs() > 0.05);
    // the second repeat is quieter by the feedback
    let second = peak(2 * want - 100, (2 * want + 100).min(o.len() - 1));
    if 2 * want + 100 < o.len() {
        assert!(o[second].abs() < o[first].abs());
    }
}

#[test]
fn reverb_has_a_tail_that_decays_and_time_lengthens_it() {
    let tail_energy = |time: u8| {
        let mut p = preset(1, 3);
        p.par[0] = 127;
        p.par[2] = time;
        let mut fx = Effect::new(&p, SR, 3, true);
        let mut l = vec![0.0f32; 4 * 48_000];
        l[0] = 1.0;
        let r = l.clone();
        let (o, _) = run(&mut fx, &l, &r, 512);
        (rms(&o[24_000..48_000]), rms(&o[96_000..120_000]), rms(&o[..4_000]))
    };
    let (mid_short, late_short, _) = tail_energy(30);
    let (mid_long, late_long, _) = tail_energy(100);
    assert!(mid_short > late_short * 2.0, "the tail decays: {mid_short} {late_short}");
    assert!(late_long > late_short * 5.0, "a longer time keeps the tail: {late_long} vs {late_short}");
    assert!(mid_long > 1e-4);
    // stereo decorrelation: the two channels are not the same
    let mut p = preset(1, 3);
    p.par[0] = 127;
    let mut fx = Effect::new(&p, SR, 3, true);
    let mut l = vec![0.0f32; 20_000];
    l[0] = 1.0;
    let (a, b) = run(&mut fx, &l, &l.clone(), 512);
    assert!(a.iter().zip(&b).any(|(x, y)| (x - y).abs() > 1e-4));
    // the bandwidth type (a 50-voice detuner in front) works and stays finite
    let mut p = preset(1, 3);
    p.par[10] = 2;
    p.par[12] = 100;
    let mut fx = Effect::new(&p, SR, 3, true);
    let (a, _) = run(&mut fx, &noise(30_000, 1, 0.3), &noise(30_000, 2, 0.3), 100);
    assert!(a.iter().all(|v| v.is_finite()) && rms(&a) > 1e-4);
}

#[test]
fn structural_parameters_ask_for_a_rebuild() {
    let mut fx = Effect::new(&preset(1, 0), SR, 1, true);
    assert!(!fx.set_par(11, 100), "room size");
    assert!(!fx.set_par(10, 2), "type");
    assert!(fx.set_par(2, 90), "time glides");
    let mut fx = Effect::new(&preset(5, 0), SR, 1, true);
    assert!(!fx.set_par(8, 40));
    assert!(fx.set_par(7, 90));
    let mut fx = Effect::new(&preset(2, 0), SR, 1, true);
    assert!(fx.set_par(2, 90));
}

#[test]
fn chorus_flanger_phaser_alienwah_modulate_and_keep_level() {
    let x = sine(24_000, 440.0, 0.5);
    for (k, p) in [(3u8, 0u8), (3, 5), (4, 0), (4, 8), (5, 0)] {
        let mut params = preset(k, p);
        params.par[0] = 127;
        let mut fx = Effect::new(&params, SR, 2, true);
        let (o, _) = run(&mut fx, &x, &x, 128);
        let level = rms(&o[4_000..]);
        assert!(level > 0.02 && level < 3.0, "effect {k}/{p}: {level}");
        // the wet signal is not a copy of the dry one
        let diff: f32 = o[4_000..].iter().zip(&x[4_000..]).map(|(a, b)| (a - b).abs()).sum::<f32>() / 20_000.0;
        assert!(diff > 0.01, "effect {k}/{p} changes the sound ({diff})");
    }
}

#[test]
fn phaser_normal_mode_is_an_allpass_chain() {
    // no feedback, wet only: the level is the all-pass chain's (unity) times the pan law (0.707)
    let mut p = preset(4, 0);
    p.par[0] = 127;
    p.par[7] = 64; // no feedback
    let x = noise(48_000, 5, 0.3);
    let mut fx = Effect::new(&p, SR, 2, true);
    let (o, _) = run(&mut fx, &x, &x, 256);
    let ratio = rms(&o[8000..]) / rms(&x[8000..]);
    assert!((ratio - 0.707).abs() < 0.08, "{ratio}");
}

/// Energy below 19 kHz not near a multiple of `f0`, relative to the energy that is, in dB
fn inharmonic_db(x: &[f32], f0: f32) -> f32 {
    let n = 16_384;
    let bh = |i: usize| {
        let a = 2.0 * core::f32::consts::PI * i as f32 / n as f32;
        0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
    };
    let w: Vec<f32> = (0..n).map(|i| x[i] * bh(i)).collect();
    let mut fft = RealFft::new(n);
    let mut sp = vec![Complex::ZERO; n / 2 + 1];
    fft.forward(&w, &mut sp);
    let bin = f0 / SR * n as f32;
    let (mut h, mut o) = (0.0f64, 0.0f64);
    for (k, c) in sp.iter().enumerate().skip(2).take_while(|(k, _)| *k as f32 / n as f32 * SR < 19_000.0) {
        let e = (c.re * c.re + c.im * c.im) as f64;
        let m = (k as f32 / bin).round();
        if m >= 1.0 && (k as f32 - m * bin).abs() <= 5.0 {
            h += e;
        } else if (k as f32 - m * bin).abs() > 5.0 {
            o += e;
        }
    }
    10.0 * ((o / h) as f32).log10()
}

#[test]
fn distortion_is_oversampled_and_does_not_alias() {
    // a 3.1 kHz sine hard into the arctangent: its harmonics run far past Nyquist
    let mut p = EffectParams { kind: 6, ..EffectParams::default() };
    p.par[0] = 127;
    p.par[3] = 70; // drive
    p.par[4] = 64;
    p.par[5] = 0; // overdrive (arctangent)
    p.par[7] = 127; // no low pass
    p.par[8] = 0;
    p.par[9] = 0;
    let f0 = 3_100.0;
    let x = sine(40_000, f0, 0.5);
    let mut fx = Effect::new(&p, SR, 1, true);
    let (o, _) = run(&mut fx, &x, &x, 256);
    assert!(rms(&o[8_000..]) > 0.05);
    let alias = inharmonic_db(&o[10_000..], f0);
    eprintln!("distortion: inharmonic energy {alias:.1} dB");
    assert!(alias < -45.0, "aliasing {alias} dB");
    // against the same shaper run at the base rate (what the original does)
    let mut plain: Vec<f32> = x.iter().map(|v| v * 0.5 * 2.0 * core::f32::consts::FRAC_1_SQRT_2 * 5.0f32.powf(38.0 / 127.0) * 2.0).collect();
    lm_zyn::waveshape::wave_shape(&mut plain, 1, 70);
    let base = inharmonic_db(&plain[10_000..], f0);
    eprintln!("distortion at the base rate: {base:.1} dB");
    assert!(alias < base - 15.0, "oversampling must help: {base} -> {alias}");
}

#[test]
fn eq_bands_match_their_response_and_flat_is_flat() {
    // one peak band: type 7 (peak), 1 kHz, dial +12 dB (the original's real gain is twice the dial)
    let mut p = EffectParams { kind: 7, ..EffectParams::default() };
    p.par[0] = 67;
    p.par[10] = 7;
    p.par[11] = 64; // 600 Hz * 30^0 = 600 Hz
    p.par[12] = 64 + 26; // dial about +12 dB
    p.par[13] = 80;
    let gain_at = |f: f32| {
        let mut fx = Effect::new(&p, SR, 1, true);
        let x = sine(30_000, f, 0.3);
        let (o, _) = run(&mut fx, &x, &x, 256);
        rms(&o[10_000..]) / rms(&x[10_000..])
    };
    let at_peak = gain_at(600.0);
    let far = gain_at(60.0);
    assert!(at_peak > 3.0 * far, "{at_peak} {far}");
    // the effect's own response curve agrees with the measured gain
    let eq = lm_zyn::fx::Eq::new(&p.par, SR, true);
    let db = |g: f32| 20.0 * g.log10();
    assert!((eq.response_db(600.0) - db(at_peak)).abs() < 0.6, "{} vs {}", eq.response_db(600.0), db(at_peak));
    assert!((eq.response_db(60.0) - db(far)).abs() < 0.6);
}

#[test]
fn dynamic_filter_opens_with_the_level() {
    // auto-wah preset (state-variable low pass): a loud input opens it more than a quiet one
    let mut p = preset(8, 0); // the wah-wah: the envelope follower moves the filter, no LFO
    p.par[0] = 127;
    let hi_to_lo = |amp: f32| {
        let mut fx = Effect::new(&p, SR, 1, true);
        let x = noise(48_000, 7, amp);
        let (o, _) = run(&mut fx, &x, &x, 128);
        let w = &o[24_000..];
        let mut fft = RealFft::new(16_384);
        let mut sp = vec![Complex::ZERO; 8193];
        fft.forward(&w[..16_384], &mut sp);
        let band = |a: usize, b: usize| sp[a..b].iter().map(|c| (c.re * c.re + c.im * c.im) as f64).sum::<f64>();
        (band(1500, 4000) / band(10, 400)) as f32
    };
    assert!(hi_to_lo(0.8) > hi_to_lo(0.02) * 1.5, "{} {}", hi_to_lo(0.8), hi_to_lo(0.02));
}

#[test]
fn parameters_glide_without_clicks() {
    let x = sine(48_000, 330.0, 0.4);
    for (k, par, from, to) in [(3u8, 1usize, 64u8, 5u8), (3, 8, 64, 120), (4, 0, 20, 127), (2, 5, 20, 120), (1, 2, 30, 110), (2, 0, 20, 127)] {
        let mut p = preset(k, 0);
        p.par[0] = 100;
        p.par[par] = from;
        let mut fx = Effect::new(&p, SR, 4, true);
        let mut y = x.clone();
        let mut y2 = x.clone();
        // before: 24000 samples, then the change, then 24000 more
        fx.process(&mut y[..24_000], &mut y2[..24_000]);
        let step_before = y[4_000..24_000].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        fx.set_par(par, to);
        fx.process(&mut y[24_000..], &mut y2[24_000..]);
        let step_after = y[24_000..30_000].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step_after < 3.0 * step_before + 0.05, "effect {k} par {par}: step {step_after} vs {step_before}");
    }
}

#[test]
fn chain_routes_and_is_invariant() {
    let presets = [preset(3, 0), preset(2, 3), preset(1, 4)];
    let l = noise(12_000, 1, 0.3);
    let r = noise(12_000, 2, 0.3);
    let render = |routes: [u8; 3], block: usize| {
        let mut ps = presets.clone();
        for (p, r) in ps.iter_mut().zip(routes) {
            p.route = r;
        }
        let mut c = EffectChain::new(&ps, SR, 3);
        let (mut a, mut b) = (l.clone(), r.clone());
        let mut s = 0;
        while s < a.len() {
            let e = (s + block).min(a.len());
            c.process(&mut a[s..e], &mut b[s..e]);
            s = e;
        }
        (a, b)
    };
    for routes in [[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 2, 1]] {
        let reference = render(routes, 64);
        assert!(reference.0.iter().all(|v| v.is_finite()));
        for block in [1usize, 16, 100, 441, 1024] {
            assert!(render(routes, block) == reference, "routes {routes:?} block {block}");
        }
    }
    // route 1 sends the first effect straight out: the second and third (silent here) do not touch it
    let direct = render([1, 0, 0], 64);
    let through = render([0, 0, 0], 64);
    assert!(direct != through);
}

#[test]
fn a_converted_preset_with_effects_renders() {
    let dir = std::env::var("ZYN_JSON_DIR").unwrap_or_else(|_| "/private/tmp/claude-501/s/854307269177/scratchpad/zyn-json".into());
    let path = std::path::Path::new(&dir).join("Cormi_Noise/0053-ImpossibleDream4.json");
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    let fx = read_effects(&doc);
    assert_eq!(fx.len(), 3);
    assert_eq!((fx[0].kind, fx[1].kind, fx[2].kind), (4, 2, 1), "phaser, echo, reverb");
    let (ins, customs) = read_instrument(&doc).unwrap();
    let built = lm_zyn::Built::build(&ins, &customs, SR, 3, &lm_zyn::Built::equal_temperament(), &mut |_, _| {});
    let mut note = lm_zyn::Note::new(&built);
    note.start(&built, 57, 220.0, 0.8, 4, 0.0);
    let mut chain = EffectChain::new(&fx, SR, 1);
    let (mut l, mut r) = (vec![0.0f32; 96_000], vec![0.0f32; 96_000]);
    let mut p = 0;
    while p < l.len() {
        let e = (p + 256).min(l.len());
        note.render(&built, 220.0, &lm_zyn::Controls::default(), &mut l[p..e], &mut r[p..e]);
        chain.process(&mut l[p..e], &mut r[p..e]);
        p = e;
    }
    assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    assert!(rms(&l[10_000..]) > 1e-4, "{}", rms(&l[10_000..]));
}

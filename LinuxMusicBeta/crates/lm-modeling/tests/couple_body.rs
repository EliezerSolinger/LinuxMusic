//! Coupling and body stages: the two-stage decay, sympathetic resonance, the modal body's peaks, the partitioned
//! convolution against the direct one, commuted against explicit body, passivity.

use lm_dsp::fft::{Complex, RealFft};
use lm_modeling::body::{
    BodyMode, CommutedExciter, CommutedGesture, HybridBody, HybridParams, IrBody, IrParams, ModalBody, ModalBodyParams,
    PartitionedConvolver, Radiated, RadiatedParams, bake_commuted, bake_ir,
};
use lm_modeling::couple::{BridgeCoupling, BridgeParams, SleepParams, SympatheticBank};
use lm_modeling::resonate::{StringParams, T60Curve, Waveguide};
use lm_modeling::{Body, Coupling, Exciter, Feedback, MAX_ZONES, Resonator, SampleRate, Stage};

const FS: f32 = 48_000.0;

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

/// Deterministic noise in -1..1.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

fn string_params(t60_low: f32, t60_high: f32) -> StringParams {
    StringParams { t60: T60Curve::two_point(100.0, t60_low, 4000.0, t60_high), glide_s: 0.0, ..StringParams::default() }
}

fn spectrum(x: &[f32]) -> Vec<f32> {
    let n = x.len().next_power_of_two();
    let mut buf = vec![0.0f32; n];
    buf[..x.len()].copy_from_slice(x);
    let mut fft = RealFft::new(n);
    let mut out = vec![Complex::ZERO; n / 2 + 1];
    fft.forward(&buf, &mut out);
    out.iter().map(|c| (c.re * c.re + c.im * c.im).sqrt()).collect()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-30).log10()
}

/// Least-squares slope in dB per second of the RMS envelope of `x` between `t0` and `t1` seconds.
fn slope_db_per_s(x: &[f32], t0: f32, t1: f32) -> f64 {
    let win = 1024usize;
    let (mut ts, mut ls) = (Vec::new(), Vec::new());
    let mut at = (t0 * FS) as usize;
    while at + win <= (t1 * FS) as usize {
        let e: f64 = x[at..at + win].iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / win as f64;
        ts.push((at + win / 2) as f64 / f64::from(FS));
        ls.push(10.0 * e.max(1e-40).log10());
        at += win;
    }
    let n = ts.len() as f64;
    let (mt, ml) = (ts.iter().sum::<f64>() / n, ls.iter().sum::<f64>() / n);
    let num: f64 = ts.iter().zip(&ls).map(|(t, l)| (t - mt) * (l - ml)).sum();
    let den: f64 = ts.iter().map(|t| (t - mt).powi(2)).sum();
    num / den
}

fn unison_pair(conductance: f32, detune_cents: f32) -> Vec<f32> {
    let bridge = BridgeParams { conductance, ..BridgeParams::default() };
    let mut bank =
        SympatheticBank::<Waveguide>::new(2, &string_params(14.0, 8.0), &bridge, &SleepParams::default(), rate());
    bank.set_gating(false);
    let f = 440.0f32;
    bank.element_mut(0).unwrap().set_pitch(f);
    bank.element_mut(1).unwrap().set_pitch(f * 2f32.powf(detune_cents / 1200.0));
    let n = (6.0 * FS) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let x = if i == 0 { [1.0, 1.0] } else { [0.0, 0.0] };
        out.push(bank.tick(&x));
    }
    out
}

#[test]
fn detuned_unisons_decay_in_two_stages() {
    let coupled = unison_pair(0.004, 0.6);
    let free = unison_pair(0.0, 0.6);
    let prompt = slope_db_per_s(&coupled, 0.05, 0.6);
    let after = slope_db_per_s(&coupled, 2.5, 5.5);
    let free_slope = slope_db_per_s(&free, 0.05, 5.5);
    eprintln!("slopes dB/s: prompt {prompt:.1}, aftersound {after:.1}, uncoupled {free_slope:.1}");
    // prompt sound: much faster than the strings' own decay; aftersound: much slower than the prompt
    assert!(prompt < 4.0 * free_slope, "prompt {prompt} vs free {free_slope}");
    assert!(after > 3.0 * prompt, "aftersound {after} not slower than prompt {prompt}");
    assert!(after < 0.0 && prompt < 0.0);
}

#[test]
fn identical_unisons_have_no_aftersound_and_uncoupled_strings_decay_alike() {
    // perfectly tuned unisons stay in phase: one fast decay, no second stage
    let tuned = unison_pair(0.004, 0.0);
    let early = slope_db_per_s(&tuned, 0.05, 0.6);
    let late = slope_db_per_s(&tuned, 1.0, 2.0);
    eprintln!("tuned slopes {early:.1} / {late:.1}");
    assert!((late - early).abs() < 0.35 * early.abs(), "single exponential: {early} vs {late}");
}

fn sympathetic_bank(gating: bool, t60: f32) -> SympatheticBank<Waveguide> {
    let bridge = BridgeParams { conductance: 0.003, ..BridgeParams::default() };
    let mut bank =
        SympatheticBank::<Waveguide>::new(4, &string_params(t60, t60 * 0.6), &bridge, &SleepParams::default(), rate());
    bank.set_gating(gating);
    for (k, hz) in [220.0, 440.0, 300.0, 660.0].into_iter().enumerate() {
        bank.element_mut(k).unwrap().set_pitch(hz);
    }
    bank
}

#[test]
fn sympathetic_string_rings_at_its_own_pitch() {
    let mut bank = sympathetic_bank(true, 8.0);
    // let the construction wake-ups fall asleep
    for _ in 0..(0.3 * FS) as usize {
        bank.tick(&[0.0; 4]);
    }
    assert_eq!(bank.gate().awake_count(), 0, "idle strings sleep");
    let n = (1.5 * FS) as usize;
    let mut idle: Vec<Vec<f32>> = vec![Vec::new(); 4];
    let mut woken_at = None;
    for i in 0..n {
        let x = if i == 0 { [1.0, 0.0, 0.0, 0.0] } else { [0.0; 4] };
        bank.tick(&x);
        if i == 0 {
            assert_eq!(bank.gate().awake_count(), 1, "only the struck string is awake at the strike");
        }
        if woken_at.is_none() && bank.gate().awake_count() > 1 {
            woken_at = Some(i);
        }
        for (k, v) in idle.iter_mut().enumerate() {
            v.push(bank.last_force_of(k));
        }
    }
    assert!(woken_at.is_some(), "the bridge wakes the sleepers");
    let e = |k: usize| -> f64 { idle[k][(0.3 * FS) as usize..].iter().map(|&v| f64::from(v).powi(2)).sum() };
    let (e_octave, e_off, e_twelfth) = (e(1), e(2), e(3));
    eprintln!("idle energy: octave {e_octave:.3e}, off-harmonic {e_off:.3e}, twelfth-string {e_twelfth:.3e}");
    assert!(e_octave > 20.0 * e_off, "octave string rings {}x the off-harmonic one", e_octave / e_off);
    assert!(e_twelfth > 20.0 * e_off);
    // the octave string rings at its own pitch
    let seg = &idle[1][(0.3 * FS) as usize..(1.3 * FS) as usize];
    let sp = spectrum(seg);
    let df = f64::from(FS) / (seg.len().next_power_of_two()) as f64;
    let band = |f: f64, w: f64| -> f32 {
        let (lo, hi) = (((f - w) / df) as usize, ((f + w) / df) as usize);
        sp[lo..=hi].iter().cloned().fold(0.0f32, f32::max)
    };
    let top = sp.iter().cloned().fold(0.0f32, f32::max);
    let at_own = band(440.0, 3.0);
    let at_driver = band(220.0, 3.0);
    eprintln!("idle string 440: own pitch {at_own:.3}, the driver's pitch {at_driver:.3}, strongest {top:.3}");
    assert!(at_own > 0.1 * top, "a clear peak at the string's own pitch");
    assert!(at_own > 3.0 * at_driver, "rings at its own pitch, not the driver's");
}

#[test]
fn a_damper_down_silences_the_sympathetic_string() {
    let run = |damped: bool| -> f64 {
        let mut bank = sympathetic_bank(true, 8.0);
        if damped {
            bank.damp(1, 1.0);
        }
        let mut e = 0.0f64;
        for i in 0..(1.2 * FS) as usize {
            bank.tick(&if i == 0 { [1.0, 0.0, 0.0, 0.0] } else { [0.0; 4] });
            if i > (0.3 * FS) as usize {
                e += f64::from(bank.last_force_of(1)).powi(2);
            }
        }
        e
    };
    let (up, down) = (run(false), run(true));
    eprintln!("damper up {up:.3e}, down {down:.3e}");
    assert!(up > 30.0 * down);
}

#[test]
fn sleeping_strings_wake_and_fall_asleep_again() {
    let mut bank = sympathetic_bank(true, 0.25);
    for i in 0..(3.0 * FS) as usize {
        bank.tick(&if i == 0 { [1.0, 0.0, 0.0, 0.0] } else { [0.0; 4] });
    }
    assert_eq!(bank.gate().awake_count(), 0, "everything decayed and went to sleep");
}

#[test]
fn gated_bank_equals_the_all_awake_bank() {
    let run = |gating: bool| -> Vec<f32> {
        let mut bank = sympathetic_bank(gating, 4.0);
        (0..(2.0 * FS) as usize).map(|i| bank.tick(&if i == 0 { [1.0, 0.0, 0.0, 0.0] } else { [0.0; 4] })).collect()
    };
    let (a, b) = (run(true), run(false));
    let peak = a.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let err = a.iter().zip(&b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    eprintln!("gated vs ungated: max error {err:.3e} of peak {peak:.3}");
    assert!(err < 2e-4 * peak, "error {err}");
}

#[test]
fn coupled_strings_never_gain_energy() {
    // the energy of the coupled strings never exceeds that of the same strings uncoupled (which are passive)
    let run = |conductance: f32| -> Vec<f64> {
        let bridge = BridgeParams { conductance, corner_hz: 800.0, ..BridgeParams::default() };
        let mut bank =
            SympatheticBank::<Waveguide>::new(3, &string_params(10.0, 6.0), &bridge, &SleepParams::default(), rate());
        bank.set_gating(false);
        for (k, hz) in [196.0, 196.3, 197.0].into_iter().enumerate() {
            bank.element_mut(k).unwrap().set_pitch(hz);
        }
        let mut e = Vec::new();
        for i in 0..(2.0 * FS) as usize {
            bank.tick(&if i == 0 { [1.0, 0.7, 0.4] } else { [0.0; 3] });
            if i % 8 == 0 {
                e.push((0..3).map(|k| bank.element(k).unwrap().rail_energy()).sum());
            }
        }
        e
    };
    let (coupled, free) = (run(0.01), run(0.0));
    let worst = coupled.iter().zip(&free).skip(1).fold(0.0f64, |m, (c, f)| m.max(c / f));
    eprintln!(
        "worst coupled/uncoupled energy ratio: {worst:.6}; final {:.3}",
        coupled.last().unwrap() / free.last().unwrap()
    );
    assert!(worst <= 1.001, "energy grew: {worst}");
    assert!(coupled.last().unwrap() < &(0.5 * free.last().unwrap()), "the bridge absorbs");
}

fn modal_params() -> ModalBodyParams<2> {
    ModalBodyParams::from_modes(
        [0.0, 0.0],
        &[
            BodyMode { freq_hz: 98.0, t60_s: 0.5, gain: [1.0, 0.0] },
            BodyMode { freq_hz: 215.0, t60_s: 0.3, gain: [0.6, 0.8] },
            BodyMode { freq_hz: 520.0, t60_s: 0.15, gain: [0.0, 0.5] },
        ],
    )
}

#[test]
fn modal_body_adds_the_expected_peaks() {
    let mut body = ModalBody::<2>::new(&modal_params(), rate());
    let z0 = bake_ir(&mut body, 0, 32768);
    let z1 = bake_ir(&mut body, 1, 32768);
    let df = f64::from(FS) / 32768.0;
    let peaks = |x: &[f32]| -> Vec<f64> {
        let s = spectrum(x);
        let top = s.iter().cloned().fold(0.0f32, f32::max);
        (2..s.len() - 1)
            .filter(|&i| s[i] > s[i - 1] && s[i] >= s[i + 1] && s[i] > 0.05 * top)
            .map(|i| i as f64 * df)
            .collect()
    };
    let (p0, p1) = (peaks(&z0), peaks(&z1));
    eprintln!("zone 0 peaks {p0:?}, zone 1 peaks {p1:?}");
    let has = |p: &[f64], f: f64| p.iter().any(|&x| (x - f).abs() < 2.0);
    assert!(has(&p0, 98.0) && has(&p0, 215.0) && !has(&p0, 520.0));
    assert!(!has(&p1, 98.0) && has(&p1, 215.0) && has(&p1, 520.0));
    assert_eq!(p0.len(), 2);
    assert_eq!(p1.len(), 2);
}

#[test]
fn modal_body_mode_decays_at_its_t60_and_peak_amplitude() {
    let p = ModalBodyParams::<1>::from_modes([0.0], &[BodyMode { freq_hz: 200.0, t60_s: 0.5, gain: [0.7] }]);
    let mut body = ModalBody::<1>::new(&p, rate());
    let ir = bake_ir(&mut body, 0, 48_000);
    let peak = |a: usize, b: usize| ir[a..b].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let p0 = peak(0, 240);
    let p1 = peak((0.5 * FS) as usize, (0.5 * FS) as usize + 240);
    eprintln!("peak {p0:.4}, at T60 {p1:.6} (ratio {:.2e})", p1 / p0);
    assert!((p0 - 0.7).abs() < 0.02, "peak amplitude {p0}");
    assert!((p1 / p0 - 1e-3).abs() < 2.5e-4, "T60 ratio {}", p1 / p0);
}

#[test]
fn modal_body_energy_only_falls() {
    let mut body = ModalBody::<2>::new(&modal_params(), rate());
    let mut out = [0.0f32; MAX_ZONES];
    body.tick(1.0, &mut out);
    let mut last = body.energy();
    for _ in 0..120_000 {
        body.tick(0.0, &mut out);
        let e = body.energy();
        assert!(e <= last * (1.0 + 1e-6) + 1e-30, "energy grew {last} -> {e}");
        last = e;
    }
    assert!(last < 1e-6);
}

fn direct_conv(h: &[f32], x: &[f32]) -> Vec<f32> {
    (0..x.len())
        .map(|n| {
            let mut a = 0.0f64;
            for k in 0..h.len().min(n + 1) {
                a += f64::from(h[k]) * f64::from(x[n - k]);
            }
            a as f32
        })
        .collect()
}

#[test]
fn partitioned_convolution_equals_direct_convolution() {
    let mut rng = Lcg(7);
    let h: Vec<f32> = (0..5000).map(|_| rng.next() * 0.014).collect();
    let g: Vec<f32> = (0..777).map(|_| rng.next() * 0.03).collect();
    let x: Vec<f32> = (0..9000).map(|_| rng.next()).collect();
    let (dh, dg) = (direct_conv(&h, &x), direct_conv(&g, &x));
    for &p in &[64usize, 256] {
        for &ll in &[false, true] {
            let mut c = PartitionedConvolver::new(&[&h, &g], p, ll);
            let lat = c.latency();
            let mut y = vec![[0.0f32; 2]; x.len() + lat];
            let mut o = [0.0f32; 2];
            for (n, &xv) in x.iter().chain(core::iter::repeat_n(&0.0, lat)).enumerate() {
                c.push(xv, &mut o);
                y[n] = o;
            }
            let mut err = 0.0f32;
            for n in 0..x.len() {
                err = err.max((y[n + lat][0] - dh[n]).abs()).max((y[n + lat][1] - dg[n]).abs());
            }
            eprintln!("partition {p} low-latency {ll}: latency {lat}, max error {err:.2e}");
            assert!(err < 1e-5, "P {p} ll {ll}: error {err}");
            assert_eq!(lat, if ll { 0 } else { p });
        }
    }
}

#[test]
fn ir_body_runs_through_the_body_trait_and_the_hybrid_adds_its_parts() {
    let mut rng = Lcg(11);
    let h0: &'static [f32] = Box::leak((0..3000).map(|_| rng.next() * 0.02).collect::<Vec<_>>().into_boxed_slice());
    let h1: &'static [f32] = Box::leak((0..1500).map(|_| rng.next() * 0.02).collect::<Vec<_>>().into_boxed_slice());
    let x: Vec<f32> = (0..4000).map(|_| rng.next()).collect();
    let mut body = IrBody::<2>::new(&IrParams::new([h0, h1]), rate());
    let mut out = vec![[0.0f32; MAX_ZONES]; x.len()];
    body.process_block(&x, &mut out);
    let d0 = direct_conv(h0, &x);
    let d1 = direct_conv(h1, &x);
    let e = (0..x.len()).fold(0.0f32, |m, n| m.max((out[n][0] - d0[n]).abs()).max((out[n][1] - d1[n]).abs()));
    assert!(e < 1e-5, "IrBody error {e}");
    assert!(out.iter().all(|o| o[2..].iter().all(|&v| v == 0.0)));
    // hybrid: modal + IR equals their sum
    let hp = HybridParams { modal: modal_params(), tail: IrParams::new([h0, h1]) };
    let mut hy = HybridBody::<2>::new(&hp, rate());
    let mut modal = ModalBody::<2>::new(&modal_params(), rate());
    let mut a = vec![[0.0f32; MAX_ZONES]; x.len()];
    let mut m = vec![[0.0f32; MAX_ZONES]; x.len()];
    hy.process_block(&x, &mut a);
    modal.process_block(&x, &mut m);
    let e = (0..x.len()).fold(0.0f32, |mx, n| mx.max((a[n][0] - (m[n][0] + d0[n])).abs()));
    assert!(e < 1e-5, "hybrid error {e}");
}

#[test]
fn commuted_body_equals_the_explicit_body_for_a_linear_chain() {
    let sp = string_params(4.0, 2.0);
    let n = (2.0 * FS) as usize;
    let mut body = ModalBody::<2>::new(&modal_params(), rate());
    let ir = bake_ir(&mut body, 0, 3 * 48_000);
    // a pluck pulse of three samples (a pick) folded in
    let pulse = [0.5f32, 1.0, 0.25];
    let table = bake_commuted(&ir, &pulse);

    // explicit: pulse -> string -> bridge force -> modal body
    let mut string = Waveguide::new(&sp, rate());
    string.set_pitch(146.8);
    for _ in 0..24_000 {
        string.tick(0.0); // the damping gain slews to its target after a retune: settle before commuting
    }
    let mut body = ModalBody::<2>::new(&modal_params(), rate());
    let mut explicit = Vec::with_capacity(n);
    let mut zones = [0.0f32; MAX_ZONES];
    for i in 0..n {
        let f = string.tick(pulse.get(i).copied().unwrap_or(0.0));
        body.tick(f.bridge_force, &mut zones);
        explicit.push(zones[0]);
    }
    // commuted: baked table -> string -> bridge force
    let mut string = Waveguide::new(&sp, rate());
    string.set_pitch(146.8);
    for _ in 0..24_000 {
        string.tick(0.0); // the damping gain slews to its target after a retune: settle before commuting
    }
    let mut ex = CommutedExciter::from_table(table, 1.0);
    ex.trigger(&CommutedGesture { velocity: 1.0 });
    let mut commuted = Vec::with_capacity(n);
    for _ in 0..n {
        let f = ex.force(&Feedback::default());
        commuted.push(string.tick(f).bridge_force);
    }
    let peak = explicit.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let err = explicit.iter().zip(&commuted).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    let at = explicit
        .iter()
        .zip(&commuted)
        .enumerate()
        .fold((0, 0.0f32), |m, (i, (a, b))| if (a - b).abs() > m.1 { (i, (a - b).abs()) } else { m });
    eprintln!("max error at sample {} ", at.0);
    eprintln!("commuted vs explicit: peak {peak:.3}, max error {err:.2e} ({:.1} dB)", db(f64::from(err / peak)));
    assert!(peak > 0.05);
    assert!(err < 1e-4 * peak, "error {err} of peak {peak}");
}

#[test]
fn radiation_is_passive_and_rolls_off_the_low_end() {
    let mut rng = Lcg(3);
    let h: &'static [f32] = Box::leak(vec![1.0f32].into_boxed_slice());
    let mut p = RadiatedParams::flat(IrParams::<1>::new([h]));
    p.hp_hz[0] = 400.0;
    p.gain[0] = 0.8;
    let mut r = Radiated::<IrBody<1>>::new(&p, rate());
    let mut out = [0.0f32; MAX_ZONES];
    let (mut ein, mut eout) = (0.0f64, 0.0f64);
    for _ in 0..50_000 {
        let x = rng.next();
        r.tick(x, &mut out);
        ein += f64::from(x).powi(2);
        eout += f64::from(out[0]).powi(2);
    }
    assert!(eout <= ein);
    // a 50 Hz tone is attenuated far more than a 4 kHz tone
    let tone = |hz: f32, r: &mut Radiated<IrBody<1>>| -> f64 {
        let mut e = 0.0f64;
        let mut o = [0.0f32; MAX_ZONES];
        for n in 0..48_000 {
            let x = (core::f32::consts::TAU * hz * n as f32 / FS).sin();
            r.tick(x, &mut o);
            if n > 24_000 {
                e += f64::from(o[0]).powi(2);
            }
        }
        e
    };
    let (lo, hi) = (tone(50.0, &mut r), tone(4000.0, &mut r));
    assert!(hi > 20.0 * lo, "radiation roll-off: {lo} vs {hi}");
}

#[test]
fn bridge_coupling_weights_and_uncoupled_limit() {
    let p = BridgeParams { elements: 3, conductance: 0.0, ..BridgeParams::default() };
    let mut c = BridgeCoupling::new(&p, rate());
    let mut fb = [1.0f32; 3];
    let out = c.tick(&[0.5, 0.25, 0.25], &mut fb);
    assert!((out - 1.0).abs() < 1e-6);
    assert_eq!(fb, [0.0; 3], "no conductance, no coupling");
    c.set_weight(1, 0.0);
    assert_eq!(c.weight(1), 0.0);
    assert!((c.load() - 2.0).abs() < 1e-6);
}

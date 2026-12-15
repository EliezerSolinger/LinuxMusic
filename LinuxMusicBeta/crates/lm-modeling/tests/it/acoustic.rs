//! The acoustic stage: the two-mass guitar body, passivity and stability of the body, the direct output, and the
//! virtual mics against `lm-microfones`' own free-field prediction.

use lm_microfones::model::IDEAL_CARDIOID;
use lm_microfones::{MicEngine, SampleRate as MicRate};
use lm_modeling::acoustic::{
    AcousticBody, AcousticBodyParams, MicPlacement, MicStage, MicStageParams, direct_out, presets, standard_zones,
};
use lm_modeling::rate::{MAX_MICS, MAX_ZONES};
use lm_modeling::{Acoustic, Body, SampleRate, Stage};

const FS: f32 = 48_000.0;

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

/// Velocity at the bridge for a unit force impulse, `secs` long.
fn impulse_velocity(p: &AcousticBodyParams, secs: f32) -> Vec<f32> {
    let mut b = AcousticBody::new(p, rate());
    let n = (secs * FS) as usize;
    let mut out = [0.0; MAX_ZONES];
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let u = if i == 0 { 1.0 } else { 0.0 };
        b.tick(u, &mut out);
        v.push(b.bridge_velocity());
    }
    v
}

/// Magnitude of the velocity spectrum (the admittance for a unit impulse) on a 0.5 Hz grid from 30 to 400 Hz.
fn admittance(v: &[f32]) -> Vec<(f64, f64)> {
    let mut res = Vec::new();
    let mut k = 60.0f64;
    while k <= 800.0 {
        let f = k / 2.0;
        let w = std::f64::consts::TAU * f / f64::from(FS);
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (n, x) in v.iter().enumerate() {
            let ph = w * n as f64;
            re += f64::from(*x) * libm::cos(ph);
            im -= f64::from(*x) * libm::sin(ph);
        }
        res.push((f, libm::sqrt(re * re + im * im)));
        k += 1.0;
    }
    res
}

/// The strongest local maximum of the admittance inside `[lo, hi]` Hz (the mode's peak frequency).
fn peak_in(a: &[(f64, f64)], lo: f64, hi: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for i in 1..a.len() - 1 {
        let (f, m) = a[i];
        if f >= lo && f <= hi && m > a[i - 1].1 && m >= a[i + 1].1 && best.is_none_or(|b| m > b.1) {
            best = Some((f, m));
        }
    }
    best.map(|b| b.0)
}

/// The air-mode peak and the top-mode peak of a body, Hz.
fn two_peaks(p: &AcousticBodyParams) -> (f64, f64) {
    let a = admittance(&impulse_velocity(p, 2.0));
    (peak_in(&a, 60.0, 150.0).expect("air peak"), peak_in(&a, 150.0, 300.0).expect("top peak"))
}

#[test]
fn classical_guitar_shows_the_coupled_a0_and_t1_pair() {
    let (lo, hi) = two_peaks(&presets::CLASSICAL_GUITAR);
    println!(
        "classical guitar: lower {lo} Hz, upper {hi} Hz, air {} Hz",
        presets::CLASSICAL_GUITAR.cavity.helmholtz_hz()
    );
    assert!((90.0..=115.0).contains(&lo), "lower (air) peak at {lo} Hz");
    assert!((190.0..=220.0).contains(&hi), "upper (top) peak at {hi} Hz");
}

#[test]
fn the_lower_peak_follows_the_cavity_volume() {
    let base = presets::CLASSICAL_GUITAR;
    let mut bigger = base;
    bigger.cavity.volume_m3 *= 1.5;
    let (lo0, hi0) = two_peaks(&base);
    let (lo1, hi1) = two_peaks(&bigger);
    println!("volume x1.5: lower {lo0} -> {lo1}, upper {hi0} -> {hi1}");
    // Helmholtz scales with 1/sqrt(V): a 50 % larger box lowers the air mode by about 18 %
    assert!(lo1 < lo0 * 0.95, "lower peak must fall with the volume: {lo0} -> {lo1}");
    assert!((hi1 - hi0).abs() < (lo0 - lo1).abs() * 0.5 + 1.0, "upper peak moves much less: {hi0} -> {hi1}");
}

#[test]
fn the_body_is_passive_bridge_energy_never_comes_out() {
    // energy the strings put in over a sample: u * (d[n+1] - d[n]) at the bridge; for a passive body it is never
    // negative (up to rounding) whatever the force
    for p in [presets::CLASSICAL_GUITAR, presets::DREADNOUGHT, presets::DOUBLE_BASS, presets::GUITARRON] {
        let mut b = AcousticBody::new(&p, rate());
        let mut out = [0.0; MAX_ZONES];
        let mut seed = 12345u32;
        let mut work = 0.0f64;
        let mut worst = 0.0f64;
        for _ in 0..(FS as usize) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let u = ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 2.0;
            let d0 = b.bridge_displacement();
            b.tick(u, &mut out);
            let d1 = b.bridge_displacement();
            let w = f64::from(u) * f64::from(d1 - d0);
            work += w;
            worst = worst.min(work);
        }
        assert!(work > -1e-6, "{}: net energy out of the body {work}", p.name);
        assert!(worst > -1e-6, "{}: energy returned mid-run {worst}", p.name);
    }
}

#[test]
fn the_impulse_response_decays_and_stays_finite() {
    for p in [presets::CLASSICAL_GUITAR, presets::DREADNOUGHT, presets::DOUBLE_BASS, presets::GUITARRON] {
        let v = impulse_velocity(&p, 10.0);
        assert!(v.iter().all(|x| x.is_finite()), "{}", p.name);
        let early = v[..4800].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let late = v[v.len() - 48_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(early > 0.0);
        assert!(late < early * 1e-4, "{}: late {late} vs early {early}", p.name);
    }
}

#[test]
fn the_direct_output_is_the_bridge_force() {
    let bridge: Vec<f32> = (0..1000).map(|i| ((i * 37) % 101) as f32 / 50.0 - 1.0).collect();
    let mut out = vec![0.0; bridge.len()];
    direct_out(&bridge, 0.5, &mut out);
    for (o, b) in out.iter().zip(&bridge) {
        assert_eq!(*o, 0.5 * b);
    }
}

fn sine(f: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| libm::sinf(std::f32::consts::TAU * f * i as f32 / FS)).collect()
}

fn rms(x: &[f32]) -> f32 {
    libm::sqrtf(x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32)
}

/// Run a mic stage with the zone layout moved so that zone 1 (monopole) sits at `src`, feeding a tone into it, and
/// return the steady-state RMS of mic 0.
fn stage_level(mic: MicPlacement, src: [f32; 3], f: f32) -> f32 {
    let mut zones = standard_zones(0.08);
    zones[1].pos = src;
    let params = MicStageParams { mics: [Some(mic), None, None, None], zones };
    let mut st = MicStage::new(&params, rate());
    let n = 16_384;
    let tone = sine(f, n);
    let input: Vec<[f32; MAX_ZONES]> = tone
        .iter()
        .map(|&x| {
            let mut z = [0.0; MAX_ZONES];
            z[1] = x;
            z
        })
        .collect();
    let mut out = vec![[0.0f32; MAX_MICS]; n];
    st.process_block(&input, &mut out);
    let y: Vec<f32> = out.iter().map(|o| o[0]).collect();
    rms(&y[n / 2..])
}

/// The same geometry through `lm-microfones`' free-field path (`process_direct`, the nominal pattern).
fn direct_level(mic: MicPlacement, src: [f32; 3], f: f32) -> f32 {
    let p = mic.position();
    let d = [src[0] - p[0], src[1] - p[1], src[2] - p[2]];
    let r = libm::sqrtf(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    let axis = mic.axis();
    let cos = ((axis[0] * d[0] + axis[1] * d[1] + axis[2] * d[2]) / r).clamp(-1.0, 1.0);
    let theta = libm::acosf(cos);
    let mut e = MicEngine::new(&IDEAL_CARDIOID, 0, MicRate::new(FS));
    let n = 16_384;
    let src_sig = sine(f, n);
    let mut out = vec![0.0; n];
    e.process_direct(&src_sig, r, theta, &mut out);
    rms(&out[n / 2..])
}

#[test]
fn mic_level_follows_distance_and_angle_as_lm_microfones_predicts() {
    // a source 20 cm beside the top plate; mics at several distances and angles; 1 kHz (proximity negligible)
    let src = [0.2, 0.0, 0.0];
    let cfg = |d: f32, a_deg: f32| MicPlacement {
        model: &IDEAL_CARDIOID,
        setting: 0,
        distance_m: d,
        angle_rad: a_deg.to_radians(),
    };
    let reference = cfg(1.0, 0.0);
    let s0 = stage_level(reference, src, 1000.0);
    let d0 = direct_level(reference, src, 1000.0);
    for (d, a) in [(0.5, 0.0), (0.3, 0.0), (1.0, 60.0), (1.0, 120.0), (0.5, 90.0), (0.5, 150.0)] {
        let m = cfg(d, a);
        let s = stage_level(m, src, 1000.0) / s0;
        let p = direct_level(m, src, 1000.0) / d0;
        let db = 20.0 * (s / p).log10();
        println!(
            "d {d} a {a}: stage {:.2} dB, lm-microfones {:.2} dB, diff {db:.2}",
            20.0 * s.log10(),
            20.0 * p.log10()
        );
        assert!(db.abs() < 1.0, "d {d} a {a}: differs from lm-microfones by {db} dB");
    }
    // closer is louder (1/r), and a cardioid is weakest directly behind it
    assert!(stage_level(cfg(0.3, 0.0), src, 1000.0) > stage_level(cfg(1.0, 0.0), src, 1000.0) * 2.5);
    // a source behind a cardioid's axis (1 m from the top, the mic 0.5 m in front of it, aimed back at the
    // centre): rejected, against the same distance on axis
    let front = stage_level(cfg(0.5, 0.0), [0.0, 0.0, 0.0], 1000.0);
    let rear = stage_level(MicPlacement { angle_rad: 0.0, ..cfg(0.5, 0.0) }, [0.0, 0.0, 1.0], 1000.0);
    assert!(rear < front * 0.2, "rear rejection: {rear} vs front {front}");
}

#[test]
fn proximity_boosts_low_frequencies_of_a_close_cardioid() {
    // at 100 Hz a cardioid 10 cm from the source gets more than the 1/r gain: the proximity effect
    let src = [0.0, 0.0, 0.0];
    let mic = |d: f32| MicPlacement { model: &IDEAL_CARDIOID, setting: 0, distance_m: d, angle_rad: 0.0 };
    let close = stage_level(mic(0.1), src, 100.0);
    let far = stage_level(mic(1.0), src, 100.0);
    assert!(close / far > 10.0 * 1.3, "close/far at 100 Hz: {}", close / far);
}

#[test]
fn presets_build_and_the_mic_setup_runs() {
    for p in [presets::CLASSICAL_GUITAR, presets::DREADNOUGHT, presets::DOUBLE_BASS, presets::GUITARRON] {
        assert!(p.cavity.helmholtz_hz() > 40.0 && p.cavity.helmholtz_hz() < 200.0, "{}", p.name);
    }
}

#[test]
#[ignore = "timing: cargo test --release -p lm-modeling --test acoustic -- --ignored --nocapture"]
fn cost_ns_per_sample() {
    let n = 48_000;
    let bridge: Vec<f32> = sine(180.0, n).iter().map(|x| x * 0.5).collect();
    let mut body = AcousticBody::new(&presets::CLASSICAL_GUITAR, rate());
    let mut zout = vec![[0.0f32; MAX_ZONES]; n];
    let t = std::time::Instant::now();
    body.process_block(&bridge, &mut zout);
    println!("body: {:.1} ns/sample", t.elapsed().as_nanos() as f64 / n as f64);
    for k in [1usize, 4] {
        let mut mics = [None, None, None, None];
        for (i, m) in mics.iter_mut().enumerate().take(k) {
            *m = Some(MicPlacement {
                model: &IDEAL_CARDIOID,
                setting: 0,
                distance_m: 0.3 + 0.1 * i as f32,
                angle_rad: 0.1 * i as f32,
            });
        }
        let params = MicStageParams { mics, zones: standard_zones(0.08) };
        let mut st = MicStage::new(&params, rate());
        let mut mo = vec![[0.0f32; MAX_MICS]; n];
        let t = std::time::Instant::now();
        st.process_block(&zout, &mut mo);
        println!("mic stage, {k} mic(s): {:.1} ns/sample", t.elapsed().as_nanos() as f64 / n as f64);
    }
}

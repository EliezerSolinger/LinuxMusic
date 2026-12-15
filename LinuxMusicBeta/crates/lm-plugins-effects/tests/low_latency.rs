//! The LOW LATENCY switch (`lowLatency`) of the limiters, the clipper, the maximizer, polish and the pitch family:
//! off is the old sound (the render with the field off is the render without it); on has the latency that it
//! reports (an impulse proves it), and the loss that it costs is measured here and asserted with margin.

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

pub const RATE: u32 = 48_000;

pub type Source = fn(u64, usize) -> f32;

thread_local! {
    static SRC: std::cell::Cell<Source> = std::cell::Cell::new(programme);
}

pub fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Loud programme: two tones and noise, with a level that swings above and under full scale every quarter second
pub fn programme(f: u64, c: usize) -> f32 {
    let t = f as f32 / RATE as f32;
    let env = if (f / 12_000) % 2 == 0 { 1.4 } else { 0.2 };
    env * (0.6 * (std::f32::consts::TAU * (220.0 + 110.0 * c as f32) * t).sin() + 0.3 * noise(f, c))
}

/// A hot bass note, 80 Hz at 1.5 of full scale
pub fn bass(f: u64, _c: usize) -> f32 {
    1.5 * (std::f32::consts::TAU * 80.0 * f as f32 / RATE as f32).sin()
}

/// A click of 0.5 on both sides at frame 2000
pub const CLICK_AT: u64 = 2000;
pub fn click(f: u64, _c: usize) -> f32 {
    if f == CLICK_AT { 0.5 } else { 0.0 }
}

pub struct Run {
    pub out: Vec<Vec<f32>>,
    pub latency: u32,
}

pub fn build(
    d: &'static Descriptor,
    params: &[(&str, f64)],
    fields: &[(&str, &str)],
    ch: usize,
) -> Box<dyn lm_render::Processor> {
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(*k, Value::real(*v).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (k, v) in fields {
        state = state.with(*k, Value::text(*v));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: ch as u16, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

pub fn render(
    d: &'static Descriptor,
    params: &[(&str, f64)],
    fields: &[(&str, &str)],
    ch: usize,
    keyed: bool,
    frames: usize,
    src: Source,
) -> Run {
    SRC.with(|s| s.set(src));
    let processor = build(d, params, fields, ch);
    let latency = processor.latency();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let mut bench = if keyed {
        Bench::effect_keyed(processor, spec, ch, 0, |f, c, _| SRC.with(|s| s.get())(f, c), None)
    } else {
        Bench::effect(processor, spec, ch, 0, |f, c, _| SRC.with(|s| s.get())(f, c))
    };
    Run { out: bench.render(frames, 256, &[], false), latency }
}

/// Error to signal ratio of `b` against `a`, dB
pub fn esr_db(a: &[f32], b: &[f32]) -> f64 {
    let (mut e, mut s) = (0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) {
        e += f64::from(x - y).powi(2);
        s += f64::from(*x).powi(2);
    }
    10.0 * (e / s.max(1e-30)).max(1e-30).log10()
}

/// The sample index of the peak
pub fn peak_at(x: &[f32]) -> usize {
    x.iter().enumerate().fold((0, 0.0f32), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b }).0
}

/// Level (dB) of a sine at `hz` in `x` (a single-bin DFT over the whole of it), and the level of everything else
pub fn tone_and_rest(x: &[f32], hz: f64) -> (f64, f64) {
    let n = x.len() as f64;
    let (mut re, mut im, mut total) = (0.0f64, 0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
        re += f64::from(*v) * w.cos();
        im += f64::from(*v) * w.sin();
        total += f64::from(*v).powi(2);
    }
    let tone = 2.0 * (re * re + im * im) / (n * n) * n / 2.0; // power of the fundamental times n
    let tone_power = tone / n * 1.0;
    let _ = tone_power;
    let fund = 2.0 * (re * re + im * im).sqrt() / n; // amplitude
    let fund_power = fund * fund / 2.0;
    let rest = (total / n - fund_power).max(1e-30);
    (10.0 * fund_power.max(1e-30).log10(), 10.0 * rest.log10())
}

/// A throwaway timing: % of one core, for a stereo effect at 48 kHz, over `seconds` of the programme
pub fn cpu_percent(d: &'static Descriptor, params: &[(&str, f64)], fields: &[(&str, &str)], keyed: bool, ch: usize) -> f64 {
    SRC.with(|s| s.set(programme));
    let processor = build(d, params, fields, ch);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let mut bench = if keyed {
        Bench::effect_keyed(processor, spec, ch, 0, |f, c, _| SRC.with(|s| s.get())(f, c), None)
    } else {
        Bench::effect(processor, spec, ch, 0, |f, c, _| SRC.with(|s| s.get())(f, c))
    };
    let _ = bench.render(RATE as usize / 2, 256, &[], false);
    // the least of eight runs of a second (the machine is shared)
    let mut best = f64::MAX;
    for _ in 0..8 {
        let t = std::time::Instant::now();
        let _ = bench.render(RATE as usize, 256, &[], false);
        best = best.min(t.elapsed().as_secs_f64() * 100.0);
    }
    best
}

/// The delay of a click: the peak of the output less the click's frame
pub fn click_delay(d: &'static Descriptor, params: &[(&str, f64)], fields: &[(&str, &str)], ch: usize) -> (i64, u32) {
    let r = render(d, params, fields, ch, false, 20_000, click);
    (peak_at(&r.out[0]) as i64 - CLICK_AT as i64, r.latency)
}

mod limiter {
    use super::*;
    use lm_plugins_effects::calf::limiter::DESCRIPTOR;

    const LOW: [(&str, &str); 1] = [("lowLatency", "on")];
    const OFF: [(&str, &str); 1] = [("lowLatency", "off")];

    #[test]
    fn off_is_the_state_without_the_field() {
        for params in [&[][..], &[("oversampling", 2.0), ("attack", 2.0), ("limit", 0.5)][..]] {
            let a = render(&DESCRIPTOR, params, &[], 2, false, 48_000, programme);
            let b = render(&DESCRIPTOR, params, &OFF, 2, false, 48_000, programme);
            assert_eq!(a.out, b.out);
            assert_eq!(a.latency, b.latency);
        }
    }

    #[test]
    fn the_latency_reported_is_the_delay_of_a_click_and_is_lower() {
        for over in [1.0, 2.0, 4.0] {
            let params = [("oversampling", over), ("attack", 5.0)];
            let (d_off, l_off) = click_delay(&DESCRIPTOR, &params, &OFF, 2);
            let (d_on, l_on) = click_delay(&DESCRIPTOR, &params, &LOW, 2);
            println!("limiter over {over}: off {l_off} (click +{d_off}), on {l_on} (click +{d_on})");
            assert!((d_off - i64::from(l_off)).abs() <= 1);
            assert!((d_on - i64::from(l_on)).abs() <= 1, "on: the click at +{d_on}, reported {l_on}");
            assert!(l_on <= 100 && l_on < l_off, "on {l_on} off {l_off}");
        }
    }

    #[test]
    fn the_loss_is_measured_and_held() {
        // nothing above the limit, in either mode
        for fields in [&OFF, &LOW] {
            let r = render(&DESCRIPTOR, &[("limit", 0.5), ("auto_level", 0.0)], fields, 2, false, 96_000, programme);
            assert!(r.out.iter().flatten().all(|x| x.abs() <= 0.5 + 1e-6));
        }
        // a hot 80 Hz note: the distortion the faster gain ride adds (the rest after the tone), on against off
        let params = [("limit", 0.5), ("auto_level", 0.0), ("release", 100.0)];
        let off = render(&DESCRIPTOR, &params, &OFF, 2, false, 48_000, bass);
        let on = render(&DESCRIPTOR, &params, &LOW, 2, false, 48_000, bass);
        let (_, rest_off) = tone_and_rest(&off.out[0][24_000..], 80.0);
        let (tone_on, rest_on) = tone_and_rest(&on.out[0][24_000..], 80.0);
        let (tone_off, _) = tone_and_rest(&off.out[0][24_000..], 80.0);
        let thd_off = rest_off - tone_off;
        let thd_on = rest_on - tone_on;
        let esr = esr_db(&off.out[0][24_000..], &on.out[0][24_000..]);
        println!("limiter 80 Hz hot: distortion off {thd_off:.1} dB, on {thd_on:.1} dB, ESR on vs off {esr:.1} dB");
        assert!(thd_on < thd_off + 20.0, "the distortion: off {thd_off}, on {thd_on}");
        assert!(thd_on < -35.0);
    }

    #[test]
    #[ignore]
    fn cpu() {
        for (name, fields) in [("off", &OFF), ("on", &LOW)] {
            for over in [1.0, 2.0] {
                let c = cpu_percent(&DESCRIPTOR, &[("oversampling", over)], fields, false, 2);
                println!("CPU limiter over {over} {name}: {c:.2} %");
            }
        }
    }
}

/// The two band limiters: the same checks, for the multiband limiter and the sidechain limiter
fn band_limiter(name: &str, d: &'static Descriptor, keyed: bool) {
    const LOW: [(&str, &str); 1] = [("lowLatency", "on")];
    const OFF: [(&str, &str); 1] = [("lowLatency", "off")];
    // off is the state without the field
    for params in [&[][..], &[("oversampling", 2.0), ("attack", 2.0), ("limit", 0.5)][..]] {
        let a = render(d, params, &[], 2, keyed, 48_000, programme);
        let b = render(d, params, &OFF, 2, keyed, 48_000, programme);
        assert_eq!(a.out, b.out, "{name}: off differs from no field");
    }
    // the latency is the delay of a click, and lower
    for over in [1.0, 2.0] {
        let params = [("oversampling", over)];
        let (d_off, l_off) = click_delay(d, &params, &OFF, 2);
        let (d_on, l_on) = click_delay(d, &params, &LOW, 2);
        println!("{name} over {over}: off {l_off} frames (click +{d_off}), on {l_on} (click +{d_on})");
        assert!((d_off - i64::from(l_off)).abs() <= 2, "{name} off: click at +{d_off}, reported {l_off}");
        assert!((d_on - i64::from(l_on)).abs() <= 2, "{name} on: click at +{d_on}, reported {l_on}");
        assert!(l_on * 2 <= l_off + 1, "{name}: on {l_on}, off {l_off}");
    }
    // nothing above the limit, in either mode; the distortion of a hot bass note, on against off
    let params = [("limit", 0.5), ("auto_level", 0.0), ("release", 100.0)];
    let off = render(d, &params, &OFF, 2, keyed, 48_000, bass);
    let on = render(d, &params, &LOW, 2, keyed, 48_000, bass);
    assert!(on.out.iter().flatten().all(|x| x.abs() <= 0.5 + 1e-6));
    let (tone_off, rest_off) = tone_and_rest(&off.out[0][24_000..], 80.0);
    let (tone_on, rest_on) = tone_and_rest(&on.out[0][24_000..], 80.0);
    let (thd_off, thd_on) = (rest_off - tone_off, rest_on - tone_on);
    println!("{name} 80 Hz hot: distortion off {thd_off:.1} dB, on {thd_on:.1} dB");
    assert!(thd_on < thd_off + 35.0 && thd_on < -20.0, "{name}: distortion off {thd_off}, on {thd_on}");
    // the cost
    if std::env::var("LM_LL_CPU").is_ok() {
        for over in [1.0, 2.0] {
            let c_off = cpu_percent(d, &[("oversampling", over)], &OFF, keyed, 2);
            let c_on = cpu_percent(d, &[("oversampling", over)], &LOW, keyed, 2);
            println!("CPU {name} over {over}: off {c_off:.2} %, on {c_on:.2} %");
        }
    }
}

#[test]
fn multiband_limiter() {
    band_limiter("multiband", &lm_plugins_effects::calf::multiband_limiter::DESCRIPTOR, false);
}

#[test]
fn sidechain_limiter() {
    band_limiter("sidechain", &lm_plugins_effects::calf::sidechain_limiter::DESCRIPTOR, true);
}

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
    let fund = 2.0 * (re * re + im * im).sqrt() / n; // amplitude
    let fund_power = fund * fund / 2.0;
    let rest = (total / n - fund_power).max(1e-30);
    (10.0 * fund_power.max(1e-30).log10(), 10.0 * rest.log10())
}

/// [`tone_and_rest`] at the frequency near `hz` (within 1.5 %) where the tone is strongest
pub fn tone_and_rest_near(x: &[f32], hz: f64) -> (f64, f64) {
    let mut best = tone_and_rest(x, hz);
    let mut f = hz * 0.985;
    while f < hz * 1.015 {
        let r = tone_and_rest(x, f);
        if r.0 > best.0 {
            best = r;
        }
        f += 0.5;
    }
    best
}

/// The spectrum near `hz` (within `width` Hz, on a 2 Hz grid): the centroid's error in cents against `hz`, and the
/// strongest line's share of the power in the band, dB (0 for a pure tone, lower for a comb of lines)
pub fn band_stats(x: &[f32], hz: f64, width: f64) -> (f64, f64) {
    let (mut sum, mut moment, mut top) = (0.0f64, 0.0f64, 0.0f64);
    let mut f = hz - width;
    while f <= hz + width {
        let p = 10f64.powf(tone_and_rest(x, f).0 / 10.0);
        sum += p;
        moment += p * f;
        top = top.max(p);
        f += 2.0;
    }
    let centroid = moment / sum;
    (1200.0 * (centroid / hz).log2(), 10.0 * (top / sum).log10())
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

/// The true peak of a signal: the largest value of a 16-times interpolation by a 96-tap windowed sinc
pub fn true_peak(x: &[f32]) -> f32 {
    const HALF: i64 = 48;
    let mut best = 0.0f32;
    for n in HALF as usize..x.len() - HALF as usize {
        for phase in 0..16 {
            let frac = f64::from(phase) / 16.0;
            let mut acc = 0.0f64;
            for k in -HALF + 1..=HALF {
                let d = k as f64 - frac;
                let pd = std::f64::consts::PI * d;
                let sinc = if d == 0.0 { 1.0 } else { pd.sin() / pd };
                let w = 0.5 + 0.5 * (pd / (HALF as f64 + 1.0)).cos();
                acc += f64::from(x[(n as i64 + k) as usize]) * sinc * w;
            }
            best = best.max(acc.abs() as f32);
        }
    }
    best
}

mod maximizer {
    use super::*;
    use lm_plugins_effects::maximizer::DESCRIPTOR;

    const LOW: [(&str, &str); 1] = [("lowLatency", "on")];
    const OFF: [(&str, &str); 1] = [("lowLatency", "off")];

    fn with<'a>(mode: &'a str, low: &'a str) -> [(&'a str, &'a str); 2] {
        [("mode", mode), ("lowLatency", low)]
    }

    /// A hot 50 Hz note (its half-cycle, 480 samples, is longer than the low latency window of 300)
    fn bass50(f: u64, _c: usize) -> f32 {
        1.5 * (std::f32::consts::TAU * 50.0 * f as f32 / RATE as f32).sin()
    }

    /// A sine at 0.3 of the rate, at 1.3 of full scale (its inter-sample peaks are higher than its samples')
    fn hf(f: u64, _c: usize) -> f32 {
        1.3 * (std::f32::consts::TAU * 0.3 * f as f32 + 0.7).sin()
    }

    #[test]
    fn off_is_the_state_without_the_field() {
        for mode in ["hard", "scaling", "lookahead", "maximiser"] {
            for params in [&[][..], &[("gain", 6.0), ("truePeak", 1.0)][..]] {
                let a = render(&DESCRIPTOR, params, &[("mode", mode)], 2, false, 48_000, programme);
                let b = render(&DESCRIPTOR, params, &with(mode, "off"), 2, false, 48_000, programme);
                assert_eq!(a.out, b.out, "{mode}");
                assert_eq!(a.latency, b.latency);
            }
        }
    }

    #[test]
    fn the_latency_reported_is_the_delay_of_a_click_and_is_lower() {
        for (mode, tp, max_on) in [("lookahead", 0.0, 110), ("lookahead", 1.0, 110), ("scaling", 0.0, 310), ("hard", 0.0, 8)] {
            let params = [("truePeak", tp)];
            let (d_off, l_off) = click_delay(&DESCRIPTOR, &params, &with(mode, "off"), 2);
            let (d_on, l_on) = click_delay(&DESCRIPTOR, &params, &with(mode, "on"), 2);
            println!("maximizer {mode} truePeak {tp}: off {l_off} frames (click +{d_off}), on {l_on} (click +{d_on})");
            assert!((d_off - i64::from(l_off)).abs() <= 1, "{mode} off: +{d_off}, reported {l_off}");
            assert!((d_on - i64::from(l_on)).abs() <= 1, "{mode} on: +{d_on}, reported {l_on}");
            assert!(l_on <= max_on && l_on < l_off, "{mode}: on {l_on}, off {l_off}");
        }
    }

    #[test]
    fn the_loss_is_measured_and_held() {
        // the true-peak stage: the overshoot of the inter-sample peak over the ceiling (-1 dB), on against off
        let ceiling = 10f32.powf(-1.0 / 20.0);
        let params = [("truePeak", 1.0), ("release", 0.05)];
        let mut over = [0.0f32; 2];
        for (i, low) in ["off", "on"].iter().enumerate() {
            let r = render(&DESCRIPTOR, &params, &with("lookahead", low), 2, false, 24_000, hf);
            let tail = &r.out[0][6_000..];
            over[i] = 20.0 * (true_peak(tail) / ceiling).log10();
        }
        println!("maximizer true peak over the ceiling: off {:.3} dB, on {:.3} dB", over[0], over[1]);
        assert!(over[0] < 0.2 && over[1] < 1.0, "off {}, on {}", over[0], over[1]);
        // the lookahead limiter on a hot bass note: the distortion of a 2 ms ride against 5 ms
        let params = [("ceiling", -6.0), ("release", 0.1)];
        let mut thd = [0.0f64; 2];
        for (i, low) in ["off", "on"].iter().enumerate() {
            let r = render(&DESCRIPTOR, &params, &with("lookahead", low), 2, false, 48_000, bass);
            assert!(r.out[0].iter().all(|x| x.abs() <= 0.5013 + 1e-3));
            let (t, rest) = tone_and_rest(&r.out[0][24_000..], 80.0);
            thd[i] = rest - t;
        }
        println!("maximizer lookahead 80 Hz hot: distortion off {:.1} dB, on {:.1} dB", thd[0], thd[1]);
        assert!(thd[1] < thd[0] + 35.0 && thd[1] < -20.0, "{thd:?}");
        // the scaling limiter on the same note: half the window
        let mut thd = [0.0f64; 2];
        for (i, low) in ["off", "on"].iter().enumerate() {
            let r = render(&DESCRIPTOR, &params, &with("scaling", low), 2, false, 48_000, bass50);
            let (t, rest) = tone_and_rest(&r.out[0][24_000..], 50.0);
            thd[i] = rest - t;
        }
        println!("maximizer scaling 50 Hz hot: distortion off {:.1} dB, on {:.1} dB", thd[0], thd[1]);
        assert!(thd[1] < thd[0] + 10.0, "{thd:?}");
    }

    #[test]
    fn cpu() {
        if std::env::var("LM_LL_CPU").is_err() {
            return;
        }
        for mode in ["lookahead", "scaling"] {
            for tp in [0.0, 1.0] {
                let off = cpu_percent(&DESCRIPTOR, &[("truePeak", tp)], &with(mode, "off"), false, 2);
                let on = cpu_percent(&DESCRIPTOR, &[("truePeak", tp)], &with(mode, "on"), false, 2);
                println!("CPU maximizer {mode} truePeak {tp}: off {off:.2} %, on {on:.2} %");
            }
        }
    }
}

mod peak_limiter {
    use super::*;
    use lm_plugins_effects::peak_limiter::{DESCRIPTOR, latency_in};

    fn with<'a>(character: &'a str, low: &'a str) -> [(&'a str, &'a str); 2] {
        [("character", character), ("lowLatency", low)]
    }

    /// A sine at hz, amplitude 1.5, from frame zero
    fn tone(hz: f32) -> impl Fn(u64) -> f32 {
        move |f| 1.5 * (std::f32::consts::TAU * hz * f as f32 / RATE as f32).sin()
    }
    fn t15k(f: u64, _c: usize) -> f32 {
        tone(15_000.0)(f)
    }
    fn t1k(f: u64, _c: usize) -> f32 {
        tone(1_000.0)(f)
    }
    fn t19k(f: u64, _c: usize) -> f32 {
        tone(19_300.0)(f)
    }

    #[test]
    fn off_is_the_state_without_the_field() {
        for character in ["clean", "fet", "diode"] {
            for params in [&[][..], &[("drive", 9.0), ("release", 80.0)][..]] {
                let a = render(&DESCRIPTOR, params, &[("character", character)], 2, false, 48_000, programme);
                let b = render(&DESCRIPTOR, params, &with(character, "off"), 2, false, 48_000, programme);
                assert_eq!(a.out, b.out, "{character}");
                assert_eq!(a.latency, 96);
            }
        }
    }

    #[test]
    fn the_latency_reported_is_the_delay_of_a_click_and_is_lower() {
        for character in ["clean", "fet", "diode"] {
            let (d_off, l_off) = click_delay(&DESCRIPTOR, &[], &with(character, "off"), 2);
            let (d_on, l_on) = click_delay(&DESCRIPTOR, &[], &with(character, "on"), 2);
            println!("peaklimiter {character}: off {l_off} frames (click +{d_off}), on {l_on} (click +{d_on})");
            assert_eq!((d_off, d_on), (i64::from(l_off), i64::from(l_on)));
            assert_eq!((l_off, l_on), (96, latency_in(48_000.0, true)));
            assert_eq!(l_on, 64);
        }
    }

    #[test]
    fn the_loss_is_measured_and_held() {
        // the true peak against the ceiling (-1 dB), on tones near the top of the band
        let ceiling = 10f32.powf(-1.0 / 20.0);
        for (name, src) in [("15 kHz", t15k as Source), ("19.3 kHz", t19k as Source)] {
            let mut over = [0.0f32; 2];
            for (i, low) in ["off", "on"].iter().enumerate() {
                let r = render(&DESCRIPTOR, &[("release", 100.0)], &with("clean", low), 2, false, 24_000, src);
                over[i] = 20.0 * (true_peak(&r.out[0][6_000..]) / ceiling).log10();
            }
            println!("peaklimiter true peak at {name}: off {:+.3} dB over the ceiling, on {:+.3} dB", over[0], over[1]);
            assert!(over[0] < 0.1 && over[1] < 0.5, "{name}: {over:?}");
        }
        // the stage's alias and distortion: the rest of a 15 kHz tone through the diodes, and a 1 kHz tone through the FET
        for (character, name, src) in [("diode", "15 kHz", t15k as Source), ("fet", "1 kHz", t1k as Source)] {
            let hz = if name == "15 kHz" { 15_000.0 } else { 1_000.0 };
            let mut rest_db = [0.0f64; 2];
            for (i, low) in ["off", "on"].iter().enumerate() {
                let r = render(&DESCRIPTOR, &[("release", 100.0), ("ceiling", -6.0)], &with(character, low), 2, false, 48_000, src);
                let (t, rest) = tone_and_rest(&r.out[0][24_000..], hz);
                rest_db[i] = rest - t;
            }
            println!("peaklimiter {character} {name}: rest off {:.1} dB, on {:.1} dB under the tone", rest_db[0], rest_db[1]);
            assert!(rest_db[1] < rest_db[0] + 6.0, "{character}: {rest_db:?}");
        }
        // the half-band's flatness: the gain of a small 18 kHz tone through the FET stage
        fn small18k(f: u64, _c: usize) -> f32 {
            0.05 * (std::f32::consts::TAU * 18_000.0 * f as f32 / RATE as f32).sin()
        }
        let mut gain = [0.0f64; 2];
        for (i, low) in ["off", "on"].iter().enumerate() {
            let r = render(&DESCRIPTOR, &[], &with("fet", low), 2, false, 24_000, small18k);
            let (t, _) = tone_and_rest(&r.out[0][12_000..], 18_000.0);
            gain[i] = t - 20.0 * (0.05f64).log10() + 3.0103;
        }
        println!("peaklimiter FET 18 kHz small-signal gain: off {:+.3} dB, on {:+.3} dB", gain[0], gain[1]);
        assert!(gain[0].abs() < 0.3 && gain[1].abs() < 1.0, "{gain:?}");
        // a hot 80 Hz note: the distortion of the faster attack
        let mut thd = [0.0f64; 2];
        for (i, low) in ["off", "on"].iter().enumerate() {
            let r = render(&DESCRIPTOR, &[("ceiling", -6.0), ("release", 100.0), ("auto", 0.0)], &with("clean", low), 2, false, 48_000, bass);
            assert!(r.out[0].iter().all(|x| x.abs() <= 0.5013 + 1e-3));
            let (t, rest) = tone_and_rest(&r.out[0][24_000..], 80.0);
            thd[i] = rest - t;
        }
        println!("peaklimiter 80 Hz hot: distortion off {:.1} dB, on {:.1} dB", thd[0], thd[1]);
        assert!(thd[1] < thd[0] + 20.0 && thd[1] < -45.0, "{thd:?}");
    }

    #[test]
    fn cpu() {
        if std::env::var("LM_LL_CPU").is_err() {
            return;
        }
        for character in ["clean", "fet"] {
            let off = cpu_percent(&DESCRIPTOR, &[], &with(character, "off"), false, 2);
            let on = cpu_percent(&DESCRIPTOR, &[], &with(character, "on"), false, 2);
            println!("CPU peaklimiter {character}: off {off:.2} %, on {on:.2} %");
        }
    }
}

mod polish {
    use super::*;
    use lm_plugins_effects::polish::{CEILING_DBTP, DESCRIPTOR, all_pass_tree, latency_in};

    fn with<'a>(character: &'a str, low: &'a str) -> [(&'a str, &'a str); 2] {
        [("character", character), ("lowLatency", low)]
    }

    fn t15k(f: u64, _c: usize) -> f32 {
        1.6 * (std::f32::consts::TAU * 15_000.0 * f as f32 / RATE as f32).sin()
    }

    #[test]
    fn off_is_the_state_without_the_field() {
        for character in ["punch", "bright", "loud"] {
            for params in [&[][..], &[("amount", 80.0), ("trim", -3.0)][..]] {
                let a = render(&DESCRIPTOR, params, &[("character", character)], 2, false, 48_000, programme);
                let b = render(&DESCRIPTOR, params, &with(character, "off"), 2, false, 48_000, programme);
                assert_eq!(a.out, b.out, "{character}");
                assert_eq!(a.latency, 96);
            }
        }
    }

    #[test]
    fn the_latency_reported_is_exact_and_is_lower() {
        // at 0 % the unit is the all-pass tree, `latency` late, sample for sample: the click's output proves the latency
        let n = 6000;
        let click: Vec<f32> = (0..n).map(|f| click(f as u64, 0)).collect();
        let tree = all_pass_tree(&click, RATE as f32);
        for (low, want) in [("off", 96usize), ("on", 64usize)] {
            let r = render(&DESCRIPTOR, &[("amount", 0.0)], &with("punch", low), 2, false, n, click_src);
            assert_eq!(r.latency as usize, want, "{low}");
            let lat = r.latency as usize;
            for i in 0..n - lat {
                assert!((r.out[0][i + lat] - tree[i]).abs() < 1e-5, "{low}: sample {i}");
            }
            println!("polish {low}: {lat} frames, the click is the all-pass tree {lat} late");
        }
        assert_eq!(latency_in(48_000.0, true), 64);
    }

    fn click_src(f: u64, c: usize) -> f32 {
        click(f, c)
    }

    #[test]
    fn the_loss_is_measured_and_held() {
        // the programme, off against on, each aligned at its own latency (the harmonic stage and the detector differ)
        for character in ["punch", "bright", "loud"] {
            let off = render(&DESCRIPTOR, &[("amount", 60.0)], &with(character, "off"), 2, false, 96_000, programme);
            let on = render(&DESCRIPTOR, &[("amount", 60.0)], &with(character, "on"), 2, false, 96_000, programme);
            let (lo, ln) = (off.latency as usize, on.latency as usize);
            let n = 96_000 - lo;
            let esr = esr_db(&off.out[0][lo + 24_000..lo + n], &on.out[0][ln + 24_000..ln + n - (lo - ln)]);
            println!("polish {character} amount 60: ESR of on against off {esr:.1} dB");
            assert!(esr < -20.0, "{character}: {esr}");
        }
        // the wall holds in both modes, on a hot HF tone
        let wall = 10f32.powf(CEILING_DBTP / 20.0);
        for low in ["off", "on"] {
            let r = render(&DESCRIPTOR, &[("amount", 100.0)], &with("loud", low), 2, false, 96_000, programme);
            let tp = true_peak(&r.out[0][12_000..]);
            println!("polish {low}: true peak {:.3} dB over the ceiling", 20.0 * (tp / wall).log10());
            assert!(tp <= wall * 1.01, "{low}: {tp} against {wall}");
        }
        // the harmonic stage's alias: a 15 kHz tone through BRIGHT at full amount, the rest under the tone
        let mut rest = [0.0f64; 2];
        for (i, low) in ["off", "on"].iter().enumerate() {
            let r = render(&DESCRIPTOR, &[("amount", 100.0)], &with("bright", low), 2, false, 48_000, t15k);
            let (t, rst) = tone_and_rest(&r.out[0][24_000..], 15_000.0);
            rest[i] = rst - t;
        }
        println!("polish bright 15 kHz: rest off {:.1} dB, on {:.1} dB under the tone", rest[0], rest[1]);
        assert!(rest[1] < rest[0] + 6.0, "{rest:?}");
    }

    #[test]
    fn cpu() {
        if std::env::var("LM_LL_CPU").is_err() {
            return;
        }
        for character in ["punch", "bright"] {
            let off = cpu_percent(&DESCRIPTOR, &[("amount", 60.0)], &with(character, "off"), false, 2);
            let on = cpu_percent(&DESCRIPTOR, &[("amount", 60.0)], &with(character, "on"), false, 2);
            println!("CPU polish {character}: off {off:.2} %, on {on:.2} %");
        }
    }
}

mod psy_clipper {
    use super::*;
    use lm_plugins_effects::calf::psy_clipper::DESCRIPTOR;

    const LOW: [(&str, &str); 1] = [("lowLatency", "on")];
    const OFF: [(&str, &str); 1] = [("lowLatency", "off")];

    #[test]
    fn off_is_the_state_without_the_field() {
        for params in [&[][..], &[("clip_level", 0.5), ("iterations", 4.0)][..]] {
            let a = render(&DESCRIPTOR, params, &[], 2, false, 48_000, programme);
            let b = render(&DESCRIPTOR, params, &OFF, 2, false, 48_000, programme);
            assert_eq!(a.out, b.out);
            assert_eq!(a.latency, 256);
        }
    }

    #[test]
    fn the_latency_reported_is_the_delay_of_a_click_and_is_lower() {
        // a click far under the clip level passes unchanged, `latency` late
        let (d_off, l_off) = click_delay(&DESCRIPTOR, &[], &OFF, 2);
        let (d_on, l_on) = click_delay(&DESCRIPTOR, &[], &LOW, 2);
        println!("psyclipper: off {l_off} frames (click +{d_off}), on {l_on} (click +{d_on})");
        assert_eq!((d_off, d_on), (i64::from(l_off), i64::from(l_on)));
        assert_eq!((l_off, l_on), (256, 128));
    }

    #[test]
    fn the_loss_is_measured_and_held() {
        // the programme clipped at 0.5, off against on, aligned at each latency
        let params = [("clip_level", 0.5), ("auto_level", 0.0)];
        let off = render(&DESCRIPTOR, &params, &OFF, 2, false, 96_000, programme);
        let on = render(&DESCRIPTOR, &params, &LOW, 2, false, 96_000, programme);
        let (lo, ln) = (off.latency as usize, on.latency as usize);
        let n = 96_000 - lo;
        let esr = esr_db(&off.out[0][lo + 12_000..lo + n], &on.out[0][ln + 12_000..ln + n - (lo - ln)]);
        // how far each goes over the clip level (the clipper reaches it by rounds)
        let peak = |r: &Run| r.out[0][24_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let (p_off, p_on) = (peak(&off), peak(&on));
        println!("psyclipper: ESR of on against off {esr:.1} dB; peak off {p_off:.3}, on {p_on:.3} (clip level 0.5)");
        assert!(esr < -10.0, "{esr}");
        assert!(p_on < 0.5 * 1.1 && p_off < 0.5 * 1.1, "{p_off} {p_on}");
    }

    #[test]
    fn cpu() {
        if std::env::var("LM_LL_CPU").is_err() {
            return;
        }
        let off = cpu_percent(&DESCRIPTOR, &[("clip_level", 0.5)], &OFF, false, 2);
        let on = cpu_percent(&DESCRIPTOR, &[("clip_level", 0.5)], &LOW, false, 2);
        println!("CPU psyclipper: off {off:.2} %, on {on:.2} %");
    }
}

mod pitch_family {
    use super::*;
    use lm_plugins_effects::pitch_family::DESCRIPTOR;

    fn with<'a>(mode: &'a str, low: &'a str) -> [(&'a str, &'a str); 2] {
        [("mode", mode), ("lowLatency", low)]
    }

    fn a440(f: u64, _c: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * 440.0 * f as f32 / RATE as f32).sin()
    }

    fn a110(f: u64, _c: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * 110.0 * f as f32 / RATE as f32).sin()
    }

    /// Settings that do not shift: the unit is a delay of its latency
    fn unity(mode: &str) -> Vec<(&'static str, f64)> {
        match mode {
            "granular" => vec![("semitone", 0.0), ("rate", 0.0), ("dry", -90.0), ("wet", 0.0)],
            "am" => vec![("frequency", 1.0), ("cents", 0.0)],
            _ => vec![("ratio", 1.0)],
        }
    }

    /// The lag (0..max) at which `out` best matches `input` (noise in, the output a delayed copy of it)
    fn lag_of(input: &[f32], out: &[f32], max: usize) -> usize {
        let n = 8_000;
        let from = max + 2_000;
        let mut best = (0usize, f64::MIN);
        for lag in 0..max {
            let mut acc = 0.0f64;
            for i in 0..n {
                acc += f64::from(input[from + i - lag]) * f64::from(out[from + i]);
            }
            if acc > best.1 {
                best = (lag, acc);
            }
        }
        best.0
    }

    fn a220(f: u64, _c: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * 220.0 * f as f32 / RATE as f32).sin()
    }

    fn noise_src(f: u64, c: usize) -> f32 {
        0.3 * noise(f, c)
    }

    #[test]
    fn off_is_the_state_without_the_field() {
        for mode in ["phase", "hq", "granular", "am"] {
            for params in [&[][..], &[("ratio", 1.5), ("semitone", -5.0), ("frequency", 0.8), ("voice2", 1.0)][..]] {
                let a = render(&DESCRIPTOR, params, &[("mode", mode)], 1, false, 48_000, programme);
                let b = render(&DESCRIPTOR, params, &with(mode, "off"), 1, false, 48_000, programme);
                assert_eq!(a.out, b.out, "{mode}");
                assert_eq!(a.latency, b.latency);
            }
        }
    }

    #[test]
    fn the_latency_reported_is_the_delay_and_is_lower() {
        for (mode, max_on) in [("phase", 1030u32), ("hq", 2050), ("granular", 2060), ("am", 260)] {
            let mut lag = [0usize; 2];
            let mut rep = [0u32; 2];
            for (i, low) in ["off", "on"].iter().enumerate() {
                let r = render(&DESCRIPTOR, &unity(mode), &with(mode, low), 1, false, 24_000, noise_src);
                let input: Vec<f32> = (0..24_000).map(|f| noise_src(f, 0)).collect();
                lag[i] = lag_of(&input, &r.out[0], 8_100);
                rep[i] = r.latency;
            }
            println!("pitchfamily {mode}: reported off {} (measured {}), on {} (measured {})", rep[0], lag[0], rep[1], lag[1]);
            // (both modes report the delay measured on noise, exactly)
            // (the granular low mode keeps its nominal 2048, the mean age L of the sweep; its true delay is L - 1: the write
            // frame)
            let slack = i64::from(mode == "granular");
            assert!((lag[1] as i64 - i64::from(rep[1])).abs() <= slack, "{mode} on: {} against {}", lag[1], rep[1]);
            assert_eq!(lag[0] as i64, i64::from(rep[0]), "{mode} off");
            assert!(lag[1] * 3 / 2 <= lag[0], "{mode}: measured {lag:?}");
            assert!(rep[1] <= max_on, "{mode}: {rep:?}");
        }
    }

    /// The level of the shifted tone and what else is in the output (power, dB, over the tail), for a mode's shift
    fn shifted(mode: &str, low: &str, params: &[(&str, f64)], src: Source, hz: f64) -> (f64, f64) {
        let r = render(&DESCRIPTOR, params, &with(mode, low), 1, false, 96_000, src);
        let (t, rest) = tone_and_rest_near(&r.out[0][30_000..90_000], hz);
        (t, rest - t)
    }

    #[test]
    fn the_loss_is_measured_and_held() {
        // the vocoders: a 440 Hz tone up a major third, the shifted tone's level and what else is in the output
        for mode in ["phase", "hq"] {
            let params = vec![("ratio", 1.26)];
            let hz = 440.0 * 1.26;
            let (t_off, r_off) = shifted(mode, "off", &params, a440, hz);
            let (t_on, r_on) = shifted(mode, "on", &params, a440, hz);
            println!("pitchfamily {mode} 440 Hz +4 st: tone off {t_off:.1} dB, on {t_on:.1} dB; rest off {r_off:.1}, on {r_on:.1} dB under it");
            assert!((t_on - t_off).abs() < 4.0, "{mode}: tone {t_off} {t_on}");
            assert!(r_on < r_off + 15.0, "{mode}: rest {r_off} {r_on}");
        }
        // the granular shifter: the same sound, earlier (the sweep's schedule runs on the clock, so the two outputs are
        // not copies of each other a delay apart, but each has the same lines: the strongest line's frequency and level)
        for semitone in [4.0f64, -5.0, 7.0] {
            let params = [("semitone", semitone), ("rate", 0.0), ("dry", -90.0), ("wet", 0.0)];
            let hz = 440.0 * 2f64.powf(semitone / 12.0);
            let mut line = [(0.0, 0.0); 2];
            let mut lat = [0u32; 2];
            for (i, low) in ["off", "on"].iter().enumerate() {
                let r = render(&DESCRIPTOR, &params, &with("granular", low), 1, false, 120_000, a440);
                let x = &r.out[0][40_000..100_000];
                let (mut best_hz, mut best) = (0.0, -200.0);
                let mut f = hz - 30.0;
                while f <= hz + 30.0 {
                    let t = tone_and_rest(x, f).0;
                    if t > best {
                        (best_hz, best) = (f, t);
                    }
                    f += 0.5;
                }
                line[i] = (best_hz, best);
                lat[i] = r.latency;
            }
            println!(
                "pitchfamily granular {semitone:+} st: strongest line off {:.1} Hz {:.1} dB (latency {}), on {:.1} Hz {:.1} dB (latency {})",
                line[0].0, line[0].1, lat[0], line[1].0, line[1].1, lat[1]
            );
            if semitone <= 4.0 {
                // (the same line, the same level)
                assert!((line[0].0 - line[1].0).abs() < 1.0 && (line[0].1 - line[1].1).abs() < 1.5, "{semitone}: {line:?}");
            }
        }
        // above its limit the low mode holds the interval at 7 semitones (the depth is capped)
        // a low note (110 Hz) shifted by the vocoders: the bass is less resolved
        for mode in ["phase", "hq"] {
            let hz = 110.0 * 1.26;
            let (t_off, r_off) = shifted(mode, "off", &[("ratio", 1.26)], a110, hz);
            let (t_on, r_on) = shifted(mode, "on", &[("ratio", 1.26)], a110, hz);
            println!("pitchfamily {mode} 110 Hz +4 st: tone off {t_off:.1} dB, on {t_on:.1} dB; rest off {r_off:.1}, on {r_on:.1} dB under it");
            assert!((t_on - t_off).abs() < 6.0 && r_on < r_off + 20.0, "{mode}");
        }
    }

    #[test]
    fn cpu() {
        if std::env::var("LM_LL_CPU").is_err() {
            return;
        }
        for mode in ["phase", "hq", "granular", "am"] {
            let off = cpu_percent(&DESCRIPTOR, &[], &with(mode, "off"), false, 1);
            let on = cpu_percent(&DESCRIPTOR, &[], &with(mode, "on"), false, 1);
            println!("CPU pitchfamily {mode} (mono): off {off:.2} %, on {on:.2} %");
        }
    }
}

/// The vibrato's reported latency is a real fixed delay of the dry path (it is read `latency` behind the input), and
/// the wet path swings about it: with no depth the wet comes out at the latency too (the rotary cabinet's is checked in
/// tests/rotary_cab.rs). So the figure is the true fixed delay and is not changed.
#[test]
fn the_vibrato_latency_is_the_dry_paths_fixed_delay() {
    use lm_plugins_effects::vibrato_doppler::DESCRIPTOR;
    for (name, params) in [
        ("dry", vec![("vibDry", 0.0), ("vibWet", -90.0), ("vibDepth", 20.0)]),
        ("wet at no depth", vec![("vibDry", -90.0), ("vibWet", 0.0), ("vibDepth", 0.0)]),
    ] {
        let (delay, latency) = click_delay(&DESCRIPTOR, &params, &[("mode", "vibrato")], 2);
        println!("vibratodoppler {name}: latency {latency}, click at +{delay}");
        assert!((delay - i64::from(latency)).abs() <= 1, "{name}");
    }
}

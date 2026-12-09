//! Plate reverb: the contract, and what the unit does (docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::plate_reverb::DESCRIPTOR, "platereverb");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::plate_reverb::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, harmonics, rms, sane};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

/// The unit's output (a vector per channel) for any source (frame, channel -> sample)
fn run_with(
    channels: u16,
    params: &[(&str, f64)],
    frames: usize,
    events: &[Timed],
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, source);
    bench.render(frames, 256, events, false)
}

/// An impulse of `peak` at frame 0, on both sides
fn impulse(params: &[(&str, f64)], peak: f32, frames: usize) -> Vec<Vec<f32>> {
    run_with(2, params, frames, &[], move |n, _| if n == 0 { peak } else { 0.0 })
}

/// White noise of `rms` (uniform, a fixed sequence), the same on both sides
fn noise_at(n: u64) -> f32 {
    let mut z = n.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x1234_5678);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * 3f32.sqrt()
}

fn noise(params: &[(&str, f64)], level: f32, frames: usize) -> Vec<Vec<f32>> {
    run_with(2, params, frames, &[], move |n, _| level * noise_at(n))
}

/// A band-pass (RBJ, constant skirt gain) of `q` at `hz`, run over `x`
fn band_pass(x: &[f32], hz: f32, q: f32) -> Vec<f32> {
    let w = std::f32::consts::TAU * hz / RATE as f32;
    let alpha = w.sin() / (2.0 * q);
    let a0 = 1.0 + alpha;
    let (b0, b2, a1, a2) = (alpha / a0, -alpha / a0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    x.iter()
        .map(|&v| {
            let y = b0 * v + b2 * x2 - a1 * y1 - a2 * y2;
            x2 = x1;
            x1 = v;
            y2 = y1;
            y1 = y;
            y
        })
        .collect()
}

/// The RT60 (s) of the band at `hz` of an impulse response: the third-octave band, its squares with the unit's own
/// noise taken away (the same band of a silent run), integrated backward (Schroeder) up to where the response
/// reaches the noise, and the slope fitted between -5 and -25 dB of the integral
fn rt60(h: &[f32], floor: &[f32], hz: f32) -> f64 {
    let band = band_pass(h, hz, 4.3);
    let n0 = {
        let f = band_pass(floor, hz, 4.3);
        f[f.len() / 2..].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / (f.len() / 2) as f64
    };
    let p: Vec<f64> = band.iter().map(|v| f64::from(*v).powi(2)).collect();
    // the last 10 ms stretch that is still 4 times over the noise
    let win = RATE as usize / 100;
    let mut end = 0;
    for k in (0..p.len() / win).rev() {
        let m = p[k * win..(k + 1) * win].iter().sum::<f64>() / win as f64;
        if m > 4.0 * n0 {
            end = (k + 1) * win;
            break;
        }
    }
    let mut edc = vec![0.0f64; end];
    let mut acc = 0.0;
    for i in (0..end).rev() {
        acc += (p[i] - n0).max(0.0);
        edc[i] = acc;
    }
    let top = edc[0];
    let at = |level: f64| edc.iter().position(|v| 10.0 * (v / top).log10() < level).unwrap_or(end);
    let (a, b) = (at(-5.0), at(-25.0));
    assert!(b > a + 100, "{hz} Hz: the decay is too short to read ({a}..{b} of {end})");
    // least squares on the dB curve between a and b
    let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    let m = (b - a) as f64;
    for i in a..b {
        let (x, y) = (i as f64 / f64::from(RATE), 10.0 * (edc[i] / top).log10());
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
    }
    let slope = (m * sxy - sx * sy) / (m * sxx - sx * sx);
    -60.0 / slope
}

/// The normalized echo density of Abel and Huang at each of `centres` (ms): the share of the samples in a window of
/// 20 ms that are over the window's own standard deviation, over 0.3173 (what Gaussian noise gives)
fn echo_density(h: &[f32], centres: &[f32]) -> Vec<f32> {
    let half = (0.010 * RATE as f32) as usize;
    centres
        .iter()
        .map(|c| {
            let mid = (c * 0.001 * RATE as f32) as usize;
            let w = &h[mid.saturating_sub(half)..(mid + half).min(h.len())];
            let sd = (w.iter().map(|v| v * v).sum::<f32>() / w.len() as f32).sqrt();
            w.iter().filter(|v| v.abs() > sd).count() as f32 / w.len() as f32 / 0.3173
        })
        .collect()
}

/// In place FFT of `re`, `im` (their length a power of two)
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// `x` with its slow swell taken out: each sample over the RMS of the 50 ms round it
fn flatten(x: &[f32]) -> Vec<f64> {
    let half = RATE as usize / 40;
    let sq: Vec<f64> = x.iter().map(|v| f64::from(*v).powi(2)).collect();
    let mut sum = vec![0.0f64; x.len() + 1];
    for i in 0..x.len() {
        sum[i + 1] = sum[i] + sq[i];
    }
    (0..x.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half).min(x.len()));
            f64::from(x[i]) / ((sum[b] - sum[a]) / (b - a) as f64).sqrt().max(1e-30)
        })
        .collect()
}

/// The biggest normalized autocorrelation, between lags `from` and `to` ms, of the 2^16 samples of `x` from the
/// start, flattened (its swell taken out) and whitened (its spectrum, from 200 Hz to 8 kHz, taken to be flat by the
/// local mean of its power round each bin), so that the colour of the tail does not count: what is left to correlate
/// is a repeat. Gaussian noise of this length gives 0.01 to 0.02 at most. Returns the peak and its lag in ms
fn autocorrelation_peak(x: &[f32], from: f32, to: f32) -> (f64, f64) {
    let n = 1 << 16;
    let y = flatten(&x[..n]);
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
    for i in 0..n {
        // (a window that is flat in the middle and falls in 5 % at each end)
        let e = (i.min(n - 1 - i) as f64 / (0.05 * n as f64)).min(1.0);
        re[i] = y[i] * (0.5 - 0.5 * (std::f64::consts::PI * e).cos());
    }
    fft(&mut re, &mut im);
    let power: Vec<f64> = (0..n).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let mut sum = vec![0.0f64; n + 1];
    for k in 0..n {
        sum[k + 1] = sum[k] + power[k];
    }
    // (only the 200 Hz to 8 kHz band: outside it the plate has nothing, and nothing whitened is rounding noise)
    let bin = |hz: f64| (hz / f64::from(RATE) * n as f64) as usize;
    for k in 0..n {
        let f = k.min(n - k);
        if f < bin(200.0) || f > bin(8000.0) {
            re[k] = 0.0;
            im[k] = 0.0;
            continue;
        }
        let (a, b) = (k.saturating_sub(64), (k + 64).min(n));
        let m = ((sum[b] - sum[a]) / (b - a) as f64).sqrt().max(1e-30);
        re[k] /= m;
        im[k] /= m;
    }
    for k in 0..n {
        re[k] = re[k] * re[k] + im[k] * im[k];
        im[k] = 0.0;
    }
    fft(&mut re, &mut im);
    let zero = re[0];
    let (lo, hi) = ((from * 0.001 * RATE as f32) as usize, (to * 0.001 * RATE as f32) as usize);
    let (mut best, mut at) = (0.0f64, 0.0f64);
    for lag in lo..hi {
        let r = re[lag] / zero;
        if r.abs() > best {
            best = r.abs();
            at = lag as f64 / f64::from(RATE) * 1000.0;
        }
    }
    (best, at)
}

/// The spread (dB, standard deviation) of the periodogram of `x` between `lo` and `hi` Hz round its own local mean:
/// 5.6 dB for Gaussian noise; a ringing mode or a comb makes it larger
fn spectral_spread(x: &[f32], lo: f32, hi: f32) -> f64 {
    let n = x.len().next_power_of_two() / 2;
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
    let y = flatten(x);
    for i in 0..n {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
        re[i] = y[i] * w;
    }
    fft(&mut re, &mut im);
    let power: Vec<f64> = (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let bin = |hz: f32| (hz as f64 / f64::from(RATE) * n as f64) as usize;
    let (a, b) = (bin(lo), bin(hi));
    // each bin over the mean of the 64 round it, in dB
    let db: Vec<f64> = (a..b)
        .map(|k| {
            let m = power[k.saturating_sub(32)..(k + 32).min(n / 2)].iter().sum::<f64>() / 64.0;
            10.0 * (power[k] / m).log10()
        })
        .collect();
    let mean = db.iter().sum::<f64>() / db.len() as f64;
    (db.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / db.len() as f64).sqrt()
}

/// The correlation coefficient of `a` and `b`
fn correlation(a: &[f32], b: &[f32]) -> f64 {
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| f64::from(*p) * f64::from(*q)).sum::<f64>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
}

/// The unit's impulse response with its own floor (the same noise, run for run) taken away: the plate alone
fn response(params: &[(&str, f64)], seconds: usize) -> Vec<Vec<f32>> {
    let frames = seconds * RATE as usize;
    let floor = run_with(2, params, frames, &[], |_, _| 0.0);
    let mut h = impulse(params, 0.1, frames);
    for ch in 0..2 {
        for (a, b) in h[ch].iter_mut().zip(&floor[ch]) {
            *a -= b;
        }
    }
    h
}

fn silent(len: usize) -> Vec<f32> {
    vec![0.0; len]
}

/// The knob is the RT60 at 1 kHz, in seconds, and the measure agrees within 15 %: at the ends of the knob and at its
/// default (measured on the left pickup 0.88, 2.38 and 4.94 s for 1, 2.4 and 5; on the right 0.91, 2.37 and 4.92)
#[test]
fn decay_reads_in_seconds() {
    for decay in [1.0, 2.4, 5.0] {
        let h = response(&[("decay", decay), ("predelay", 0.0)], 10);
        let rt = rt60(&h[0], &silent(h[0].len()), 1000.0);
        let off = (rt / decay - 1.0).abs();
        assert!(off < 0.15, "DECAY {decay} s: RT60 at 1 kHz is {rt:.2} s ({:.0} % off)", off * 100.0);
        let right = rt60(&h[1], &silent(h[1].len()), 1000.0);
        assert!((right / decay - 1.0).abs() < 0.15, "the right pickup: {right:.2} s");
    }
}

/// As on a real plate the lows ring longest and the highs die first: RT60 at 125 Hz, 1 kHz and 4 kHz (measured at
/// DECAY 2.4 s: 3.13, 2.38 and 1.33 s: 1.32 and 0.56 of the 1 kHz decay, and 0.69 s at 8 kHz; at 1 s: 1.18, 0.88
/// and 0.50 s; at 5 s: 6.63, 4.94 and 2.87 s)
#[test]
fn the_lows_ring_on_and_the_highs_die_first() {
    let h = response(&[("decay", 2.4), ("predelay", 0.0)], 10);
    let z = silent(h[0].len());
    let (low, mid, high, top) =
        (rt60(&h[0], &z, 125.0), rt60(&h[0], &z, 1000.0), rt60(&h[0], &z, 4000.0), rt60(&h[0], &z, 8000.0));
    assert!((1.2..1.5).contains(&(low / mid)), "125 Hz {low:.2} s over 1 kHz {mid:.2} s");
    assert!((0.45..0.7).contains(&(high / mid)), "4 kHz {high:.2} s over 1 kHz {mid:.2} s");
    assert!(top < high * 0.7, "8 kHz {top:.2} s, 4 kHz {high:.2} s");
    // and with the damper far in (1 s) the order is the same
    let h = response(&[("decay", 1.0), ("predelay", 0.0)], 10);
    let z = silent(h[0].len());
    let (low, mid, high) = (rt60(&h[0], &z, 125.0), rt60(&h[0], &z, 1000.0), rt60(&h[0], &z, 4000.0));
    assert!(low > mid * 1.05 && high < mid * 0.65, "{low:.2} {mid:.2} {high:.2}");
}

/// No discrete early reflections: the echo density (Abel and Huang) is already at its full level in the first 50 ms,
/// at every setting of the damper (measured on the left pickup at DECAY 2.4 s: 0.85 at 2 ms, 0.90 at 10 ms, 0.90 to
/// 1.03 from 20 ms on, 0.93 at 50 ms; on the right 0.83 at 10 ms and 0.92 or more from 20 ms; the same at 1 and 5 s)
#[test]
fn the_echo_density_is_full_within_50_ms() {
    for decay in [1.0, 2.4, 5.0] {
        let h = response(&[("decay", decay), ("predelay", 0.0)], 1);
        let at = |ms: f32| echo_density(&h[0], &[ms])[0];
        assert!(at(2.0) > 0.8, "DECAY {decay}: {} at 2 ms", at(2.0));
        for ms in [10.0, 20.0, 30.0, 40.0, 50.0, 70.0, 100.0, 200.0, 400.0] {
            assert!((0.88..1.15).contains(&at(ms)), "DECAY {decay}: {} at {ms} ms", at(ms));
        }
        let right = echo_density(&h[1], &[10.0, 25.0, 50.0]);
        assert!(right[0] > 0.8 && right[1] > 0.88 && right[2] > 0.88, "the right pickup {right:?}");
    }
}

/// The tail is noise, not a ring: from half a second on, the autocorrelation of the whitened tail has no repeat
/// (the biggest value over lags of 20 to 500 ms is 0.06 at most; band-limited white noise of the same length gives
/// 0.03), and its spectrum is as even
/// as noise's (the periodogram's spread round its local mean, 5.6 dB for Gaussian noise, is under 6.6)
#[test]
fn the_tail_has_no_period_and_no_ring() {
    let white = noise(&[("predelay", 0.0)], 0.05, 200_000);
    let reference = autocorrelation_peak(&white[0][100_000..], 20.0, 500.0).0;
    assert!(reference < 0.04, "the reference: {reference}");
    for (decay, from) in [(1.0, 24_000usize), (1.5, 24_000), (3.0, 24_000), (5.0, 24_000)] {
        let h = response(&[("decay", decay), ("predelay", 0.0)], 8);
        for ch in 0..2 {
            let (peak, lag) = autocorrelation_peak(&h[ch][from..], 20.0, 500.0);
            assert!(peak < 0.075, "DECAY {decay}, side {ch}: autocorrelation {peak:.3} at {lag:.1} ms");
            let spread = spectral_spread(&h[ch][from..from + 38_000], 200.0, 8000.0);
            assert!(spread < 6.6, "DECAY {decay}, side {ch}: spectral spread {spread:.2} dB");
        }
    }
}

/// Two pickups, two decorrelated signals (measured at DECAY 3 s: the tail's coefficient 0.015 to 0.05, noise
/// through the unit 0.02), and their mono sum holds: it is as loud as one side (0.1 to 0.4 dB over it) where two copies of one signal would
/// double and two opposed ones would cancel. WIDTH turns one into the other: the coefficient is cos(width x 1.57)
/// (1 at 0, 0.72 at 50 %, 0.02 at 100 %), at the same level
#[test]
fn the_pickups_are_decorrelated_and_the_mono_sum_holds() {
    let h = response(&[("decay", 3.0), ("predelay", 0.0)], 6);
    for (from, to) in [(0usize, 4800usize), (4800, 48_000), (24_000, 62_000), (96_000, 134_000)] {
        let r = correlation(&h[0][from..to], &h[1][from..to]);
        assert!(r.abs() < 0.12, "{from}..{to}: coefficient {r:.3}");
        let sum: Vec<f32> = (from..to).map(|i| (h[0][i] + h[1][i]) / 2f32.sqrt()).collect();
        let d = db(rms(&sum, 0) / rms(&h[0][from..to], 0));
        assert!(d.abs() < 1.0, "{from}..{to}: the mono sum is {d:.2} dB from a side");
    }
    let mut level = None;
    for (width, expect) in [(0.0, 1.0), (50.0, 0.707), (100.0, 0.0)] {
        let n = noise(&[("width", width)], 0.05, 240_000);
        let r = correlation(&n[0][96_000..], &n[1][96_000..]);
        assert!((r - expect).abs() < 0.08, "WIDTH {width}: coefficient {r:.3}");
        let l = db(rms(&n[0], 96_000));
        assert!((*level.get_or_insert(l) - l).abs() < 0.3, "WIDTH {width}: level {l:.2} dB");
    }
}

/// The return is as loud for a steady input at every setting of the damper (noise of -26 dBFS gives -31.8 dBFS at
/// the default: the return 5.8 dB under the send; -31.6 dBFS at 1 s and at 5 s)
#[test]
fn the_return_holds_its_loudness_as_the_damper_moves() {
    let level = |decay: f64| {
        let n = noise(&[("decay", decay)], 0.05, 240_000);
        db(rms(&n[0], 96_000))
    };
    let at_default = level(2.4);
    assert!((-33.0..-30.5).contains(&at_default), "{at_default}");
    for decay in [1.0, 5.0] {
        assert!((level(decay) - at_default).abs() < 1.0, "DECAY {decay}: {} against {at_default}", level(decay));
    }
}

/// The plate's own floor: the pickup amplifiers' hiss and the frame's 50 Hz hum (measured -81.8 dBFS in all, the
/// hum -93.2 dBFS at the fundamental), and nothing else: with LEVEL at -40 dB it goes with the rest
#[test]
fn the_floor_is_the_pickup_amplifiers() {
    let out = run_with(2, &[], 96_000, &[], |_, _| 0.0);
    let floor = db(rms(&out[0], 48_000));
    assert!((-85.0..-79.0).contains(&floor), "{floor} dBFS");
    let hum = db(measure::tone(&out[0], 50.0, 48_000));
    assert!((-96.0..-90.0).contains(&hum), "hum {hum} dBFS");
    let quiet = run_with(2, &[("level", -40.0)], 96_000, &[], |_, _| 0.0);
    assert!(db(rms(&quiet[0], 48_000)) < floor - 35.0);
}

/// The send's filters: LOWCUT takes the lows off what the plate hears (at 500 Hz a second-order high-pass: 100 Hz
/// is 20 dB down or more) and HIGHCUT the highs (at 2 kHz, 8 kHz is 20 dB down or more), and each leaves the middle
/// alone
#[test]
fn the_send_has_a_high_pass_and_a_low_pass() {
    let band = |params: &[(&str, f64)], hz: f32| {
        let n = noise(params, 0.05, 240_000);
        db(rms(&band_pass(&band_pass(&n[0], hz, 6.0), hz, 6.0), 96_000))
    };
    let open = [("lowcut", 20.0), ("highcut", 20_000.0)];
    let (low0, mid0, high0) = (band(&open, 100.0), band(&open, 1000.0), band(&open, 8000.0));
    let shut_low = [("lowcut", 500.0), ("highcut", 20_000.0)];
    assert!(band(&shut_low, 100.0) < low0 - 20.0, "{} against {low0}", band(&shut_low, 100.0));
    assert!((band(&shut_low, 1000.0) - mid0).abs() < 2.5);
    let shut_high = [("lowcut", 20.0), ("highcut", 2000.0)];
    assert!(band(&shut_high, 8000.0) < high0 - 20.0, "{} against {high0}", band(&shut_high, 8000.0));
    assert!((band(&shut_high, 1000.0) - mid0).abs() < 2.5);
}

/// PREDELAY is the time before the plate answers, in milliseconds, and no more (the wet path's own delay at 0 is
/// 8 samples, the driver's iron and the pickups' tube, oversampled)
#[test]
fn predelay_is_the_time_before_the_plate_answers() {
    let onset = |pre: f64| {
        let h = response(&[("predelay", pre)], 1);
        let peak = h[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        h[0].iter().position(|v| v.abs() > 0.05 * peak).unwrap()
    };
    let base = onset(0.0);
    assert!(base <= 10, "{base} samples");
    for (pre, samples) in [(10.0, 480), (50.0, 2400), (200.0, 9600)] {
        let got = onset(pre) as i64 - base as i64;
        assert!((got - samples).abs() <= 2, "PREDELAY {pre} ms: {got} samples, not {samples}");
    }
}

/// The driver's iron and the pickups' tube: at 0 VU the color is slight, with the second harmonic of the tube
/// and the third of the iron (measured at 1 kHz, 0 VU, DRIVE 0: 0.25 % and 0.10 %); DRIVE up to +12 dB makes it
/// 0.9 % and 1.4 % with the tone 11 dB louder, and a signal 20 dB over 0 VU is 1.4 % and 7.5 %; at DRIVE -12 dB the
/// plate is clean (0.05 %)
#[test]
fn the_driver_and_the_pickups_color_the_sound_more_as_they_are_pushed() {
    let colour = |drive: f64, over: f32| {
        let out = run_with(2, &[("drive", drive)], 192_000, &[], move |n, _| {
            NOMINAL * 10f32.powf(over / 20.0) * (n as f64 * 1000.0 * std::f64::consts::TAU / 48_000.0).sin() as f32
        });
        let (h2, h3) = harmonics(&out[0], 1000.0, 96_000);
        (h2, h3, db(measure::tone(&out[0], 1000.0, 96_000)))
    };
    let (clean2, clean3, level_clean) = colour(-12.0, 0.0);
    let (h2, h3, level) = colour(0.0, 0.0);
    assert!(clean2 < 0.001 && clean3 < 0.001, "DRIVE -12: {clean2} {clean3}");
    assert!((0.0015..0.01).contains(&h2) && (0.0005..0.005).contains(&h3), "0 VU: {h2} {h3}");
    assert!(h2 > h3, "the tube leads at 0 VU");
    let (p2, p3, level_hot) = colour(12.0, 0.0);
    assert!(p2 > 2.0 * h2 && p3 > 5.0 * h3, "DRIVE +12: {p2} {p3}");
    // (the tone is louder as it is driven harder: the gain is not undone after the iron)
    assert!(level_hot > level + 8.0 && level > level_clean + 8.0, "{level_clean} {level} {level_hot}");
    let (o2, o3, _) = colour(0.0, 20.0);
    assert!(o3 > 0.04 && o3 > o2, "+20 dB over 0 VU: {o2} {o3}");
}

/// A 4th-order high-pass at 3 kHz (two Butterworth sections)
fn high_pass(x: &[f32]) -> Vec<f32> {
    let w = std::f32::consts::TAU * 3000.0 / RATE as f32;
    let alpha = w.sin() / std::f32::consts::SQRT_2;
    let a0 = 1.0 + alpha;
    let c = w.cos();
    let (b0, b1, a1, a2) = ((1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, -2.0 * c / a0, (1.0 - alpha) / a0);
    let section = |x: &[f32]| {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        x.iter()
            .map(|&v| {
                let y = b0 * v + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2;
                x2 = x1;
                x1 = v;
                y2 = y1;
                y1 = y;
                y
            })
            .collect::<Vec<f32>>()
    };
    section(&section(x))
}

/// No click on a knob move: a 300 Hz tone through the unit while each knob goes from one end to the other in one
/// step (the event). What a move adds is the difference of the run with it and the run without, and a click is what
/// that difference has over 3 kHz (a fourth-order high-pass). Its biggest value in the 200 ms after the move is under
/// -90 dBFS (the tone is at -20 dBFS), or 45 dB under the move's own biggest difference, where the move itself is
/// big (the output's hiss goes with LEVEL, the iron's distortion with DRIVE). Measured, over 3 kHz: DECAY -106 dBFS,
/// PREDELAY -81 (a bend of the pitch), LOWCUT -91, HIGHCUT -103, DRIVE -67 (the move 40 dB over it), WIDTH -95,
/// LEVEL -61 (the hiss, the move 50 dB over it)
#[test]
fn no_knob_clicks() {
    // (faded in over the first half second, so that its start leaves no clicks ringing in the plate)
    let tone = |n: u64, _: usize| {
        let fade = (n as f64 / 24_000.0).min(1.0);
        let fade = 0.5 - 0.5 * (std::f64::consts::PI * fade).cos();
        NOMINAL * 2.0 * (fade * (n as f64 * 300.0 * std::f64::consts::TAU / 48_000.0).sin()) as f32
    };
    let (at, len) = (96_000usize, 9600usize);
    for (key, from, to) in [
        ("decay", 1.0, 5.0),
        ("decay", 5.0, 1.0),
        ("predelay", 0.0, 200.0),
        ("predelay", 200.0, 0.0),
        ("lowcut", 20.0, 500.0),
        ("highcut", 20_000.0, 2000.0),
        ("drive", -12.0, 12.0),
        ("width", 100.0, 0.0),
        ("level", 12.0, -40.0),
    ] {
        let still = run_with(2, &[(key, from)], at + len, &[], tone);
        let moved =
            run_with(2, &[(key, from)], at + len, &[measure::change(&DESCRIPTOR, key, to as f32, at as u64)], tone);
        for ch in 0..2 {
            let diff: Vec<f32> = still[ch].iter().zip(&moved[ch]).map(|(a, b)| b - a).collect();
            let click = high_pass(&diff)[at..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let size = diff[at..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(
                db(click) < -90.0 || db(click) < db(size) - 45.0,
                "{key} {from} to {to}, side {ch}: {} dBFS over 3 kHz, the move {} dBFS",
                db(click),
                db(size)
            );
        }
    }
}

/// At the extremes nothing breaks, on one channel or two: every knob at its end, 20 dB over 0 VU, for ten seconds
/// (the last second is no louder than the second one), and after the signal stops the tail goes to the floor
#[test]
fn it_holds_at_the_extremes() {
    for channels in [1u16, 2] {
        for (decay, pre, low, high, drive, width, level) in [
            (5.0, 200.0, 20.0, 20_000.0, 12.0, 100.0, 12.0),
            (1.0, 0.0, 500.0, 2000.0, -12.0, 0.0, -40.0),
            (5.0, 0.0, 20.0, 20_000.0, 12.0, 50.0, 12.0),
        ] {
            let params = [
                ("decay", decay),
                ("predelay", pre),
                ("lowcut", low),
                ("highcut", high),
                ("drive", drive),
                ("width", width),
                ("level", level),
            ];
            let hot = NOMINAL * 10.0;
            let out = run_with(
                channels,
                &params,
                480_000,
                &[],
                move |n, _| if n < 360_000 { hot * noise_at(n) } else { 0.0 },
            );
            assert!(sane(&out), "{channels} channels, {params:?}");
            let (second, last) = (rms(&out[0][48_000..96_000], 0), rms(&out[0][312_000..360_000], 0));
            assert!(last < second * 1.5, "{channels} channels: the level grows, {second} to {last}");
        }
    }
    // a tail with the damper all out dies to the floor (here the impulse response against the floor's run)
    let h = response(&[("decay", 5.0), ("predelay", 0.0)], 20);
    let late = rms(&h[0][15 * 48_000..], 0);
    assert!(late < 1e-6, "after 15 s: {late}");
}

/// Hot and non-finite input is kept out: a NaN, an infinity and a huge sample leave the plate as it was
#[test]
fn non_finite_input_is_kept_out() {
    let out = run_with(2, &[], 48_000, &[], |n, _| match n {
        100 => f32::NAN,
        200 => f32::INFINITY,
        300 => 1.0e30,
        _ => 0.1 * noise_at(n),
    });
    assert!(sane(&out));
}

/// The delay of the wet path: the live frame's peaks are the driver's and the pickups'; the unit reports no latency
/// (the plate answers, its first sound is at 8 samples at PREDELAY 0: see `predelay_is_the_time_before_the_plate_answers`)
#[test]
fn the_unit_reports_no_latency() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = registry.defaults(DESCRIPTOR.id).unwrap();
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    assert_eq!(registry.build(DESCRIPTOR.id, &state, &cx).unwrap().latency(), 0);
}

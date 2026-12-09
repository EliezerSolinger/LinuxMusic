//! Graphic equalizer: the contract, and what the unit does (31 constant-Q bells whose combining is solved:
//! docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::graphic_eq::DESCRIPTOR, "graphiceq");

use lm_plugins_effects::graphic_eq::{BANDS, CENTRES, DESCRIPTOR, Design, LEFT, RIGHT};
use measure::{NOMINAL, RATE, Signal, db, gain_db, harmonics, noise_dbfs, render, render_with, sane, tone};

/// The sliders (dB) of a curve over the bands, as parameters of the left channel
fn left(curve: impl Fn(usize) -> f64) -> Vec<(&'static str, f64)> {
    (0..BANDS).map(|k| (LEFT[k], curve(k))).collect()
}

fn sliders(curve: impl Fn(usize) -> f64) -> [f64; BANDS] {
    let mut g = [0.0; BANDS];
    for (k, v) in g.iter_mut().enumerate() {
        *v = curve(k);
    }
    g
}

/// A smooth curve of +-12 dB over the bands' position `x` (0 to 30), as a function of the position, so the curve
/// can be read between the centres too
fn hump(x: f64) -> f64 {
    12.0 * (std::f64::consts::TAU * x / 30.0).sin()
}

fn smile(x: f64) -> f64 {
    -9.6 * (std::f64::consts::PI * x / 15.0).cos()
}

fn tilt(x: f64) -> f64 {
    -12.0 + 24.0 * x / 30.0
}

fn plateau(x: f64) -> f64 {
    12.0 * (-((x - 15.0) / 5.0).powi(2)).exp()
}

fn worst_at_centres(d: &Design, g: &[f64; BANDS]) -> f64 {
    (0..BANDS).map(|k| (d.response_db(g, CENTRES[k]) - g[k]).abs()).fold(0.0, f64::max)
}

/// Flat sliders are a wire: the design is 0 dB everywhere (and the solution is nothing at all), at any rate
#[test]
fn flat_is_flat() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        let d = Design::new(rate);
        let g = [0.0; BANDS];
        for hz in [20.0, 100.0, 1000.0, 5000.0, 18_000.0] {
            assert!(d.response_db(&g, hz).abs() < 1e-9);
        }
    }
    for hz in [31.5, 100.0, 1000.0, 10_000.0, 20_000.0] {
        let g = gain_db(&DESCRIPTOR, &[], hz);
        assert!(g.abs() < 0.1, "{hz} Hz: {g} dB");
    }
}

/// The combining: two neighbours at +12 dB are +12 dB each at their centres (the bare cascade of constant-Q bells
/// makes more), and a slider on its own leaves its neighbours' centres alone
#[test]
#[allow(clippy::print_stdout)]
fn adjacent_bands_do_not_add() {
    let d = Design::new(48_000.0);
    let two = sliders(|k| if k == 17 || k == 18 { 12.0 } else { 0.0 });
    let (a, b) = (d.response_db(&two, CENTRES[17]), d.response_db(&two, CENTRES[18]));
    let between = d.response_db(&two, (CENTRES[17] * CENTRES[18]).sqrt());
    let (bare_a, bare_between) = (d.bare_db(&two, CENTRES[17]), d.bare_db(&two, (CENTRES[17] * CENTRES[18]).sqrt()));
    println!(
        "two at +12: centres {a:.2} {b:.2} dB, between {between:.2}; bare cascade {bare_a:.2}, between {bare_between:.2}"
    );
    assert!((a - 12.0).abs() < 0.3 && (b - 12.0).abs() < 0.3, "{a} {b}");
    assert!(bare_between > 16.0, "the bare cascade makes {bare_between} dB: the error the solution takes out");
    assert!(between > 11.5 && between < 13.5, "between them: {between} dB");
    // one on its own
    let one = sliders(|k| if k == 17 { 12.0 } else { 0.0 });
    let at = d.response_db(&one, CENTRES[17]);
    let next = (d.response_db(&one, CENTRES[16]).abs()).max(d.response_db(&one, CENTRES[18]).abs());
    println!("one at +12: {at:.3} dB, the neighbours' centres {next:.3} dB");
    assert!((at - 12.0).abs() < 0.5 && next < 0.5, "{at} {next}");
}

/// A smooth curve of sliders is what the response is at the centres, within 0.5 dB (flat to 0.01), at the three
/// rates; and between the centres it does not run away from the line between the sliders' values
#[test]
#[allow(clippy::print_stdout)]
fn the_curve_is_the_sliders() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        let d = Design::new(rate);
        let curves: [(&str, fn(f64) -> f64); 6] = [
            ("hump", hump),
            ("smile", smile),
            ("plateau", plateau),
            ("all +12", |_| 12.0),
            ("all -12", |_| -12.0),
            ("tilt", tilt),
        ];
        for (name, shape) in curves {
            let g = sliders(|k| shape(k as f64));
            let worst = worst_at_centres(&d, &g);
            // between: the largest distance from the curve the sliders are points of
            let mut between = 0.0f64;
            for k in 0..BANDS - 1 {
                for t in [0.25, 0.5, 0.75] {
                    let hz = CENTRES[k] * (CENTRES[k + 1] / CENTRES[k]).powf(t);
                    if CENTRES[k + 1] < 0.45 * rate {
                        between = between.max((d.response_db(&g, hz) - shape(k as f64 + t)).abs());
                    }
                }
            }
            println!(
                "{rate} Hz {name}: centres within {worst:.4} dB, between the sliders' line within {between:.2} dB"
            );
            assert!(worst < 0.15, "{rate} {name}: {worst}");
            assert!(between < 0.6, "{rate} {name} between: {between}");
        }
    }
}

/// What the unit does to sines at 0 VU (the whole box: the stages, the hiss's mean, the sections of the real filters
/// with their tolerance) is the slider curve at the centres, within 1 dB (the tolerance of the gyrators' parts)
#[test]
#[allow(clippy::print_stdout)]
fn the_box_follows_the_sliders() {
    let curve = sliders(|k| hump(k as f64));
    let params = left(|k| hump(k as f64));
    let mut worst = 0.0f64;
    for k in (0..BANDS).step_by(3) {
        let hz = CENTRES[k] as f32;
        let got = f64::from(gain_db(&DESCRIPTOR, &params, hz));
        worst = worst.max((got - curve[k]).abs());
        assert!((got - curve[k]).abs() < 1.0, "{hz} Hz: {got} dB for a slider at {} dB", curve[k]);
    }
    println!("the hump through the box: worst {worst:.2} dB at the centres sampled");
}

/// RANGE halves the sliders' travel: +-6 dB at the plate's +12
#[test]
fn range_is_six_db() {
    let mut p = vec![("l1000", 12.0), ("l250", -12.0)];
    let wide = (gain_db(&DESCRIPTOR, &p, 1000.0), gain_db(&DESCRIPTOR, &p, 250.0));
    p.push(("range", 1.0));
    let narrow = (gain_db(&DESCRIPTOR, &p, 1000.0), gain_db(&DESCRIPTOR, &p, 250.0));
    assert!((wide.0 - 12.0).abs() < 0.3 && (wide.1 + 12.0).abs() < 0.3, "{wide:?}");
    assert!((narrow.0 - 6.0).abs() < 0.3 && (narrow.1 + 6.0).abs() < 0.3, "{narrow:?}");
}

/// EQ IN out of the path takes the bands out and nothing else; INPUT is a level before the bands
#[test]
fn eq_in_and_input() {
    let mut p = left(|k| hump(k as f64));
    p.push(("eq_in", 0.0));
    for hz in [100.0, 1000.0, 5000.0] {
        assert!(gain_db(&DESCRIPTOR, &p, hz).abs() < 0.1, "{hz}");
    }
    let g = gain_db(&DESCRIPTOR, &[("input", 6.0)], 1000.0);
    assert!((g - 6.0).abs() < 0.2, "{g}");
    let g = gain_db(&DESCRIPTOR, &[("input", -12.0)], 1000.0);
    assert!((g + 12.0).abs() < 0.2, "{g}");
}

/// HPF: 12 dB/octave at its corner and flat above
#[test]
#[allow(clippy::print_stdout)]
fn the_high_pass() {
    let p = [("hpf_on", 1.0), ("hpf", 80.0)];
    let (at, under, over) =
        (gain_db(&DESCRIPTOR, &p, 80.0), gain_db(&DESCRIPTOR, &p, 40.0), gain_db(&DESCRIPTOR, &p, 1000.0));
    println!("HPF 80 Hz: corner {at:.2} dB, an octave under {under:.2}, 1 kHz {over:.3}");
    assert!((at + 3.0).abs() < 0.3, "{at}");
    assert!((under + 12.3).abs() < 0.8, "{under}");
    assert!(over.abs() < 0.05, "{over}");
    assert!(gain_db(&DESCRIPTOR, &[("hpf", 80.0)], 40.0).abs() < 0.1, "off it does nothing");
}

/// Each channel has its sliders, or the right takes the left's (LINK): and on a mono channel the left's
#[test]
fn channels_and_link() {
    let p = [("l1000", 12.0), ("r1000", -12.0), ("link", 0.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let (l, r) = (db(tone(&out[0], 1000.0, 48_000) / NOMINAL), db(tone(&out[1], 1000.0, 48_000) / NOMINAL));
    assert!((l - 12.0).abs() < 0.3 && (r + 12.0).abs() < 0.3, "{l} {r}");
    let p = [("l1000", 12.0), ("r1000", -12.0), ("link", 1.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let (l, r) = (db(tone(&out[0], 1000.0, 48_000) / NOMINAL), db(tone(&out[1], 1000.0, 48_000) / NOMINAL));
    assert!((l - 12.0).abs() < 0.3 && (r - 12.0).abs() < 0.3, "{l} {r}");
    // mono: one channel, the left's sliders, even with LINK off
    let p = [("l1000", 12.0), ("r1000", -12.0), ("link", 0.0)];
    let out = render(&DESCRIPTOR, 1, &p, Signal::nominal(1000.0), 96_000);
    let m = db(tone(&out[0], 1000.0, 48_000) / NOMINAL);
    assert!((m - 12.0).abs() < 0.3, "{m}");
    assert_eq!(RIGHT.len(), LEFT.len());
}

/// The character: an op-amp stage, clean at 0 VU; and the floor, which a boost raises (the gyrators amplify it)
#[test]
#[allow(clippy::print_stdout)]
fn the_character_and_the_floor() {
    let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    println!("0 VU: second {h2:.6}, third {h3:.6}");
    assert!(h2 < 0.0005 && h3 < 0.0005, "{h2} {h3}");
    let flat = noise_dbfs(&DESCRIPTOR, &[]);
    let up = noise_dbfs(&DESCRIPTOR, &left(|_| 12.0));
    println!("floor: flat {flat:.1} dBFS, all +12 {up:.1}");
    assert!((-96.0..-92.0).contains(&flat), "{flat}");
    assert!(up > flat + 8.0 && up < -78.0, "{up}");
    // pushed: +20 dB over 0 VU into the input stage, drive a third harmonic
    let out = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 19.0), 96_000);
    let (_, h3) = harmonics(&out[0], 1000.0, 48_000);
    println!("+19 dB: third {h3:.4}");
    assert!(h3 > 0.001, "{h3}");
}

/// A slider moved while a tone plays does not click: the second difference of the output stays where the tone's
/// own curve keeps it, within the change in the level
#[test]
#[allow(clippy::print_stdout)]
fn a_moved_slider_does_not_click() {
    let hz = 1000.0;
    let events =
        [measure::change(&DESCRIPTOR, "l1000", 12.0, 24_000), measure::change(&DESCRIPTOR, "l800", -12.0, 40_000)];
    let out = render_with(&DESCRIPTOR, 2, &[], Signal::nominal(hz), 72_000, &events);
    let x = &out[0];
    let curvature =
        |a: usize, b: usize| (a.max(2)..b).map(|i| (x[i] - 2.0 * x[i - 1] + x[i - 2]).abs()).fold(0.0f32, f32::max);
    let after = curvature(60_000, 72_000);
    let during = curvature(24_000, 40_000);
    println!("second difference: settled {after:.5}, over the move {during:.5}");
    // a tone of 1 kHz at 4x the level has a second difference of at most 4 x peak x (2 pi 1000 / 48000)^2
    let bound = 4.0 * NOMINAL * (std::f32::consts::TAU * hz / RATE as f32).powi(2);
    assert!(during < bound * 1.15, "{during} against {bound}");
    // and the switch EQ IN
    let events = [measure::change(&DESCRIPTOR, "eq_in", 0.0, 30_000)];
    let p = left(|_| 6.0);
    let out = render_with(&DESCRIPTOR, 2, &p, Signal::nominal(hz), 60_000, &events);
    let x = &out[0];
    let curve = (28_000..45_000).map(|i| (x[i] - 2.0 * x[i - 1] + x[i - 2]).abs()).fold(0.0f32, f32::max);
    let bound = 2.1 * NOMINAL * (std::f32::consts::TAU * hz / RATE as f32).powi(2);
    println!("EQ IN crossfade: {curve:.5} (bound {bound:.5})");
    assert!(curve < bound * 1.3, "{curve} against {bound}");
}

/// Every control at its extreme, on one channel and on two, at the band's edges and 20 dB over 0 VU
#[test]
fn the_extremes_hold() {
    let all = left(|k| if k % 2 == 0 { 12.0 } else { -12.0 });
    for channels in [1, 2] {
        for p in [
            all.clone(),
            [all.clone(), vec![("input", 12.0), ("hpf_on", 1.0), ("hpf", 200.0), ("link", 0.0), ("range", 1.0)]]
                .concat(),
            left(|_| 12.0),
        ] {
            for hz in [20.0, 1000.0, 20_000.0] {
                let out = render(&DESCRIPTOR, channels, &p, Signal::at(hz, 20.0), 48_000);
                assert!(sane(&out), "{channels} channels {hz} Hz");
            }
        }
    }
}

/// The sections are for the rate in use: the centres are right at 44.1 and 96 kHz in the box too
#[test]
fn the_design_holds_at_every_rate_in_use() {
    for rate in [44_100.0, 96_000.0, 192_000.0] {
        let d = Design::new(rate);
        let g = sliders(|k| hump(k as f64));
        assert!(worst_at_centres(&d, &g) < 0.15, "{rate}: {}", worst_at_centres(&d, &g));
    }
}

/// The solver runs when a slider moves, on the audio thread: its worst cases (a cold solve of a hard curve, and all
/// 31 sliders moved at once, warm) against a quarter of a 64-frame block
#[test]
#[allow(clippy::print_stdout)]
fn the_solver_is_light_enough_for_the_audio_thread() {
    use lm_plugins_effects::graphic_eq::Design;
    use std::time::Instant;
    for rate in [48_000.0, 192_000.0] {
        let d = Design::new(rate);
        let quarter = 64.0 / rate / 4.0 * 1e6; // microseconds
        let hard = sliders(|k| if k % 2 == 0 { 12.0 } else { -12.0 });
        let mut a = [0.0; BANDS];
        let t = Instant::now();
        d.solve(&hard, &mut a);
        let cold = t.elapsed().as_secs_f64() * 1e6;
        // all sliders moved at once, from the hump to the smile, warm
        let mut a = [0.0; BANDS];
        d.solve(&sliders(|k| hump(k as f64)), &mut a);
        let t = Instant::now();
        d.solve(&sliders(|k| smile(k as f64)), &mut a);
        let moved = t.elapsed().as_secs_f64() * 1e6;
        let one = {
            let mut a = hard;
            let t = Instant::now();
            d.solve_steps(&hard, &mut a, 1);
            t.elapsed().as_secs_f64() * 1e6
        };
        println!(
            "{rate} Hz: one step {one:.0} us, cold zigzag {cold:.0} us, 31 sliders moved {moved:.0} us (a quarter block: {quarter:.0} us)"
        );
        // the unit does one step a piece (a twentieth of this per channel), so the loose bound is on the whole solve
        assert!(cold < quarter * 20.0 && moved < quarter * 20.0, "far too heavy");
    }
}

/// Spread over pieces, as the unit does it (one step a piece), the solution reaches the sliders: the box follows a
/// curve set from the start, and one set mid-tone, within 0.3 dB after a moment
#[test]
fn the_spread_solution_arrives() {
    let events: Vec<_> =
        (0..BANDS).map(|k| measure::change(&DESCRIPTOR, LEFT[k], smile(k as f64) as f32, 24_000)).collect();
    for hz in [100.0f32, 1000.0, 8000.0] {
        let out = render_with(&DESCRIPTOR, 2, &[], Signal::nominal(hz), 96_000, &events);
        let k = CENTRES.iter().position(|c| *c == f64::from(hz)).unwrap();
        let got = db(tone(&out[0], hz, 72_000) / NOMINAL);
        assert!((f64::from(got) - smile(k as f64)).abs() < 0.3, "{hz} Hz: {got} dB for {}", smile(k as f64));
    }
}

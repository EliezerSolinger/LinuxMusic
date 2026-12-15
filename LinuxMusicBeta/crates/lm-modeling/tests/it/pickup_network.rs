//! The Precision's passive network against its analytic solution (docs/pickup-simulation.md 1.5, 6.2, 6.5 item 3):
//! one split coil (series humbucking), one 500k volume, one 500k tone with a 22 nF cap, the standard 450 pF cable and
//! the 1 MOhm amplifier input. The analytic response is a 4-node nodal solve written out in the test (it does not
//! reuse the network code), so the closed form of `PickupCircuit::response` is checked against an independent one.

use core::f64::consts::PI;
use lm_modeling::Resolve;
use lm_modeling::components::PRECISION_SPLIT_COIL;
use lm_modeling::pickup::presets::{PRECISION_TONE_CAP_F, PRECISION_TONE_OHM, PRECISION_VOLUME_OHM, precision_params};
use lm_modeling::pickup::{CoilElectrical, Load, MAX_COILS, PickupCircuit, Taper, WiringControls};

/// A complex number, just enough for the nodal solve.
#[derive(Clone, Copy, Debug, PartialEq)]
struct C(f64, f64);

impl core::ops::Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
}
impl core::ops::Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
}
impl core::ops::Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
}
impl core::ops::Div for C {
    type Output = C;
    fn div(self, o: C) -> C {
        let d = o.0 * o.0 + o.1 * o.1;
        C((self.0 * o.0 + self.1 * o.1) / d, (self.1 * o.0 - self.0 * o.1) / d)
    }
}
impl C {
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
}

/// Solve `a x = b` for a small complex system by Gaussian elimination with partial pivoting.
fn solve<const N: usize>(mut a: [[C; N]; N], mut b: [C; N]) -> [C; N] {
    for col in 0..N {
        let piv = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs())).unwrap();
        a.swap(col, piv);
        b.swap(col, piv);
        for row in col + 1..N {
            let f = a[row][col] / a[col][col];
            for k in col..N {
                a[row][k] = a[row][k] - f * a[col][k];
            }
            b[row] = b[row] - f * b[col];
        }
    }
    let mut x = [C(0.0, 0.0); N];
    for row in (0..N).rev() {
        let mut s = b[row];
        for k in row + 1..N {
            s = s - a[row][k] * x[k];
        }
        x[row] = s / a[row][row];
    }
    x
}

/// The Precision's passive network at `f` Hz, from first principles: the source EMF `e` through the coil's
/// resistance `r` and inductance `l` (nodes m, h), the winding capacitance `cw` and the cable and amplifier at the
/// output `o`, the volume pot `(hot to out, out to ground)`, and the tone (pot then cap to ground) on the hot node.
/// Returns the output node's voltage for `e = 1`.
fn analytic(
    f: f64,
    r: f64,
    l: f64,
    cw: f64,
    load: Load,
    vol_pot: f64,
    vol_rot: f64,
    tone_pot: f64,
    tone_rot: f64,
    ct: f64,
) -> C {
    let s = C(0.0, 2.0 * PI * f);
    let frac = |p: f64, rot: f64| f64::from(Taper::Audio.fraction(rot as f32)) * p;
    let g = |ohm: f64| C(1.0 / ohm.max(1.0), 0.0);
    let g_hv = g(vol_pot * (1.0 - f64::from(Taper::Audio.fraction(vol_rot as f32))));
    let g_v = g(frac(vol_pot, vol_rot));
    let g_t = g(frac(tone_pot, tone_rot));
    let g_r = C(1.0 / r, 0.0);
    let one = C(1.0, 0.0);
    let zl = C(1.0, 0.0) / (s * C(l, 0.0)); // 1 / (s L)
    let c_t = s * C(ct, 0.0);
    let c_o = s * C(f64::from(load.cable_f + load.amp_c_f), 0.0);
    let c_w = s * C(cw, 0.0);
    let g_amp = C(1.0 / f64::from(load.amp_r_ohm), 0.0);
    // unknowns: V_m, V_h, V_t, V_o
    let a = [
        [g_r + zl, C(0.0, 0.0) - zl, C(0.0, 0.0), C(0.0, 0.0)],
        [C(0.0, 0.0) - zl, zl + c_w + g_hv + g_t, C(0.0, 0.0) - g_t, C(0.0, 0.0) - g_hv],
        [C(0.0, 0.0), C(0.0, 0.0) - g_t, g_t + c_t, C(0.0, 0.0)],
        [C(0.0, 0.0), C(0.0, 0.0) - g_hv, C(0.0, 0.0), g_hv + c_o + g_amp + g_v],
    ];
    let b = [g_r * one, C(0.0, 0.0), C(0.0, 0.0), C(0.0, 0.0)];
    solve(a, b)[3]
}

/// The Precision's network as the stage builds it: the coil's values and the controls.
fn circuit(vol: f32, tone: f32, load: Load) -> PickupCircuit {
    let p = precision_params();
    let el: [CoilElectrical; MAX_COILS] = core::array::from_fn(|c| p.coils[c].electrical);
    let pol: [f32; MAX_COILS] = core::array::from_fn(|c| p.coils[c].string_sign());
    let ctl =
        WiringControls { switch: 0, volume: [vol; 4], tone: [tone; 4], mode_override: [None; 4], blend: [1.0; 4] };
    let mut c = PickupCircuit::new(48_000.0);
    c.set(&el, &pol, &p.wiring, &ctl, &load);
    c
}

/// The peak frequency and the -3 dB Q of a response on a log grid.
fn peak_and_q(h: impl Fn(f64) -> f64) -> (f64, f64) {
    let mut grid = Vec::new();
    let mut f = 20.0f64;
    while f < 20_000.0 {
        grid.push((f, h(f)));
        f *= 1.0005;
    }
    let (i0, &(f0, m0)) = grid.iter().enumerate().max_by(|a, b| a.1.1.total_cmp(&b.1.1)).unwrap();
    let half = m0 / 2f64.sqrt();
    let lo = grid[..i0].iter().rev().find(|(_, m)| *m < half).map_or(20.0, |x| x.0);
    let hi = grid[i0..].iter().find(|(_, m)| *m < half).map_or(20_000.0, |x| x.0);
    (f0, f0 / (hi - lo))
}

/// The component table's pair: DCR, inductance and terminal capacitance (SI), the values the network is built from.
fn precision_el() -> (f64, f64, f64) {
    let d = PRECISION_SPLIT_COIL.try_resolve().expect("resolves");
    (f64::from(d.dcr_ohm), f64::from(d.inductance_h), f64::from(d.capacitance_pf) * 1e-12)
}

#[test]
fn precision_network_matches_the_nodal_solution_across_the_band() {
    let load = Load::STANDARD;
    let (r, l, cw) = precision_el();
    let (vp, tp, tc) =
        (f64::from(PRECISION_VOLUME_OHM), f64::from(PRECISION_TONE_OHM), f64::from(PRECISION_TONE_CAP_F));
    for (vol, tone) in [(1.0f32, 1.0f32), (1.0, 0.0), (0.5, 0.7)] {
        let c = circuit(vol, tone, load);
        let mut worst: f64 = 0.0;
        let mut f = 20.0;
        while f < 20_000.0 {
            // the circuit's response sums the EMF weights of the series pair (2 coils, string sign +1 each): e = 2
            let want = 2.0 * analytic(f, r, l, cw, load, vp, f64::from(vol), tp, f64::from(tone), tc).abs();
            let got = c.response(f);
            worst = worst.max((got / want - 1.0).abs());
            f *= 1.01;
        }
        println!("vol {vol} tone {tone}: worst relative error vs the nodal solution {worst:.2e}");
        assert!(worst < 1e-6, "vol {vol} tone {tone}: {worst}");
    }
}

#[test]
fn precision_peak_frequency_and_q_with_volume_10_and_tone_10_and_0() {
    let load = Load::STANDARD;
    let (r, l, cw) = precision_el();
    // the undamped LC resonance of the coil with its capacitances (no load resistance), for the expectation
    let c_tot = cw + f64::from(load.cable_f + load.amp_c_f);
    let (vp, tp, tc) =
        (f64::from(PRECISION_VOLUME_OHM), f64::from(PRECISION_TONE_OHM), f64::from(PRECISION_TONE_CAP_F));
    let lc = 1.0 / (2.0 * PI * (l * c_tot).sqrt());
    for (tone, label) in [(1.0f32, "tone 10"), (0.0, "tone 0")] {
        let an = |f: f64| analytic(f, r, l, cw, load, vp, 1.0, tp, f64::from(tone), tc).abs();
        let (f_an, q_an) = peak_and_q(an);
        let c = circuit(1.0, tone, load);
        let (f_c, q_c) = peak_and_q(|f| c.response(f) / 2.0);
        println!("{label}: nodal peak {f_an:.1} Hz Q {q_an:.2}; circuit peak {f_c:.1} Hz Q {q_c:.2}; LC {lc:.1} Hz");
        assert!((f_c / f_an - 1.0).abs() < 1e-3, "{label}: peak {f_c} vs {f_an}");
        assert!((q_c / q_an - 1.0).abs() < 1e-3, "{label}: Q {q_c} vs {q_an}");
        if tone > 0.5 {
            // the 250k tone pot with the 0.1 uF cap and the 250k volume load the hot node: the peak sits about 20 %
            // below the bare LC resonance
            assert!((f_an / lc - 1.0).abs() < 0.30, "tone 10 peak {f_an} vs the LC {lc}");
            // the source's 10.5 kOhm and the 500k tone and volume loads (about 330 kOhm and 200 kOhm in parallel with
            // the cable) make it a broad peak: Q near 1.5, checked against the nodal solution above
            assert!(q_an > 0.3 && q_an < 1.5, "a loaded P-bass peak: Q {q_an}");
        } else {
            // the tone cap across the hot node pulls the peak down to a few hundred hertz
            assert!(f_an < 1000.0 && q_an < 1.0, "tone 0: a low, damped peak: {f_an} Hz Q {q_an}");
            println!(
                "tone 0 curve |H| at 100/200/500/1000/2000 Hz: {:?}",
                [100.0, 200.0, 500.0, 1000.0, 2000.0].map(|f| c.response(f) / 2.0)
            );
        }
    }
}

#[test]
fn volume_pot_turns_the_peak_down_and_the_treble_with_it() {
    let load = Load::STANDARD;
    let full = circuit(1.0, 1.0, load);
    let low = circuit(0.2, 1.0, load);
    let g = |c: &PickupCircuit| c.response(2_000.0) / c.response(100.0);
    assert!(g(&low) < g(&full), "less volume, less treble");
    assert!(low.response(100.0) < full.response(100.0));
}

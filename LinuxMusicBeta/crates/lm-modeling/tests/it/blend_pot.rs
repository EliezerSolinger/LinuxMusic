//! The balance (blend) pot: a dual gang, each gang a resistance in series with its pickup (docs/baixo-lm-models.md 8,
//! the SR506's balancer), against an independent nodal solve written out here (it does not reuse the network code).
//! The master volume is one pot after both pickups; the balance never loads the output, so at either end of its
//! travel one pickup plays whole and the other is cut.

use core::f64::consts::PI;
use lm_modeling::pickup::circuit::{
    CoilElectrical, Load, PickupCircuit, Taper, WiringControls, WiringSchematic, blend_resistance,
};
use lm_modeling::pickup::presets::JAZZ_WIRING;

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
    fn re(x: f64) -> C {
        C(x, 0.0)
    }
}

/// Solve `a x = b` (complex, Gaussian elimination with partial pivoting).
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

/// Admittance `y` between nodes `a` and `b` (`None` is ground).
fn stamp<const N: usize>(m: &mut [[C; N]; N], a: Option<usize>, b: Option<usize>, y: C) {
    if let Some(a) = a {
        m[a][a] = m[a][a] + y;
    }
    if let Some(b) = b {
        m[b][b] = m[b][b] + y;
    }
    if let (Some(a), Some(b)) = (a, b) {
        m[a][b] = m[a][b] - y;
        m[b][a] = m[b][a] - y;
    }
}

fn jw(f: f64) -> C {
    C(0.0, 2.0 * PI * f)
}

fn audio_fraction(rot: f64) -> f64 {
    f64::from(Taper::Audio.fraction(rot as f32))
}

/// Cable and amplifier at the output node.
fn load_admittance(f: f64, load: &Load) -> C {
    C::re(1.0 / f64::from(load.amp_r_ohm)) + jw(f) * C::re(f64::from(load.cable_f + load.amp_c_f))
}

/// One single coil (R, L, winding C) with its EMF of 1 V.
struct Coil {
    r: f64,
    l: f64,
    c: f64,
}

const POT: f64 = 250e3;

fn coils() -> [Coil; 2] {
    [Coil { r: 9_500.0, l: 5.5, c: 120e-12 }, Coil { r: 9_100.0, l: 5.2, c: 120e-12 }]
}

/// Two coils, each behind its balance gang `gangs` (ohms in series), into one master volume (`master` rotation).
/// Nodes: 0 m1, 1 w1, 2 m2, 3 w2, 4 hot, 5 out.
fn nodal(f: f64, gangs: [f64; 2], master: f64, load: &Load) -> C {
    let mut m = [[C(0.0, 0.0); 6]; 6];
    let mut i = [C(0.0, 0.0); 6];
    // (a coil with no gang in front of it has its winding node on the master pot's hot node itself)
    let (mids, ws) = ([0usize, 2], [if gangs[0] > 0.0 { 1usize } else { 4 }, if gangs[1] > 0.0 { 3usize } else { 4 }]);
    for (k, c) in coils().iter().enumerate() {
        let (mid, w) = (mids[k], ws[k]);
        let g_r = C::re(1.0 / c.r);
        stamp(&mut m, Some(mid), None, g_r);
        i[mid] = i[mid] + g_r;
        stamp(&mut m, Some(mid), Some(w), C::re(1.0) / (jw(f) * C::re(c.l)));
        stamp(&mut m, Some(w), None, jw(f) * C::re(c.c));
        if gangs[k] > 0.0 {
            stamp(&mut m, Some(w), Some(4), C::re(1.0 / gangs[k]));
        }
    }
    // (the unused winding nodes of a coil with no gang stay out of the solve: a leak keeps the matrix regular)
    for n in [1usize, 3] {
        stamp(&mut m, Some(n), None, C::re(1.0e-12));
    }
    let top = POT * (1.0 - audio_fraction(master));
    let bottom = POT * audio_fraction(master);
    stamp(&mut m, Some(4), Some(5), C::re(1.0 / top.max(1.0)));
    stamp(&mut m, Some(5), None, C::re(1.0 / bottom.max(1.0)));
    stamp(&mut m, Some(5), None, load_admittance(f, load));
    solve(m, i)[5]
}

/// The two-humbucker-style wiring of the test: both units on the one master volume, no tone.
fn wiring() -> WiringSchematic {
    let mut w = JAZZ_WIRING;
    w.units[1].volume = 0;
    w.units[0].tone = None;
    w.units[1].tone = None;
    w.n_tones = 0;
    w.n_volumes = 1;
    w
}

fn circuit(master: f32, blend: [f32; 2]) -> PickupCircuit {
    let mut c = PickupCircuit::new(48_000.0);
    let k = coils();
    let el = [
        CoilElectrical::new(k[0].r as f32, k[0].l as f32, k[0].c as f32),
        CoilElectrical::new(k[1].r as f32, k[1].l as f32, k[1].c as f32),
        CoilElectrical::new(1.0, 1e-3, 0.0),
        CoilElectrical::new(1.0, 1e-3, 0.0),
    ];
    let ctl =
        WiringControls { volume: [master; 4], blend: [blend[0], blend[1], 1.0, 1.0], ..WiringControls::default() };
    c.set(&el, &[1.0; 4], &wiring(), &ctl, &Load::STANDARD);
    c
}

#[test]
fn the_balance_gangs_match_the_nodal_solve_at_every_setting() {
    let load = Load::STANDARD;
    for (master, blend) in [
        (1.0f32, [1.0f32, 1.0f32]),
        (1.0, [1.0, 0.7]),
        (0.6, [0.3, 1.0]),
        (1.0, [1.0, 0.0]),
        (0.8, [0.0, 1.0]),
        (0.5, [0.5, 0.9]),
    ] {
        let c = circuit(master, blend);
        let gangs = [
            if blend[0] < 1.0 { blend_resistance(blend[0]) } else { 0.0 },
            if blend[1] < 1.0 { blend_resistance(blend[1]) } else { 0.0 },
        ];
        for f in [60.0, 200.0, 800.0, 2_500.0, 6_000.0, 12_000.0] {
            let solved = nodal(f, gangs, f64::from(master), &load).abs();
            let closed = c.response(f);
            let rel = (closed - solved).abs() / solved.max(1e-12);
            assert!(rel < 2e-3, "{master} {blend:?} at {f} Hz: closed {closed} vs solved {solved}");
        }
    }
}

#[test]
fn the_ends_of_the_balance_play_one_pickup_whole_and_never_short_the_output() {
    let both = circuit(1.0, [1.0, 1.0]).response(800.0);
    let neck_only = circuit(1.0, [0.0, 1.0]).response(800.0);
    let bridge_only = circuit(1.0, [1.0, 0.0]).response(800.0);
    // (each end is a normal level: about half of both, the other pickup being cut, never a short)
    assert!(neck_only > 0.3 * both && bridge_only > 0.3 * both, "{both} {neck_only} {bridge_only}");
    assert!(neck_only < 1.5 * both && bridge_only < 1.5 * both);
    // the cut pickup is down at least 40 dB: the sum of the two ends is the centre's
    let cut = circuit(1.0, [0.0, 0.0]).response(800.0);
    assert!(cut < 0.01 * both, "everything cut is silent: {cut}");
}

#[test]
fn the_balance_sweep_is_smooth_and_monotone_on_each_side() {
    // rotation of the far gang from 1 (centre) to 0 (end): the output moves a little at a time
    let level = |p: f32| circuit(1.0, [p, 1.0]).response(800.0);
    let mut last = level(1.0);
    let mut worst = 0.0f64;
    for k in 1..=100 {
        let p = 1.0 - k as f32 / 100.0;
        let now = level(p);
        worst = worst.max((now - last).abs() / last.max(1e-12));
        assert!(now <= last * 1.01 + 1e-9 || p < 0.01, "monotone at {p}: {now} after {last}");
        last = now;
    }
    assert!(worst < 0.25, "the largest step of a hundred is {worst}");
}

//! The Jazz Bass's one shared tone (volume, volume, tone; docs/baixo-lm-models.md 1) and the passive bass cut, against
//! an independent nodal solve written out here (it does not reuse the network code): the closed-form response of
//! `PickupCircuit::response` must equal the solved output node at every frequency and control setting.
//!
//! The solve is Norton-equivalent per coil: the EMF `e = 1` behind the coil's DC resistance is a current `e / R` into
//! the coil's first node; the inductance, the winding capacitance, each volume pot (its top leg to the output node,
//! its bottom leg to ground), the shared tone (pot to the output node, cap to ground) and the load (cable and amplifier
//! capacitance, amplifier resistance) are admittances. Both coils are sources at once, so the output is the sum.

use core::f64::consts::PI;
use lm_modeling::pickup::circuit::{
    BassCut, CoilElectrical, Load, MAX_UNITS, MAX_VOLUMES, PickupCircuit, PotSpec, SwitchPosition, Taper, ToneSpec,
    UnitHookup, UnitSpec, WiringControls, WiringSchematic,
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

/// One single coil (R, L, winding C) with its EMF of 1 V, as a Norton source into its first node.
struct Coil {
    r: f64,
    l: f64,
    c: f64,
}

/// The Jazz Bass's volume-volume-tone network, solved at `f`. Nodes: 0 m1, 1 h1, 2 m2, 3 h2, 4 out, 5 tone.
fn jazz_nodal(f: f64, coils: [Coil; 2], vol_pots: [(f64, f64); 2], tone_pot: (f64, f64), load: &Load) -> C {
    let mut m = [[C(0.0, 0.0); 6]; 6];
    let mut i = [C(0.0, 0.0); 6];
    let (mids, hots) = ([0usize, 2], [1usize, 3]);
    let out = Some(4);
    for (k, c) in coils.iter().enumerate() {
        let (mid, hot) = (mids[k], hots[k]);
        // EMF 1 V behind R: Norton current 1/R into the mid node, admittance 1/R to ground
        let g_r = C::re(1.0 / c.r);
        stamp(&mut m, Some(mid), None, g_r);
        i[mid] = i[mid] + g_r;
        stamp(&mut m, Some(mid), Some(hot), C::re(1.0) / (jw(f) * C::re(c.l)));
        stamp(&mut m, Some(hot), None, jw(f) * C::re(c.c));
        // the volume pot: its top leg hot to out, its bottom leg out to ground
        let (total, rot) = vol_pots[k];
        let top = total * (1.0 - audio_fraction(rot));
        let bottom = total * audio_fraction(rot);
        stamp(&mut m, Some(hot), out, C::re(1.0 / top.max(1.0)));
        stamp(&mut m, out, None, C::re(1.0 / bottom.max(1.0)));
    }
    // the shared tone: pot from out to the tone node, cap from the tone node to ground
    let (tone_total, tone_rot) = tone_pot;
    stamp(&mut m, out, Some(5), C::re(1.0 / (tone_total * audio_fraction(tone_rot)).max(1.0)));
    stamp(&mut m, Some(5), None, jw(f) * C::re(JAZZ_TONE_CAP));
    stamp(&mut m, out, None, load_admittance(f, load));
    let x = solve(m, i);
    x[4]
}

const JAZZ_TONE_CAP: f64 = 0.047e-6;
const JAZZ_POT: f64 = 250e3;

fn jazz_coils() -> [Coil; 2] {
    [Coil { r: 7_500.0, l: 3.35, c: 110e-12 }, Coil { r: 7_250.0, l: 3.2, c: 110e-12 }]
}

fn jazz_circuit(ctl: &WiringControls) -> PickupCircuit {
    let mut c = PickupCircuit::new(48_000.0);
    let coils = jazz_coils();
    let el = [
        CoilElectrical::new(coils[0].r as f32, coils[0].l as f32, coils[0].c as f32),
        CoilElectrical::new(coils[1].r as f32, coils[1].l as f32, coils[1].c as f32),
        CoilElectrical::new(1.0, 1e-3, 0.0),
        CoilElectrical::new(1.0, 1e-3, 0.0),
    ];
    c.set(&el, &[1.0; 4], &JAZZ_WIRING, ctl, &Load::STANDARD);
    c
}

#[test]
fn the_jazz_shared_tone_matches_the_nodal_solve_at_every_setting() {
    let load = Load::STANDARD;
    let settings = [(1.0f32, 1.0f32, 1.0f32), (0.6, 0.3, 0.4), (0.2, 0.9, 0.0), (0.0, 0.0, 0.7)];
    for (v1, v2, t) in settings {
        let ctl = WiringControls {
            switch: 0,
            volume: [v1, v2, 1.0, 1.0],
            tone: [t, 1.0, 1.0, 1.0],
            mode_override: [None; MAX_UNITS],
            blend: [1.0; MAX_UNITS],
        };
        let circuit = jazz_circuit(&ctl);
        for f in [60.0, 200.0, 800.0, 2_500.0, 6_000.0, 12_000.0] {
            let solved = jazz_nodal(
                f,
                jazz_coils(),
                [(JAZZ_POT, f64::from(v1)), (JAZZ_POT, f64::from(v2))],
                (JAZZ_POT, f64::from(t)),
                &load,
            )
            .abs();
            let closed = circuit.response(f);
            let rel = (closed - solved).abs() / solved.max(1e-12);
            assert!(rel < 1e-3, "settings {v1} {v2} {t} at {f} Hz: closed {closed} vs solved {solved}");
        }
    }
}

#[test]
fn the_shared_tone_rolls_off_the_top_and_the_volumes_both_feed_the_one_tone() {
    // tone open against tone closed: the treble is well above the closed tone's
    let open = jazz_circuit(&WiringControls { tone: [1.0; 4], ..WiringControls::default() });
    let closed = jazz_circuit(&WiringControls { tone: [0.0; 4], ..WiringControls::default() });
    assert!(open.response(3_000.0) > 2.0 * closed.response(3_000.0), "the tone cuts the top");
    // at half volumes the same holds: the tone sits behind the sum of both pickups
    let half_open = jazz_circuit(&WiringControls { volume: [0.5, 0.5, 1.0, 1.0], ..WiringControls::default() });
    let half_closed =
        jazz_circuit(&WiringControls { volume: [0.5, 0.5, 1.0, 1.0], tone: [0.0; 4], ..WiringControls::default() });
    assert!(half_open.response(3_000.0) > 1.5 * half_closed.response(3_000.0));
}

/// A test schematic: one single coil, one volume, a passive bass cut, in circuit in position 1 only.
fn bass_cut_schematic() -> WiringSchematic {
    let unit = UnitSpec { first_coil: 0, n_coils: 1, mutual_k: 0.0, volume: 0, tone: None };
    let pot = PotSpec { ohms: JAZZ_POT as f32, taper: Taper::Audio, bleed: None };
    let off =
        SwitchPosition { units: [UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF], bass_cut: false };
    let on = SwitchPosition { bass_cut: true, ..off };
    let none = SwitchPosition { units: [UnitHookup::OFF; MAX_UNITS], bass_cut: false };
    let tone = ToneSpec { pot_ohms: 1.0, taper: Taper::Linear, cap_f: 1e-9, on_sum: false };
    let mut positions = [none; 8];
    positions[0] = off;
    positions[1] = on;
    let mut units = [unit; MAX_UNITS];
    units[0] = unit;
    let mut volumes = [pot; MAX_VOLUMES];
    volumes[0] = pot;
    WiringSchematic {
        n_units: 1,
        units,
        n_positions: 2,
        positions,
        n_volumes: 1,
        volumes,
        n_tones: 0,
        tones: [tone; 4],
        bass_cut: Some(BassCut { cap_f: 0.01e-6, shunt_ohm: 100e3 }),
    }
}

/// The same network solved by hand: nodes 0 m, 1 h, 2 out (the volume's wiper node), 3 the load node behind the cut.
fn bass_cut_nodal(f: f64, cut_in: bool, rot: f64, load: &Load) -> C {
    let mut m = [[C(0.0, 0.0); 4]; 4];
    let mut i = [C(0.0, 0.0); 4];
    let coil = Coil { r: 7_500.0, l: 3.35, c: 110e-12 };
    let g_r = C::re(1.0 / coil.r);
    stamp(&mut m, Some(0), None, g_r);
    i[0] = i[0] + g_r;
    stamp(&mut m, Some(0), Some(1), C::re(1.0) / (jw(f) * C::re(coil.l)));
    stamp(&mut m, Some(1), None, jw(f) * C::re(coil.c));
    let top = JAZZ_POT * (1.0 - audio_fraction(rot));
    let bottom = JAZZ_POT * audio_fraction(rot);
    stamp(&mut m, Some(1), Some(2), C::re(1.0 / top.max(1.0)));
    stamp(&mut m, Some(2), None, C::re(1.0 / bottom.max(1.0)));
    if cut_in {
        // the series cap from the summed node to the load node: admittance j w C
        stamp(&mut m, Some(2), Some(3), jw(f) * C::re(0.01e-6));
        stamp(&mut m, Some(3), None, C::re(1.0 / 100e3));
        stamp(&mut m, Some(3), None, load_admittance(f, load));
    } else {
        stamp(&mut m, Some(2), None, load_admittance(f, load));
        // the load node is unconnected when the cut is out: a 1 S leak keeps the system regular (its value is unused)
        stamp(&mut m, Some(3), None, C::re(1.0));
    }
    let x = solve(m, i);
    if cut_in { x[3] } else { x[2] }
}

#[test]
fn the_passive_bass_cut_is_a_first_order_high_pass_matching_the_nodal_solve() {
    let load = Load::STANDARD;
    let sch = bass_cut_schematic();
    for (cut_in, pos) in [(false, 0u8), (true, 1u8)] {
        let mut c = PickupCircuit::new(48_000.0);
        let el = [
            CoilElectrical::new(7_500.0, 3.35, 110e-12),
            CoilElectrical::new(1.0, 1e-3, 0.0),
            CoilElectrical::new(1.0, 1e-3, 0.0),
            CoilElectrical::new(1.0, 1e-3, 0.0),
        ];
        let ctl = WiringControls { switch: pos, ..WiringControls::default() };
        c.set(&el, &[1.0; 4], &sch, &ctl, &load);
        for f in [30.0, 80.0, 150.0, 400.0, 1_500.0, 6_000.0] {
            let closed = c.response(f);
            let solved = bass_cut_nodal(f, cut_in, 1.0, &load).abs();
            let rel = (closed - solved).abs() / solved.max(1e-12);
            assert!(rel < 1e-3, "cut {cut_in} at {f} Hz: closed {closed} vs solved {solved}");
        }
    }
    // the cut takes the bass out and leaves the treble alone
    let cut = |f: f64| bass_cut_nodal(f, true, 1.0, &load).abs();
    let flat = |f: f64| bass_cut_nodal(f, false, 1.0, &load).abs();
    assert!(cut(40.0) / flat(40.0) < 0.25, "40 Hz cut {}", cut(40.0) / flat(40.0));
    // the 100 kOhm shunt loads the high-impedance pickup at the top as well: about half the level at 3 kHz (the
    // pickup's reactance at 3 kHz is some 60 kOhm), so a passive cut costs treble too
    let top = cut(3_000.0) / flat(3_000.0);
    assert!(top > 0.4 && top < 0.6, "treble with the shunt: {top}");
}

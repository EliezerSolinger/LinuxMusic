//! The nonlinear parts of [`super::Circuit`] and their library, with the same equations written for ngspice in
//! [`spice_library`].

use super::fast::{exp, ln};
use crate::math::atan;
use crate::tube::{Current, Triode};

/// A pentode, after Norman Koren ("Improved VT models for SPICE simulations", 1996): the plate current
/// 2 E1^ex / kg1 atan(Vpk / kvb), E1 = Vg2k / kp ln(1 + exp(kp (1 / mu + Vg1k / Vg2k))), and the screen current
/// (Vg1k + Vg2k / mu)^1.5 / kg2; the control grid draws current as a triode's (Dempwolf and Zölzer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pentode {
    pub mu: f64,
    pub ex: f64,
    pub kg1: f64,
    pub kg2: f64,
    pub kp: f64,
    pub kvb: f64,
    /// F, grid to cathode (input) and plate to cathode (output)
    pub grid_to_cathode: f64,
    pub plate_to_cathode: f64,
    pub grid_to_plate: f64,
}

/// The pentode's three currents (grid, screen, plate) and their derivatives by Vg1k, Vg2k and Vpk
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PentodeCurrents {
    pub grid: f64,
    pub screen: f64,
    pub plate: f64,
    /// d(grid, screen, plate) / d(vg1k, vg2k, vpk)
    pub jacobian: [[f64; 3]; 3],
}

impl Pentode {
    pub fn currents(&self, vg1k: f64, vg2k: f64, vpk: f64) -> PentodeCurrents {
        let mut c = PentodeCurrents::default();
        let grid = grid_current(vg1k);
        c.grid = grid.value;
        c.jacobian[0][0] = grid.by_grid;

        if vg2k > 1e-6 {
            // The screen
            let s = vg2k / self.mu + vg1k;
            if s > 0.0 {
                let root = s.sqrt();
                c.screen = s * root / self.kg2;
                let by_s = 1.5 * root / self.kg2;
                c.jacobian[1][0] = by_s;
                c.jacobian[1][1] = by_s / self.mu;
            }
            // The plate
            let x = self.kp * (1.0 / self.mu + vg1k / vg2k);
            let (soft, sigma) = softplus_logistic(x);
            let e1 = vg2k / self.kp * soft;
            if e1 > 1e-12 && vpk > 0.0 {
                let knee = atan(vpk / self.kvb);
                let power = exp((self.ex - 1.0) * ln(e1));
                let base = 2.0 * power * e1 / self.kg1;
                c.plate = base * knee;
                let by_e1 = 2.0 * self.ex * power / self.kg1 * knee;
                let e1_by_g1 = sigma;
                let e1_by_g2 = soft / self.kp - vg1k / vg2k * sigma;
                c.jacobian[2][0] = by_e1 * e1_by_g1;
                c.jacobian[2][1] = by_e1 * e1_by_g2;
                c.jacobian[2][2] = base / (self.kvb * (1.0 + (vpk / self.kvb) * (vpk / self.kvb)));
            }
        }
        c
    }
}

/// The triodes, by the name a netlist uses: Koren's parameters, and the datasheets' capacitances
pub const TRIODES: &[(&str, Triode)] = &[
    // Koren's
    (
        "12AX7",
        Triode {
            mu: 100.0,
            ex: 1.4,
            kg1: 1060.0,
            kp: 600.0,
            kvb: 300.0,
            grid_to_plate: 1.7e-12,
            grid_to_cathode: 1.6e-12,
        },
    ),
    (
        "12AU7",
        Triode {
            mu: 21.5,
            ex: 1.35,
            kg1: 1180.0,
            kp: 84.0,
            kvb: 300.0,
            grid_to_plate: 1.5e-12,
            grid_to_cathode: 1.6e-12,
        },
    ),
    (
        "12AT7",
        Triode {
            mu: 60.0,
            ex: 1.35,
            kg1: 460.0,
            kp: 300.0,
            kvb: 300.0,
            grid_to_plate: 1.5e-12,
            grid_to_cathode: 2.2e-12,
        },
    ),
    // Fitted to RCA's 12BH7A (250 V, -10.5 V: 11.5 mA, gm 3.1 mA/V, rp 5.3 k): 11.5 mA, 3.08 mA/V, 5.24 k
    (
        "12BH7",
        Triode {
            mu: 19.5,
            ex: 1.35,
            kg1: 929.5,
            kp: 84.0,
            kvb: 300.0,
            grid_to_plate: 2.6e-12,
            grid_to_cathode: 3.2e-12,
        },
    ),
    // The 6CG7 (the Altec 436C's output pair), fitted to the 6FQ7's data it shares (RCA/GE: 250 V, -8 V: 9 mA, gm
    // 2.6 mA/V, rp 7.7 k, mu 20): 8.99 mA, 2.60 mA/V, 7.62 k
    (
        "6CG7",
        Triode {
            mu: 20.0,
            ex: 1.35,
            kg1: 1720.0,
            kp: 205.0,
            kvb: 300.0,
            grid_to_plate: 4.0e-12,
            grid_to_cathode: 2.8e-12,
        },
    ),
    // The 6U8A's triode (medium mu), fitted to GE's 6U8A (125 V, -1 V: 13.5 mA, gm 7.5 mA/V, rp 5.3 k, mu 40) and
    // TungSol's 6U8 (150 V, 56 ohm: 18 mA, 8.5 mA/V, 5 k): 18.3 and 13.4 mA, 8.32 and 7.51 mA/V, 4.91 and 5.32 k
    // (tests/tube_6u8a.rs; the capacitances are the 6U8's). No plate curves were found: the shape is Koren's
    (
        "6U8A_T",
        Triode {
            mu: 52.6487,
            ex: 1.24616,
            kg1: 284.154,
            kp: 116.467,
            kvb: 1478.23,
            grid_to_plate: 1.8e-12,
            grid_to_cathode: 2.5e-12,
        },
    ),
];

/// A remote-cutoff triode's grid sections: (mu, kg1) each
pub type Sections = [(f64, f64); 3];

/// The remote-cutoff triodes, by the name a netlist uses: the tube's kp, kvb, ex and capacitances, and its sections
pub const REMOTE_TRIODES: &[(&str, Triode, Sections)] = &[
    // The 6386 (the Fairchild 670's): three sections fitted to GE's plate characteristics (ET-T1113, each section,
    // 2 to 20 mA from 0 to -50 V: 6.8 % rms) and its typical point (100 V, -1.92 V: 10.5 mA, gm 3.65 mA/V, rp 4.07 k
    // against 9.6 mA, 4.0, 4.25 k; gm 81 uS at -16 V against 100); `mu` is the sheet's 17, for reading only
    (
        "6386",
        Triode {
            mu: 17.0,
            ex: 2.0,
            kg1: 2233.9,
            kp: 114.35,
            kvb: 9270.3,
            grid_to_plate: 1.2e-12,
            grid_to_cathode: 2.0e-12,
        },
        [(32.027, 2233.9), (14.912, 11135.9), (4.9598, 306000.8)],
    ),
    // The 6BC8 (the Altec 436C's variable-mu pair: RCA's "medium-mu twin triode with semiremote-cutoff
    // characteristic"): no sheet with curves was at hand, so the sections are fitted to the 436C schematic's own
    // voltages: 3.4 mA a side at 65 V on the plate and -0.7 V (the schematic's 3.1), gm 3.9 mA/V (a 6BQ7A-like medium-mu
    // twin's 4 to 6), and with the grids at -30 V and the plates at 285 V (its "under 20 dB of compression") 0.13 mA and
    // the stage's gain 26 dB down. `mu` is for reading only
    (
        "6BC8",
        Triode {
            mu: 40.0,
            ex: 1.4,
            kg1: 481.5,
            kp: 100.0,
            kvb: 300.0,
            grid_to_plate: 1.5e-12,
            grid_to_cathode: 3.0e-12,
        },
        [(60.0, 481.5), (22.0, 7970.7), (6.0, 208804.1)],
    ),
];

/// The pentodes, by the name a netlist uses
pub const PENTODES: &[(&str, Pentode)] = &[
    // The 6AQ5 is a 6V6 in a miniature bulb: Koren's 6V6, with kg2 fitted to the 6AQ5's screen current (4.5 mA at
    // 250 V, 250 V, -12.5 V; 3 mA at 180 V, 180 V, -8.5 V); the plate current, 46 and 32 mA, is the datasheet's 45
    // and 29 mA
    (
        "6AQ5",
        Pentode {
            mu: 10.7,
            ex: 1.31,
            kg1: 1672.0,
            kg2: 7960.0,
            kp: 41.16,
            kvb: 12.7,
            grid_to_cathode: 7.6e-12,
            plate_to_cathode: 6.0e-12,
            grid_to_plate: 0.35e-12,
        },
    ),
    // The RCA BA-6A's tubes. The 6V6-GT is the 6AQ5's (its miniature twin: Koren's 6V6, with kg2 fitted)
    (
        "6V6GT",
        Pentode {
            mu: 10.7,
            ex: 1.31,
            kg1: 1672.0,
            kg2: 7960.0,
            kp: 41.16,
            kvb: 12.7,
            grid_to_cathode: 9.5e-12,
            plate_to_cathode: 7.5e-12,
            grid_to_plate: 0.7e-12,
        },
    ),
    // The 6J7, fitted to RCA's sharp-cutoff pentode data (250 V, 100 V, -3 V: 2.0 mA, 0.5 mA to the screen, gm 1.225 mA/V,
    // rp 1.5 M): 1.97 mA, 0.49 mA, 1.22 mA/V, 1.25 M
    (
        "6J7",
        Pentode {
            mu: 19.37,
            ex: 1.341,
            kg1: 4062.4,
            kg2: 6520.2,
            kp: 277.46,
            kvb: 36.94,
            grid_to_cathode: 7e-12,
            plate_to_cathode: 12e-12,
            grid_to_plate: 0.005e-12,
        },
    ),
    // The 6SK7 (a remote-cutoff pentode: three sections of different mu side by side, as the netlist's three tubes
    // 6SK7A, 6SK7B and 6SK7C in parallel), fitted to RCA's data (250 V, 100 V, -3 V: 9.2 mA, 2.6 mA to the screen, gm 2.0 mA/V,
    // rp 0.8 M) and to the shape of its remote cutoff (gm about 0.75 mA/V at -10 V, 0.12 at -20 V; no sheet with curves
    // was at hand: the shape is from memory of such curves, flagged in docs/analogicos.md): 9.55 mA, 2.58 mA, 1.96 mA/V,
    // 0.68 at -10 V, 0.05 at -20 V; rp 0.24 M (the sections' plate law is Koren's)
    (
        "6SK7A",
        Pentode {
            mu: 24.0,
            ex: 1.35,
            kg1: 4287.1,
            kg2: 45402.4,
            kp: 250.0,
            kvb: 40.0,
            grid_to_cathode: 2.0e-12,
            plate_to_cathode: 2.3e-12,
            grid_to_plate: 0.001e-12,
        },
    ),
    (
        "6SK7B",
        Pentode {
            mu: 8.0,
            ex: 1.35,
            kg1: 8351.9,
            kg2: 89562.6,
            kp: 250.0,
            kvb: 40.0,
            grid_to_cathode: 2.0e-12,
            plate_to_cathode: 2.3e-12,
            grid_to_plate: 0.001e-12,
        },
    ),
    (
        "6SK7C",
        Pentode {
            mu: 2.5,
            ex: 1.35,
            kg1: 222936.0,
            kg2: 101093.5,
            kp: 250.0,
            kvb: 40.0,
            grid_to_cathode: 2.0e-12,
            plate_to_cathode: 2.4e-12,
            grid_to_plate: 0.001e-12,
        },
    ),
    // The 6973 (the Fairchild 670's sidechain output pair), fitted to RCA's data: class A 250 V, 250 V, -15 V: 45 mA
    // (46), gm 4.80 mA/V (4.8), rp 73.0 k (73); the push-pull tables' rest currents, 30.6 mA at 350 V, 280 V, -22 V (29)
    // and 24.1 at 400 V, 290 V, -25 V (25); 0.1 mA at -40 V (0.1); kg2 between those points' screen currents
    (
        "6973",
        Pentode {
            mu: 8.7715,
            ex: 1.5079,
            kg1: 3334.0,
            kg2: 16000.0,
            kp: 61.215,
            kvb: 28.07,
            grid_to_cathode: 9.0e-12,
            plate_to_cathode: 6.0e-12,
            grid_to_plate: 0.4e-12,
        },
    ),
    // The 6U8A's pentode (a sharp-cutoff beam tetrode; the HG-2's PENTODE), fitted to GE's 6U8A (125 V, 110 V screen,
    // -1 V: 9.5 mA, 3.5 mA to the screen, gm 5.0 mA/V, rp 200 k) and TungSol's 6U8 (250 V, 110 V, 68 ohm: -0.92 V: 10 mA,
    // 3.5 mA, 5.2 mA/V, rp 400 k), exponent held at 1.5 and kp at 300 (the sheets cannot fix them): 10.2 and 9.3 mA,
    // 3.57 and 3.43 mA, 5.26 and 4.95 mA/V, rp 549 k and 145 k (the two sheets' rp differ by 2x: the atan law gives 3.8x
    // for the same voltages, so rp is +37 % and -27 %). No plate curves were found (tests/tube_6u8a.rs)
    (
        "6U8A_P",
        Pentode {
            mu: 28.7905,
            ex: 1.5,
            kg1: 1460.59,
            kg2: 1382.22,
            kp: 300.0,
            kvb: 16.8925,
            grid_to_cathode: 5.0e-12,
            plate_to_cathode: 2.6e-12,
            grid_to_plate: 0.01e-12,
        },
    ),
];

/// A triode's plate to cathode capacitance (F): the netlists' tubes share it
pub const TRIODE_PLATE_TO_CATHODE: f64 = 0.46e-12;

/// The triode's grid and plate currents and their derivatives: [`Triode::grid_current`] and
/// [`Triode::plate_current`], with the solver's fast exp and ln
#[inline]
pub(super) fn triode_currents(t: &Triode, vgk: f64, vpk: f64) -> (Current, Current) {
    let grid = grid_current(vgk);
    if vpk <= 0.0 {
        return (grid, Current::default());
    }
    (grid, koren_plate(t, t.mu, t.kg1, vgk, vpk))
}

/// A remote-cutoff triode's currents: its grid's sections (a variable-pitch grid is triodes of different mu side by
/// side) each Koren's plate law with its own mu and kg1, the tube's kp, kvb and ex, summed
#[inline]
pub(super) fn remote_triode_currents(t: &Triode, sections: &Sections, vgk: f64, vpk: f64) -> (Current, Current) {
    let grid = grid_current(vgk);
    if vpk <= 0.0 {
        return (grid, Current::default());
    }
    let mut plate = Current::default();
    for &(mu, kg1) in sections {
        let c = koren_plate(t, mu, kg1, vgk, vpk);
        plate.value += c.value;
        plate.by_grid += c.by_grid;
        plate.by_plate += c.by_plate;
    }
    (grid, plate)
}

/// Koren's plate current with @p mu and @p kg1, and its derivatives
#[inline]
fn koren_plate(t: &Triode, mu: f64, kg1: f64, vgk: f64, vpk: f64) -> Current {
    let root = (t.kvb + vpk * vpk).sqrt();
    let x = t.kp * (1.0 / mu + vgk / root);
    let (soft, sigma) = softplus_logistic(x);
    let e1 = vpk / t.kp * soft;
    if e1 <= 1e-12 {
        return Current::default();
    }
    let power = exp((t.ex - 1.0) * ln(e1));
    let value = 2.0 * power * e1 / kg1;
    let by_e1 = 2.0 * t.ex * power / kg1;
    let e1_by_grid = vpk * sigma / root;
    let e1_by_plate = soft / t.kp - vpk * vpk * vgk * sigma / (root * root * root);
    Current { value, by_grid: by_e1 * e1_by_grid, by_plate: by_e1 * e1_by_plate }
}

/// ln(1 + e^x) and its derivative, the logistic function, from one exponential
#[inline]
fn softplus_logistic(x: f64) -> (f64, f64) {
    if x > 36.0 {
        (x, 1.0)
    } else if x < -36.0 {
        let e = exp(x);
        (e, e)
    } else {
        let e = exp(x);
        let u = 1.0 + e;
        // ln(1 + e), accurate where e is small too
        (ln(u) - ((u - 1.0) - e) / u, e / u)
    }
}

/// Dempwolf and Zölzer's grid current, 6.06e-4 (ln(1 + e^(13.9 v)) / 13.9)^1.354 (crate::tube's), and its
/// derivative. Below -0.66 V (the grid's usual place) ln(1 + e) is e (1 - e / 2) within e^3 / 3 < 4e-13, so one
/// more exponential gives the power without a logarithm
#[inline]
fn grid_current(vgk: f64) -> Current {
    const G: f64 = 6.06e-4;
    const N: f64 = 1.354;
    const SHARPNESS: f64 = 13.9;
    const LN_SHARPNESS: f64 = 2.631_888_840_136_646;
    let x = SHARPNESS * vgk;
    if x < -700.0 {
        return Current::default();
    }
    if x < -9.2 {
        let e = exp(x);
        let value = G * exp(N * (x - LN_SHARPNESS - e / 2.0 - e * e / 8.0));
        return Current { value, by_grid: N * SHARPNESS * value * (1.0 - e / 2.0), by_plate: 0.0 };
    }
    let (soft, sigma) = softplus_logistic(x);
    let s = soft / SHARPNESS;
    let power = exp((N - 1.0) * ln(s));
    Current { value: G * power * s, by_grid: G * N * power * sigma, by_plate: 0.0 }
}

/// The same devices for ngspice: subcircuits whose behavioral sources compute the same equations
pub fn spice_library() -> String {
    let mut s = String::from("* lm-dsp circuit library\n");
    let grid = "6.06e-4*pwr(ln(1+exp(13.9*V(G,K)))/13.9,1.354)";
    for (name, t) in TRIODES {
        s += &format!(
            ".subckt {name} P G K\n\
             Bg G K I={grid}\n\
             Bp P K I=(V(P,K)>0) ? 2*pwr(max(V(P,K)/{kp}*ln(1+exp({kp}*(1/{mu}+V(G,K)/sqrt({kvb}+V(P,K)*V(P,K))))),1e-30),{ex})/{kg1} : 0\n\
             Cgp G P {cgp}\nCgk G K {cgk}\nCpk P K {cpk}\n.ends\n",
            kp = t.kp,
            mu = t.mu,
            kvb = t.kvb,
            ex = t.ex,
            kg1 = t.kg1,
            cgp = t.grid_to_plate,
            cgk = t.grid_to_cathode,
            cpk = TRIODE_PLATE_TO_CATHODE,
        );
    }
    for (name, t, sections) in REMOTE_TRIODES {
        s += &format!(".subckt {name} P G K\nBg G K I={grid}\n");
        for (k, (mu, kg1)) in sections.iter().enumerate() {
            s += &format!(
                "Bp{k} P K I=(V(P,K)>0) ? 2*pwr(max(V(P,K)/{kp}*ln(1+exp({kp}*(1/{mu}+V(G,K)/sqrt({kvb}+V(P,K)*V(P,K))))),1e-30),{ex})/{kg1} : 0\n",
                kp = t.kp,
                kvb = t.kvb,
                ex = t.ex,
            );
        }
        s += &format!(
            "Cgp G P {}\nCgk G K {}\nCpk P K {}\n.ends\n",
            t.grid_to_plate, t.grid_to_cathode, TRIODE_PLATE_TO_CATHODE
        );
    }
    for (name, t) in PENTODES {
        let grid = grid.replace("V(G,K)", "V(G1,K)");
        s += &format!(
            ".subckt {name} P G2 G1 K\n\
             Bg G1 K I={grid}\n\
             Bs G2 K I=(V(G2,K)/{mu}+V(G1,K)>0 && V(G2,K)>1e-6) ? pwr(V(G2,K)/{mu}+V(G1,K),1.5)/{kg2} : 0\n\
             Bp P K I=(V(G2,K)>1e-6 && V(P,K)>0) ? 2*pwr(max(V(G2,K)/{kp}*ln(1+exp({kp}*(1/{mu}+V(G1,K)/V(G2,K)))),1e-30),{ex})/{kg1}*atan(V(P,K)/{kvb}) : 0\n\
             Cgk G1 K {cgk}\nCpk P K {cpk}\nCgp G1 P {cgp}\n.ends\n",
            mu = t.mu,
            kg2 = t.kg2,
            kp = t.kp,
            ex = t.ex,
            kg1 = t.kg1,
            kvb = t.kvb,
            cgk = t.grid_to_cathode,
            cpk = t.plate_to_cathode,
            cgp = t.grid_to_plate,
        );
    }
    // The core: the flux integrated on a 1 F capacitor, and the saturation's excess magnetizing current drawn from it
    s += ".subckt CORE A B params: LM=1 PHIS=1\n\
          Gf 0 flux A B 1\nCf flux 0 1\nRf flux 0 1e12\n\
          Bm A B I=V(flux)*V(flux)*V(flux)/(PHIS*PHIS)/LM\n.ends\n";
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn derivative(f: impl Fn(f64) -> f64, x: f64) -> f64 {
        (f(x + 1e-6) - f(x - 1e-6)) / 2e-6
    }

    #[test]
    fn the_6aq5_meets_its_datasheet() {
        let t = PENTODES[0].1;
        let c = t.currents(-12.5, 250.0, 250.0);
        assert!((c.plate - 0.045).abs() < 0.002, "{}", c.plate);
        assert!((c.screen - 0.0045).abs() < 0.0002, "{}", c.screen);
        let gm = derivative(|v| t.currents(v, 250.0, 250.0).plate, -12.5);
        assert!((gm - 0.0041).abs() < 0.0004, "{gm}");
    }

    #[test]
    fn the_pentode_jacobian_is_its_derivative() {
        let t = PENTODES[0].1;
        let at = [-6.0, 200.0, 150.0];
        let c = t.currents(at[0], at[1], at[2]);
        for (port, row) in [(0, 0), (1, 0), (1, 1), (2, 0), (2, 1), (2, 2)] {
            let numeric = derivative(
                |x| {
                    let mut v = at;
                    v[row] = x;
                    let d = t.currents(v[0], v[1], v[2]);
                    [d.grid, d.screen, d.plate][port]
                },
                at[row],
            );
            let analytic = c.jacobian[port][row];
            assert!(
                (numeric - analytic).abs() <= 1e-6 * analytic.abs().max(1e-6),
                "{port} {row}: {numeric} {analytic}"
            );
        }
    }

    #[test]
    fn the_fast_triode_is_the_desk_s() {
        for (_, t) in TRIODES {
            for vgk in [-8.0, -2.0, -0.5, 0.0, 0.3, 1.0] {
                for vpk in [0.5, 20.0, 150.0, 300.0] {
                    let (g, p) = triode_currents(t, vgk, vpk);
                    let (g0, p0) = (t.grid_current(vgk), t.plate_current(vgk, vpk));
                    for (a, b) in [
                        (g.value, g0.value),
                        (g.by_grid, g0.by_grid),
                        (p.value, p0.value),
                        (p.by_grid, p0.by_grid),
                        (p.by_plate, p0.by_plate),
                    ] {
                        assert!((a - b).abs() <= 1e-12 * b.abs().max(1e-12), "{vgk} {vpk}: {a} {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_12bh7_meets_its_datasheet() {
        let t = TRIODES.iter().find(|(n, _)| *n == "12BH7").unwrap().1;
        assert!((t.plate_current(-10.5, 250.0).value - 0.0115).abs() < 0.0002);
        let gm = derivative(|v| t.plate_current(v, 250.0).value, -10.5);
        assert!((gm - 0.0031).abs() < 0.0001, "{gm}");
    }
}

#[cfg(test)]
mod bench {
    #[test]
    #[ignore]
    #[allow(clippy::print_stderr)]
    fn triode_speed() {
        let t = super::TRIODES[0].1;
        for _ in 0..3 {
            let now = std::time::Instant::now();
            let mut s = 0.0;
            for i in 0..2_000_000 {
                let v = -2.0 + (i % 1000) as f64 * 0.003;
                s += t.plate_current(v, 150.0).value + t.grid_current(v).value;
            }
            let libm = now.elapsed().as_nanos() as f64 / 2e6;
            let now = std::time::Instant::now();
            for i in 0..2_000_000 {
                let v = -2.0 + (i % 1000) as f64 * 0.003;
                let (g, p) = super::triode_currents(&t, v, 150.0);
                s += g.value + p.value;
            }
            let fast = now.elapsed().as_nanos() as f64 / 2e6;
            eprintln!("libm {libm:.1} ns, fast {fast:.1} ns ({s})");
        }
    }
}

/// A bipolar transistor, SPICE's Gummel-Poon model with what an audio circuit's transistor needs of it (its
/// saturation current, forward and reverse beta, forward Early voltage; ngspice's defaults for the rest: no series
/// resistances, no high injection, no junction capacitances, which the netlists give as capacitors): the base-emitter
/// and base-collector diodes, IS / BF (e^(Vbe/Vt) - 1) and IS / BR (e^(Vbc/Vt) - 1), and the transport current
/// IS (e^(Vbe/Vt) - e^(Vbc/Vt)) (1 - Vbc / VAF). A PNP is the same with every voltage and current reversed
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bjt {
    pub saturation: f64,
    pub forward_beta: f64,
    pub reverse_beta: f64,
    /// V; infinite: no Early effect
    pub early: f64,
    pub pnp: bool,
}

/// The currents of a [`Bjt`] (base to emitter, base to collector, collector to emitter) and their slopes by Vbe and
/// Vbc
pub(super) fn bjt_currents(t: &Bjt, vbe: f64, vbc: f64, vt: f64) -> ([f64; 3], [[f64; 2]; 3]) {
    let s = if t.pnp { -1.0 } else { 1.0 };
    let (v1, v2) = (s * vbe, s * vbc);
    let e1 = exp((v1 / vt).min(80.0));
    let e2 = exp((v2 / vt).min(80.0));
    let (d1, d2) = (e1 / vt, e2 / vt);
    let ibe = t.saturation / t.forward_beta * (e1 - 1.0);
    let ibc = t.saturation / t.reverse_beta * (e2 - 1.0);
    let early = if t.early.is_finite() { 1.0 - v2 / t.early } else { 1.0 };
    let transport = t.saturation * (e1 - e2);
    let ict = transport * early;
    let dict_dv1 = t.saturation * d1 * early;
    let dict_dv2 = -t.saturation * d2 * early - if t.early.is_finite() { transport / t.early } else { 0.0 };
    // (reversed voltages and currents: the slopes keep their signs)
    (
        [s * ibe, s * ibc, s * ict],
        [[t.saturation / t.forward_beta * d1, 0.0], [0.0, t.saturation / t.reverse_beta * d2], [dict_dv1, dict_dv2]],
    )
}

/// A junction field effect transistor, SPICE's Shichman-Hodges model (ngspice's level 1 with its default B of 1):
/// the channel, symmetric (its drain and source trade places when Vds goes negative, as a voltage-controlled resistor
/// needs), beta (Vgs - VTO) (2 Vds... ) in the linear region and beta (Vgs - VTO)^2 in saturation, both times
/// (1 + lambda Vds); and the gate's two diodes, IS (e^(V/Vt) - 1). A P channel is the same reversed
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jfet {
    pub beta: f64,
    pub threshold: f64,
    pub lambda: f64,
    pub saturation: f64,
    pub p_channel: bool,
}

/// The channel's current (from drain to source) for Vgs and Vds (normal mode, Vds >= 0), and its slopes by them
fn channel(t: &Jfet, vgs: f64, vds: f64) -> (f64, f64, f64) {
    let over = vgs - t.threshold;
    if over <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let lam = 1.0 + t.lambda * vds;
    if vds < over {
        let core = t.beta * vds * (2.0 * over - vds);
        (core * lam, 2.0 * t.beta * vds * lam, t.beta * (2.0 * over - 2.0 * vds) * lam + core * t.lambda)
    } else {
        let core = t.beta * over * over;
        (core * lam, 2.0 * t.beta * over * lam, core * t.lambda)
    }
}

/// The currents of a [`Jfet`] (gate to source, gate to drain, drain to source) and their slopes by Vgs and Vgd
pub(super) fn jfet_currents(t: &Jfet, vgs: f64, vgd: f64, vt: f64) -> ([f64; 3], [[f64; 2]; 3]) {
    let s = if t.p_channel { -1.0 } else { 1.0 };
    let (vgs, vgd) = (s * vgs, s * vgd);
    let egs = exp((vgs / vt).min(80.0));
    let egd = exp((vgd / vt).min(80.0));
    let vds = vgs - vgd;
    // Normal mode: by Vgs and Vds; inverse: the drain is the source, Id = -channel(Vgd, -Vds)
    let (id, by_gs, by_gd) = if vds >= 0.0 {
        let (i, g, d) = channel(t, vgs, vds);
        // Vds = Vgs - Vgd
        (i, g + d, -d)
    } else {
        let (i, g, d) = channel(t, vgd, -vds);
        // -channel(Vgd, Vgd - Vgs): by Vgs, d; by Vgd, -(g + d)
        (-i, d, -(g + d))
    };
    (
        [s * t.saturation * (egs - 1.0), s * t.saturation * (egd - 1.0), s * id],
        [[t.saturation * egs / vt, 0.0], [0.0, t.saturation * egd / vt], [by_gs, by_gd]],
    )
}

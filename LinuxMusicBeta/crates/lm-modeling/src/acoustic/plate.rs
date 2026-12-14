//! The acoustic body: plate modes, the air cavity and the back, as one passive mechanical system, and its
//! presets (docs 4.11, 4.14; the two-mass guitar model of Christensen & Vistisen 1980 is the first-order picture).
//!
//! Coordinates: `MAX_TOP` plate modes of the top (the first `n_top` are used), the air plug, and `MAX_BACK` back
//! modes. Each plate mode has a modal mass `m` (kg), a quality factor `Q`, the volume it displaces per unit of its
//! amplitude `sigma` (m^2) and how strongly the bridge drives it (`bridge`, dimensionless, 1 at the bridge point).
//! The cavity couples every plate and back mode to the plug through the volume change (see [`super::cavity`]).
//!
//! [`AcousticBody`] is a [`Body`]: the bridge force in, [`N_ZONES`] radiation zones out (pressure at 1 m per unit
//! volume acceleration, times `rho/(4 pi)`), and [`AcousticBody::bridge_velocity`] for the coupling stage. Zones:
//! 0 top plate low modes (dipole), 1 sound hole (monopole), 2 back (monopole), 3 top higher modes (diffuse).

use super::cavity::{Cavity, RHO_AIR};
use super::radiation::N_ZONES;
use super::state::{Discrete, Mechanics, N_DOF};
use crate::rate::{MAX_ZONES, SampleRate};
use crate::stage::{Body, Stage};

/// Plate modes of the top in the body (the first `n_top` are used).
pub const MAX_TOP: usize = 4;
/// Back modes in the body.
pub const MAX_BACK: usize = 3;
const _: () = assert!(MAX_TOP + 1 + MAX_BACK == N_DOF);

/// One plate (or back) mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateMode {
    /// Frequency with the cavity closed, Hz (0 = unused slot).
    pub freq_hz: f32,
    /// Quality factor (about 15-40 for a braced spruce top [guess from the literature range]).
    pub q: f32,
    /// Modal mass, kg.
    pub mass_kg: f32,
    /// Volume displaced per unit modal amplitude, m^2.
    pub sigma_m2: f32,
    /// Bridge drive of the mode (top modes; 0 for back modes).
    pub bridge: f32,
}

impl PlateMode {
    /// An unused slot.
    pub const NONE: Self = Self { freq_hz: 0.0, q: 1.0, mass_kg: 1.0, sigma_m2: 0.0, bridge: 0.0 };

    /// A mode from its frequency, Q, modal mass, volume sensitivity and bridge drive.
    pub const fn new(freq_hz: f32, q: f32, mass_kg: f32, sigma_m2: f32, bridge: f32) -> Self {
        Self { freq_hz, q, mass_kg, sigma_m2, bridge }
    }
}

/// The parameters of an acoustic body (a preset is one of these as a constant).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AcousticBodyParams {
    /// Top plate modes; the first `n_top` are used.
    pub top: [PlateMode; MAX_TOP],
    /// Number of top modes in use.
    pub n_top: u8,
    /// Back modes; the first `n_back` are used.
    pub back: [PlateMode; MAX_BACK],
    /// Number of back modes in use.
    pub n_back: u8,
    /// The air cavity.
    pub cavity: Cavity,
    /// Top modes at or above this frequency radiate as the diffuse zone (Hz).
    pub diffuse_from_hz: f32,
    /// Per-zone level (linear).
    pub zone_gain: [f32; N_ZONES],
    /// Back depth of the back zone, m (the zone layout uses it).
    pub back_depth_m: f32,
    /// Preset name.
    pub name: &'static str,
}

/// Mechanics of a body: the coordinate order is top modes `0..MAX_TOP`, the air plug `MAX_TOP`, back modes after.
pub fn mechanics(p: &AcousticBodyParams) -> (Mechanics, [f64; N_DOF]) {
    let mut m = Mechanics::default();
    let mut g = [0.0f64; N_DOF];
    let tau = core::f64::consts::TAU;
    let air = MAX_TOP;
    for i in 0..MAX_TOP {
        if i < p.n_top as usize {
            let s = &p.top[i];
            let w = tau * f64::from(s.freq_hz);
            m.mass[i] = f64::from(s.mass_kg).max(1e-9);
            m.stiff[i][i] = m.mass[i] * w * w;
            m.damp[i] = m.mass[i] * w / f64::from(s.q.max(0.5));
            m.force[i] = f64::from(s.bridge);
            g[i] = f64::from(s.sigma_m2);
        }
    }
    // the air plug: mass rho A L, its own stiffness comes only from the cavity term
    let c = &p.cavity;
    m.mass[air] = c.plug_mass().max(1e-12);
    let wh = tau * f64::from(c.helmholtz_hz());
    m.damp[air] = m.mass[air] * wh / f64::from(c.q.max(0.5));
    g[air] = -f64::from(c.hole_area_m2);
    for j in 0..MAX_BACK {
        let i = MAX_TOP + 1 + j;
        if j < p.n_back as usize {
            let s = &p.back[j];
            let w = tau * f64::from(s.freq_hz);
            m.mass[i] = f64::from(s.mass_kg).max(1e-9);
            m.stiff[i][i] = m.mass[i] * w * w;
            m.damp[i] = m.mass[i] * w / f64::from(s.q.max(0.5));
            g[i] = f64::from(s.sigma_m2);
        }
    }
    // the cavity: K += K_a g g^T
    let ka = c.stiffness();
    for i in 0..N_DOF {
        for j in 0..N_DOF {
            m.stiff[i][j] += ka * g[i] * g[j];
        }
    }
    (m, g)
}

/// The acoustic body stage.
#[derive(Clone, Debug)]
pub struct AcousticBody {
    sys: Discrete,
    zone_w: [[f64; N_DOF]; N_ZONES],
    bridge_w: [f64; N_DOF],
    v_bridge: f32,
    gain: [f32; N_ZONES],
    params: AcousticBodyParams,
}

impl AcousticBody {
    /// The bridge velocity of the last sample (m/s per N of force, the admittance's output; no feedthrough).
    pub fn bridge_velocity(&self) -> f32 {
        self.v_bridge
    }

    /// The bridge displacement of the last sample (the integral of [`Self::bridge_velocity`]; the energy the strings
    /// put in is `sum u (d[n+1] - d[n])`, which the passivity test checks).
    pub fn bridge_displacement(&self) -> f32 {
        let mut d = 0.0f64;
        for i in 0..N_DOF {
            d += self.bridge_w[i] * self.sys.displacement(i);
        }
        if d.is_finite() { d as f32 } else { 0.0 }
    }

    /// The preset's parameters.
    pub fn params(&self) -> &AcousticBodyParams {
        &self.params
    }

    fn design(&mut self, p: &AcousticBodyParams, rate: SampleRate) {
        let (mech, _) = mechanics(p);
        self.sys = Discrete::new(&mech, rate.hz_f64());
        // pressure at 1 m per unit volume acceleration: rho / (4 pi)
        let scale = RHO_AIR / (4.0 * core::f64::consts::PI);
        self.zone_w = [[0.0; N_DOF]; N_ZONES];
        self.bridge_w = [0.0; N_DOF];
        for i in 0..MAX_TOP {
            if i < p.n_top as usize {
                let s = &p.top[i];
                self.bridge_w[i] = f64::from(s.bridge);
                let sig = f64::from(s.sigma_m2) * scale;
                if s.freq_hz < p.diffuse_from_hz {
                    self.zone_w[0][i] = sig;
                } else {
                    self.zone_w[3][i] = sig;
                }
            }
        }
        self.zone_w[1][MAX_TOP] = -f64::from(p.cavity.hole_area_m2) * scale;
        for j in 0..MAX_BACK {
            if j < p.n_back as usize {
                self.zone_w[2][MAX_TOP + 1 + j] = f64::from(p.back[j].sigma_m2) * scale;
            }
        }
        for z in 0..N_ZONES {
            self.gain[z] = p.zone_gain[z];
        }
        self.params = *p;
    }
}

impl Stage for AcousticBody {
    type Params = AcousticBodyParams;

    fn new(p: &AcousticBodyParams, rate: SampleRate) -> Self {
        let (mech, _) = mechanics(p);
        let mut b = Self {
            sys: Discrete::new(&mech, rate.hz_f64()),
            zone_w: [[0.0; N_DOF]; N_ZONES],
            bridge_w: [0.0; N_DOF],
            v_bridge: 0.0,
            gain: [1.0; N_ZONES],
            params: *p,
        };
        b.design(p, rate);
        b
    }

    fn retune(&mut self, p: &AcousticBodyParams, rate: SampleRate) {
        // no allocation: the discrete system is stack data; the state carries over
        self.design(p, rate);
    }

    fn reset(&mut self) {
        self.sys.reset();
        self.v_bridge = 0.0;
    }
}

impl Body for AcousticBody {
    const ZONES: usize = N_ZONES;

    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]) {
        let u = if bridge.is_finite() { f64::from(bridge) } else { 0.0 };
        let mut acc = [0.0f64; N_DOF];
        self.sys.accelerations(u, &mut acc);
        let mut v = 0.0f64;
        for i in 0..N_DOF {
            v += self.bridge_w[i] * self.sys.velocity(i);
        }
        self.v_bridge = if v.is_finite() { v as f32 } else { 0.0 };
        *out = [0.0; MAX_ZONES];
        for z in 0..N_ZONES {
            let mut s = 0.0f64;
            for i in 0..N_DOF {
                s += self.zone_w[z][i] * acc[i];
            }
            let y = (s * f64::from(self.gain[z])) as f32;
            out[z] = if y.is_finite() { y } else { 0.0 };
        }
        self.sys.step(u);
    }

    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        for (b, o) in bridge.iter().zip(out.iter_mut()) {
            self.tick(*b, o);
        }
    }
}

/// Presets. Values are from the literature where a source gives them, else [guess] (marked per constant). The
/// classical guitar is tuned so the two coupled peaks fall near 100 Hz (lower, the air mode) and 200 Hz (upper, the
/// top's T1); the test `acoustic_two_mass` checks it.
pub mod presets {
    use super::*;

    const EMPTY: PlateMode = PlateMode::NONE;

    /// Classical guitar. Two-mass picture: Christensen & Vistisen 1980 (JASA 68(3)); A0 about 100 Hz and T(1,1)
    /// about 200 Hz for a classical guitar [Fletcher & Rossing, The Physics of Musical Instruments, 2nd ed., ch. 10,
    /// as recalled: verify]. The modal masses, Q and sigma values, the 0.0125 m^3 volume and the 98 mm hole are [guess].
    pub const CLASSICAL_GUITAR: AcousticBodyParams = AcousticBodyParams {
        top: [
            PlateMode::new(200.0, 25.0, 0.030, 0.020, 1.0),
            PlateMode::new(390.0, 30.0, 0.030, 0.006, 0.6),
            PlateMode::new(470.0, 30.0, 0.030, 0.010, 0.4),
            EMPTY,
        ],
        n_top: 3,
        back: [PlateMode::new(230.0, 20.0, 0.050, 0.015, 0.0), EMPTY, EMPTY],
        n_back: 1,
        cavity: Cavity { volume_m3: 0.0125, hole_area_m2: 0.00709, end_length_m: 0.128, q: 12.0 },
        diffuse_from_hz: 300.0,
        zone_gain: [1.0; N_ZONES],
        back_depth_m: 0.08,
        name: "classical guitar",
    };

    /// Steel-string dreadnought. Larger box and a stiffer top: the air mode falls to about 95 Hz and the top's T1
    /// rises toward 190-200 Hz [guess; Fletcher & Rossing give the classical picture only]. Volume 0.0175 m^3 and a
    /// 100 mm hole [guess].
    pub const DREADNOUGHT: AcousticBodyParams = AcousticBodyParams {
        top: [
            PlateMode::new(195.0, 20.0, 0.040, 0.030, 1.0),
            PlateMode::new(410.0, 25.0, 0.040, 0.008, 0.6),
            PlateMode::new(520.0, 25.0, 0.040, 0.012, 0.4),
            EMPTY,
        ],
        n_top: 3,
        back: [PlateMode::new(250.0, 18.0, 0.060, 0.020, 0.0), PlateMode::new(330.0, 18.0, 0.060, 0.010, 0.0), EMPTY],
        n_back: 2,
        cavity: Cavity { volume_m3: 0.0175, hole_area_m2: 0.00785, end_length_m: 0.1, q: 12.0 },
        diffuse_from_hz: 300.0,
        zone_gain: [1.0; N_ZONES],
        back_depth_m: 0.10,
        name: "steel-string dreadnought",
    };

    /// Upright (double) bass. Air mode about 70 Hz (Helmholtz of the two f-holes) and the top's first mode about
    /// 105 Hz, in the ranges of microphone-simulation.md 4.4 (practice, not a measurement) [guess]. Volume 0.08 m^3,
    /// two f-holes of 0.0025 m^2 in all [guess].
    pub const DOUBLE_BASS: AcousticBodyParams = AcousticBodyParams {
        top: [
            PlateMode::new(105.0, 15.0, 0.25, 0.10, 1.0),
            PlateMode::new(230.0, 20.0, 0.20, 0.03, 0.6),
            PlateMode::new(330.0, 20.0, 0.20, 0.02, 0.4),
            EMPTY,
        ],
        n_top: 3,
        back: [PlateMode::new(140.0, 15.0, 0.30, 0.06, 0.0), EMPTY, EMPTY],
        n_back: 1,
        cavity: Cavity { volume_m3: 0.08, hole_area_m2: 0.0025, end_length_m: 0.02, q: 10.0 },
        diffuse_from_hz: 250.0,
        zone_gain: [1.0; N_ZONES],
        back_depth_m: 0.20,
        name: "upright bass",
    };

    /// Mexican guitarron (six strings, a deep body with a V back). No published modal data was found [guess
    /// throughout]: a volume of 0.05 m^3, a 90 mm hole, an air mode near 85 Hz, the top near 150 Hz.
    pub const GUITARRON: AcousticBodyParams = AcousticBodyParams {
        top: [
            PlateMode::new(150.0, 15.0, 0.12, 0.05, 1.0),
            PlateMode::new(300.0, 18.0, 0.12, 0.012, 0.6),
            PlateMode::new(420.0, 18.0, 0.12, 0.008, 0.4),
            EMPTY,
        ],
        n_top: 3,
        back: [PlateMode::new(180.0, 15.0, 0.15, 0.04, 0.0), PlateMode::new(260.0, 15.0, 0.15, 0.02, 0.0), EMPTY],
        n_back: 2,
        cavity: Cavity { volume_m3: 0.05, hole_area_m2: 0.0064, end_length_m: 0.075, q: 10.0 },
        diffuse_from_hz: 280.0,
        zone_gain: [1.0; N_ZONES],
        back_depth_m: 0.15,
        name: "guitarron",
    };
}

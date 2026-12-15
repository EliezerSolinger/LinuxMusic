//! The second string polarisation of a waveguide: a horizontal plane with its own rails, dispersion, loss and fretted
//! end, slightly different end conditions, coupled to the vertical plane at the bridge, read by the displacement
//! taps (`displacement_h`). OFF by default: a string with `enabled: false` is bit for bit the single-plane string.
//!
//! ```text
//!   vertical rails V   ---- bridge: unitary rotation by `coupling` (energy-preserving) ----   horizontal rails H
//!        each plane then reflects with its own magnitude <= 1 (the saddle is stiffer vertically: V reflects more)
//! ```
//!
//! The coupling is a rotation of the pair of incident waves (cosine on the diagonal, sine across), followed by
//! each plane's own reflection gain, so the pair loses energy and never gains it. The plane's rails are longer or
//! shorter than V's by the detune (cents): a constant ratio, so the beat of partial `k` is `k` times the
//! fundamental's. The pluck's force splits `cos`, `sin` between the planes (`pluck_h`), and the exciter's contact
//! reads the same mix, so the energy balance with the Doppler glide and the fret contact is the single-plane one
//! in each plane (each plane has its own fretted end, loss and Doppler gain, the delay offsets are constant).

use super::dispersion::BiquadDispersion;
use super::loss::LossFilter;
use super::waveguide::FretEnd;
use lm_dsp::fractional_delay::FractionalDelay;

/// Parameters of the two-polarisation string.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolarisationParams {
    /// Run the horizontal plane. Off: the string is single-plane, bit for bit.
    pub enabled: bool,
    /// Pitch of the horizontal plane relative to the vertical, cents (clamped to +-20).
    pub detune_cents: f32,
    /// Magnitude of the horizontal bridge reflection relative to the vertical's (`<= 1`; the saddle is stiffer
    /// vertically, so the horizontal plane gives more energy to the bridge).
    pub bridge_scale: f32,
    /// Factor on the horizontal loop gain (`<= 1`).
    pub loss_scale: f32,
    /// Rotation between the planes at the bridge, `0 .. 0.5` (sine of the angle; 0 = independent planes).
    pub coupling: f32,
    /// Share of the pluck's force into the horizontal plane as a fraction of a quarter turn, `0 ..= 1` (0 = all
    /// vertical, 1 = all horizontal).
    pub pluck_h: f32,
    /// Share of the horizontal plane in the `motion` output (the single-number pickup reading used when there are
    /// no taps), `0 ..= 1`: a pickup tilted from the vertical. With taps the pickup reads both planes itself.
    pub read_h: f32,
}

impl PolarisationParams {
    /// Single plane (the default).
    pub const OFF: PolarisationParams = PolarisationParams {
        enabled: false,
        detune_cents: 0.0,
        bridge_scale: 1.0,
        loss_scale: 1.0,
        coupling: 0.0,
        pluck_h: 0.0,
        read_h: 0.0,
    };

    /// Two planes with a plausible bass setting **[guess]**: 0.5 cent detune, the horizontal bridge reflection 1.5 %
    /// lower, weak coupling 0.01, a pluck 15 % of a quarter turn out of the vertical plane.
    pub const BASS: PolarisationParams = PolarisationParams {
        enabled: true,
        detune_cents: 0.5,
        bridge_scale: 0.985,
        loss_scale: 0.9998,
        coupling: 0.01,
        pluck_h: 0.15,
        read_h: 0.2,
    };
}

impl Default for PolarisationParams {
    fn default() -> Self {
        Self::OFF
    }
}

/// The horizontal plane's state.
#[derive(Debug)]
pub(super) struct Plane {
    pub right: FractionalDelay,
    pub left: FractionalDelay,
    pub disp: BiquadDispersion,
    pub loss: LossFilter,
    pub fret: FretEnd,
    /// Read-delay offsets (samples) of the rails against the vertical's, and length offsets.
    pub read_off: [f64; 2],
    pub tau_off: [f64; 2],
    pub wr: super::rail_read::RailRead,
    pub wl: super::rail_read::RailRead,
    /// Bridge reflection of this plane.
    pub bridge_gain: f32,
    pub tap_disp: [f32; crate::stage::MAX_TAPS],
    pub tap_vel: [f32; crate::stage::MAX_TAPS],
    pub absorber: super::dead_spots::EndAbsorber,
}

impl Plane {
    /// A plane for `design` at rate `fs` with rails of `cap` samples.
    pub fn new(design: &super::waveguide::LoopDesign, fs: f64, cap: usize) -> Self {
        Self {
            right: FractionalDelay::new(cap),
            left: FractionalDelay::new(cap),
            disp: BiquadDispersion::new(&design.biquad),
            loss: LossFilter::new(&design.loss, fs),
            fret: FretEnd::new(),
            read_off: [0.0; 2],
            tau_off: [0.0; 2],
            wr: super::rail_read::RailRead::new(0.05, 1.0),
            wl: super::rail_read::RailRead::new(0.05, 1.0),
            bridge_gain: -1.0,
            tap_disp: [0.0; crate::stage::MAX_TAPS],
            tap_vel: [0.0; crate::stage::MAX_TAPS],
            absorber: super::dead_spots::EndAbsorber::off(),
        }
    }

    /// Silence the plane (its rails, filters, taps and fretted end).
    pub fn clear(&mut self) {
        self.right.clear();
        self.left.clear();
        self.disp.reset();
        self.loss.reset();
        self.fret.y = 0.0;
        self.absorber.reset();
        self.wr.clear();
        self.wl.clear();
        self.tap_disp = [0.0; crate::stage::MAX_TAPS];
        self.tap_vel = [0.0; crate::stage::MAX_TAPS];
    }
}

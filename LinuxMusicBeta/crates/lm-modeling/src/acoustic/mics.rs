//! The virtual mics of an acoustic instrument (docs 2.9, 4.14; microphone-simulation.md 5). The mic stage takes the
//! body's radiation zones and makes one signal per mic with `lm-microfones`' [`MicEngine`].
//!
//! Per mic and zone: the zone's distance and direction give the mic's pattern gain per band (the mic's band table at
//! the arrival angle, divided by its on-axis value so the engine's own on-axis term is not counted twice), the
//! dipole factor for a figure-of-eight zone, the diffuse response for the diffuse zone, the spreading `1/r` relative
//! to the instrument's centre, and a fractional delay (the path difference to the centre). The per-mic sum goes
//! into ONE engine as a single source with one arrival along the mic's axis: the engine then applies the proximity
//! effect at the mic-to-centre distance, the mic's on-axis response and the electronics once per mic. The
//! per-zone band split is done once per zone and shared by all mics.
//!
//! Approximation [guess]: the proximity boost is applied at the mic-centre distance, not per zone; this is accurate
//! when the zones are small against the mic distance (a mic 30 cm or more from a body about 40 cm across).

use super::radiation::{N_ZONES, ZoneGeom, ZoneKind, dipole_factor};
use crate::rate::{MAX_MICS, MAX_ZONES, SampleRate};
use crate::stage::{Acoustic, Stage};
use lm_microfones::{Arrival, BandSplitter, MicEngine, MicModel, N_BANDS, SPEED_OF_SOUND_M_S};

/// Longest block the stage processes at once (larger calls are split).
pub const CHUNK: usize = 256;
/// Longest zone-to-mic delay the stage can hold, s (about 34 m).
pub const MAX_DELAY_S: f32 = 0.1;
/// Common latency added to every path so the zone delays are never negative, m.
const PAD_M: f32 = 0.5;

/// One virtual mic: a model, a pattern setting, a distance from the instrument's centre and an angle off the top
/// plate's normal (in the x-z plane). The mic points at the centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicPlacement {
    /// The mic model (a `'static` table from `lm-microfones`).
    pub model: &'static MicModel,
    /// The model's pattern setting index.
    pub setting: u8,
    /// Distance from the centre, m (at least 0.05).
    pub distance_m: f32,
    /// Angle from the top plate's normal, rad (0 = in front of the top, pi/2 = beside the neck side).
    pub angle_rad: f32,
}

impl MicPlacement {
    /// Position in the instrument frame, m.
    pub fn position(&self) -> [f32; 3] {
        let d = self.distance_m.max(0.05);
        [d * libm::sinf(self.angle_rad), 0.0, d * libm::cosf(self.angle_rad)]
    }

    /// Unit axis: toward the centre.
    pub fn axis(&self) -> [f32; 3] {
        let p = self.position();
        let n = libm::sqrtf(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).max(1e-6);
        [-p[0] / n, -p[1] / n, -p[2] / n]
    }
}

/// Parameters of the mic stage: the mics in use and the zone layout of the body.
#[derive(Clone, Copy, Debug)]
pub struct MicStageParams {
    /// Mics; `None` slots are silent.
    pub mics: [Option<MicPlacement>; MAX_MICS],
    /// Zones, in the body's order.
    pub zones: [ZoneGeom; N_ZONES],
}

/// Per mic: the engine, the diffuse response per band, and the placement in use.
#[derive(Debug)]
struct MicSlot {
    engine: MicEngine,
    place: MicPlacement,
    diffuse: [f32; N_BANDS],
    pat0: [f32; N_BANDS],
}

/// The mic stage: zones in, up to `MAX_MICS` mic signals out.
#[derive(Debug)]
pub struct MicStage {
    params: MicStageParams,
    fs: f32,
    slots: [Option<MicSlot>; MAX_MICS],
    splitters: [BandSplitter; N_ZONES],
    /// Band signals of the zone being split, one array per band (scratch).
    bandbuf: [[f32; CHUNK]; N_BANDS],
    /// Delay lines: zone, band, sample.
    rings: [Vec<f32>; N_ZONES * N_BANDS],
    ring_len: usize,
    write: usize,
    mic_out: [f32; CHUNK],
}

/// Sphere average of a mic's band gains, `sqrt(sum sin(t) g^2 / sum sin(t))` (its diffuse-field weight per band).
fn diffuse_weights(m: &MicPlacement) -> [f32; N_BANDS] {
    let s = m.model.setting(m.setting);
    let mut num = [0.0f32; N_BANDS];
    let mut den = 0.0f32;
    for k in 0..=36 {
        let t = (k as f32 * 5.0).to_radians();
        let w = libm::sinf(t);
        let g = s.band_gains(t);
        for b in 0..N_BANDS {
            num[b] += w * g[b] * g[b];
        }
        den += w;
    }
    core::array::from_fn(|b| libm::sqrtf(num[b] / den.max(1e-6)))
}

fn slot(m: &MicPlacement, rate: SampleRate) -> MicSlot {
    let mut engine = MicEngine::new(m.model, m.setting, rate);
    engine.set_axis(m.axis());
    let s = m.model.setting(m.setting);
    MicSlot { engine, place: *m, diffuse: diffuse_weights(m), pat0: s.band_gains(0.0) }
}

/// Linear-interpolated read of a delay line `delay` samples before `pos`.
#[inline]
fn tap(ring: &[f32], mask: usize, pos: usize, delay: f32) -> f32 {
    let d_int = delay as usize;
    let frac = delay - d_int as f32;
    let p = (pos + ring.len() - d_int) & mask;
    let q = (p + mask) & mask;
    ring[p] * (1.0 - frac) + ring[q] * frac
}

impl MicStage {
    /// Set the mics and zones again. Without allocation when the models and settings are the same as before (move
    /// a mic, change its distance or angle); a new model allocates an engine (off the audio thread).
    fn apply(&mut self, p: &MicStageParams, rate: SampleRate) {
        for k in 0..MAX_MICS {
            match (p.mics[k], self.slots[k].as_mut()) {
                (Some(m), Some(s)) if s.place.model == m.model && s.place.setting == m.setting => {
                    s.place = m;
                    s.engine.set_axis(m.axis());
                }
                (Some(m), _) => self.slots[k] = Some(slot(&m, rate)),
                (None, _) => self.slots[k] = None,
            }
        }
        self.params = *p;
    }

    fn chunk(&mut self, zones: &[[f32; MAX_ZONES]], out: &mut [[f32; MAX_MICS]]) {
        let n = zones.len().min(CHUNK);
        let mask = self.ring_len - 1;
        let w = self.write;
        // 1. split each zone once and store its band signals in the delay lines
        for z in 0..N_ZONES {
            let mut sig = [0.0f32; CHUNK];
            for i in 0..n {
                let v = zones[i][z];
                sig[i] = if v.is_finite() { v } else { 0.0 };
            }
            self.splitters[z].split(&sig[..n]);
            {
                let bands = self.splitters[z].bands(n);
                for b in 0..N_BANDS {
                    self.bandbuf[b][..n].copy_from_slice(&bands[b][..n]);
                }
            }
            for b in 0..N_BANDS {
                let ring = &mut self.rings[z * N_BANDS + b];
                for i in 0..n {
                    ring[(w + i) & mask] = self.bandbuf[b][i];
                }
            }
        }
        // 2. per mic: the pre-mix of the zones, one engine pass
        for k in 0..MAX_MICS {
            let Some(mic) = self.slots[k].as_mut() else {
                for o in out.iter_mut().take(n) {
                    o[k] = 0.0;
                }
                continue;
            };
            let mut mix = [[0.0f32; CHUNK]; N_BANDS];
            for (zi, zg) in self.params.zones.iter().enumerate() {
                let (g, delay) = geometry_of(mic, zg, self.fs);
                for b in 0..N_BANDS {
                    let ring = &self.rings[zi * N_BANDS + b];
                    let gb = g[b];
                    for i in 0..n {
                        mix[b][i] += gb * tap(ring, mask, w + i, delay);
                    }
                }
            }
            let d_mc = mic.place.distance_m.max(0.05);
            let arr = Arrival { delay_s: d_mc / SPEED_OF_SOUND_M_S, gain: 1.0 / d_mc, dir: mic.place.axis(), bands: [1.0; N_BANDS] };
            let refs: [&[f32]; N_BANDS] = core::array::from_fn(|b| &mix[b][..n]);
            mic.engine.process(&refs, &[arr], &mut self.mic_out[..n]);
            for i in 0..n {
                out[i][k] = self.mic_out[i];
            }
        }
        self.write = (w + n) & mask;
    }
}

/// `geometry` as a free function, so the caller can hold the mic slot mutably.
fn geometry_of(mic: &MicSlot, z: &ZoneGeom, fs: f32) -> ([f32; N_BANDS], f32) {
    let mp = mic.place;
    let mpos = mp.position();
    let d_mc = mp.distance_m.max(0.05);
    let dv = [z.pos[0] - mpos[0], z.pos[1] - mpos[1], z.pos[2] - mpos[2]];
    let d_zm = libm::sqrtf(dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).max(0.01);
    let u = [dv[0] / d_zm, dv[1] / d_zm, dv[2] / d_zm];
    let axis = mp.axis();
    let cos = (axis[0] * u[0] + axis[1] * u[1] + axis[2] * u[2]).clamp(-1.0, 1.0);
    let spread = d_mc / d_zm;
    let to_mic = [-u[0], -u[1], -u[2]];
    let dir = dipole_factor(z, to_mic);
    let pat = mp.model.setting(mp.setting).band_gains(libm::acosf(cos));
    let mut g = [0.0f32; N_BANDS];
    for b in 0..N_BANDS {
        let shape = match z.kind {
            ZoneKind::Diffuse => mic.diffuse[b],
            _ => pat[b] * dir,
        };
        g[b] = spread * shape / mic.pat0[b].max(1e-6);
    }
    let delay_s = (d_zm - d_mc + PAD_M) / SPEED_OF_SOUND_M_S;
    let delay = (delay_s * fs).clamp(0.0, MAX_DELAY_S * fs);
    (g, delay)
}

impl Stage for MicStage {
    type Params = MicStageParams;

    fn new(p: &MicStageParams, rate: SampleRate) -> Self {
        let ring_len = ((MAX_DELAY_S * rate.hz()) as usize + CHUNK + 4).next_power_of_two();
        let mut s = Self {
            params: *p,
            fs: rate.hz(),
            slots: [None, None, None, None],
            splitters: core::array::from_fn(|_| BandSplitter::new(rate)),
            bandbuf: [[0.0; CHUNK]; N_BANDS],
            rings: core::array::from_fn(|_| vec![0.0; ring_len]),
            ring_len,
            write: 0,
            mic_out: [0.0; CHUNK],
        };
        s.apply(p, rate);
        s
    }

    fn retune(&mut self, p: &MicStageParams, rate: SampleRate) {
        self.fs = rate.hz();
        self.apply(p, rate);
    }

    fn reset(&mut self) {
        for r in self.rings.iter_mut() {
            r.fill(0.0);
        }
        for s in self.splitters.iter_mut() {
            s.reset();
        }
        for slot in self.slots.iter_mut().flatten() {
            slot.engine.reset();
        }
        self.write = 0;
    }
}

impl Acoustic for MicStage {
    const MICS: usize = MAX_MICS;

    fn process_block(&mut self, zones: &[[f32; MAX_ZONES]], out: &mut [[f32; MAX_MICS]]) {
        let total = zones.len().min(out.len());
        let mut start = 0;
        while start < total {
            let n = (total - start).min(CHUNK);
            self.chunk(&zones[start..start + n], &mut out[start..start + n]);
            start += n;
        }
    }
}

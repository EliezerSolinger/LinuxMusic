//! The mic engine: arrivals (the direct path plus image sources) in, one mono mic signal out
//! (docs/lm-modeling-architecture.md 2.9; microphone-simulation.md 5.3).
//!
//! The source is given already split in `N_BANDS` bands (the split is done once per source by the caller, shared
//! by all its mics). Per arrival and band: gain = `arrival.gain * arrival.bands[b] * D(theta, b)` with the mic's
//! signed pattern, delayed by `arrival.delay_s` (linear interpolation). The proximity filter acts on the direct
//! arrival only (index 0), the doc's rule. On-axis EQ and electronics are later steps, so far this is flat.

use crate::electronics::ElectronicsChain;
use crate::filters::{MAX_SECTIONS, ResponseEq, table_db};
use crate::model::{MicKind, MicModel, MicSetting, Powering, ResponsePoint};
use crate::pattern::FirstOrder;
use crate::proximity::{ProximityFilter, SPEED_OF_SOUND_M_S};
use crate::{BAND_CENTERS_HZ, N_BANDS, SampleRate};

/// Longest block the engine processes in one call.
pub const MAX_BLOCK: usize = 4096;
/// Longest arrival delay in seconds the engine can hold (image sources up to ~170 m).
pub const MAX_DELAY_S: f32 = 0.5;

/// One arrival at the mic: the direct sound or one image of the source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    /// Propagation delay in seconds (path length / c).
    pub delay_s: f32,
    /// Overall gain (`1 / r` and the like), linear.
    pub gain: f32,
    /// Unit vector from the mic toward where the sound comes from.
    pub dir: [f32; 3],
    /// Wall and air gain per band, linear.
    pub bands: [f32; N_BANDS],
}

impl Arrival {
    /// The free-field direct arrival from a source at `distance_m`, at `dir`, with `1 / r` gain (at least 1 cm).
    pub fn direct(distance_m: f32, dir: [f32; 3]) -> Self {
        let r = distance_m.max(0.01);
        Self { delay_s: r / SPEED_OF_SOUND_M_S, gain: 1.0 / r, dir, bands: [1.0; N_BANDS] }
    }
}

/// Default SPL (dB, rms of a sine) of a peak-1.0 engine signal at the capsule.
pub const DEFAULT_FULL_SCALE_SPL_DB: f32 = 120.0;
/// Time the phantom gate takes to fade in or out, seconds (no click).
const PHANTOM_RAMP_S: f32 = 0.02;

/// The pattern the near-field term sees: the low-frequency `a` (mean of the two lowest bands), where proximity
/// lives; the constant `a` of nominal settings.
fn prox_pattern(s: &MicSetting) -> FirstOrder {
    FirstOrder::new(0.5 * (s.pattern.a[0] + s.pattern.a[1]))
}

/// The diffuse-field target of a setting: its table, or `on_axis + 20 log10(W)` at the band centres with `W` the
/// sphere average of the polar gains.
fn diffuse_target(s: &MicSetting) -> Vec<ResponsePoint> {
    if !s.diffuse.is_empty() {
        return s.diffuse.to_vec();
    }
    let mut out = Vec::with_capacity(N_BANDS);
    for b in 0..N_BANDS {
        let w = match s.polar {
            Some(t) => {
                let (mut e, mut ws) = (0.0f32, 0.0f32);
                for i in 0..19 {
                    let wt = libm::sinf((i as f32 * 10.0).to_radians());
                    e += wt * t.gain[b][i] * t.gain[b][i];
                    ws += wt;
                }
                libm::sqrtf(e / ws)
            }
            None => FirstOrder { a: s.pattern.a[b] }.diffuse_weight(),
        };
        let hz = BAND_CENTERS_HZ[b];
        out.push(ResponsePoint {
            hz,
            db: table_db(s.on_axis, f64::from(hz)) as f32 + 20.0 * libm::log10f(w.max(1e-6)),
        });
    }
    out
}

/// One virtual microphone.
#[derive(Debug)]
pub struct MicEngine {
    model: &'static MicModel,
    setting: u8,
    rate: SampleRate,
    axis: [f32; 3],
    /// One ring per band.
    rings: Vec<f32>,
    ring_len: usize,
    write: usize,
    prox: ProximityFilter,
    prox_r: f32,
    direct: Vec<f32>,
    rest: Vec<f32>,
    tail: Vec<f32>,
    /// (on-axis, diffuse) response per setting, fitted once in `new`.
    eqs: Vec<(ResponseEq, ResponseEq)>,
    chain: ElectronicsChain,
    phantom: bool,
    phantom_gain: f32,
    full_scale_spl_db: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl MicEngine {
    /// Build (allocates). The mic axis starts at +x.
    pub fn new(model: &'static MicModel, setting: u8, rate: SampleRate) -> Self {
        let ring_len = (rate.samples(MAX_DELAY_S) as usize + MAX_BLOCK + 2).next_power_of_two();
        let s = model.setting(setting);
        let prox = ProximityFilter::new(prox_pattern(s), s.prox_k, 1.0, s.prox_lf_limit_db, rate);
        let eqs = model
            .settings
            .iter()
            .map(|st| {
                (
                    ResponseEq::fit(st.on_axis, rate, MAX_SECTIONS),
                    ResponseEq::fit(&diffuse_target(st), rate, MAX_SECTIONS),
                )
            })
            .collect();
        Self {
            model,
            setting,
            rate,
            axis: [1.0, 0.0, 0.0],
            rings: vec![0.0; ring_len * N_BANDS],
            ring_len,
            write: 0,
            prox,
            prox_r: 1.0,
            direct: vec![0.0; MAX_BLOCK],
            rest: vec![0.0; MAX_BLOCK],
            tail: vec![0.0; MAX_BLOCK],
            eqs,
            chain: ElectronicsChain::new(&model.electronics, rate, DEFAULT_FULL_SCALE_SPL_DB),
            phantom: true,
            phantom_gain: 1.0,
            full_scale_spl_db: DEFAULT_FULL_SCALE_SPL_DB,
        }
    }

    /// The channel's phantom state (the host passes its `rack.tube.phantom`). Starts on. A `Phantom48` mic is
    /// silent without it.
    pub fn set_phantom(&mut self, on: bool) {
        self.phantom = on;
    }

    /// The phantom state last set.
    pub fn phantom(&self) -> bool {
        self.phantom
    }

    /// True when phantom is on for a mic that must not get it (a passive ribbon): the host shows a warning.
    pub fn phantom_warning(&self) -> bool {
        self.phantom && self.model.powering == Powering::Ribbon
    }

    /// True while the mic delivers signal (powered, or not needing power).
    pub fn is_powered(&self) -> bool {
        self.phantom || !self.model.powering.needs_phantom()
    }

    /// Set the SPL of a peak-1.0 signal at the capsule (default 120 dB); resets the electronics state.
    pub fn set_full_scale_spl_db(&mut self, db: f32) {
        if (db - self.full_scale_spl_db).abs() > f32::EPSILON {
            self.full_scale_spl_db = db;
            self.chain.configure(db);
        } else {
            self.chain.reset();
        }
    }

    /// Whether the electronics add their self noise (default off). Rebuilds the electronics: allocates, call it
    /// from the control thread, not the audio callback.
    pub fn set_self_noise(&mut self, on: bool) {
        let mut spec = self.model.electronics;
        if !on {
            spec.self_noise_dba = 0.0;
        }
        self.chain = ElectronicsChain::new(&spec, self.rate, self.full_scale_spl_db);
    }

    /// True if the model is a ribbon or dynamic (informational for the host's gain staging).
    pub fn is_passive(&self) -> bool {
        matches!(self.model.kind, MicKind::Dynamic | MicKind::Ribbon)
    }

    /// The model.
    pub fn model(&self) -> &'static MicModel {
        self.model
    }

    /// The active setting.
    pub fn setting(&self) -> &'static MicSetting {
        self.model.setting(self.setting)
    }

    /// Aim the mic: `axis` is normalised here; a zero vector keeps the old axis.
    pub fn set_axis(&mut self, axis: [f32; 3]) {
        let n = libm::sqrtf(dot(axis, axis));
        if n > 1e-6 {
            self.axis = [axis[0] / n, axis[1] / n, axis[2] / n];
        }
    }

    /// Switch the pattern setting (allocation-free; the proximity filter is re-designed on the next block).
    pub fn set_setting(&mut self, setting: u8) {
        self.setting = setting;
        self.prox_r = 0.0;
    }

    /// Clear all state.
    pub fn reset(&mut self) {
        self.rings.fill(0.0);
        self.prox.reset();
        for (a, b) in &mut self.eqs {
            a.reset();
            b.reset();
        }
        self.chain.reset();
    }

    /// `cos(theta)` between the mic axis and an arrival direction.
    pub fn cos_theta(&self, dir: [f32; 3]) -> f32 {
        dot(self.axis, dir).clamp(-1.0, 1.0)
    }

    fn retune_prox(&mut self, r: f32) {
        if (r - self.prox_r).abs() > 1e-4 * r.max(1e-3) {
            let s = self.setting();
            self.prox.retune(prox_pattern(s), s.prox_k, r, s.prox_lf_limit_db);
            self.prox_r = r;
        }
    }

    /// Combine `arrivals` of a source given as `N_BANDS` band signals (all `out.len()` long) into `out`
    /// (overwritten). Arrival 0 is the direct path and gets the proximity filter. At most `MAX_BLOCK` frames;
    /// longer blocks must be split by the caller. Allocation-free.
    pub fn process(&mut self, source_bands: &[&[f32]], arrivals: &[Arrival], out: &mut [f32]) {
        self.process_full(source_bands, arrivals, &[], out);
    }

    /// Like [`Self::process`] plus a diffuse `tail` (the room's late field at this mic, mono, `out.len()` long or
    /// empty): it goes through the setting's diffuse-field response, is added to the direct and image sound, and
    /// the sum shares one set of electronics, as in a real capsule. Allocation-free.
    pub fn process_full(&mut self, source_bands: &[&[f32]], arrivals: &[Arrival], tail: &[f32], out: &mut [f32]) {
        let n = out.len();
        assert!(n <= MAX_BLOCK, "block longer than MAX_BLOCK");
        assert!(source_bands.len() == N_BANDS && source_bands.iter().all(|b| b.len() == n), "band signals");
        assert!(tail.is_empty() || tail.len() == n, "tail length");
        let mask = self.ring_len - 1;
        // write the block into the rings
        for (b, band) in source_bands.iter().enumerate() {
            let ring = &mut self.rings[b * self.ring_len..(b + 1) * self.ring_len];
            for (i, &x) in band.iter().enumerate() {
                ring[(self.write + i) & mask] = x;
            }
        }
        if self.gate_closed() {
            self.write = (self.write + n) & mask;
            out.fill(0.0);
            return;
        }
        self.direct[..n].fill(0.0);
        self.rest[..n].fill(0.0);
        let setting = *self.setting();
        for (k, arr) in arrivals.iter().enumerate() {
            let theta = libm::acosf(self.cos_theta(arr.dir));
            let pat = setting.band_gains(theta);
            let delay = (arr.delay_s * self.rate.hz()).clamp(0.0, (self.ring_len - MAX_BLOCK - 2) as f32);
            let d_int = delay as usize;
            let frac = delay - d_int as f32;
            let dst = if k == 0 { &mut self.direct } else { &mut self.rest };
            for b in 0..N_BANDS {
                let g = arr.gain * arr.bands[b] * pat[b];
                if g == 0.0 {
                    continue;
                }
                let ring = &self.rings[b * self.ring_len..(b + 1) * self.ring_len];
                for (i, d) in dst[..n].iter_mut().enumerate() {
                    let p = (self.write + i + self.ring_len - d_int) & mask;
                    let q = (p + mask) & mask; // one sample older
                    *d += g * (ring[p] * (1.0 - frac) + ring[q] * frac);
                }
            }
        }
        self.write = (self.write + n) & mask;
        if let Some(first) = arrivals.first() {
            let r = (first.delay_s * SPEED_OF_SOUND_M_S).max(0.01);
            self.retune_prox(r);
        }
        for i in 0..n {
            self.direct[i] = self.prox.tick(self.direct[i]) + self.rest[i];
        }
        // direct + images through the on-axis response; the tail through the diffuse response
        let si = (self.setting as usize).min(self.eqs.len() - 1);
        self.eqs[si].0.process(&mut self.direct[..n]);
        if !tail.is_empty() {
            self.tail[..n].copy_from_slice(tail);
            self.eqs[si].1.process(&mut self.tail[..n]);
            for i in 0..n {
                self.direct[i] += self.tail[i];
            }
        }
        out.copy_from_slice(&self.direct[..n]);
        self.chain.process(out);
        self.apply_gate(out);
    }

    /// Free field, no room: one full-band source at `distance_m` and `theta` radians off the axis. Uses the
    /// setting's nominal pattern `a_ref` (no band split), `1 / r`, the proximity filter, the on-axis response and
    /// the electronics; no delay.
    pub fn process_direct(&mut self, src: &[f32], distance_m: f32, theta: f32, out: &mut [f32]) {
        assert_eq!(src.len(), out.len());
        if self.gate_closed() {
            out.fill(0.0);
            return;
        }
        let r = distance_m.max(0.01);
        let s = *self.setting();
        let g = FirstOrder::new(s.a_ref).gain(theta) / r;
        self.retune_prox(r);
        for (o, &x) in out.iter_mut().zip(src.iter()) {
            *o = self.prox.tick(g * x);
        }
        let si = (self.setting as usize).min(self.eqs.len() - 1);
        self.eqs[si].0.process(out);
        self.chain.process(out);
        self.apply_gate(out);
    }

    /// True once the phantom gate has faded fully out.
    fn gate_closed(&self) -> bool {
        !self.is_powered() && self.phantom_gain <= 0.0
    }

    /// Fade the output toward the phantom state (a `Phantom48` mic without phantom ends in exact silence).
    fn apply_gate(&mut self, out: &mut [f32]) {
        let target = if self.is_powered() { 1.0 } else { 0.0 };
        if self.phantom_gain == target {
            return;
        }
        let step = 1.0 / (PHANTOM_RAMP_S * self.rate.hz());
        for o in out.iter_mut() {
            if self.phantom_gain < target {
                self.phantom_gain = (self.phantom_gain + step).min(target);
            } else {
                self.phantom_gain = (self.phantom_gain - step).max(target);
            }
            *o *= self.phantom_gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::IDEAL_CARDIOID;

    const RATE: f32 = 48_000.0;

    fn engine() -> MicEngine {
        MicEngine::new(&IDEAL_CARDIOID, 0, SampleRate::new(RATE))
    }

    fn rms(x: &[f32]) -> f32 {
        libm::sqrtf(x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32)
    }

    fn sine(f: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| libm::sinf(2.0 * core::f32::consts::PI * f * i as f32 / RATE)).collect()
    }

    #[test]
    fn direct_path_follows_the_pattern() {
        // far (2 m) and mid-band: proximity is negligible, the gain is a(theta)/r
        let src = sine(2000.0, 4096);
        let mut out = vec![0.0; 4096];
        for (theta_deg, want) in [(0.0f32, 1.0), (90.0, 0.5), (180.0, 0.0)] {
            let mut e = engine();
            e.process_direct(&src, 2.0, theta_deg.to_radians(), &mut out);
            let got = rms(&out[2048..]) / rms(&src[2048..]) * 2.0;
            assert!((got - want).abs() < 0.03, "{theta_deg}: {got} vs {want}");
        }
    }

    #[test]
    fn arrivals_with_band_signals_match_the_direct_path() {
        let n = 2048;
        let band = sine(1000.0, n);
        let zero = vec![0.0; n];
        let bands: [&[f32]; N_BANDS] = [&zero, &zero, &band, &zero, &zero, &zero];
        let mut e = engine();
        e.set_axis([0.0, 2.0, 0.0]);
        // source along +y (on axis), 2 m: gain 1/2 per the free-field arrival, delay 5.8 ms
        let arr = [Arrival::direct(2.0, [0.0, 1.0, 0.0])];
        let mut out = vec![0.0; n];
        e.process(&bands, &arr, &mut out);
        let want_delay = (arr[0].delay_s * RATE) as usize;
        assert!(out[..want_delay.saturating_sub(1)].iter().all(|v| v.abs() < 1e-6), "silent before the delay");
        let got = rms(&out[1024..]) / rms(&band[1024..]);
        assert!((got - 0.5).abs() < 0.03, "{got}");
    }

    #[test]
    fn image_arrival_behind_a_cardioid_is_rejected() {
        let n = 1024;
        let band = sine(1000.0, n);
        let zero = vec![0.0; n];
        let bands: [&[f32]; N_BANDS] = [&zero, &zero, &band, &zero, &zero, &zero];
        let mut e = engine();
        let mut out = vec![0.0; n];
        let behind = Arrival { delay_s: 0.0, gain: 1.0, dir: [-1.0, 0.0, 0.0], bands: [1.0; N_BANDS] };
        let front = Arrival { dir: [1.0, 0.0, 0.0], ..behind };
        // arrival 0 is the direct one (proximity); put the front arrival first with a long distance so it is flat
        e.process(&bands, &[Arrival { delay_s: 10.0 / SPEED_OF_SOUND_M_S, gain: 0.0, ..front }, behind], &mut out);
        assert!(rms(&out) < 1e-5, "cardioid null at 180 degrees");
    }

    #[test]
    fn state_and_setting() {
        let mut e = engine();
        e.set_axis([0.0, 0.0, 0.0]);
        assert_eq!(e.cos_theta([1.0, 0.0, 0.0]), 1.0);
        e.set_axis([0.0, 0.0, 3.0]);
        assert_eq!(e.cos_theta([0.0, 0.0, 1.0]), 1.0);
        e.set_setting(5);
        assert_eq!(e.setting().name, "cardioid");
        e.reset();
        assert_eq!(e.model().id, "ideal-cardioid");
    }
}

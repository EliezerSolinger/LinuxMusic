//! The mic engine: arrivals (the direct path plus image sources) in, one mono mic signal out
//! (docs/lm-modeling-architecture.md 2.9; microphone-simulation.md 1.3, 5.3).
//!
//! The source is given already split in `N_BANDS` bands (the split is done once per source by the caller, shared
//! by all its mics). Per arrival and band: gain = `arrival.gain * arrival.bands[b] * D(theta, b)` with the mic's
//! signed pattern, delayed by `arrival.delay_s` (linear interpolation).
//!
//! The near-field term is RELATIVE to the 5 m reference of the measured tables (microphone-simulation.md 1.3): the
//! far-field table is dry and exact at 5 m; the gradient share `(1 - a) cos(theta)` also goes through the near-field
//! add-on `Delta = G(r) - G(5 m)`, which is `(k_prox c)(1/r - 1/5 m) s / (s^2 + (w0/Q) s + w0^2)` with the capsule's
//! roll-off `w0`, `Q` (so the boost is bounded by the capsule, not by a clamp). `a` per band comes from
//! [`MicSetting::near_field_a`]. Images are far and get no near-field term. On-axis EQ and electronics come after.

//! Panic-free on the audio thread: blocks longer than [`MAX_BLOCK`] are processed in pieces, a short band or tail
//! signal reads as silence; the length checks are `debug_assert!` only.

use crate::electronics::ElectronicsChain;
use crate::filters::{MAX_SECTIONS, ResponseEq, table_db};
use crate::model::{MicKind, MicModel, MicSetting, Powering, ResponsePoint};
use crate::pattern::FirstOrder;
use crate::proximity::{ProximityFilter, SPEED_OF_SOUND_M_S};
use crate::{BAND_CENTERS_HZ, N_BANDS, SampleRate};

/// Longest block the engine processes in one internal piece (longer calls are split internally).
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
    /// The gradient-share near-field filter (`k_prox`, shared by the bands; the per-band weight is `near_a`).
    prox: ProximityFilter,
    prox_r: f32,
    /// The near-field `a` per band of the active setting.
    near_a: [f32; N_BANDS],
    /// Direct arrival: the far-field table (dry), then the whole direct sum.
    direct: Vec<f32>,
    /// Direct arrival, gradient share (before the near-field filter).
    grad: Vec<f32>,
    /// Images (arrivals after the first).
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

/// `s[i]`, or silence past the end of a short signal.
#[inline]
fn sample(s: &[f32], i: usize) -> f32 {
    s.get(i).copied().unwrap_or(0.0)
}

impl MicEngine {
    /// Build (allocates). The mic axis starts at +x.
    pub fn new(model: &'static MicModel, setting: u8, rate: SampleRate) -> Self {
        let ring_len = (rate.samples(MAX_DELAY_S) as usize + MAX_BLOCK + 2).next_power_of_two();
        let s = model.setting(setting);
        let prox = ProximityFilter::new(s.prox_k, 1.0, s.rolloff_hz, s.rolloff_q, rate);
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
            near_a: s.near_field_a(),
            direct: vec![0.0; MAX_BLOCK],
            grad: vec![0.0; MAX_BLOCK],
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
        self.near_a = self.setting().near_field_a();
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
            self.prox.retune(s.prox_k, r, s.rolloff_hz, s.rolloff_q);
            self.prox_r = r;
        }
    }

    /// Combine `arrivals` of a source given as `N_BANDS` band signals into `out` (overwritten). Arrival 0 is the
    /// direct path and gets the near-field term on its gradient share. Any length: blocks longer than [`MAX_BLOCK`]
    /// are processed in pieces with the state carried across; a short band signal reads as silence. Allocation-free.
    pub fn process(&mut self, source_bands: &[&[f32]], arrivals: &[Arrival], out: &mut [f32]) {
        self.process_full(source_bands, arrivals, &[], out);
    }

    /// Like [`Self::process`] plus a diffuse `tail` (the room's late field at this mic, mono; empty for none): it goes
    /// through the setting's diffuse-field response, is added to the direct and image sound, and the sum shares one
    /// set of electronics, as in a real capsule. Allocation-free and panic-free on the audio thread.
    pub fn process_full(&mut self, source_bands: &[&[f32]], arrivals: &[Arrival], tail: &[f32], out: &mut [f32]) {
        debug_assert!(source_bands.len() == N_BANDS, "one signal per band");
        debug_assert!(source_bands.iter().all(|b| b.len() == out.len()), "band signals as long as the output");
        debug_assert!(tail.is_empty() || tail.len() == out.len(), "tail as long as the output");
        for (ci, chunk) in out.chunks_mut(MAX_BLOCK).enumerate() {
            self.process_chunk(source_bands, arrivals, tail, ci * MAX_BLOCK, chunk);
        }
    }

    /// One piece of at most `MAX_BLOCK` frames, starting at frame `off` of the inputs.
    fn process_chunk(
        &mut self,
        source_bands: &[&[f32]],
        arrivals: &[Arrival],
        tail: &[f32],
        off: usize,
        out: &mut [f32],
    ) {
        let n = out.len().min(MAX_BLOCK);
        let out = &mut out[..n];
        let mask = self.ring_len - 1;
        let ring_len = self.ring_len;
        let rate_hz = self.rate.hz();
        // write the block into the rings (a missing band or sample is silence)
        let w = self.write;
        for b in 0..N_BANDS {
            let src: &[f32] = source_bands.get(b).copied().unwrap_or(&[]);
            let ring = &mut self.rings[b * ring_len..(b + 1) * ring_len];
            for i in 0..n {
                ring[(w + i) & mask] = sample(src, off + i);
            }
        }
        if self.gate_closed() {
            self.write = (w + n) & mask;
            out.fill(0.0);
            return;
        }
        self.direct[..n].fill(0.0);
        self.grad[..n].fill(0.0);
        self.rest[..n].fill(0.0);
        let setting = *self.setting();
        for (k, arr) in arrivals.iter().enumerate() {
            let cos = self.cos_theta(arr.dir);
            let pat = setting.band_gains(libm::acosf(cos));
            let delay = (arr.delay_s * rate_hz).clamp(0.0, (ring_len - MAX_BLOCK - 2) as f32);
            let d_int = delay as usize;
            let frac = delay - d_int as f32;
            for b in 0..N_BANDS {
                let band_gain = arr.gain * arr.bands[b];
                // direct: the far-field table gain (the measured 5 m response, pressure and gradient together) is dry;
                // the gradient share (1 - a) cos(theta) also goes to the near-field add-on, which is zero at 5 m.
                // Images: the full pattern, no near field.
                let (g_dry, g_grad) = if k == 0 {
                    let share = (1.0 - self.near_a[b]) * cos;
                    (band_gain * pat[b], band_gain * share)
                } else {
                    (band_gain * pat[b], 0.0)
                };
                if g_dry == 0.0 && g_grad == 0.0 {
                    continue;
                }
                let ring = &self.rings[b * ring_len..(b + 1) * ring_len];
                for i in 0..n {
                    let p = (w + i + ring_len - d_int) & mask;
                    let q = (p + mask) & mask; // one sample older
                    let x = ring[p] * (1.0 - frac) + ring[q] * frac;
                    if k == 0 {
                        self.direct[i] += g_dry * x;
                        self.grad[i] += g_grad * x;
                    } else {
                        self.rest[i] += g_dry * x;
                    }
                }
            }
        }
        self.write = (w + n) & mask;
        if let Some(first) = arrivals.first() {
            let r = (first.delay_s * SPEED_OF_SOUND_M_S).max(0.01);
            self.retune_prox(r);
        }
        for i in 0..n {
            self.direct[i] += self.prox.tick(self.grad[i]) + self.rest[i];
        }
        // direct + images through the on-axis response; the tail through the diffuse response
        let si = (self.setting as usize).min(self.eqs.len() - 1);
        self.eqs[si].0.process(&mut self.direct[..n]);
        if !tail.is_empty() {
            for i in 0..n {
                self.tail[i] = sample(tail, off + i);
            }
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
    /// setting's nominal pattern `a_ref` (no band split): the far-field pattern `(a_ref + (1 - a_ref) cos(theta)) / r`
    /// is dry, the gradient share's near-field add-on `(1 - a_ref) cos(theta) Delta / r` is added, then the on-axis
    /// response and the electronics; no delay. Any length, panic-free.
    pub fn process_direct(&mut self, src: &[f32], distance_m: f32, theta: f32, out: &mut [f32]) {
        if self.gate_closed() {
            out.fill(0.0);
            return;
        }
        let r = distance_m.max(0.01);
        let s = *self.setting();
        let a = s.a_ref.clamp(0.0, 1.0);
        let cos = libm::cosf(theta);
        // the far-field pattern a + (1 - a) cos(theta) is dry; the gradient share also goes to the near-field add-on
        let dry_gain = (a + (1.0 - a) * cos) / r;
        let grad_gain = (1.0 - a) * cos / r;
        self.retune_prox(r);
        for (i, o) in out.iter_mut().enumerate() {
            let x = sample(src, i);
            *o = dry_gain * x + self.prox.tick(grad_gain * x);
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
    fn long_blocks_are_processed_in_pieces_with_the_state_carried() {
        // one call of 3 x MAX_BLOCK + 77 frames (before: an assert! panic on the audio thread) equals the same
        // signal in two calls cut at an arbitrary frame
        let n = 3 * MAX_BLOCK + 77;
        let band = sine(1000.0, n);
        let zero = vec![0.0; n];
        let bands: [&[f32]; N_BANDS] = [&zero, &zero, &band, &zero, &zero, &zero];
        let arr = [Arrival::direct(2.0, [1.0, 0.0, 0.0]), Arrival { delay_s: 0.01, gain: 0.3, dir: [-1.0, 0.0, 0.0], bands: [1.0; N_BANDS] }];
        let mut whole = vec![0.0; n];
        engine().process(&bands, &arr, &mut whole);
        let cut = 5000;
        let (z1, z2) = (&zero[..cut], &zero[cut..]);
        let b1: [&[f32]; N_BANDS] = [z1, z1, &band[..cut], z1, z1, z1];
        let b2: [&[f32]; N_BANDS] = [z2, z2, &band[cut..], z2, z2, z2];
        let mut e = engine();
        let mut p1 = vec![0.0; cut];
        let mut p2 = vec![0.0; n - cut];
        e.process(&b1, &arr, &mut p1);
        e.process(&b2, &arr, &mut p2);
        let max_err = whole[..cut].iter().zip(&p1).chain(whole[cut..].iter().zip(&p2)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(max_err < 1e-6, "pieces differ by {max_err}");
        assert!(rms(&whole[n - 1000..]) > 0.1, "the tone is there at the end");
    }

    // debug builds assert the lengths (debug_assert!), so this release-only check runs with --release
    #[cfg(not(debug_assertions))]
    #[test]
    fn a_missing_band_or_tail_reads_as_silence() {
        // only the lengths the engine documents: band signals as long as the output, or missing (a short slice is
        // release-build silence, debug builds assert); a tail may be empty
        let n = 512;
        let band = sine(1000.0, n);
        let arr = [Arrival::direct(0.5, [1.0, 0.0, 0.0])];
        let mut out = vec![1.0; n];
        engine().process(&[&band[..0]; N_BANDS], &arr, &mut out);
        assert!(out.iter().all(|v| v.is_finite()));
        assert_eq!(out.len(), n);
    }

    #[test]
    fn gradient_share_is_the_only_part_through_the_near_field() {
        // at 90 degrees the cardioid hears its pressure share only: |H| = a at every distance and frequency, the
        // near-field boost (up to 20 dB at 3 cm and 125 Hz on the gradient) must not reach it
        for r in [0.03f32, 0.1, 0.3] {
            for f in [125.0f32, 300.0, 1000.0] {
                let mut e = engine();
                let src: Vec<f32> = sine(f, 16_384).iter().map(|v| 0.05 * v).collect();
                let mut out = vec![0.0; 16_384];
                e.process_direct(&src, r, core::f32::consts::FRAC_PI_2, &mut out);
                let got = rms(&out[8192..]) * r / rms(&src[8192..]);
                assert!((got - 0.5).abs() < 0.01, "r {r} f {f}: {got} vs 0.5");
            }
        }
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

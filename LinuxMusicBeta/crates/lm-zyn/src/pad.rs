//! PADsynth: the harmonic profile, the long spectra and the bank of cyclic samples (`PADnoteParameters`).
//!
//! [`PadBank::build`] is the expensive part (up to dozens of IFFTs of 2^14..2^21 points): it runs on a build
//! thread with a progress callback, and only a **complete** bank is ever handed to a note (`Arc<PadBank>`), so no
//! note sees a half-built set. It allocates freely: it is not an audio-thread function.

use core::f32::consts::PI;
use libm::{atanf, cosf, expf, fabsf, floorf, fmodf, powf, sinf, sqrtf};
use lm_dsp::fft::{Complex, RealFft};

use crate::oscil::OscilGen;
use crate::params::PadParams;
use crate::resonance::Resonance;
use crate::rng::Rng;
use crate::{OSCIL_SIZE};

/// `PAD_MAX_SAMPLES`
pub const PAD_MAX_SAMPLES: usize = 64;

/// One sample of the bank
#[derive(Clone, Debug)]
pub struct PadSample {
    /// A power of two points, cyclic
    pub data: Vec<f32>,
    /// The frequency the sample was made for, Hz
    pub basefreq: f32,
}

/// The samples of a PADsynth (`sample[]`)
#[derive(Clone, Debug, Default)]
pub struct PadBank {
    pub samples: Vec<PadSample>,
}

/// The harmonic profile (the shape of one harmonic's frequency distribution), `size` points, max 1; the second value
/// is the estimated perceived bandwidth (`getprofile`)
pub fn get_profile(p: &PadParams, smp: &mut [f32]) -> f32 {
    let h = &p.profile;
    let size = smp.len();
    smp.fill(0.0);
    const SUPER: usize = 16;
    let basepar = powf(2.0, (1.0 - h.base_par1 as f32 / 127.0) * 12.0);
    let freqmult = floorf(powf(2.0, h.freqmult as f32 / 127.0 * 5.0) + 0.000001);
    let modfreq = floorf(powf(2.0, h.mod_freq as f32 / 127.0 * 5.0) + 0.000001);
    let modpar1 = powf(h.mod_par1 as f32 / 127.0, 4.0) * 5.0 / sqrtf(modfreq);
    let amppar1 = powf(2.0, powf(h.amp_par1 as f32 / 127.0, 2.0) * 10.0) - 0.999;
    let amppar2 = (1.0 - h.amp_par2 as f32 / 127.0) * 0.998 + 0.001;
    let width = powf(150.0 / (h.width as f32 + 22.0), 2.0);
    for i in 0..size * SUPER {
        let mut makezero = false;
        let mut x = i as f32 / (size as f32 * SUPER as f32);
        let mut origx = x;
        x = (x - 0.5) * width + 0.5;
        if x < 0.0 {
            x = 0.0;
            makezero = true;
        } else if x > 1.0 {
            x = 1.0;
            makezero = true;
        }
        match h.onehalf {
            1 => x = x * 0.5 + 0.5,
            2 => x *= 0.5,
            _ => {}
        }
        let before = x;
        x *= freqmult;
        x += sinf(before * 3.141_592_6 * modfreq) * modpar1;
        x = fmodf(x + 1000.0, 1.0) * 2.0 - 1.0;
        let mut f = match h.base_type {
            1 => {
                let f = expf(-(x * x) * basepar);
                if f < 0.4 { 0.0 } else { 1.0 }
            }
            2 => expf(-fabsf(x) * sqrtf(basepar)),
            _ => expf(-(x * x) * basepar),
        };
        if makezero {
            f = 0.0;
        }
        let mut amp = 1.0;
        origx = origx * 2.0 - 1.0;
        match h.amp_type {
            1 => amp = expf(-(origx * origx) * 10.0 * amppar1),
            2 => amp = 0.5 * (1.0 + cosf(3.141_592_6 * origx * sqrtf(amppar1 * 4.0 + 1.0))),
            3 => amp = 1.0 / (powf(origx * (amppar1 * 2.0 + 0.8), 14.0) + 1.0),
            _ => {}
        }
        let mut fin = f;
        if h.amp_type != 0 {
            match h.amp_mode {
                0 => fin = amp * (1.0 - amppar2) + fin * amppar2,
                1 => fin *= amp * (1.0 - amppar2) + amppar2,
                2 => fin /= amp + powf(amppar2, 4.0) * 20.0 + 0.0001,
                3 => fin = amp / (fin + powf(amppar2, 4.0) * 20.0 + 0.0001),
                _ => {}
            }
        }
        smp[i / SUPER] += fin / SUPER as f32;
    }
    let mut max = 0.0f32;
    for v in smp.iter_mut() {
        if *v < 0.0 {
            *v = 0.0;
        }
        max = max.max(*v);
    }
    if max < 0.00001 {
        max = 1.0;
    }
    for v in smp.iter_mut() {
        *v /= max;
    }
    if !h.autoscale {
        return 0.5;
    }
    let mut sum = 0.0;
    let mut i = 0;
    while i < size / 2 - 2 {
        sum += smp[i] * smp[i] + smp[size - i - 1] * smp[size - i - 1];
        if sum >= 4.0 {
            break;
        }
        i += 1;
    }
    1.0 - 2.0 * i as f32 / size as f32
}

/// The real bandwidth of the harmonics in cents (`setPbandwidth`)
pub fn bandwidth_cents(bandwidth: u16) -> f32 {
    let r = powf(bandwidth as f32 / 1000.0, 1.1);
    powf(10.0, r * 4.0) * 0.25
}

/// The position of harmonic `n` (1-based) in the spectrum, a multiple of the fundamental (`getNhr`)
pub fn harmonic_position(p: &PadParams, n: usize) -> f32 {
    let [ty, p1, p2, p3] = p.hrpos;
    let par1 = powf(10.0, -(1.0 - p1 as f32 / 255.0) * 3.0);
    let par2 = p2 as f32 / 255.0;
    let nf = n as f32;
    let n0 = nf - 1.0;
    let result = match ty {
        1 => {
            let thresh = (par2 * par2 * 100.0) as i32 as f32 + 1.0;
            if nf < thresh { nf } else { 1.0 + n0 + (n0 - thresh + 1.0) * par1 * 8.0 }
        }
        2 => {
            let thresh = (par2 * par2 * 100.0) as i32 as f32 + 1.0;
            if nf < thresh { nf } else { 1.0 + n0 - (n0 - thresh + 1.0) * par1 * 0.90 }
        }
        3 => {
            let tmp = par1 * 100.0 + 1.0;
            powf(n0 / tmp, 1.0 - par2 * 0.8) * tmp + 1.0
        }
        4 => n0 * (1.0 - par1) + powf(n0 * 0.1, par2 * 3.0 + 1.0) * par1 * 10.0 + 1.0,
        5 => n0 + sinf(n0 * par2 * par2 * PI * 0.999) * sqrtf(par1) * 2.0 + 1.0,
        6 => {
            let tmp = powf(par2 * 2.0, 2.0) + 0.1;
            n0 * powf(1.0 + par1 * powf(n0 * 0.8, tmp), tmp) + 1.0
        }
        7 => (nf + p1 as f32 / 255.0) / (p1 as f32 / 255.0 + 1.0),
        _ => nf,
    };
    let par3 = p3 as f32 / 255.0;
    let iresult = floorf(result + 0.5);
    iresult + (1.0 - par3) * (result - iresult)
}

/// What the spectrum generators need besides the parameters
struct Gen<'a> {
    p: &'a PadParams,
    sr: f32,
    harmonics: &'a [f32],
    resonance: &'a Resonance,
}

impl Gen<'_> {
    /// Bandwidth mode (`generatespectrum_bandwidthMode`)
    fn bandwidth_mode(&self, spectrum: &mut [f32], basefreq: f32, profile: &[f32], bwadjust: f32) {
        spectrum.fill(0.0);
        let size = spectrum.len();
        let profilesize = profile.len();
        let bandwidthcents = bandwidth_cents(self.p.bandwidth);
        let power = match self.p.bw_scale {
            1 => 0.0,
            2 => 0.25,
            3 => 0.5,
            4 => 0.75,
            5 => 1.5,
            6 => 2.0,
            7 => -0.5,
            _ => 1.0,
        };
        for nh in 1..self.harmonics.len() {
            let realfreq = harmonic_position(self.p, nh) * basefreq;
            if realfreq > self.sr * 0.49999 || realfreq < 20.0 {
                break;
            }
            if self.harmonics[nh - 1] < 1e-4 {
                continue;
            }
            let mut bw = (powf(2.0, bandwidthcents / 1200.0) - 1.0) * basefreq / bwadjust;
            bw *= powf(realfreq / basefreq, power);
            let ibw = (bw / (self.sr * 0.5) * size as f32) as usize + 1;
            let mut amp = self.harmonics[nh - 1];
            if self.resonance.enabled {
                amp *= self.resonance.response(realfreq);
            }
            if ibw > profilesize {
                let rap = sqrtf(profilesize as f32 / ibw as f32);
                let cfreq = (realfreq / (self.sr * 0.5) * size as f32) as i64 - (ibw / 2) as i64;
                for i in 0..ibw {
                    let src = ((i as f32 * rap * rap) as usize).min(profilesize - 1);
                    let spfreq = i as i64 + cfreq;
                    if spfreq < 0 {
                        continue;
                    }
                    if spfreq as usize >= size {
                        break;
                    }
                    spectrum[spfreq as usize] += amp * profile[src] * rap;
                }
            } else {
                let rap = sqrtf(ibw as f32 / profilesize as f32);
                let ibasefreq = realfreq / (self.sr * 0.5) * size as f32;
                for (i, pv) in profile.iter().enumerate() {
                    let mut idfreq = i as f32 / profilesize as f32 - 0.5;
                    idfreq *= ibw as f32;
                    let spfreq = (idfreq + ibasefreq) as i64;
                    let fspfreq = fmodf(idfreq + ibasefreq, 1.0);
                    if spfreq <= 0 {
                        continue;
                    }
                    if spfreq as usize >= size - 1 {
                        break;
                    }
                    let k = spfreq as usize;
                    spectrum[k] += amp * pv * rap * (1.0 - fspfreq);
                    spectrum[k + 1] += amp * pv * rap * fspfreq;
                }
            }
        }
    }

    /// Discrete and continuous modes (`generatespectrum_otherModes`)
    fn other_modes(&self, spectrum: &mut [f32], basefreq: f32) {
        spectrum.fill(0.0);
        let size = spectrum.len();
        for nh in 1..self.harmonics.len() {
            let realfreq = harmonic_position(self.p, nh) * basefreq;
            if realfreq > self.sr * 0.49999 || realfreq < 20.0 {
                break;
            }
            let mut amp = self.harmonics[nh - 1];
            if self.resonance.enabled {
                amp *= self.resonance.response(realfreq);
            }
            let cfreq = ((realfreq / (self.sr * 0.5) * size as f32) as usize).min(size - 1);
            spectrum[cfreq] = amp + 1e-9;
        }
        if self.p.mode != 1 {
            let mut old = 0usize;
            for k in 1..size {
                if spectrum[k] > 1e-10 || k == size - 1 {
                    let delta = k - old;
                    let (v1, v2) = (spectrum[old], spectrum[k]);
                    let idelta = 1.0 / delta as f32;
                    for i in 0..delta {
                        let x = idelta * i as f32;
                        spectrum[old + i] = v1 * (1.0 - x) + v2 * x;
                    }
                    old = k;
                }
            }
        }
    }
}

impl PadBank {
    /// How many samples a quality setting makes (`samplemax`)
    pub fn sample_count(p: &PadParams) -> usize {
        let q = &p.quality;
        let mut samplemax = q.oct as usize + 1;
        let smpoct = match q.smpoct {
            5 => 6,
            6 => 12,
            n => n as usize,
        };
        if smpoct != 0 {
            samplemax *= smpoct;
        } else {
            samplemax = samplemax / 2 + 1;
        }
        samplemax.clamp(1, PAD_MAX_SAMPLES)
    }

    /// The length of each sample, points
    pub fn sample_size(p: &PadParams) -> usize {
        1usize << (p.quality.samplesize.min(7) as usize + 14)
    }

    /// Builds the whole bank (`applyparameters`). `progress(done, total)` is called after each sample; the dice are
    /// seeded from `seed`, so the same parameters and seed give the same bank. `custom_base` is the oscillator's
    /// custom base function (cos, sin per harmonic) when it uses base function 127
    pub fn build(
        p: &PadParams,
        sample_rate: f32,
        seed: u32,
        custom_base: Option<&[(f32, f32)]>,
        progress: &mut dyn FnMut(usize, usize),
    ) -> PadBank {
        let samplesize = Self::sample_size(p);
        let spectrumsize = samplesize / 2;
        let mut spectrum = vec![0.0f32; spectrumsize];
        let mut profile = vec![0.0f32; 512];
        let bwadjust = get_profile(p, &mut profile);
        let q = &p.quality;
        let mut basefreq = 65.406 * powf(2.0, (q.basenote / 2) as f32);
        if q.basenote % 2 == 1 {
            basefreq *= 1.5;
        }
        let samplemax = Self::sample_count(p);
        let oct1 = q.oct as f32 + 1.0;
        let adj: Vec<f32> = (0..samplemax).map(|n| oct1 * n as f32 / samplemax as f32).collect();
        // the harmonic structure: an oscillator whose `get` returns magnitudes
        let mut og = OscilGen::new(OSCIL_SIZE, sample_rate);
        og.set_ad_vs_pad(true);
        if let Some(c) = custom_base {
            let spec: Vec<Complex> = c.iter().map(|(a, b)| Complex::new(*a, *b)).collect();
            og.set_custom_base(&spec);
        }
        og.prepare(&p.oscil);
        let mut fft = RealFft::new(samplesize);
        let mut bins = vec![Complex::ZERO; spectrumsize + 1];
        let mut out = vec![0.0f32; samplesize];
        let mut harmonics = vec![0.0f32; OSCIL_SIZE / 2];
        let mut rng = Rng::new(seed);
        let mut bank = PadBank { samples: Vec::with_capacity(samplemax) };
        for n in 0..samplemax {
            let tmp = adj[n] - adj[samplemax - 1] * 0.5;
            let bf = basefreq * powf(2.0, tmp);
            harmonics.fill(0.0);
            let mut dummy = Rng::new(0);
            og.get(&mut harmonics, bf, None, &mut dummy);
            let max = harmonics.iter().cloned().fold(0.0f32, f32::max);
            let max = if max < 0.000_001 { 1.0 } else { max };
            for h in harmonics.iter_mut() {
                *h /= max;
            }
            let g = Gen { p, sr: sample_rate, harmonics: &harmonics, resonance: &p.resonance };
            if p.mode == 0 {
                g.bandwidth_mode(&mut spectrum, bf, &profile, bwadjust);
            } else {
                g.other_modes(&mut spectrum, bf);
            }
            // random phases, one IFFT, no window
            bins[0] = Complex::ZERO;
            for i in 1..spectrumsize {
                let ph = rng.next_f32() * 2.0 * PI;
                bins[i] = Complex::new(spectrum[i] * cosf(ph), spectrum[i] * sinf(ph));
            }
            bins[spectrumsize] = Complex::ZERO;
            fft.inverse(&bins, &mut out);
            // RMS normalise
            let mut rms = sqrtf(out.iter().map(|v| v * v).sum::<f32>());
            if rms < 0.000_001 {
                rms = 1.0;
            }
            rms *= sqrtf(262_144.0 / samplesize as f32);
            let k = 1.0 / rms * 50.0;
            let data: Vec<f32> = out.iter().map(|v| v * k).collect();
            bank.samples.push(PadSample { data, basefreq: bf });
            progress(n + 1, samplemax);
        }
        bank
    }

    /// The sample closest (in log frequency) to `freq` (`PADnote::setup`'s search)
    pub fn closest(&self, freq: f32) -> usize {
        let logf = libm::logf(freq.max(1.0));
        let mut best = 0;
        let mut dist = f32::MAX;
        for (i, s) in self.samples.iter().enumerate() {
            let d = fabsf(logf - libm::logf(s.basefreq + 0.0001));
            if d < dist {
                dist = d;
                best = i;
            }
        }
        best
    }
}

#[allow(dead_code)]
fn _atan(x: f32) -> f32 {
    atanf(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quick() -> PadParams {
        let mut p = PadParams::default();
        p.quality = crate::params::PadQuality { samplesize: 0, basenote: 4, oct: 1, smpoct: 1 }; // 16384 points, 2 samples
        p.oscil.base_func = 3;
        p.oscil.base_par = 127;
        p
    }

    #[test]
    fn profile_is_normalised_and_centred() {
        let p = PadParams::default();
        let mut prof = vec![0.0; 512];
        let bw = get_profile(&p, &mut prof);
        let max = prof.iter().cloned().fold(0.0f32, f32::max);
        assert!((max - 1.0).abs() < 1e-6);
        // a gaussian around the middle... the original's profile is 0..1 cyclic: peaks at the ends and the middle? it
        // is symmetric
        for i in 0..256 {
            assert!((prof[i] - prof[511 - i]).abs() < 0.02, "{i}");
        }
        assert!(bw > 0.0 && bw <= 1.0);
        let mut q = p.clone();
        q.profile.autoscale = false;
        assert_eq!(get_profile(&q, &mut prof), 0.5);
    }

    #[test]
    fn harmonic_positions() {
        let mut p = PadParams::default();
        for n in 1..20 {
            assert_eq!(harmonic_position(&p, n), n as f32);
        }
        p.hrpos = [7, 128, 64, 0]; // type 7: (n + a) / (a + 1)
        let a = 128.0 / 255.0;
        assert!((harmonic_position(&p, 4) - (4.0 + a) / (a + 1.0)).abs() < 1e-3);
        // 100% "return to integers" (par3 = 255) snaps to the nearest integer
        p.hrpos = [5, 200, 200, 255];
        for n in 1..10 {
            assert_eq!(harmonic_position(&p, n), floorf(harmonic_position(&p, n) + 0.5));
        }
    }

    #[test]
    fn bandwidth_law() {
        assert!((bandwidth_cents(0) - 0.25).abs() < 1e-4);
        assert!(bandwidth_cents(500) > 1.0 && bandwidth_cents(1000) > 2000.0);
    }

    #[test]
    fn bank_has_the_right_shape_and_level() {
        let p = quick();
        let mut calls = 0;
        let bank = PadBank::build(&p, 48_000.0, 1, None, &mut |d, t| {
            assert!(d <= t);
            calls += 1;
        });
        assert_eq!(bank.samples.len(), 2);
        assert_eq!(calls, 2);
        for s in &bank.samples {
            assert_eq!(s.data.len(), 16384);
            assert!(s.data.iter().all(|v| v.is_finite()));
            // RMS = 50 / sqrt(16384) * sqrt(262144 / 16384)... the original's normalisation: |data|_2 = 50 / sqrt(262144/size)
            let l2 = libm::sqrtf(s.data.iter().map(|v| v * v).sum::<f32>());
            let want = 50.0 / libm::sqrtf(262_144.0 / 16384.0);
            assert!((l2 / want - 1.0).abs() < 0.01, "{l2} {want}");
        }
        // base frequencies: basenote 4 -> 65.406 * 4 = 261.6 Hz, spread over 2 octaves... around it
        let f0 = bank.samples[0].basefreq;
        let f1 = bank.samples[1].basefreq;
        assert!((f1 / f0 - 2.0).abs() < 1e-3 || (f1 / f0 - libm::powf(2.0, 1.0)).abs() < 0.01 || f1 > f0);
        assert_eq!(bank.closest(f1 * 1.01), 1);
        assert_eq!(bank.closest(f0 * 0.99), 0);
        // deterministic and seed-dependent
        let again = PadBank::build(&p, 48_000.0, 1, None, &mut |_, _| {});
        assert_eq!(again.samples[0].data, bank.samples[0].data);
        let other = PadBank::build(&p, 48_000.0, 2, None, &mut |_, _| {});
        assert_ne!(other.samples[0].data, bank.samples[0].data);
    }

    #[test]
    fn discrete_mode_puts_energy_at_the_harmonics() {
        let mut p = quick();
        p.mode = 1;
        p.oscil.base_func = 2; // square-ish: odd harmonics
        p.oscil.base_par = 64;
        let bank = PadBank::build(&p, 48_000.0, 3, None, &mut |_, _| {});
        let s = &bank.samples[0];
        let n = s.data.len();
        let mut fft = RealFft::new(n);
        let mut spec = vec![Complex::ZERO; n / 2 + 1];
        fft.forward(&s.data, &mut spec);
        let mag = |hz: f32| {
            let k = (hz / 48_000.0 * n as f32).round() as usize;
            spec[k].re.hypot(spec[k].im)
        };
        let f = s.basefreq;
        assert!(mag(f) > 20.0 * mag(f * 1.5), "{} {}", mag(f), mag(f * 1.5));
        assert!(mag(3.0 * f) > 20.0 * mag(2.0 * f));
    }
}

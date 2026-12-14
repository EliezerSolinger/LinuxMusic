//! The ADDsynth note (`ADnote`): up to 8 voices, each an oscillator (a pre-made wave table, or noise) with its own
//! amplitude, frequency and filter sections, unison sub-voices, and optional modulation (morph, ring, phase, frequency)
//! by another voice's output or by an own modulator table; summed through the global section.
//!
//! Differences from the original, each on purpose: cubic table reads; the tables are cut at the highest frequency
//! the note can reach (built into [`AddTables`]); every control is interpolated across the control step (the
//! original's special 10-sample ramp for rising amplitudes and its per-buffer thresholds are gone); a note start
//! fades in over ~1.5 ms; a finished envelope fades the voice out over one step; the voice filters are set with
//! frequency and Q on the same call for every filter category.

use libm::{expf, logf, powf};

use crate::envelope::Envelope;
use crate::filter::Filter;
use crate::halfband::Decimator;
use crate::lfo::Lfo;
use crate::note::{Controls, Gl, TICK, noise_at, pan_gains, read_cubic};
use crate::oscil::OscilGen;
use crate::params::{AddParams, AddVoice, NUM_VOICES};
use crate::resonance::Resonance;
use crate::rng::Rng;
use crate::unison::{UnisonParams, UnisonVoices};
use crate::util::{fade_in, fixed_freq, get_detune, vel_f, voice_volume};
use crate::{OSCIL_SIZE, filter::FilterParams};

/// `FM_AMP_MULTIPLIER`
const FM_AMP_MULTIPLIER: f32 = 14.712_806;

/// The wave tables of one oscillator of one voice: a table per key per random variant
#[derive(Clone, Debug, Default)]
pub struct VoiceTables {
    pub variants: usize,
    /// `[key][variant][OSCIL_SIZE]`, 128 keys
    pub data: Vec<f32>,
    /// The start position each table asks for (phase randomness below 64)
    pub starts: Vec<u32>,
}

impl VoiceTables {
    #[inline]
    pub fn table(&self, key: u8, variant: usize) -> &[f32] {
        let i = (key as usize * self.variants + variant % self.variants) * OSCIL_SIZE;
        &self.data[i..i + OSCIL_SIZE]
    }

    #[inline]
    pub fn start(&self, key: u8, variant: usize) -> u32 {
        self.starts[key as usize * self.variants + variant % self.variants]
    }
}

/// All the tables of an ADD engine: the voice's own and its modulator's
#[derive(Clone, Debug, Default)]
pub struct AddTables {
    /// `[voice][0 oscillator, 1 modulator]`, empty where unused
    pub tables: Vec<[VoiceTables; 2]>,
}

/// The note frequency of a voice's carrier at key `key`, from the note's base frequency (the voice's detunes and the
/// fixed-frequency option; `bw_rel` the bandwidth controller times the bandwidth multiplier)
pub fn voice_base_freq(p: &AddParams, v: &AddVoice, basefreq: f32, key: u8, bw_rel: f32) -> f32 {
    let (detune, fine) = voice_detunes(p, v);
    let global = get_detune(p.global.detune_type, p.global.coarse_detune, p.global.detune);
    let d = detune / 100.0 + fine / 100.0 * bw_rel + global / 100.0;
    let base = if v.fixed_freq { fixed_freq(v.fixed_freq_et, key) } else { basefreq };
    base * powf(2.0, d / 12.0)
}

fn voice_detunes(p: &AddParams, v: &AddVoice) -> (f32, f32) {
    let ty = if v.detune_type != 0 { v.detune_type } else { p.global.detune_type };
    (get_detune(ty, v.coarse_detune, 8192), get_detune(ty, 0, v.detune))
}

fn fm_detune(p: &AddParams, v: &AddVoice) -> f32 {
    let ty = if v.fm_detune_type != 0 { v.fm_detune_type } else { p.global.detune_type };
    get_detune(ty, v.fm_coarse_detune, v.fm_detune)
}

/// Builds the tables of an ADD engine for the 128 keys (`key_hz`). `seed` makes the random variants. For the build
/// thread: it allocates and runs `128 x voices x variants` IFFTs
pub fn build_tables(p: &AddParams, customs: &[(usize, bool, Vec<(f32, f32)>)], sr: f32, seed: u32, key_hz: &[f32; 128]) -> AddTables {
    let n = OSCIL_SIZE;
    // one prepared generator per voice oscillator and modulator
    let mut gens: Vec<[Option<OscilGen>; 2]> = (0..NUM_VOICES).map(|_| [None, None]).collect();
    for v in 0..NUM_VOICES {
        let vp = &p.voices[v];
        for fm in 0..2 {
            let params = if fm == 0 { &vp.oscil } else { &vp.fm_oscil };
            let mut g = OscilGen::new(n, sr);
            if let Some((_, _, c)) = customs.iter().find(|(cv, cf, _)| *cv == v && *cf == (fm == 1)) {
                let spec: Vec<lm_dsp::fft::Complex> = c.iter().map(|(a, b)| lm_dsp::fft::Complex::new(*a, *b)).collect();
                g.set_custom_base(&spec);
            }
            g.prepare(params);
            gens[v][fm] = Some(g);
        }
    }
    let res: &Resonance = &p.resonance;
    let mut out = AddTables { tables: (0..NUM_VOICES).map(|_| [VoiceTables::default(), VoiceTables::default()]).collect() };
    let bwmult = p.bandwidth_detune_multiplier();
    let mut rng = Rng::new(seed);
    for v in 0..NUM_VOICES {
        let vp = &p.voices[v];
        let used_as_source = |fm: usize| p.voices.iter().any(|w| w.enabled && if fm == 0 { w.ext_oscil == v as i8 } else { w.ext_fm_oscil == v as i8 });
        for fm in 0..2usize {
            let needed = if fm == 0 {
                vp.enabled && vp.kind == 0
            } else {
                vp.enabled && vp.fm_enabled != 0 && vp.fm_voice < 0
            };
            if !needed && !used_as_source(fm) {
                continue;
            }
            // which generator makes this voice's table: its own, or the external voice's
            let ext = if fm == 0 { vp.ext_oscil } else { vp.ext_fm_oscil };
            let src = if ext >= 0 { ext as usize } else { v };
            let params = if fm == 0 { &p.voices[src].oscil } else { &p.voices[src].fm_oscil };
            let variants = if params.rand > 64 || params.amprand_type != 0 { 4 } else { 1 };
            let mut vt = VoiceTables { variants, data: vec![0.0; 128 * variants * n], starts: vec![0; 128 * variants] };
            for key in 0..128usize {
                let base = voice_base_freq(p, vp, key_hz[key], key as u8, bwmult);
                for var in 0..variants {
                    let g = gens[src][fm].as_mut().expect("prepared");
                    g.set_rand_seed(rng.next_u32());
                    let i = key * variants + var;
                    let mut r = Rng::new(rng.next_u32());
                    let (freq, resonance) = if fm == 0 {
                        // cut at the highest frequency the note reaches: bend, vibrato and unison
                        (base * CUT_MARGIN, if vp.resonance { Some(res) } else { None })
                    } else {
                        let morph_or_ring = vp.fm_enabled == 1 || vp.fm_enabled == 2;
                        let f = if params.adaptive != 0 || morph_or_ring {
                            base * powf(2.0, fm_detune(p, vp) / 1200.0) * CUT_MARGIN
                        } else {
                            1.0
                        };
                        (f, None)
                    };
                    let slot = &mut vt.data[i * n..(i + 1) * n];
                    let start = g.get(slot, freq, resonance, &mut r);
                    vt.starts[i] = start as u32;
                }
            }
            out.tables[v][fm] = vt;
        }
    }
    out
}

/// How far above its nominal frequency a note's harmonics are kept (bend, glide, vibrato, unison; a fifth)
pub const CUT_MARGIN: f32 = 1.5;

/// The sound of an ADD engine's FM kinds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fm {
    None,
    Morph,
    Ring,
    Phase,
    Freq,
}

#[derive(Debug)]
struct Voice {
    on: bool,
    noise: bool,
    fm: Fm,
    fm_voice: i32,
    // which tables
    osc_src: usize,
    fm_src: usize,
    variant: usize,
    fm_variant: usize,
    unison: UnisonVoices,
    pos: Vec<f64>,
    pos_fm: Vec<f64>,
    fm_old: Vec<f32>,
    fm_hist: Vec<[f32; 3]>,
    dec: Vec<Decimator>,
    amp_env: Option<Envelope>,
    amp_lfo: Option<Lfo>,
    freq_env: Option<Envelope>,
    freq_lfo: Option<Lfo>,
    filter_l: Option<Filter>,
    filter_r: Option<Filter>,
    filter_env: Option<Envelope>,
    filter_lfo: Option<Lfo>,
    fm_freq_env: Option<Envelope>,
    fm_amp_env: Option<Envelope>,
    filter_center: f32,
    filter_tracking: f32,
    filter_q: f32,
    volume: f32,
    panning: f32,
    old_amp: f32,
    new_amp: f32,
    fm_old_amp: f32,
    fm_new_amp: f32,
    fm_volume: f32,
    delay_ticks: i32,
    /// Speed in table points per sample, per sub-voice
    speed: Vec<f64>,
    speed_fm: Vec<f64>,
    played: usize,
    ending: bool,
}

/// An ADDsynth note, pre-sized for an [`AddParams`]
#[derive(Debug)]
pub struct AddNote {
    sr: f32,
    dt: f32,
    active: bool,
    stereo: bool,
    key: u8,
    basefreq: f32,
    gl: Gl,
    voices: Vec<Voice>,
    unison_wave: Vec<f32>,
    voice_out: Vec<f32>,
    rng: Rng,
    fade_len: usize,
    ending: bool,
    bw_mult: f32,
    time_s: f32,
    noise_seed: u32,
}

fn opt_env(on: bool, p: &crate::envelope::EnvelopeParams, f: f32) -> Option<Envelope> {
    on.then(|| Envelope::new(p, f))
}

impl AddNote {
    pub fn new(p: &AddParams, sr: f32) -> Self {
        let max_unison = p.voices.iter().map(|v| (v.unison_size as usize).max(1)).max().unwrap_or(1);
        let voices = p
            .voices
            .iter()
            .map(|v| {
                let u = (v.unison_size as usize).max(1);
                Voice {
                    on: false,
                    noise: false,
                    fm: Fm::None,
                    fm_voice: -1,
                    osc_src: 0,
                    fm_src: 0,
                    variant: 0,
                    fm_variant: 0,
                    unison: UnisonVoices::with_capacity(u),
                    pos: vec![0.0; u],
                    pos_fm: vec![0.0; u],
                    fm_old: vec![0.0; u],
                    fm_hist: vec![[0.0; 3]; u],
                    dec: vec![Decimator::new(); u],
                    amp_env: None,
                    amp_lfo: None,
                    freq_env: None,
                    freq_lfo: None,
                    filter_l: v.filter_enabled.then(|| Filter::new(&v.filter, sr)),
                    filter_r: v.filter_enabled.then(|| Filter::new(&v.filter, sr)),
                    filter_env: None,
                    filter_lfo: None,
                    fm_freq_env: None,
                    fm_amp_env: None,
                    filter_center: 0.0,
                    filter_tracking: 0.0,
                    filter_q: 1.0,
                    volume: 1.0,
                    panning: 0.5,
                    old_amp: 1.0,
                    new_amp: 1.0,
                    fm_old_amp: 0.0,
                    fm_new_amp: 0.0,
                    fm_volume: 0.0,
                    delay_ticks: 0,
                    speed: vec![0.0; u],
                    speed_fm: vec![0.0; u],
                    played: 0,
                    ending: false,
                }
            })
            .collect();
        Self {
            sr,
            dt: TICK as f32 / sr,
            active: false,
            stereo: p.global.stereo,
            key: 60,
            basefreq: 440.0,
            gl: Gl::new(&p.global, sr),
            voices,
            unison_wave: vec![0.0; max_unison * TICK],
            voice_out: vec![0.0; NUM_VOICES * TICK],
            rng: Rng::new(1),
            fade_len: ((sr * 0.0015) as usize).max(8),
            ending: false,
            bw_mult: 1.0,
            time_s: 0.0,
            noise_seed: 1,
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Starts the note on `key` at `freq` Hz (`ADnote` constructor + `initparameters`). `tables` are the engine's
    /// tables; `seed` the note's dice; `time_s` the part's time for continuous LFOs
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, p: &AddParams, tables: &AddTables, key: u8, freq: f32, velocity: f32, seed: u32, time_s: f32) {
        self.rng = Rng::new(seed);
        self.noise_seed = self.rng.next_u32();
        self.active = true;
        self.ending = false;
        self.key = key;
        self.basefreq = freq;
        self.stereo = p.global.stereo;
        self.time_s = time_s;
        let dt = self.dt;
        self.gl.start(&p.global, freq, velocity, time_s, &mut self.rng, self.sr, dt, self.stereo);
        self.bw_mult = p.bandwidth_detune_multiplier();
        let detunes_global = get_detune(p.global.detune_type, p.global.coarse_detune, p.global.detune);
        let _ = detunes_global;
        for (nv, vp) in p.voices.iter().enumerate() {
            let vseed = self.rng.next_u32();
            let v = &mut self.voices[nv];
            v.on = vp.enabled;
            v.ending = false;
            v.played = 0;
            if !vp.enabled {
                continue;
            }
            v.noise = vp.kind != 0;
            v.fm = match vp.fm_enabled {
                1 => Fm::Morph,
                2 => Fm::Ring,
                3 => Fm::Phase,
                4 => Fm::Freq,
                _ => Fm::None,
            };
            v.fm_voice = if (vp.fm_voice as i32) >= nv as i32 { -1 } else { vp.fm_voice as i32 };
            v.osc_src = if vp.ext_oscil >= 0 { vp.ext_oscil as usize } else { nv };
            v.fm_src = if vp.ext_fm_oscil >= 0 { vp.ext_fm_oscil as usize } else { nv };
            let mut r = Rng::new(vseed);
            let variants = tables.tables[nv][0].variants.max(1);
            v.variant = (r.next_u32() as usize) % variants;
            let fvariants = tables.tables[nv][1].variants.max(1);
            v.fm_variant = (r.next_u32() as usize) % fvariants;
            v.unison.reset(
                &UnisonParams {
                    size: vp.unison_size.max(1),
                    frequency_spread: vp.unison_frequency_spread,
                    stereo_spread: vp.unison_stereo_spread,
                    vibrato: vp.unison_vibrato,
                    vibrato_speed: vp.unison_vibrato_speed,
                    invert_phase: vp.unison_invert_phase,
                },
                &mut r,
            );
            let u = v.unison.size();
            // start positions: the table's own start (phase randomness) plus the voice's phase, other sub-voices random
            let start_tab = if v.noise { 0 } else { tables.tables[nv][0].start(key, v.variant) as i64 };
            let phase_off = ((vp.oscil_phase as f32 - 64.0) / 128.0 * OSCIL_SIZE as f32 + OSCIL_SIZE as f32 * 4.0) as i64;
            let mut start = (start_tab + phase_off).rem_euclid(OSCIL_SIZE as i64);
            for k in 0..u {
                v.pos[k] = start as f64;
                start = (r.next_f32() * vp.unison_phase_randomness as f32 / 127.0 * (OSCIL_SIZE - 1) as f32) as i64;
                v.fm_old[k] = 0.0;
                v.fm_hist[k] = [0.0; 3];
                v.dec[k].clear();
            }
            if v.fm != Fm::None && v.fm_voice < 0 {
                let fstart = tables.tables[nv][1].start(key, v.fm_variant) as i64;
                let add = ((vp.fm_oscil_phase as f32 - 64.0) / 128.0 * OSCIL_SIZE as f32 + OSCIL_SIZE as f32 * 4.0) as i64;
                for k in 0..u {
                    v.pos_fm[k] = ((v.pos[k] as i64 + fstart + add).rem_euclid(OSCIL_SIZE as i64)) as f64;
                }
            }
            // amplitude
            v.volume = voice_volume(vp.volume) * vel_f(velocity, vp.amp_vel_sense);
            if vp.volume_minus {
                v.volume = -v.volume;
            }
            v.panning = if vp.panning == 0 { r.next_f32() } else { vp.panning as f32 / 128.0 };
            v.amp_env = opt_env(vp.amp_env_enabled, &vp.amp_env, freq);
            v.amp_lfo = vp.amp_lfo_enabled.then(|| Lfo::new(&vp.amp_lfo, freq, time_s, r.next_u32()));
            v.new_amp = 1.0;
            if let Some(e) = v.amp_env.as_mut() {
                e.out_db(dt);
                v.new_amp *= e.out_db(dt);
            }
            if let Some(l) = v.amp_lfo.as_mut() {
                v.new_amp *= l.amp_out(dt);
            }
            v.old_amp = v.new_amp;
            v.freq_env = opt_env(vp.freq_env_enabled, &vp.freq_env, freq);
            v.freq_lfo = vp.freq_lfo_enabled.then(|| Lfo::new(&vp.freq_lfo, freq, time_s, r.next_u32()));
            if vp.filter_enabled {
                if let Some(f) = v.filter_l.as_mut() {
                    f.restart(&vp.filter, self.sr);
                }
                if let Some(f) = v.filter_r.as_mut() {
                    f.restart(&vp.filter, self.sr);
                }
            }
            v.filter_env = opt_env(vp.filter_env_enabled, &vp.filter_env, freq);
            v.filter_lfo = vp.filter_lfo_enabled.then(|| Lfo::new(&vp.filter_lfo, freq, time_s, r.next_u32()));
            v.filter_center = vp.filter.get_freq();
            v.filter_tracking = vp.filter.get_freq_tracking(freq);
            v.filter_q = vp.filter.get_q();
            // modulator
            let vbf = voice_base_freq(p, vp, freq, key, self.bw_mult);
            let fmvoldamp_base = vp.fm_volume_damp as f32 / 64.0;
            let mut fmvol = match v.fm {
                Fm::Phase => {
                    let damp = powf(440.0 / vbf, fmvoldamp_base);
                    (expf(vp.fm_volume as f32 / 127.0 * FM_AMP_MULTIPLIER) - 1.0) * damp * 4.0
                }
                Fm::Freq => {
                    let damp = powf(440.0 / vbf, fmvoldamp_base - 1.0);
                    (expf(vp.fm_volume as f32 / 127.0 * FM_AMP_MULTIPLIER) - 1.0) * damp * 4.0
                }
                _ => {
                    let damp = powf(440.0 / vbf, fmvoldamp_base - 1.0).min(1.0);
                    vp.fm_volume as f32 / 127.0 * damp
                }
            };
            fmvol *= vel_f(velocity, vp.fm_vel_sense);
            v.fm_volume = fmvol;
            v.fm_freq_env = opt_env(vp.fm_freq_env_enabled, &vp.fm_freq_env, freq);
            v.fm_amp_env = opt_env(vp.fm_amp_env_enabled, &vp.fm_amp_env, freq);
            v.fm_new_amp = v.fm_volume;
            if let Some(e) = v.fm_amp_env.as_mut() {
                v.fm_new_amp *= e.out_db(dt);
            }
            v.fm_old_amp = v.fm_new_amp;
            let delay_s = (expf(vp.delay as f32 / 127.0 * logf(50.0)) - 1.0) / 10.0;
            v.delay_ticks = (delay_s / dt).ceil() as i32;
            for k in 0..u {
                v.speed[k] = 0.0;
                v.speed_fm[k] = 0.0;
            }
            if vp.filter_bypass {
                // nothing: handled at mix time
            }
        }
        // the first tick computes the real values
        self.tick_pending();
    }

    fn tick_pending(&mut self) {
        // The next render's first chunk runs a tick (phase 0); nothing to do now
    }

    /// Releases the key
    pub fn release(&mut self) {
        self.gl.freq_env.release();
        self.gl.filter_env.release();
        self.gl.amp_env.release();
        for v in &mut self.voices {
            for e in [&mut v.amp_env, &mut v.freq_env, &mut v.filter_env, &mut v.fm_freq_env, &mut v.fm_amp_env].into_iter().flatten() {
                e.release();
            }
        }
    }

    /// Whether the note has ended (its amplitude envelope finished and faded)
    pub fn finished(&self) -> bool {
        !self.active
    }

    /// The control step: call at the start of every tick (phase 0) before the chunks
    pub fn begin_tick(&mut self, p: &AddParams, ctl: &Controls, freq_now: f32) {
        self.tick(p, ctl, freq_now);
        if self.gl.amp_env.finished() {
            self.ending = true;
        }
    }

    /// The tick has been rendered in full: a note that is ending is over
    pub fn end_tick(&mut self) {
        if self.ending {
            self.active = false;
        }
    }

    fn tick(&mut self, p: &AddParams, ctl: &Controls, freq_now: f32) {
        let dt = self.dt;
        let ratio = freq_now / self.basefreq.max(1.0e-3);
        self.gl.tick(&p.global, ctl, dt, self.stereo);
        let globalpitch = self.gl.pitch;
        let relbw = ctl.bandwidth * self.bw_mult;
        let sr = self.sr;
        for nv in 0..NUM_VOICES {
            let vp = &p.voices[nv];
            let v = &mut self.voices[nv];
            if !v.on {
                continue;
            }
            if v.delay_ticks > 0 {
                v.delay_ticks -= 1;
                if v.delay_ticks > 0 {
                    continue;
                }
            }
            v.unison.update(dt, relbw);
            v.old_amp = v.new_amp;
            v.new_amp = 1.0;
            if let Some(e) = v.amp_env.as_mut() {
                v.new_amp *= e.out_db(dt);
            }
            if let Some(l) = v.amp_lfo.as_mut() {
                v.new_amp *= l.amp_out(dt);
            }
            if v.filter_l.is_some() {
                let mut pitch = v.filter_center;
                if let Some(e) = v.filter_env.as_mut() {
                    pitch += e.out(dt);
                }
                if let Some(l) = v.filter_lfo.as_mut() {
                    pitch += l.out(dt);
                }
                let f = FilterParams::real_freq(pitch + v.filter_tracking);
                if let Some(fl) = v.filter_l.as_mut() {
                    fl.set_freq_and_q(f, v.filter_q);
                }
                if self.stereo {
                    if let Some(fr) = v.filter_r.as_mut() {
                        fr.set_freq_and_q(f, v.filter_q);
                    }
                }
            }
            if !v.noise {
                let mut voicepitch = 0.0;
                if let Some(l) = v.freq_lfo.as_mut() {
                    voicepitch += l.out(dt) / 100.0 * ctl.bandwidth;
                }
                if let Some(e) = v.freq_env.as_mut() {
                    voicepitch += e.out(dt) / 100.0;
                }
                let base = voice_base_freq(p, vp, self.basefreq, self.key, relbw);
                let voicefreq = base * powf(2.0, (voicepitch + globalpitch) / 12.0) * ratio;
                let n = v.unison.size();
                for k in 0..n {
                    let f = voicefreq.abs() * v.unison.ratio(k);
                    v.speed[k] = (f as f64 * OSCIL_SIZE as f64 / sr as f64).min(OSCIL_SIZE as f64);
                }
                if v.fm != Fm::None {
                    let mut rel = fm_detune(p, vp) / 100.0;
                    if let Some(e) = v.fm_freq_env.as_mut() {
                        rel += e.out(dt) / 100.0;
                    }
                    let fmf = powf(2.0, rel / 12.0) * voicefreq;
                    for k in 0..n {
                        let f = fmf.abs() * v.unison.ratio(k);
                        v.speed_fm[k] = (f as f64 * OSCIL_SIZE as f64 / sr as f64).min(OSCIL_SIZE as f64);
                    }
                    v.fm_old_amp = v.fm_new_amp;
                    v.fm_new_amp = v.fm_volume * ctl.fm_amp;
                    if let Some(e) = v.fm_amp_env.as_mut() {
                        v.fm_new_amp *= e.out_db(dt);
                    }
                }
            }
        }
    }

    /// Renders `n <= TICK` samples at tick phase `phase`, adding into `left`/`right`
    #[allow(clippy::too_many_arguments)]
    pub fn chunk(
        &mut self,
        p: &AddParams,
        tables: &AddTables,
        phase: usize,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let n = left.len();
        let stereo = self.stereo;
        let mut outl = [0.0f32; TICK];
        let mut outr = [0.0f32; TICK];
        let mut byl = [0.0f32; TICK];
        let mut byr = [0.0f32; TICK];
        let inv_tick = 1.0 / TICK as f32;
        // the voice outputs used as modulators this chunk
        for x in self.voice_out.iter_mut() {
            *x = 0.0;
        }
        for nv in 0..NUM_VOICES {
            let vp = &p.voices[nv];
            if !self.voices[nv].on || self.voices[nv].delay_ticks > 0 {
                continue;
            }
            let usize_u = self.voices[nv].unison.size();
            // 1. the oscillator of every sub-voice into unison_wave
            {
                let (fm, fm_voice, noise) = (self.voices[nv].fm, self.voices[nv].fm_voice, self.voices[nv].noise);
                let t_main = if noise { &[][..] } else { tables.tables[self.voices[nv].osc_src][0].table(self.key, self.voices[nv].variant) };
                        let fm_src = self.voices[nv].fm_src;
                let t_fm: &[f32] = if fm != Fm::None && fm_voice < 0 && !noise {
                    tables.tables[fm_src][1].table(self.key, self.voices[nv].fm_variant)
                } else {
                    &[]
                };
                for k in 0..usize_u {
                    let tw = &mut self.unison_wave[k * TICK..k * TICK + n];
                    if noise {
                        let seed = self.noise_seed.wrapping_add((nv * 64 + k) as u32 * 7919);
                        let base = self.voices[nv].played as u64;
                        for (i, s) in tw.iter_mut().enumerate() {
                            *s = noise_at(seed, base + i as u64);
                        }
                        continue;
                    }
                    let v = &mut self.voices[nv];
                    let sp = v.speed[k];
                    let mut pos = v.pos[k];
                    let (fo, fnw) = (v.fm_old_amp.min(if matches!(fm, Fm::Morph | Fm::Ring) { 1.0 } else { f32::MAX }), v.fm_new_amp.min(if matches!(fm, Fm::Morph | Fm::Ring) { 1.0 } else { f32::MAX }));
                    let amp_at = |i: usize| fo + (fnw - fo) * ((phase + i) as f32 * inv_tick);
                    match fm {
                        Fm::None => {
                            for s in tw.iter_mut() {
                                *s = read_cubic(t_main, pos);
                                pos += sp;
                                if pos >= OSCIL_SIZE as f64 {
                                    pos -= OSCIL_SIZE as f64;
                                }
                            }
                        }
                        Fm::Morph | Fm::Ring => {
                            let mut pfm = v.pos_fm[k];
                            let spfm = v.speed_fm[k];
                            for (i, s) in tw.iter_mut().enumerate() {
                                let carrier = read_cubic(t_main, pos);
                                let amp = amp_at(i);
                                let modv = if fm_voice >= 0 {
                                    self.voice_out[fm_voice as usize * TICK + i]
                                } else {
                                    let m = read_cubic(t_fm, pfm);
                                    pfm += spfm;
                                    if pfm >= OSCIL_SIZE as f64 {
                                        pfm -= OSCIL_SIZE as f64;
                                    }
                                    m
                                };
                                *s = if fm == Fm::Morph { carrier * (1.0 - amp) + amp * modv } else { carrier * (modv * amp + (1.0 - amp)) };
                                pos += sp;
                                if pos >= OSCIL_SIZE as f64 {
                                    pos -= OSCIL_SIZE as f64;
                                }
                            }
                            v.pos_fm[k] = pfm;
                        }
                        Fm::Phase | Fm::Freq => {
                            let mut pfm = v.pos_fm[k];
                            let mut fmold = v.fm_old[k];
                            let size = OSCIL_SIZE as f32;
                            let os = p.fm_oversample;
                            // oversampled: two sub-samples per output sample, half the step each
                            let (sub, scale) = if os { (2usize, 0.5f64) } else { (1, 1.0) };
                            let (spc, spm) = (sp * scale, v.speed_fm[k] * scale);
                            let norm_f = size / 262_144.0 * 44_100.0 / (self.sr * sub as f32);
                            let mut hist = v.fm_hist[k];
                            for (i, s) in tw.iter_mut().enumerate() {
                                let mut y = [0.0f32; 2];
                                for (j, yy) in y.iter_mut().enumerate().take(sub) {
                                    let modv = if fm_voice >= 0 {
                                        let cur = self.voice_out[fm_voice as usize * TICK + i];
                                        if os {
                                            // the modulating voice runs at the base rate: its samples two steps late and the
                                            // half-way ones by a 4-point Hermite curve (a linear one would put a -25 dB
                                            // error into a strong modulation)
                                            if j == 0 { hist[1] } else { lm_dsp::math::hermite(hist[0], hist[1], hist[2], cur, 0.5) }
                                        } else {
                                            cur
                                        }
                                    } else {
                                        let m = read_cubic(t_fm, pfm);
                                        pfm += spm;
                                        if pfm >= OSCIL_SIZE as f64 {
                                            pfm -= OSCIL_SIZE as f64;
                                        }
                                        m
                                    };
                                    let m = modv * amp_at(i);
                                    let off = if fm == Fm::Freq {
                                        fmold = (fmold + m * norm_f).rem_euclid(size);
                                        fmold
                                    } else {
                                        m * (size / 262_144.0)
                                    };
                                    *yy = read_cubic(t_main, (pos + off as f64).rem_euclid(OSCIL_SIZE as f64));
                                    pos += spc;
                                    if pos >= OSCIL_SIZE as f64 {
                                        pos -= OSCIL_SIZE as f64;
                                    }
                                }
                                if fm_voice >= 0 {
                                    hist = [hist[1], hist[2], self.voice_out[fm_voice as usize * TICK + i]];
                                }
                                *s = if os { v.dec[k].push2(y[0], y[1]) } else { y[0] };
                            }
                            v.fm_hist[k] = hist;
                            v.pos_fm[k] = pfm;
                            v.fm_old[k] = fmold;
                        }
                    }
                    v.pos[k] = pos;
                }
            }
            // 2. mix the sub-voices (stereo spread, inversion)
            let mut wl = [0.0f32; TICK];
            let mut wr = [0.0f32; TICK];
            {
                let v = &self.voices[nv];
                let un = v.unison.size();
                let spread = v.unison.stereo_spread() * 2.0;
                for k in 0..un {
                    let tw = &self.unison_wave[k * TICK..k * TICK + n];
                    if stereo {
                        let mut sp = if un > 1 { k as f32 / (un - 1) as f32 * 2.0 - 1.0 } else { 0.0 };
                        if spread > 1.0 {
                            let edge = if sp >= 0.0 { 1.0 } else { -1.0 };
                            sp = (2.0 - spread) * sp + (spread - 1.0) * edge;
                        } else {
                            sp *= spread;
                        }
                        let panning = (sp + 1.0) * 0.5;
                        let mut lvol = ((1.0 - panning) * 2.0).min(1.0);
                        let mut rvol = (panning * 2.0).min(1.0);
                        if v.unison.inverted(k) {
                            lvol = -lvol;
                            rvol = -rvol;
                        }
                        for i in 0..n {
                            wl[i] += tw[i] * lvol;
                            wr[i] += tw[i] * rvol;
                        }
                    } else {
                        for i in 0..n {
                            wl[i] += tw[i];
                        }
                    }
                }
            }
            // 3. amplitude, fade-in, filter, fade-out
            {
                let fade_len = self.fade_len;
                let v = &mut self.voices[nv];
                let ua = 1.0 / libm::sqrtf(v.unison.size() as f32);
                let (oa, na) = (v.old_amp * ua, v.new_amp * ua);
                for i in 0..n {
                    let a = oa + (na - oa) * ((phase + i) as f32 * inv_tick);
                    let f = fade_in(v.played + i, fade_len);
                    wl[i] *= a * f;
                    if stereo {
                        wr[i] *= a * f;
                    }
                }
                v.played += n;
                if let Some(f) = v.filter_l.as_mut() {
                    f.process(&mut wl[..n]);
                }
                if stereo {
                    if let Some(f) = v.filter_r.as_mut() {
                        f.process(&mut wr[..n]);
                    }
                }
                if v.amp_env.as_ref().is_some_and(|e| e.finished()) {
                    v.ending = true;
                }
                if v.ending {
                    for i in 0..n {
                        let g = 1.0 - (phase + i) as f32 * inv_tick;
                        wl[i] *= g;
                        wr[i] *= g;
                    }
                }
            }
            // 4. the voice's output as a modulator, then into the mix
            if stereo {
                for i in 0..n {
                    self.voice_out[nv * TICK + i] = wl[i] + wr[i];
                }
            } else {
                for i in 0..n {
                    self.voice_out[nv * TICK + i] = wl[i];
                }
            }
            let (vol, pan) = (self.voices[nv].volume, self.voices[nv].panning);
            let (gl_, gr_) = pan_gains(pan);
            let bypass = vp.filter_bypass;
            for i in 0..n {
                if stereo {
                    let (l, r) = (wl[i] * vol * gl_, wr[i] * vol * gr_);
                    if bypass {
                        byl[i] += l;
                        byr[i] += r;
                    } else {
                        outl[i] += l;
                        outr[i] += r;
                    }
                } else {
                    let l = wl[i] * vol;
                    if bypass {
                        byl[i] += l;
                    } else {
                        outl[i] += l;
                    }
                }
            }
            if self.voices[nv].ending && phase + n >= TICK {
                self.voices[nv].on = false;
            }
        }
        // global filter, bypass, amplitude and pan, punch
        self.gl.filter_l.process(&mut outl[..n]);
        if stereo {
            self.gl.filter_r.process(&mut outr[..n]);
        } else {
            outr[..n].copy_from_slice(&outl[..n]);
            byr[..n].copy_from_slice(&byl[..n]);
        }
        let (pl, pr) = pan_gains(self.gl.panning);
        let ending = self.ending;
        for i in 0..n {
            let t = (phase + i) as f32 * inv_tick;
            let amp = self.gl.old_amp + (self.gl.new_amp - self.gl.old_amp) * t;
            let punch = self.gl.punch.next();
            let fade = if ending { 1.0 - t } else { 1.0 };
            let g = amp * punch * fade;
            // the original's global pan weights each side by 0.5 at the centre (the voices' own pan is x2)
            left[i] += (outl[i] + byl[i]) * g * pl * 0.5;
            right[i] += (outr[i] + byr[i]) * g * pr * 0.5;
        }
    }
}

clone_fields!(Voice { on, noise, fm, fm_voice, osc_src, fm_src, variant, fm_variant, unison, pos, pos_fm, fm_old, fm_hist, dec, amp_env, amp_lfo, freq_env, freq_lfo, filter_l, filter_r, filter_env, filter_lfo, fm_freq_env, fm_amp_env, filter_center, filter_tracking, filter_q, volume, panning, old_amp, new_amp, fm_old_amp, fm_new_amp, fm_volume, delay_ticks, speed, speed_fm, played, ending });

clone_fields!(AddNote { sr, dt, active, stereo, key, basefreq, gl, voices, unison_wave, voice_out, rng, fade_len, ending, bw_mult, time_s, noise_seed });

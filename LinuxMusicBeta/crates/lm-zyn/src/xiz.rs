//! Reads the generic JSON tree of a `.xiz` (`lm-zyn-presets`: `{"tag", "name", "id", "value", "children"}`) into the
//! typed [`Instrument`]. The converter of phase Z4 is built on this; the tests of the engines use it for a few real
//! presets. Anything absent keeps the original's default of its component, exactly as the original's `getfromXML`.

use serde_json::Value;

use crate::envelope::EnvelopeParams;
use crate::filter::{FilterParams, FormantPar};
use crate::lfo::LfoParams;
use crate::oscil::OscilParams;
use crate::params::*;
use crate::resonance::Resonance;
use crate::{FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS, MAX_AD_HARMONICS, MAX_ENVELOPE_POINTS, N_RES_POINTS};

/// A node of the tree
#[derive(Clone, Copy)]
struct N<'a>(&'a Value);

impl<'a> N<'a> {
    fn children(&self) -> impl Iterator<Item = &'a Value> {
        self.0.get("children").and_then(|c| c.as_array()).into_iter().flatten()
    }

    fn branch(&self, tag: &str) -> Option<N<'a>> {
        self.children().find(|c| c.get("tag").and_then(|t| t.as_str()) == Some(tag)).map(N)
    }

    fn branch_id(&self, tag: &str, id: usize) -> Option<N<'a>> {
        let id = id.to_string();
        self.children()
            .find(|c| {
                c.get("tag").and_then(|t| t.as_str()) == Some(tag) && c.get("id").and_then(|t| t.as_str()) == Some(&id)
            })
            .map(N)
    }

    fn raw(&self, name: &str) -> Option<&'a str> {
        self.children()
            .find(|c| {
                c.get("name").and_then(|t| t.as_str()) == Some(name)
                    && matches!(c.get("tag").and_then(|t| t.as_str()), Some("par" | "par_real" | "par_bool"))
            })
            .and_then(|c| c.get("value").and_then(|v| v.as_str()))
    }

    fn int(&self, name: &str, d: i64) -> i64 {
        self.raw(name).and_then(|s| s.parse::<i64>().ok()).unwrap_or(d)
    }

    fn u8(&self, name: &str, d: u8) -> u8 {
        self.int(name, d as i64).clamp(0, 255) as u8
    }

    fn u16(&self, name: &str, d: u16) -> u16 {
        self.int(name, d as i64).clamp(0, 65535) as u16
    }

    fn i8(&self, name: &str, d: i8) -> i8 {
        self.int(name, d as i64).clamp(-128, 127) as i8
    }

    fn real(&self, name: &str, d: f32) -> f32 {
        self.raw(name).and_then(|s| s.parse::<f32>().ok()).unwrap_or(d)
    }

    fn flag(&self, name: &str, d: bool) -> bool {
        match self.raw(name) {
            Some("yes") => true,
            Some("no") => false,
            _ => d,
        }
    }

    fn text(&self, name: &str) -> String {
        self.children()
            .find(|c| c.get("name").and_then(|t| t.as_str()) == Some(name) && c.get("tag").and_then(|t| t.as_str()) == Some("string"))
            .and_then(|c| c.get("text").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string()
    }
}

/// The original (2.4.4) weights the LEFT channel with `PPanning` (higher pans left); the engines here pan the
/// conventional way (higher is right). Every stored panning is mirrored so a preset keeps its stereo image: 0 stays
/// random, 64 stays the centre, the others become `128 - P` (1..127)
pub fn mirror_pan(p: u8) -> u8 {
    if p == 0 { 0 } else { (128 - p as i32).clamp(1, 127) as u8 }
}

fn read_env(n: Option<N>, e: &mut EnvelopeParams) {
    let Some(n) = n else { return };
    e.freemode = n.flag("free_mode", e.freemode);
    e.envpoints = n.u8("env_points", e.envpoints).min(MAX_ENVELOPE_POINTS as u8);
    e.envsustain = n.u8("env_sustain", e.envsustain);
    e.envstretch = n.u8("env_stretch", e.envstretch);
    e.forcedrelease = n.flag("forced_release", e.forcedrelease);
    e.linearenvelope = n.flag("linear_envelope", e.linearenvelope);
    e.a_dt = n.u8("A_dt", e.a_dt);
    e.d_dt = n.u8("D_dt", e.d_dt);
    e.r_dt = n.u8("R_dt", e.r_dt);
    e.a_val = n.u8("A_val", e.a_val);
    e.d_val = n.u8("D_val", e.d_val);
    e.s_val = n.u8("S_val", e.s_val);
    e.r_val = n.u8("R_val", e.r_val);
    for i in 0..e.envpoints as usize {
        if let Some(p) = n.branch_id("POINT", i) {
            if i != 0 {
                e.envdt[i] = p.u8("dt", e.envdt[i]);
            }
            e.envval[i] = p.u8("val", e.envval[i]);
        }
    }
    if !e.freemode {
        e.convert_to_free();
    }
}

fn read_lfo(n: Option<N>, l: &mut LfoParams) {
    let Some(n) = n else { return };
    l.freq = n.real("freq", l.freq).clamp(0.0, 1.0);
    l.intensity = n.u8("intensity", l.intensity);
    l.startphase = n.u8("start_phase", l.startphase);
    l.lfotype = n.u8("lfo_type", l.lfotype);
    l.randomness = n.u8("randomness_amplitude", l.randomness);
    l.freqrand = n.u8("randomness_frequency", l.freqrand);
    l.delay = n.u8("delay", l.delay);
    l.stretch = n.u8("stretch", l.stretch);
    l.continuous = n.flag("continous", l.continuous);
}

fn read_filter(n: Option<N>, f: &mut FilterParams) {
    let Some(n) = n else { return };
    f.category = n.u8("category", f.category);
    f.ftype = n.u8("type", f.ftype);
    f.freq = n.u8("freq", f.freq);
    f.q = n.u8("q", f.q);
    f.stages = n.u8("stages", f.stages);
    f.freqtrack = n.u8("freq_track", f.freqtrack);
    f.gain = n.u8("gain", f.gain);
    if let Some(ff) = n.branch("FORMANT_FILTER") {
        f.numformants = ff.u8("num_formants", f.numformants);
        f.formantslowness = ff.u8("formant_slowness", f.formantslowness);
        f.vowelclearness = ff.u8("vowel_clearness", f.vowelclearness);
        f.centerfreq = ff.u8("center_freq", f.centerfreq);
        f.octavesfreq = ff.u8("octaves_freq", f.octavesfreq);
        for v in 0..FF_MAX_VOWELS {
            let Some(vn) = ff.branch_id("VOWEL", v) else { continue };
            for i in 0..FF_MAX_FORMANTS {
                let Some(fo) = vn.branch_id("FORMANT", i) else { continue };
                let old = f.vowels[v][i];
                f.vowels[v][i] = FormantPar { freq: fo.u8("freq", old.freq), amp: fo.u8("amp", old.amp), q: fo.u8("q", old.q) };
            }
        }
        f.sequencesize = ff.u8("sequence_size", f.sequencesize);
        f.sequencestretch = ff.u8("sequence_stretch", f.sequencestretch);
        f.sequencereversed = ff.flag("sequence_reversed", f.sequencereversed);
        for i in 0..FF_MAX_SEQUENCE {
            if let Some(s) = ff.branch_id("SEQUENCE_POS", i) {
                f.sequence[i] = s.u8("vowel_id", f.sequence[i]).min(FF_MAX_VOWELS as u8 - 1);
            }
        }
    }
}

fn read_resonance(n: Option<N>, r: &mut Resonance) {
    let Some(n) = n else { return };
    r.enabled = n.flag("enabled", r.enabled);
    r.max_db = n.u8("max_db", r.max_db);
    r.center_freq = n.u8("center_freq", r.center_freq);
    r.octaves_freq = n.u8("octaves_freq", r.octaves_freq);
    r.protect_fundamental = n.flag("protect_fundamental_frequency", r.protect_fundamental);
    for i in 0..N_RES_POINTS {
        if let Some(p) = n.branch_id("RESPOINT", i) {
            r.points[i] = p.u8("val", r.points[i]);
        }
    }
}

/// The oscillator. `custom` receives the custom base function (base function 127) as (cos, sin) per harmonic
fn read_oscil(n: Option<N>, o: &mut OscilParams, custom: &mut Option<Vec<(f32, f32)>>) {
    let Some(n) = n else { return };
    o.hmagtype = n.u8("harmonic_mag_type", o.hmagtype);
    o.base_func = n.u8("base_function", o.base_func);
    o.base_par = n.u8("base_function_par", o.base_par);
    o.base_mod = n.u8("base_function_modulation", o.base_mod);
    for (i, k) in ["base_function_modulation_par1", "base_function_modulation_par2", "base_function_modulation_par3"].iter().enumerate() {
        o.base_mod_par[i] = n.u8(k, o.base_mod_par[i]);
    }
    o.modulation = n.u8("modulation", o.modulation);
    for (i, k) in ["modulation_par1", "modulation_par2", "modulation_par3"].iter().enumerate() {
        o.mod_par[i] = n.u8(k, o.mod_par[i]);
    }
    o.waveshaping = n.u8("wave_shaping", o.waveshaping);
    o.waveshaping_func = n.u8("wave_shaping_function", o.waveshaping_func);
    o.filter_type = n.u8("filter_type", o.filter_type);
    o.filter_par1 = n.u8("filter_par1", o.filter_par1);
    o.filter_par2 = n.u8("filter_par2", o.filter_par2);
    o.filter_before_ws = n.u8("filter_before_wave_shaping", o.filter_before_ws as u8) != 0;
    o.sa_type = n.u8("spectrum_adjust_type", o.sa_type);
    o.sa_par = n.u8("spectrum_adjust_par", o.sa_par);
    o.rand = n.u8("rand", o.rand);
    o.amprand_type = n.u8("amp_rand_type", o.amprand_type);
    o.amprand_power = n.u8("amp_rand_power", o.amprand_power);
    o.harmonic_shift = n.int("harmonic_shift", o.harmonic_shift as i64).clamp(-64, 64) as i8;
    o.harmonic_shift_first = n.flag("harmonic_shift_first", o.harmonic_shift_first);
    o.adaptive = n.u8("adaptive_harmonics", o.adaptive);
    o.adaptive_basefreq = n.u8("adaptive_harmonics_base_frequency", o.adaptive_basefreq);
    o.adaptive_power = n.u8("adaptive_harmonics_power", o.adaptive_power);
    if let Some(h) = n.branch("HARMONICS") {
        o.hmag[0] = 64;
        o.hphase[0] = 64;
        for i in 0..MAX_AD_HARMONICS {
            if let Some(hn) = h.branch_id("HARMONIC", i + 1) {
                o.hmag[i] = hn.u8("mag", 64);
                o.hphase[i] = hn.u8("phase", 64);
            }
        }
    }
    if let Some(b) = n.branch("BASE_FUNCTION") {
        let mut v = vec![(0.0f32, 0.0f32); 512];
        for (i, slot) in v.iter_mut().enumerate().skip(1) {
            if let Some(h) = b.branch_id("BF_HARMONIC", i) {
                *slot = (h.real("cos", 0.0), h.real("sin", 0.0));
            }
        }
        *custom = Some(v);
    }
}

/// The custom base functions found while reading an oscillator, by owner
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Customs {
    /// (voice, is_fm, harmonics (cos, sin) per bin)
    pub add: Vec<(usize, bool, Vec<(f32, f32)>)>,
    pub pad: Option<Vec<(f32, f32)>>,
}

fn read_global_common(n: N, g: &mut Global) {
    if let Some(a) = n.branch("AMPLITUDE_PARAMETERS") {
        g.volume = a.u8("volume", g.volume);
        g.panning = mirror_pan(a.u8("panning", 128 - g.panning));
        g.amp_vel_sense = a.u8("velocity_sensing", g.amp_vel_sense);
        g.punch_strength = a.u8("punch_strength", g.punch_strength);
        g.punch_time = a.u8("punch_time", g.punch_time);
        g.punch_stretch = a.u8("punch_stretch", g.punch_stretch);
        g.punch_vel_sense = a.u8("punch_velocity_sensing", g.punch_vel_sense);
        g.hrandgrouping = a.u8("harmonic_randomness_grouping", g.hrandgrouping as u8) != 0;
        read_env(a.branch("AMPLITUDE_ENVELOPE"), &mut g.amp_env);
        read_lfo(a.branch("AMPLITUDE_LFO"), &mut g.amp_lfo);
    }
    if let Some(f) = n.branch("FREQUENCY_PARAMETERS") {
        g.detune = f.u16("detune", g.detune);
        g.coarse_detune = f.u16("coarse_detune", g.coarse_detune);
        g.detune_type = f.u8("detune_type", g.detune_type);
        g.bandwidth = f.u8("bandwidth", g.bandwidth);
        read_env(f.branch("FREQUENCY_ENVELOPE"), &mut g.freq_env);
        read_lfo(f.branch("FREQUENCY_LFO"), &mut g.freq_lfo);
    }
    if let Some(f) = n.branch("FILTER_PARAMETERS") {
        g.filter_vel_scale = f.u8("velocity_sensing_amplitude", g.filter_vel_scale);
        g.filter_vel_func = f.u8("velocity_sensing", g.filter_vel_func);
        read_filter(f.branch("FILTER"), &mut g.filter);
        read_env(f.branch("FILTER_ENVELOPE"), &mut g.filter_env);
        read_lfo(f.branch("FILTER_LFO"), &mut g.filter_lfo);
    }
}

fn read_add(n: N, customs: &mut Customs) -> AddParams {
    let mut p = AddParams::default();
    p.global.stereo = n.flag("stereo", p.global.stereo);
    read_global_common(n, &mut p.global);
    read_resonance(n.branch("RESONANCE"), &mut p.resonance);
    for v in 0..NUM_VOICES {
        p.voices[v].enabled = false;
        let Some(vn) = n.branch_id("VOICE", v) else { continue };
        let a = &mut p.voices[v];
        a.enabled = vn.flag("enabled", false);
        a.unison_size = vn.u8("unison_size", a.unison_size);
        a.unison_frequency_spread = vn.u8("unison_frequency_spread", a.unison_frequency_spread);
        a.unison_stereo_spread = vn.u8("unison_stereo_spread", a.unison_stereo_spread);
        a.unison_vibrato = vn.u8("unison_vibratto", a.unison_vibrato);
        a.unison_vibrato_speed = vn.u8("unison_vibratto_speed", a.unison_vibrato_speed);
        a.unison_invert_phase = vn.u8("unison_invert_phase", a.unison_invert_phase);
        a.unison_phase_randomness = vn.u8("unison_phase_randomness", a.unison_phase_randomness);
        a.kind = vn.u8("type", a.kind);
        a.delay = vn.u8("delay", a.delay);
        a.resonance = vn.flag("resonance", a.resonance);
        a.ext_oscil = vn.i8("ext_oscil", -1);
        a.ext_fm_oscil = vn.i8("ext_fm_oscil", -1);
        a.oscil_phase = vn.u8("oscil_phase", a.oscil_phase);
        a.fm_oscil_phase = vn.u8("oscil_fm_phase", a.fm_oscil_phase);
        a.filter_enabled = vn.flag("filter_enabled", a.filter_enabled);
        a.filter_bypass = vn.flag("filter_bypass", a.filter_bypass);
        a.fm_enabled = vn.u8("fm_enabled", a.fm_enabled);
        let mut c = None;
        read_oscil(vn.branch("OSCIL"), &mut a.oscil, &mut c);
        if let Some(c) = c {
            customs.add.push((v, false, c));
        }
        if let Some(am) = vn.branch("AMPLITUDE_PARAMETERS") {
            a.panning = mirror_pan(am.u8("panning", 128 - a.panning));
            a.volume = am.u8("volume", a.volume);
            a.volume_minus = am.flag("volume_minus", a.volume_minus);
            a.amp_vel_sense = am.u8("velocity_sensing", a.amp_vel_sense);
            a.amp_env_enabled = am.flag("amp_envelope_enabled", a.amp_env_enabled);
            read_env(am.branch("AMPLITUDE_ENVELOPE"), &mut a.amp_env);
            a.amp_lfo_enabled = am.flag("amp_lfo_enabled", a.amp_lfo_enabled);
            read_lfo(am.branch("AMPLITUDE_LFO"), &mut a.amp_lfo);
        }
        if let Some(fr) = vn.branch("FREQUENCY_PARAMETERS") {
            a.fixed_freq = fr.flag("fixed_freq", a.fixed_freq);
            a.fixed_freq_et = fr.u8("fixed_freq_et", a.fixed_freq_et);
            a.detune = fr.u16("detune", a.detune);
            a.coarse_detune = fr.u16("coarse_detune", a.coarse_detune);
            a.detune_type = fr.u8("detune_type", a.detune_type);
            a.freq_env_enabled = fr.flag("freq_envelope_enabled", a.freq_env_enabled);
            read_env(fr.branch("FREQUENCY_ENVELOPE"), &mut a.freq_env);
            a.freq_lfo_enabled = fr.flag("freq_lfo_enabled", a.freq_lfo_enabled);
            read_lfo(fr.branch("FREQUENCY_LFO"), &mut a.freq_lfo);
        }
        if let Some(fp) = vn.branch("FILTER_PARAMETERS") {
            read_filter(fp.branch("FILTER"), &mut a.filter);
            a.filter_env_enabled = fp.flag("filter_envelope_enabled", a.filter_env_enabled);
            read_env(fp.branch("FILTER_ENVELOPE"), &mut a.filter_env);
            a.filter_lfo_enabled = fp.flag("filter_lfo_enabled", a.filter_lfo_enabled);
            read_lfo(fp.branch("FILTER_LFO"), &mut a.filter_lfo);
        }
        if let Some(fm) = vn.branch("FM_PARAMETERS") {
            a.fm_voice = fm.i8("input_voice", a.fm_voice);
            a.fm_volume = fm.u8("volume", a.fm_volume);
            a.fm_volume_damp = fm.u8("volume_damp", a.fm_volume_damp);
            a.fm_vel_sense = fm.u8("velocity_sensing", a.fm_vel_sense);
            a.fm_amp_env_enabled = fm.flag("amp_envelope_enabled", a.fm_amp_env_enabled);
            read_env(fm.branch("AMPLITUDE_ENVELOPE"), &mut a.fm_amp_env);
            if let Some(m) = fm.branch("MODULATOR") {
                a.fm_detune = m.u16("detune", a.fm_detune);
                a.fm_coarse_detune = m.u16("coarse_detune", a.fm_coarse_detune);
                a.fm_detune_type = m.u8("detune_type", a.fm_detune_type);
                a.fm_freq_env_enabled = m.flag("freq_envelope_enabled", a.fm_freq_env_enabled);
                read_env(m.branch("FREQUENCY_ENVELOPE"), &mut a.fm_freq_env);
                let mut c = None;
                read_oscil(m.branch("OSCIL"), &mut a.fm_oscil, &mut c);
                if let Some(c) = c {
                    customs.add.push((v, true, c));
                }
            }
        }
        // the voice may only reference earlier voices
        if a.ext_oscil >= v as i8 {
            a.ext_oscil = -1;
        }
        if a.ext_fm_oscil >= v as i8 {
            a.ext_fm_oscil = -1;
        }
        if a.fm_voice >= v as i8 {
            a.fm_voice = -1;
        }
    }
    p
}

fn read_sub(n: N) -> SubParams {
    let mut p = SubParams::default();
    p.num_stages = n.u8("num_stages", p.num_stages);
    p.hmag_type = n.u8("harmonic_mag_type", p.hmag_type);
    p.start = n.u8("start", p.start);
    if let Some(h) = n.branch("HARMONICS") {
        p.hmag[0] = 0;
        for i in 0..MAX_SUB_HARMONICS {
            if let Some(hn) = h.branch_id("HARMONIC", i) {
                p.hmag[i] = hn.u8("mag", p.hmag[i]);
                p.hrelbw[i] = hn.u8("relbw", p.hrelbw[i]);
            }
        }
    }
    if let Some(a) = n.branch("AMPLITUDE_PARAMETERS") {
        p.stereo = a.flag("stereo", p.stereo);
        p.volume = a.u8("volume", p.volume);
        p.panning = mirror_pan(a.u8("panning", 128 - p.panning));
        p.amp_vel_sense = a.u8("velocity_sensing", p.amp_vel_sense);
        read_env(a.branch("AMPLITUDE_ENVELOPE"), &mut p.amp_env);
    }
    if let Some(f) = n.branch("FREQUENCY_PARAMETERS") {
        p.fixed_freq = f.flag("fixed_freq", p.fixed_freq);
        p.fixed_freq_et = f.u8("fixed_freq_et", p.fixed_freq_et);
        p.detune = f.u16("detune", p.detune);
        p.coarse_detune = f.u16("coarse_detune", p.coarse_detune);
        p.spread[0] = f.u8("overtone_spread_type", p.spread[0]);
        p.spread[1] = f.u8("overtone_spread_par1", p.spread[1]);
        p.spread[2] = f.u8("overtone_spread_par2", p.spread[2]);
        p.spread[3] = f.u8("overtone_spread_par3", p.spread[3]);
        p.detune_type = f.u8("detune_type", p.detune_type);
        p.bandwidth = f.u8("bandwidth", p.bandwidth);
        p.bw_scale = f.u8("bandwidth_scale", p.bw_scale);
        p.freq_env_enabled = f.flag("freq_envelope_enabled", p.freq_env_enabled);
        read_env(f.branch("FREQUENCY_ENVELOPE"), &mut p.freq_env);
        p.bandwidth_env_enabled = f.flag("band_width_envelope_enabled", p.bandwidth_env_enabled);
        read_env(f.branch("BANDWIDTH_ENVELOPE"), &mut p.bandwidth_env);
    }
    if let Some(f) = n.branch("FILTER_PARAMETERS") {
        p.filter_enabled = f.flag("enabled", p.filter_enabled);
        read_filter(f.branch("FILTER"), &mut p.filter);
        p.filter_vel_func = f.u8("filter_velocity_sensing", p.filter_vel_func);
        p.filter_vel_scale = f.u8("filter_velocity_sensing_amplitude", p.filter_vel_scale);
        read_env(f.branch("FILTER_ENVELOPE"), &mut p.filter_env);
    }
    p
}

fn read_pad(n: N, customs: &mut Customs) -> PadParams {
    let mut p = PadParams::default();
    p.global.stereo = n.flag("stereo", p.global.stereo);
    p.mode = n.u8("mode", 0);
    p.bandwidth = n.u16("bandwidth", p.bandwidth).min(1000);
    p.bw_scale = n.u8("bandwidth_scale", p.bw_scale);
    if let Some(h) = n.branch("HARMONIC_PROFILE") {
        let q = &mut p.profile;
        q.base_type = h.u8("base_type", q.base_type);
        q.base_par1 = h.u8("base_par1", q.base_par1);
        q.freqmult = h.u8("frequency_multiplier", q.freqmult);
        q.mod_par1 = h.u8("modulator_par1", q.mod_par1);
        q.mod_freq = h.u8("modulator_frequency", q.mod_freq);
        q.width = h.u8("width", q.width);
        q.amp_type = h.u8("amplitude_multiplier_type", q.amp_type);
        q.amp_mode = h.u8("amplitude_multiplier_mode", q.amp_mode);
        q.amp_par1 = h.u8("amplitude_multiplier_par1", q.amp_par1);
        q.amp_par2 = h.u8("amplitude_multiplier_par2", q.amp_par2);
        q.autoscale = h.flag("autoscale", q.autoscale);
        q.onehalf = h.u8("one_half", q.onehalf);
    }
    let mut c = None;
    read_oscil(n.branch("OSCIL"), &mut p.oscil, &mut c);
    customs.pad = c;
    read_resonance(n.branch("RESONANCE"), &mut p.resonance);
    if let Some(h) = n.branch("HARMONIC_POSITION") {
        p.hrpos[0] = h.u8("type", p.hrpos[0]);
        p.hrpos[1] = h.u8("parameter1", p.hrpos[1]);
        p.hrpos[2] = h.u8("parameter2", p.hrpos[2]);
        p.hrpos[3] = h.u8("parameter3", p.hrpos[3]);
    }
    if let Some(q) = n.branch("SAMPLE_QUALITY") {
        p.quality.samplesize = q.u8("samplesize", p.quality.samplesize);
        p.quality.basenote = q.u8("basenote", p.quality.basenote);
        p.quality.oct = q.u8("octaves", p.quality.oct);
        p.quality.smpoct = q.u8("samples_per_octave", p.quality.smpoct);
    }
    read_global_common(n, &mut p.global);
    if let Some(f) = n.branch("FREQUENCY_PARAMETERS") {
        p.fixed_freq = f.u8("fixed_freq", 0) != 0;
        p.fixed_freq_et = f.u8("fixed_freq_et", p.fixed_freq_et);
    }
    p
}

/// Reads the part's three insert effects (`INSTRUMENT_EFFECTS`) of a `zyn-json` document. Parameters absent from the
/// file are 0, as the original's loader sets every parameter to 0 before reading
pub fn read_effects(doc: &Value) -> Vec<crate::fx::EffectParams> {
    use crate::fx::EffectParams;
    let mut out = Vec::new();
    let Some(inst) = N(doc.get("root").unwrap_or(&Value::Null)).branch("INSTRUMENT") else { return out };
    let Some(effs) = inst.branch("INSTRUMENT_EFFECTS") else { return out };
    for i in 0..3 {
        let mut p = EffectParams::default();
        if let Some(slot) = effs.branch_id("INSTRUMENT_EFFECT", i) {
            p.route = slot.u8("route", 0);
            p.bypass = slot.flag("bypass", false);
            if let Some(e) = slot.branch("EFFECT") {
                p.kind = e.u8("type", 0);
                p.preset = e.u8("preset", 0);
                if let Some(ps) = e.branch("EFFECT_PARAMETERS") {
                    for n in 0..64 {
                        if let Some(pn) = ps.branch_id("par_no", n) {
                            p.par[n] = pn.u8("par", 0);
                        }
                    }
                    if p.kind == 8 {
                        p.filter = crate::fx::dynfilter_filter(p.preset);
                        read_filter(ps.branch("FILTER"), &mut p.filter);
                    }
                }
            }
        }
        out.push(p);
    }
    out
}

/// Reads the instrument of a `zyn-json` document (the output of `xiz2json`), and the custom base functions found
pub fn read_instrument(doc: &Value) -> Option<(Instrument, Customs)> {
    let (ins, per_item) = read_instrument_items(doc)?;
    let mut all = Customs::default();
    for c in per_item {
        all.add.extend(c.add);
        if c.pad.is_some() {
            all.pad = c.pad;
        }
    }
    Some((ins, all))
}

/// Like [`read_instrument`], with the custom base functions of each kit item apart (they belong to their item)
pub fn read_instrument_items(doc: &Value) -> Option<(Instrument, Vec<Customs>)> {
    let root = N(doc.get("root")?);
    let inst = root.branch("INSTRUMENT")?;
    let mut per_item: Vec<Customs> = Vec::new();
    let mut ins = Instrument { name: inst.branch("INFO").map(|i| i.text("name")).unwrap_or_default(), kit_mode: 0, items: vec![] };
    let kit = inst.branch("INSTRUMENT_KIT")?;
    ins.kit_mode = kit.u8("kit_mode", 0);
    for i in 0..NUM_KIT_ITEMS {
        let Some(it) = kit.branch_id("INSTRUMENT_KIT_ITEM", i) else { break };
        let mut customs = Customs::default();
        let mut item = KitItem {
            enabled: it.flag("enabled", i == 0),
            name: it.text("name"),
            muted: it.flag("muted", false),
            min_key: it.u8("min_key", 0),
            max_key: it.u8("max_key", 127),
            ..KitItem::default()
        };
        if it.flag("add_enabled", false) {
            if let Some(a) = it.branch("ADD_SYNTH_PARAMETERS") {
                item.add = Some(read_add(a, &mut customs));
            }
        }
        if it.flag("sub_enabled", false) {
            if let Some(a) = it.branch("SUB_SYNTH_PARAMETERS") {
                item.sub = Some(read_sub(a));
            }
        }
        if it.flag("pad_enabled", false) {
            if let Some(a) = it.branch("PAD_SYNTH_PARAMETERS") {
                item.pad = Some(read_pad(a, &mut customs));
            }
        }
        ins.items.push(item);
        per_item.push(customs);
    }
    Some((ins, per_item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_mirror() {
        assert_eq!(mirror_pan(0), 0);
        assert_eq!(mirror_pan(64), 64);
        assert_eq!(mirror_pan(1), 127);
        assert_eq!(mirror_pan(127), 1);
        assert_eq!(mirror_pan(100), 28);
        for p in 1..=127u8 {
            assert!((1..=127).contains(&mirror_pan(p)));
        }
    }

    #[test]
    fn reads_a_small_tree() {
        let doc = serde_json::json!({"root": {"children": [{"tag": "INSTRUMENT", "children": [
            {"tag": "INFO", "children": [{"name": "name", "tag": "string", "text": "Test"}]},
            {"tag": "INSTRUMENT_KIT", "children": [
                {"name": "kit_mode", "tag": "par", "value": "1"},
                {"tag": "INSTRUMENT_KIT_ITEM", "id": "0", "children": [
                    {"name": "enabled", "tag": "par_bool", "value": "yes"},
                    {"name": "add_enabled", "tag": "par_bool", "value": "yes"},
                    {"tag": "ADD_SYNTH_PARAMETERS", "children": [
                        {"tag": "AMPLITUDE_PARAMETERS", "children": [{"name": "volume", "tag": "par", "value": "55"}]},
                        {"tag": "VOICE", "id": "0", "children": [
                            {"name": "enabled", "tag": "par_bool", "value": "yes"},
                            {"name": "unison_size", "tag": "par", "value": "5"}]}]}]}]}]}]}});
        let (ins, _) = read_instrument(&doc).unwrap();
        assert_eq!(ins.name, "Test");
        assert_eq!(ins.kit_mode, 1);
        let add = ins.items[0].add.as_ref().unwrap();
        assert_eq!(add.global.volume, 55);
        assert_eq!(add.voices[0].unison_size, 5);
        assert!(add.voices[0].enabled && !add.voices[1].enabled);
    }
}

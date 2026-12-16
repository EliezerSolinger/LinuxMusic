//! Translation as data (spec item 15): keys in English in the code, the shown language in `locales/<lang>/*.txt`
//! (`Key = Translation`, one per line, `#` comments). One file per area, so each screen's author edits only its own
//! file; add the file to `FILES` below (one line). A missing key shows the English key (and is listed by the test).
//!
//! The language: `LM_LANG` (`pt-BR`, `en`), else the preference `language`, else Portuguese. English shows the keys
//! themselves. Chosen once, when the program starts (`set_language`); the settings say it applies at the restart.

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

static LANGUAGE: OnceLock<String> = OnceLock::new();

/// Chooses the language, once (later calls are ignored); `LM_LANG` wins over `preferred`
pub fn set_language(preferred: Option<&str>) {
    let lang = std::env::var("LM_LANG").ok().or_else(|| preferred.map(str::to_owned)).unwrap_or_else(|| "pt-BR".into());
    let _ = LANGUAGE.set(lang);
}

/// The language shown
pub fn language() -> &'static str {
    LANGUAGE.get().map_or("pt-BR", String::as_str)
}

/// The Portuguese tables, one per area. ONE LINE PER FILE: add yours here.
const FILES: &[&str] = &[
    include_str!("../../locales/pt-BR/common.txt"),
    include_str!("../../locales/pt-BR/composition.txt"),
    include_str!("../../locales/pt-BR/mixing.txt"),
    include_str!("../../locales/pt-BR/screens.txt"),
    include_str!("../../locales/pt-BR/editors.txt"),
    include_str!("../../locales/pt-BR/plugins.txt"),
    include_str!("../../locales/pt-BR/system.txt"),
    include_str!("../../locales/pt-BR/midi.txt"),
    include_str!("../../locales/pt-BR/ruler.txt"),
    include_str!("../../locales/pt-BR/keys.txt"),
    include_str!("../../locales/pt-BR/freeze.txt"),
    include_str!("../../locales/pt-BR/remote.txt"),
    include_str!("../../locales/pt-BR/errors-session.txt"),
    include_str!("../../locales/pt-BR/errors-doc.txt"),
    include_str!("../../locales/pt-BR/errors-io.txt"),
    include_str!("../../locales/pt-BR/errors-remote.txt"),
];

static TABLE: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut t = HashMap::new();
    for file in FILES {
        for line in file.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once(" = ") {
                t.insert(k.trim(), v.trim());
            }
        }
    }
    t
});

/// The shown text for an English key
pub fn tr(key: &'static str) -> &'static str {
    if language().starts_with("en") {
        return key;
    }
    TABLE.get(key).copied().unwrap_or(key)
}

/// `tr` for a key known only at run time (a plugin's port, a mode read from the document): the key becomes an
/// interned symbol, made once for each distinct key and owned by the symbol table (lm_base::intern), so drawing it
/// every frame allocates nothing new
pub fn tr_str(key: &str) -> &'static str {
    tr(lm_port::intern(key))
}

/// The names of the program's plugins, in English, by the middle of their name key (`plugin.<this>.name`): the
/// keys the descriptors carry (rule 7) are not texts, and the tables translate the English names
const PLUGIN_NAMES: &[(&str, &str)] = &[
    ("ampandir", "Amp + IR"),
    ("amplifier", "Amplifier"),
    ("amplifikation", "Amplifikation Lite"),
    ("arpeggiator", "Arpeggiator"),
    ("bassbooster", "Bass Booster"),
    ("bitcrush", "Bitcrush"),
    ("bitinvader", "BitInvader"),
    ("calf-analyzer", "Calf Analyzer"),
    ("calf-bassenhancer", "Calf Bass Enhancer"),
    ("calf-compensationdelay", "Calf Compensation Delay"),
    ("calf-compressor", "Calf Compressor"),
    ("calf-crusher", "Calf Crusher"),
    ("calf-deesser", "Calf Deesser"),
    ("calf-emphasis", "Calf Emphasis"),
    ("calf-envelopefilter", "Calf Envelope Filter"),
    ("calf-equalizer12band", "Calf Equalizer 12 Band"),
    ("calf-equalizer30band", "Calf Equalizer 30 Band"),
    ("calf-equalizer5band", "Calf Equalizer 5 Band"),
    ("calf-equalizer8band", "Calf Equalizer 8 Band"),
    ("calf-exciter", "Calf Exciter"),
    ("calf-filter", "Calf Filter"),
    ("calf-filterclavier", "Calf Filterclavier"),
    ("calf-flanger", "Calf Flanger"),
    ("calf-gate", "Calf Gate"),
    ("calf-haasenhancer", "Calf Haas Stereo Enhancer"),
    ("calf-limiter", "Calf Limiter"),
    ("calf-monocompressor", "Calf Mono Compressor"),
    ("calf-monoinput", "Calf Mono Input"),
    ("calf-multibandcompressor", "Calf Multiband Compressor"),
    ("calf-multibandenhancer", "Calf Multiband Enhancer"),
    ("calf-multibandgate", "Calf Multiband Gate"),
    ("calf-multibandlimiter", "Calf Multiband Limiter"),
    ("calf-multichorus", "Calf Multi Chorus"),
    ("calf-multispread", "Calf Multi Spread"),
    ("calf-phaser", "Calf Phaser"),
    ("calf-psyclipper", "Calf Psychoacoustic Clipper"),
    ("calf-pulsator", "Calf Pulsator"),
    ("calf-reverb", "Calf Reverb"),
    ("calf-reversedelay", "Calf Reverse Delay"),
    ("calf-ringmodulator", "Calf Ring Modulator"),
    ("calf-rotaryspeaker", "Calf Rotary Speaker"),
    ("calf-saturator", "Calf Saturator"),
    ("calf-sidechaincompressor", "Calf Sidechain Compressor"),
    ("calf-sidechaingate", "Calf Sidechain Gate"),
    ("calf-sidechainlimiter", "Calf Sidechain Limiter"),
    ("calf-stereotools", "Calf Stereo Tools"),
    ("calf-tapesimulator", "Calf Tape Simulator"),
    ("calf-transientdesigner", "Calf Transient Designer"),
    ("calf-vintagedelay", "Calf Vintage Delay"),
    ("calf-vocoder", "Calf Vocoder"),
    ("calf-xover2band", "Calf X-Over 2 Band"),
    ("calf-xover3band", "Calf X-Over 3 Band"),
    ("calf-xover4band", "Calf X-Over 4 Band"),
    ("chords", "Chords"),
    ("chorus", "Chorus"),
    ("compressor", "Compressor"),
    ("crossovereq", "Crossover EQ"),
    ("dbx160x", "dbx 160X"),
    ("dbx166xl", "dbx 166XL"),
    ("api2500", "API 2500+"),
    ("dbx231", "dbx 231"),
    ("dbx266xl", "dbx 266XL"),
    ("deesser", "De-esser"),
    ("delay", "Delay"),
    ("dispersion", "Dispersion"),
    ("distressor", "Empirical Labs Distressor"),
    ("dualfilter", "Dual Filter"),
    ("dynamicsprocessor", "Dynamics Processor"),
    ("emt140", "EMT 140"),
    ("eq", "Equalizer"),
    ("exciter", "Exciter"),
    ("fairchild670", "Fairchild 670"),
    ("fender6g15", "Fender Reverb (6G15)"),
    ("flanger", "Flanger"),
    ("freeboy", "FreeBoy"),
    ("frequencyshifter", "Frequency Shifter"),
    ("granularpitchshifter", "Granular Pitch Shifter"),
    ("graphiceq", "Graphic EQ"),
    ("kicker", "Kicker"),
    ("la2a", "Teletronix LA-2A"),
    ("lb302", "LB302"),
    ("lomm", "LOMM"),
    ("maletomp", "Maletomp"),
    ("modeling-test", "Modeling test"),
    ("baixo-lm", "Baixo LM"),
    ("zyn", "ZynAddSubFX"),
    ("vinyllofi", "Vinyl and Lo-Fi"),
    ("harmonicgen", "Harmonic Generator"),
    ("filterlab", "Filter Lab"),
    ("hermesfilter", "Hermes Modular Filter"),
    ("scatterdelay", "Scatter Delay"),
    ("wavefolder", "Wave Folder"),
    ("vibratodoppler", "Vibrato and Doppler"),
    ("binauralpan", "Binaural Pan"),
    ("suboctave", "Sub-Octave"),
    ("isolator", "Isolator"),
    ("curvedynamics", "Curve Dynamics"),
    ("scdynamics", "SC Dynamics"),
    ("roomreverbs", "Room Reverbs"),
    ("valvewarmth", "Valve Warmth"),
    ("restoration", "Restoration"),
    ("doubler", "Fractal Doubler"),
    ("delaylab", "Stereo Delay Lab"),
    ("echofamily", "Echo Family"),
    ("polish", "Polish"),
    ("bassdrive", "Bass Drive"),
    ("mallets", "Mallets"),
    ("mdx1400", "Behringer Autocom Pro MDX1400"),
    ("memoryman", "Electro-Harmonix Deluxe Memory Man"),
    ("monstro", "Monstro"),
    ("multitapecho", "Multitap Echo"),
    ("nes", "Nescaline"),
    ("noisegate", "Noise Gate"),
    ("opulenz", "OpulenZ"),
    ("organic", "Organic"),
    ("oscilloscope", "Oscilloscope"),
    ("peaklimiter", "Peak Limiter"),
    ("juicy-limiter", "Juicy Limiter"),
    ("juicy-compressor", "Juicy Compressor"),
    ("phaser", "Phaser"),
    ("platereverb", "Plate Reverb"),
    ("pultec-eqh2", "Pultec EQH-2"),
    ("pultec-eqp1a", "Pultec EQP-1A"),
    ("pultec-hlf3c", "Pultec HLF-3C"),
    ("pultec-meq5", "Pultec MEQ-5"),
    ("re201", "Roland RE-201 Space Echo"),
    ("reverbsc", "ReverbSC"),
    ("sampler", "Sampler"),
    ("scale", "Scale"),
    ("sfxr", "sfxr"),
    ("sid", "SID"),
    ("slewdistortion", "Slew Distortion"),
    ("slicert", "SlicerT"),
    ("spectrumanalyzer", "Spectrum Analyzer"),
    ("springreverb", "Spring Reverb"),
    ("stereoenhancer", "Stereo Enhancer"),
    ("stereomatrix", "Stereo Matrix"),
    ("tapeecho", "Tape Echo"),
    ("testsine", "Test sine"),
    ("tremolo", "Tremolo"),
    ("tripleoscillator", "TripleOscillator"),
    ("ts808", "Ibanez TS808 Tube Screamer"),
    ("klon", "Klon Centaur"),
    ("ocd", "Fulltone OCD"),
    ("bd2", "Boss BD-2 Blues Driver"),
    ("ce2", "Boss CE-2 Chorus"),
    ("phase90", "MXR Phase 90"),
    ("dynacomp", "MXR Dyna Comp"),
    ("dd3", "Boss DD-3 Digital Delay"),
    ("kuassa-lite", "Kuassa Lite"),
    ("urei1176", "UREI 1176LN"),
    ("vectorscope", "Vectorscope"),
    ("velocity", "Velocity"),
    ("vibed", "Vibed"),
    ("vx2000", "Behringer Ultravoice VX2000"),
    ("watsyn", "Watsyn"),
    ("waveshaper", "Waveshaper"),
    ("xpressive", "Xpressive"),
    ("parameqfamily", "Parametric EQ Family"),
    ("graphiceqfamily", "Graphic EQ Family"),
    ("filterbank", "Filter Bank"),
    ("maximizer", "Maximizer"),
    ("dynstrip", "Dynamics Strip"),
    ("chorusfamily", "Chorus Family"),
    ("flangerfamily", "Flanger Family"),
    ("phaselab", "Phase Lab"),
    ("platefamily", "Plate and Freeverb Family"),
    ("pitchfamily", "Pitch Shifter Family"),
    ("bodeshifter", "Bode Frequency Shifter"),
    ("stereoimage", "Stereo Image Tools"),
    ("tremolopan", "Tremolo and Autopan"),
    ("modulatorfamily", "Modulator Family"),
    ("vocoder16", "Vocoder 16"),
    ("rotarycab", "Rotary Cabinet"),
    ("resonator", "Comb and Allpass Resonator"),
    ("detaildyn", "Detail Dynamics"),
    ("capsamp", "CAPS Tube Amp"),
    ("capscab", "CAPS Cabinet"),
    ("gong", "Gong"),
    ("cmtorgan", "CMT Organ"),
    ("cmtanalogue", "Analogue Voice"),
    ("cmtphasemod", "Phase Modulated Voice"),
    ("syndrum", "Syn Drum"),
    ("chaososc", "Chaos Oscillator"),
];

/// The shown name of a plugin from what its descriptor calls it: a key of the program's (`plugin.<x>.name`) is its
/// English name, translated; anything else (a third-party plugin's own name) is shown as it is
pub fn plugin_name_text(name: &str) -> &'static str {
    let Some(middle) = name.strip_prefix("plugin.").and_then(|n| n.strip_suffix(".name")) else {
        return lm_port::intern(name);
    };
    match PLUGIN_NAMES.iter().find(|(k, _)| *k == middle) {
        Some((_, english)) => tr(english),
        // a Guitarix unit: the name on its faceplate (a product's name, not translated)
        None => lm_gui_plugins::guitarix_title(middle).unwrap_or_else(|| lm_port::intern(middle)),
    }
}

/// `tr` with `{0}`, `{1}`... replaced
pub fn trf(key: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = tr(key).to_string();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), &a.to_string());
    }
    s
}

#[cfg(test)]
mod tests {
    /// A Guitarix unit is shown by the name on its faceplate, not by its id
    #[test]
    fn a_guitarix_unit_has_its_name() {
        assert_eq!(super::plugin_name_text("plugin.gx-ts9sim.name"), "Tube Screamer");
        for id in lm_gui_plugins::plugins_with_panels().into_iter().filter(|id| id.starts_with("gx-")) {
            let name = super::plugin_name_text(&format!("plugin.{id}.name"));
            assert!(!name.starts_with("gx-") && !name.is_empty(), "{id}: {name}");
        }
    }

    #[test]
    fn tables_parse_without_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for file in super::FILES {
            for line in file.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                let (k, _) = line.split_once(" = ").unwrap_or_else(|| panic!("not `Key = Value`: {line}"));
                assert!(seen.insert(k.trim()), "duplicate key {k}");
            }
        }
    }
}

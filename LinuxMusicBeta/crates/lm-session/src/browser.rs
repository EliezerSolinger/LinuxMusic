//! The browser entries the core has given out (I-15), and the actions that name one. An entry is an id the interface
//! (local or remote) holds; the file behind it is the session's: `plugin.load_preset {node, entry}`,
//! `project.open_entry <entry>` and `browser.reveal <entry>` become the same actions with the file, in
//! `Session::run_action`, so a remote client, the headless runner and the `LocalPort` all get it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lm_base::{Error, Result};
use lm_port::{BrowseEntry, BrowsePage, EntryId, EntryKind};
use lm_state::Value;

/// One entry of the browser the core has given out, to find its children and its file again
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub(crate) page: BrowsePage,
    pub(crate) path: Option<PathBuf>,
    /// Other folders listed together with `path` (the factory's folder of the same name, F-BRW-002)
    pub(crate) extra: Vec<PathBuf>,
    /// The children of a folder that is not on the disk (a plugin category, F-BRW-009/010)
    pub(crate) kids: Option<Vec<BrowseEntry>>,
    /// The folder is the factory's (what it lists is)
    pub(crate) factory: bool,
    /// When it was last given out (`BrowserEntries::stamp`): the oldest go when the cache is over its cap
    pub(crate) stamp: u64,
}

/// Entries kept; past this the oldest quarter is forgotten (M9). A forgotten id answers `port.browse.unknown_entry`,
/// and the interface lists its parent again to get fresh ones
pub(crate) const MAX_KNOWN: usize = 40_000;

/// Every entry given out, by id
#[derive(Debug, Default)]
pub struct BrowserEntries {
    pub(crate) known: BTreeMap<EntryId, Known>,
    /// The index the background scan makes (the last complete one); the scan replaces it when it ends
    pub(crate) index: std::sync::Arc<std::sync::Mutex<std::sync::Arc<crate::index::Index>>>,
    /// A scan is running (the worker clears it)
    pub(crate) indexing: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) indexed_at: Option<std::time::Instant>,
    clock: u64,
}

impl BrowserEntries {
    fn put(&mut self, id: EntryId, mut known: Known) {
        self.clock += 1;
        known.stamp = self.clock;
        self.known.insert(id, known);
        if self.known.len() > MAX_KNOWN {
            let mut stamps: Vec<u64> = self.known.values().map(|k| k.stamp).collect();
            let cut = stamps.len() / 4;
            let (_, limit, _) = stamps.select_nth_unstable(cut);
            let limit = *limit;
            self.known.retain(|_, k| k.stamp > limit);
        }
    }

    pub(crate) fn remember(&mut self, id: EntryId, page: BrowsePage, path: Option<PathBuf>) {
        self.put(id, Known { page, path, extra: Vec::new(), kids: None, factory: false, stamp: 0 });
    }

    /// A folder made of several (the user's and the factory's of the same name) or of entries given by the core
    pub(crate) fn remember_folder(
        &mut self,
        id: EntryId,
        page: BrowsePage,
        path: Option<PathBuf>,
        extra: Vec<PathBuf>,
        kids: Option<Vec<BrowseEntry>>,
        factory: bool,
    ) {
        self.put(id, Known { page, path, extra, kids, factory, stamp: 0 });
    }

    /// The file of an entry, when it has one
    pub fn path(&self, id: EntryId) -> Option<PathBuf> {
        self.known.get(&id).and_then(|k| k.path.clone())
    }

    /// The actions that name a browser entry with the entry's file in its place; the others, and the ones that
    /// already have the file, as they are. `port.browse.unknown_entry` for an id never given out
    pub fn resolve(&self, action: &str, params: Value) -> Result<Value> {
        let entry = match action {
            "plugin.load_preset" => params.get("entry").and_then(Value::as_int),
            "project.open_entry" | "browser.reveal" | "midi.import" | "resources.import" => {
                params.as_int().or_else(|| params.get("entry").and_then(Value::as_int))
            }
            _ => return Ok(params),
        };
        let Some(entry) = entry else { return Ok(params) };
        let path = self
            .path(EntryId(u64::try_from(entry).unwrap_or(0)))
            .ok_or_else(|| Error::new("port.browse.unknown_entry"))?;
        let text = Value::text(path.display().to_string());
        Ok(match action {
            "plugin.load_preset" => params.with("path", text).without("entry"),
            "project.open_entry" => Value::object([("folder", text)]),
            // The others keep what else they carry (`at`, `track`): only the entry becomes the file
            "midi.import" | "resources.import" if params.get("entry").is_some() => {
                params.with("path", text).without("entry")
            }
            _ => Value::object([("path", text)]),
        })
    }
}

// ---- recognised files (F-BRW-003) ----

/// The audio the program reads
pub const AUDIO_EXTENSIONS: [&str; 7] = ["wav", "flac", "ogg", "mp3", "aif", "aiff", "rf64"];

/// What a file is for the browser: its kind and its type's name (`info.type`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileType {
    pub kind: EntryKind,
    pub name: &'static str,
    /// Listed on the Samples page (what a sampler or a sound bank can open)
    pub sample: bool,
}

/// The type of a file by its extension (lower case or not); `None` for what the browser does not know
pub fn file_type(path: &Path) -> Option<FileType> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let t = |kind, name, sample| Some(FileType { kind, name, sample });
    match ext.as_str() {
        e if AUDIO_EXTENSIONS.contains(&e) => t(EntryKind::Audio, "audio", true),
        "mid" | "midi" | "rmi" => t(EntryKind::Midi, "midi", false),
        "sf2" | "sf3" => t(EntryKind::Other, "soundfont", true),
        "sfz" => t(EntryKind::Other, "sfz", true),
        "scl" => t(EntryKind::Other, "scale", true),
        "kbm" => t(EntryKind::Other, "keymap", true),
        "pat" => t(EntryKind::Other, "patch", true),
        "gig" => t(EntryKind::Other, "gig", true),
        "nam" => t(EntryKind::Other, "nam", true),
        "ds" => t(EntryKind::Other, "drumsynth", true),
        "voc" => t(EntryKind::Other, "voc", true),
        "lv2" => t(EntryKind::Other, "lv2", false),
        "vst3" => t(EntryKind::Other, "vst3", false),
        "clap" => t(EntryKind::Other, "clap", false),
        "dll" | "vst" => t(EntryKind::Other, "vst", false),
        _ => None,
    }
}

// ---- the instrument a file goes to (item 3 of 26/11: one Sampler plugin) ----

/// What opens a type of file, the one table: (`info.type`, the plugin, the source `format` it sets there, the resource
/// `field` the file is loaded into). "Send to the instrument" loads the file there; an empty `format` leaves the
/// plugin's choice of source alone
pub const LOADS: &[(&str, &str, &str, &str)] = &[
    ("soundfont", "sampler", "sf2", "soundfont"),
    ("gig", "sampler", "gig", "gig"),
    ("patch", "sampler", "pat", "patch"),
    ("sfz", "sampler", "sfz", "sfz"),
    ("audio", "sampler", "audio", "sample"),
    ("nam", "ampandir", "", "nam"),
];

/// The plugin id that opens files of this type (`info.type`)
pub fn opened_by(file_type: &str) -> Option<&'static str> {
    LOADS.iter().find(|l| l.0 == file_type).map(|l| l.1)
}

/// `info` with what the browser needs to send a file of `ty` to its plugin: `opened_by`, the source `format` and the
/// `field` (the GUI never carries the table)
pub fn with_opener(info: Value, ty: &str) -> Value {
    let Some(&(_, plugin, format, field)) = LOADS.iter().find(|l| l.0 == ty) else { return info };
    let info = info.with("opened_by", Value::text(plugin)).with("field", Value::text(field));
    if format.is_empty() { info } else { info.with("format", Value::text(format)) }
}

// ---- plugin categories (F-BRW-009/010, F-FX-036) ----

/// A plugin's category (a key) and the name the browser shows for it
pub fn plugin_category(id: &str, instrument: bool) -> (&'static str, &'static str) {
    if instrument {
        match id {
            "tripleoscillator" | "monstro" | "watsyn" | "bitinvader" | "vibed" | "xpressive" | "lb302" | "organic"
            | "mallets" => ("synth", "Synths"),
            "sid" | "freeboy" | "nes" | "opulenz" | "sfxr" => ("chip", "Chip and retro"),
            "sampler" | "slicert" | "kicker" => ("sampler", "Samplers and drums"),
            _ => ("other", "Other"),
        }
    } else {
        match id {
            // The classic units, each a real piece of gear by its own name (`lm-plugins-analog`, and the Maletomp)
            "la2a" | "urei1176" | "fairchild670" | "dbx160x" | "dbx166xl" | "dbx266xl" | "pultec-eqp1a"
            | "pultec-meq5" | "dbx231" | "re201" | "pultec-eqh2" | "pultec-hlf3c" | "emt140" | "fender6g15" | "memoryman" | "vx2000" | "mdx1400" | "distressor" | "maletomp" => {
                ("classics", "Analog classics")
            }
            "compressor" | "dynamicsprocessor" | "curvedynamics" | "scdynamics" | "polish" | "lomm" | "amplifier" | "deesser" | "noisegate" | "peaklimiter" => {
                ("dynamics", "Dynamics")
            }
            "eq" | "crossovereq" | "filterlab" | "hermesfilter" | "isolator" | "restoration" | "dualfilter" | "bassbooster" | "graphiceq" | "exciter" => ("filter", "Filters and EQ"),
            "waveshaper" | "slewdistortion" | "vinyllofi" | "harmonicgen" | "wavefolder" | "valvewarmth" | "bassdrive" | "bitcrush" | "ampandir" | "amplifikation" => ("distortion", "Distortion"),
            "delay" | "multitapecho" | "scatterdelay" | "vibratodoppler" | "roomreverbs" | "doubler" | "delaylab" | "echofamily" | "reverbsc" | "flanger" | "dispersion" | "chorus" | "phaser" | "tremolo"
            | "tapeecho" | "springreverb" | "platereverb" => {
                ("time", "Delay, reverb and modulation")
            }
            "stereomatrix" | "stereoenhancer" | "binauralpan" => ("stereo", "Stereo"),
            "granularpitchshifter" | "frequencyshifter" | "suboctave" => ("pitch", "Pitch and frequency"),
            _ if id.starts_with("calf-") => ("calf", "Calf Studio Gear"),
            _ if id.starts_with("gx-") => ("guitar", "Guitar rack"),
            _ => ("other", "Other"),
        }
    }
}

/// The category of a third-party plugin without a known format
pub const THIRD_PARTY_CATEGORY: (&str, &str) = ("third_party", "Third party");

/// The category of a third-party plugin by its id's format prefix (`clap-…`, `vst3-…`, `lv2-…`, `ladspa-…`): one
/// folder per format, the plugin lists' sub-groups (F-BRW-009)
pub fn third_party_category(id: &str) -> (&'static str, &'static str) {
    match id.split('-').next() {
        Some("clap") => ("third_party_clap", "CLAP"),
        Some("vst3") => ("third_party_vst3", "VST3"),
        Some("lv2") => ("third_party_lv2", "LV2"),
        Some("ladspa") => ("third_party_ladspa", "LADSPA"),
        _ => THIRD_PARTY_CATEGORY,
    }
}

/// One line about a plugin of the program (an English key, translated by the screen), shown as the tooltip of its row
/// in the plugin lists; none for a plugin without one
pub fn plugin_description(id: &str) -> Option<&'static str> {
    const LINES: &[(&str, &str)] = &[
        ("ampandir", "Guitar amp models (NAM) and impulse responses"),
        ("amplifikation", "Guitar amp: clean, rhythm and lead channels, after Kuassa's Amplifikation Lite"),
        ("amplifier", "Gain, pan and phase in one stage"),
        ("arpeggiator", "Plays the held chord note by note"),
        ("bassbooster", "Adds weight to the low end"),
        ("bitcrush", "Lowers the sample rate and the bit depth"),
        ("bitinvader", "A synth drawn from a single wave"),
        ("chords", "Turns each note into a chord"),
        ("click", "The metronome click"),
        ("compressor", "Evens out the loud and quiet parts"),
        ("deesser", "Takes the harsh s sounds of a voice down"),
        ("isolator", "Three-band DJ isolator: cut or boost low, mid and high from -70 to +6 dB"),
        ("curvedynamics", "Compressor, limiter, expander and gate on 15 transfer curves, with a stereo link"),
        ("scdynamics", "Studio compressor and expander: SC1 to SC4, SC4m, SE4 and Dyson characters, with a key input"),
        ("roomreverbs", "Room reverbs: GVerb, JVRev and the TAP Reverberator's 43 rooms under one algorithm switch"),
        ("valvewarmth", "Tube line-amp saturator: overdrive, sigmoid, tube, valve and rectifier modes"),
        ("restoration", "Declipper and DC offset remover: one switch for the two repairs"),
        ("doubler", "Artificial double tracking: a copy that wanders in time and pitch, placed across the stereo field"),
        ("delaylab", "Three stereo delays under one switch: L/C/R taps, cross-fed Canyon, and Scape locked to the tempo"),
        ("echofamily", "Tape delay, TAP stereo echo with cross, Haas and swap, and reverse delay; tempo sync and ducking"),
        ("polish", "One-knob enhancer: six characters over a four-band engine, level-matched, with a -1 dBTP safety limiter"),
        ("bassdrive", "Multiband bass overdrive: a clean low end and dirt on the mids and highs, blended to taste"),
        ("vinyllofi", "Record and lo-fi ageing: worn vinyl, lo-fi console, GSM phone codec, aliasing and two decimators"),
        ("harmonicgen", "Ten harmonic levels build the waveform, or Chebyshev distortion with a drive"),
        ("filterlab", "Modulated filters: AutoWah with a tempo LFO, two Lorenz-fractal sweeps and a 303-style filter"),
        ("hermesfilter", "Modular filter path: LFOs and oscillators into ring modulators and a three-band split, each band with its filter and echo"),
        ("scatterdelay", "Texture delays: a multi-tap Delayorama with random spread and a granular cloud"),
        ("wavefolder", "Nine waveshapers: folding, sine wrap, crossover, diode, pointer cast, shaper, disintegrator, sine fold and an oversampled clipper"),
        ("vibratodoppler", "A pitch vibrato and a moving-reflector Doppler in one box"),
        ("binauralpan", "Places a mono source around the head for headphones, by dummy-head responses in 5-degree steps"),
        ("suboctave", "Octave divider: a square wave at 1/N of the input's pitch, with a tracking gate"),
        ("maletomp", "Handmade tube vari-mu compressor: stereo linked, four modes, one big VU"),
        ("chorus", "Stereo bucket-brigade chorus and ensemble, with a vibrato mode"),
        ("phaser", "Studio phase shifter: 4 to 12 stages swept in octaves, with feedback"),
        ("tremolo", "Tube tremolo: bias, optical, harmonic and auto-pan, free or locked to the tempo"),
        ("noisegate", "Noise gate with key filters, hold, hysteresis and look-ahead; gate or duck"),
        ("peaklimiter", "Look-ahead true-peak limiter: drive, ceiling, auto release, a clean, FET or diode character"),
        ("tapeecho", "Tape loop echo: three playback heads, a speed that glides the pitch, wow, flutter, self-oscillation"),
        ("springreverb", "Tube-driven three-spring tank: chirp and drip, a boing when hit hard, dwell, tone and a damper"),
        ("platereverb", "Steel plate reverb: dense and bright, decay set in seconds, send filters, pre-delay and width"),
        ("exciter", "Harmonic exciter: adds harmonics to a high band and weight to the low end; solo to hear what it adds"),
        ("graphiceq", "31-band third-octave graphic equalizer: the bands sum to the curve the faders draw"),
        ("calf-vintagedelay", "Calf's vintage delay: tape and plain delays synced to the tempo, ping-pong and stereo modes"),
        ("calf-transientdesigner", "Calf's transient designer: boosts or softens the attack and the release of each hit"),
        ("calf-multibandcompressor", "Calf's four-band compressor: each band compressed on its own, then summed"),
        ("calf-rotaryspeaker", "Calf's rotary speaker: the horn and the drum turning, chorale and tremolo speeds"),
        ("calf-envelopefilter", "Calf's envelope filter: a filter swept by the playing, an auto-wah"),
        ("calf-ringmodulator", "Calf's ring modulator with two LFOs"),
        ("calf-saturator", "Calf's saturator: drive, blend between even and odd harmonics, tone filters"),
        ("calf-reverb", "Calf's stereo reverb: room sizes, decay, pre-delay, damping and cuts"),
        ("calf-multichorus", "Calf's multi chorus: up to eight voices, an LFO, overlap and two band-pass filters"),
        ("calf-tapesimulator", "Calf's tape simulator: speed wobble, hiss, magnetic transients and saturation"),
        ("calf-vocoder", "Calf's vocoder: the key input shapes the channel's own signal in up to 32 bands, with noise, pan and solo per band"),
        ("calf-xover2band", "Calf's two-band crossover: the bands come out as two outputs a channel can send on, the main output is their sum"),
        ("calf-xover3band", "Calf's three-band crossover: the bands come out as three outputs a channel can send on, the main output is their sum"),
        ("calf-xover4band", "Calf's four-band crossover: the bands come out as four outputs a channel can send on, the main output is their sum"),
        ("calf-filterclavier", "Calf's filterclavier: a filter whose cutoff follows the notes played into the channel, the velocity setting the resonance"),
        ("calf-monoinput", "Calf's mono input: turns a mono signal into a stereo one with balance, delay, stereo base and phase"),
        ("calf-analyzer", "Calf's analyzer: spectrum in eleven modes, levels and a goniometer; the audio passes untouched"),
        ("calf-sidechaincompressor", "Calf's sidechain compressor: keyed by its own signal or another channel, with ten filter modes for the key"),
        ("calf-sidechaingate", "Calf's sidechain gate: opened by its own signal or another channel, with filters on the key"),
        ("calf-sidechainlimiter", "Calf's sidechain limiter: a multiband limiter with a fifth band from another channel"),
        ("calf-bassenhancer", "Calf's bass enhancer: harmonics of the lows to make them heard on small speakers"),
        ("calf-psyclipper", "Calf's psychoacoustic clipper: its distortion shaped by the spectrum, hidden under the loud parts"),
        ("calf-stereotools", "Calf's stereo tools: mid/side, mono sums and flips, per-side mute, phase, delay and balance, stereo base"),
        ("calf-haasenhancer", "Calf's Haas enhancer: a delayed copy of the middle pushed to each side, to spread a mono source"),
        ("calf-multibandenhancer", "Calf's multiband enhancer: four bands, each with a stereo base, harmonics and a solo"),
        ("calf-multispread", "Calf's multi spread: splits the signal across the stereo field with filters per band"),
        ("calf-filter", "Calf's filter: 6 to 36 dB/oct low-pass, high-pass, band-pass, band-reject or all-pass, gliding"),
        ("calf-emphasis", "Calf's emphasis: RIAA, CD, tape and FM pre-emphasis and de-emphasis curves"),
        ("calf-compensationdelay", "Calf's compensation delay: delays by the time sound takes to cross a distance at a temperature"),
        ("calf-reversedelay", "Calf's reverse delay: repeats that play backwards, synced to the tempo"),
        ("calf-equalizer5band", "Calf's 5-band equalizer: two shelves and three bells, each on both sides, one side, mid or side"),
        ("calf-equalizer12band", "Calf's 12-band equalizer: passes, shelves and eight bells, each on both sides, one side, mid or side"),
        ("calf-equalizer30band", "Calf's 30-band graphic equalizer: Butterworth, Chebyshev or elliptic bands, linked or per side"),
        ("calf-monocompressor", "Calf's mono compressor: threshold, ratio, knee, attack, release, makeup and mix"),
        ("calf-multibandgate", "Calf's multiband gate: four bands, each with its own expander, split by a crossover"),
        ("calf-multibandlimiter", "Calf's multiband limiter: four bands limited together with weights, lookahead and oversampling"),
        ("calf-crusher", "Calf's crusher: linear or logarithmic bit reduction and sample-rate reduction with an LFO"),
        ("calf-exciter", "Calf's exciter: harmonics of the highs above a scope frequency, with a ceiling"),
        ("calf-compressor", "Calf's stereo compressor: RMS or peak detection, knee, ratio, makeup and mix"),
        ("calf-gate", "Calf's gate: an expander under a threshold, with ratio, knee and a limit on reduction"),
        ("calf-limiter", "Calf's lookahead limiter with oversampling and automatic release control"),
        ("calf-deesser", "Calf's de-esser: compresses only the sibilance band, split or wide"),
        ("calf-phaser", "Calf's phaser: up to 12 stages swept by an LFO, with feedback and a stereo phase"),
        ("calf-flanger", "Calf's flanger: a swept short delay with feedback, the sides on a stereo phase"),
        ("calf-pulsator", "Calf's pulsator: sweeps each side's level with a wave, synced to the tempo if wanted"),
        ("calf-equalizer8band", "Calf's 8-band equalizer: passes, shelves and four bells, each on both sides, one side, mid or side"),
        ("crossovereq", "Splits the sound in bands with their own gain"),
        ("delay", "Echoes with feedback"),
        ("dispersion", "Smears the phase of the sound"),
        ("dualfilter", "Two filters in series or in parallel"),
        ("dynamicsprocessor", "Compressor and expander with a drawn curve"),
        ("eq", "Parametric equalizer with a spectrum"),
        ("flanger", "A short, swept delay with feedback"),
        ("freeboy", "The Game Boy sound chip"),
        ("frequencyshifter", "Moves every frequency by a fixed amount"),
        ("granularpitchshifter", "Shifts the pitch with grains"),
        ("kicker", "A bass drum made of a sweeping sine"),
        ("lb302", "A bass line synth"),
        ("lomm", "A compressor with upward and downward bands"),
        ("mallets", "Struck bars, tubes and bowed sounds"),
        ("monstro", "A three-oscillator synth with a matrix"),
        ("multitapecho", "An echo with many taps"),
        ("nes", "The NES sound chip"),
        ("opulenz", "An FM synth in the OPL2 chip style"),
        ("organic", "An additive organ"),
        ("oscilloscope", "Shows the wave as it goes"),
        ("reverbsc", "A lush stereo reverb"),
        ("sampler", "Plays SoundFonts, SFZ, GIG, patches, samples and kits"),
        ("scale", "Keeps the notes inside a scale"),
        ("sfxr", "Retro sound effects from a few knobs"),
        ("sid", "The C64 sound chip"),
        ("slewdistortion", "Distortion that limits how fast the wave moves"),
        ("slicert", "Slices a loop and plays the slices by key"),
        ("spectrumanalyzer", "Shows the frequencies as they go"),
        ("stereoenhancer", "Widens the stereo image"),
        ("stereomatrix", "Mixes the left and right channels"),
        ("tripleoscillator", "Three oscillators that modulate each other"),
        ("vectorscope", "Shows left against right"),
        ("velocity", "Reshapes the velocity of the notes"),
        ("vibed", "Plucked strings you draw"),
        ("watsyn", "A four-wave synth"),
        ("waveshaper", "Distortion by a drawn curve"),
        ("xpressive", "A synth you write as formulas"),
    ];
    LINES.iter().find(|l| l.0 == id).map(|l| l.1)
}

// ---- the factory content (F-BRW-002, F-BRW-012) ----

/// The folders of the factory content: samples, presets (`<plugin>/<name>.json`), projects, in this order of
/// search: `LINUXMUSIC_FACTORY`, `factory` beside the program, `../share/linuxmusic/factory`
pub fn factory_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(d) = std::env::var_os("LINUXMUSIC_FACTORY") {
        out.push(PathBuf::from(d));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join("factory"));
        out.push(dir.join("../share/linuxmusic/factory"));
    }
    out.retain(|d| d.is_dir());
    out
}

/// A part of the factory content (`"samples"`, `"presets"`, `"projects"`) in the given factory folders
pub fn factory_part(factories: &[PathBuf], part: &str) -> Vec<PathBuf> {
    factories.iter().map(|f| f.join(part)).filter(|p| p.is_dir()).collect()
}

/// The entries of a folder and its factory twins merged (F-BRW-002): the folders of the same name become one (its
/// children are listed from all of them), a file of the user's hides the factory's of the same name, the user's come
/// first. Each entry is with the other folders of its name
pub fn merge_listing(
    user: Vec<(BrowseEntry, PathBuf)>,
    factory: Vec<(BrowseEntry, PathBuf)>,
) -> Vec<(BrowseEntry, PathBuf, Vec<PathBuf>)> {
    let mut out: Vec<(BrowseEntry, PathBuf, Vec<PathBuf>)> =
        user.into_iter().map(|(e, p)| (e, p, Vec::new())).collect();
    for (mut e, p) in factory {
        e.factory = true;
        if let Some(same) = out.iter_mut().find(|(x, _, _)| x.name == e.name && x.kind == e.kind) {
            if e.kind == EntryKind::Folder {
                same.2.push(p);
            }
            continue;
        }
        out.push((e, p, Vec::new()));
    }
    out
}

impl crate::session::Session {
    /// The SoundFont a MIDI file is played on, in a preview and on import: the preferences' (`folders.soundfont`), else
    /// the first of the index
    pub fn default_soundfont(&self) -> Option<std::path::PathBuf> {
        if let Some(p) = self.preferences().text(&["folders", "soundfont"]).filter(|p| !p.is_empty()) {
            return Some(std::path::PathBuf::from(p));
        }
        let index = self.browser.index.lock().ok()?.clone();
        index.items.iter().find(|i| i.ty == "soundfont").map(|i| std::path::PathBuf::from(&i.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> BrowserEntries {
        let mut b = BrowserEntries::default();
        b.remember(EntryId(7), BrowsePage::Presets, Some(PathBuf::from("/tmp/a.json")));
        b.remember(EntryId(8), BrowsePage::Presets, None);
        b
    }

    #[test]
    fn an_entry_becomes_its_file() {
        let b = entries();
        let p =
            b.resolve("plugin.load_preset", Value::object([("node", Value::text("n:1")), ("entry", Value::int(7))]));
        let p = p.unwrap();
        assert_eq!(p.get("path").and_then(Value::as_text), Some("/tmp/a.json"));
        assert!(p.get("entry").is_none());
        let o = b.resolve("project.open_entry", Value::int(7)).unwrap();
        assert_eq!(o.get("folder").and_then(Value::as_text), Some("/tmp/a.json"));
        let r = b.resolve("browser.reveal", Value::object([("entry", Value::int(7))])).unwrap();
        assert_eq!(r.get("path").and_then(Value::as_text), Some("/tmp/a.json"));
    }

    /// M9: the cache is bounded; the newest entries survive
    #[test]
    fn the_known_entries_are_capped() {
        let mut b = BrowserEntries::default();
        let total = MAX_KNOWN as u64 + 10;
        for i in 0..total {
            b.remember(EntryId(i), BrowsePage::Samples, Some(PathBuf::from(format!("/x/{i}"))));
        }
        assert!(b.known.len() <= MAX_KNOWN);
        assert!(b.known.len() > MAX_KNOWN / 2);
        assert!(b.path(EntryId(total - 1)).is_some());
        assert!(b.path(EntryId(0)).is_none());
    }

    #[test]
    fn unknown_entries_and_other_actions() {
        let b = entries();
        assert_eq!(b.resolve("browser.reveal", Value::int(99)).unwrap_err().key(), "port.browse.unknown_entry");
        assert_eq!(b.resolve("browser.reveal", Value::int(8)).unwrap_err().key(), "port.browse.unknown_entry");
        let params = Value::object([("path", Value::text("/x"))]);
        assert_eq!(b.resolve("browser.reveal", params.clone()).unwrap(), params);
        assert_eq!(b.resolve("transport.play", Value::NULL).unwrap(), Value::NULL);
    }

    #[test]
    fn recognised_types() {
        let t = |p: &str| file_type(Path::new(p)).map(|f| (f.kind, f.name));
        assert_eq!(t("/x/a.WAV"), Some((EntryKind::Audio, "audio")));
        assert_eq!(t("/x/a.mid"), Some((EntryKind::Midi, "midi")));
        assert_eq!(t("/x/a.sf3"), Some((EntryKind::Other, "soundfont")));
        assert_eq!(t("/x/a.gig"), Some((EntryKind::Other, "gig")));
        assert_eq!(t("/x/a.nam"), Some((EntryKind::Other, "nam")));
        assert_eq!(t("/x/a.txt"), None);
        assert_eq!(t("/x/noext"), None);
        assert!(!file_type(Path::new("a.lv2")).unwrap().sample);
    }

    #[test]
    fn the_sampler_opens_the_banks() {
        assert_eq!(opened_by("soundfont"), Some("sampler"));
        assert_eq!(opened_by("gig"), Some("sampler"));
        assert_eq!(opened_by("midi"), None);
    }

    #[test]
    fn third_party_plugins_group_by_format_and_the_program_ones_have_a_line() {
        assert_eq!(third_party_category("clap-abc").1, "CLAP");
        assert_eq!(third_party_category("lv2-0123").0, "third_party_lv2");
        assert_eq!(third_party_category("weird"), THIRD_PARTY_CATEGORY);
        assert!(plugin_description("sampler").is_some());
        assert!(plugin_description("clap-abc").is_none());
    }

    #[test]
    fn tuning_files_are_recognised_and_a_bank_says_where_it_loads() {
        let t = |p: &str| file_type(Path::new(p)).map(|f| (f.kind, f.name, f.sample));
        assert_eq!(t("/x/a.SCL"), Some((EntryKind::Other, "scale", true)));
        assert_eq!(t("/x/a.kbm"), Some((EntryKind::Other, "keymap", true)));
        let info = with_opener(Value::empty_object(), "soundfont");
        assert_eq!(info.get("opened_by").and_then(Value::as_text), Some("sampler"));
        assert_eq!(info.get("format").and_then(Value::as_text), Some("sf2"));
        assert_eq!(info.get("field").and_then(Value::as_text), Some("soundfont"));
        let nam = with_opener(Value::empty_object(), "nam");
        assert!(nam.get("format").is_none(), "the amp has no source format");
        assert_eq!(nam.get("field").and_then(Value::as_text), Some("nam"));
        assert!(with_opener(Value::empty_object(), "midi").get("opened_by").is_none());
    }

    #[test]
    fn categories_cover_the_lists() {
        assert_eq!(plugin_category("sid", true).0, "chip");
        assert_eq!(plugin_category("compressor", false).0, "dynamics");
        assert_eq!(plugin_category("nothing", false).0, "other");
    }

    fn file(name: &str, kind: EntryKind) -> BrowseEntry {
        BrowseEntry {
            id: EntryId(1),
            parent: None,
            name: name.into(),
            kind,
            factory: false,
            hidden: false,
            favorite: false,
            info: Value::NULL,
        }
    }

    #[test]
    fn the_factory_merges_into_the_user_s() {
        let user = vec![
            (file("drums", EntryKind::Folder), PathBuf::from("/u/drums")),
            (file("a.wav", EntryKind::Audio), PathBuf::from("/u/a.wav")),
        ];
        let factory = vec![
            (file("drums", EntryKind::Folder), PathBuf::from("/f/drums")),
            (file("a.wav", EntryKind::Audio), PathBuf::from("/f/a.wav")),
            (file("b.wav", EntryKind::Audio), PathBuf::from("/f/b.wav")),
        ];
        let m = merge_listing(user, factory);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].2, vec![PathBuf::from("/f/drums")]);
        assert!(!m[0].0.factory && !m[1].0.factory);
        assert!(m[2].0.factory && &*m[2].0.name == "b.wav");
    }

    #[test]
    fn entries_resolve_for_the_imports() {
        let b = entries();
        let r = b.resolve("midi.import", Value::object([("entry", Value::int(7)), ("at", Value::int(960))])).unwrap();
        assert_eq!(r.get("path").and_then(Value::as_text), Some("/tmp/a.json"));
        assert_eq!(r.get("at").and_then(Value::as_int), Some(960));
        // a call that already has its path goes through as it is
        let p = Value::object([("path", Value::text("/x.mid"))]);
        assert_eq!(b.resolve("midi.import", p.clone()).unwrap(), p);
    }
}

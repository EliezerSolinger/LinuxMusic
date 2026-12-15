//! The two-level categories of the plugin explorers (docs/plugin-categories.md, with the user's decisions of 10/12):
//! every plugin of the program has a category and a subcategory here, by function. The guitar stompboxes (overdrive,
//! distortion, fuzz, wah, boosters) are under "Guitar and bass", the classic units have a folder of their own, and
//! where a unit comes from (Calf, Guitarix, a LADSPA port, a classic) is an origin, not a folder.
//!
//! A new plugin needs a line here: `every_registered_plugin_has_a_place` fails on one that would land in "Other".

use std::collections::HashMap;
use std::sync::LazyLock;

/// A subcategory: its key, its English name and the plugins in it
pub(crate) struct Sub {
    pub key: &'static str,
    pub name: &'static str,
    pub ids: &'static [&'static str],
}

/// A category with its subcategories, in the order the explorer shows them
pub(crate) struct Cat {
    pub key: &'static str,
    pub name: &'static str,
    pub subs: &'static [Sub],
}

/// Where a plugin is: the category and subcategory (key and name), and their places in the order of the tables
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub category: &'static str,
    pub category_name: &'static str,
    pub sub: &'static str,
    pub sub_name: &'static str,
    pub category_order: u16,
    pub sub_order: u16,
}

/// The effects
pub(crate) const EFFECTS: &[Cat] = &[
    Cat {
        key: "classics",
        name: "Analog classics",
        subs: &[
            Sub {
                key: "compressors-and-limiters",
                name: "Compressors and limiters",
                ids: &[
                    "api2500",
                    "dbx160x",
                    "dbx166xl",
                    "dbx266xl",
                    "distressor",
                    "fairchild670",
                    "la2a",
                    "maletomp",
                    "mdx1400",
                    "neve33609",
                    "urei1176",
                    "vx2000",
                ],
            },
            Sub {
                key: "eq-and-filters",
                name: "EQ and filters",
                ids: &[
                    "api550a",
                    "api550b",
                    "api560",
                    "dbx231",
                    "neve1073",
                    "neve1084",
                    "pultec-eqh2",
                    "pultec-eqp1a",
                    "pultec-hlf3c",
                    "pultec-meq5",
                ],
            },
            Sub { key: "delay-and-echo", name: "Delay and echo", ids: &["memoryman", "re201"] },
            Sub { key: "reverb", name: "Reverb", ids: &["emt140", "fender6g15"] },
        ],
    },
    Cat {
        key: "dynamics",
        name: "Dynamics",
        subs: &[
            Sub {
                key: "compressors",
                name: "Compressors",
                ids: &[
                    "calf-compressor",
                    "calf-monocompressor",
                    "calf-sidechaincompressor",
                    "compressor",
                    "curvedynamics",
                    "dynamicsprocessor",
                    "dynstrip",
                    "gx-compressor",
                    "gx-susta",
                    "juicy-compressor",
                    "scdynamics",
                ],
            },
            Sub {
                key: "limiters-and-clippers",
                name: "Limiters and clippers",
                ids: &["calf-limiter", "calf-psyclipper", "calf-sidechainlimiter", "juicy-limiter", "maximizer", "peaklimiter"],
            },
            Sub {
                key: "gates-and-expanders",
                name: "Gates and expanders",
                ids: &["calf-gate", "calf-sidechaingate", "gx-abgate", "gx-expander", "noisegate"],
            },
            Sub {
                key: "de-essers-and-transients",
                name: "De-essers and transients",
                ids: &["calf-deesser", "calf-transientdesigner", "deesser", "detaildyn"],
            },
            Sub {
                key: "multiband",
                name: "Multiband",
                ids: &[
                    "calf-multibandcompressor",
                    "calf-multibandgate",
                    "calf-multibandlimiter",
                    "gx-mbc",
                    "gx-mbcs",
                    "lomm",
                ],
            },
        ],
    },
    Cat {
        key: "filter",
        name: "EQ and filters",
        subs: &[
            Sub {
                key: "parametric-and-tone-eq",
                name: "Parametric and tone EQ",
                ids: &[
                    "bassbooster",
                    "calf-equalizer12band",
                    "calf-equalizer5band",
                    "calf-equalizer8band",
                    "eq",
                    "gx-baxandall",
                    "gx-eq",
                    "gx-eqs",
                    "gx-tonemodul",
                    "parameqfamily",
                ],
            },
            Sub {
                key: "graphic-eq-and-band-splitting",
                name: "Graphic EQ and band splitting",
                ids: &[
                    "calf-equalizer30band",
                    "calf-xover2band",
                    "calf-xover3band",
                    "calf-xover4band",
                    "crossovereq",
                    "graphiceq",
                    "graphiceqfamily",
                    "gx-graphiceq",
                    "isolator",
                ],
            },
            Sub {
                key: "filters",
                name: "Filters",
                ids: &[
                    "calf-emphasis",
                    "calf-filter",
                    "dispersion",
                    "dualfilter",
                    "filterbank",
                    "gong",
                    "gx-biquad",
                    "gx-feedback",
                    "gx-low-highpass",
                    "gx-moog",
                    "resonator",
                ],
            },
            Sub {
                key: "modulated-filters",
                name: "Modulated filters",
                ids: &["calf-envelopefilter", "calf-filterclavier", "filterlab", "hermesfilter"],
            },
        ],
    },
    Cat {
        key: "distortion",
        name: "Saturation and distortion",
        subs: &[
            Sub {
                key: "warmth-and-exciters",
                name: "Warmth and exciters",
                ids: &[
                    "calf-bassenhancer",
                    "calf-exciter",
                    "calf-multibandenhancer",
                    "calf-saturator",
                    "calf-tapesimulator",
                    "exciter",
                    "gx-bassenhancer",
                    "harmonicgen",
                    "polish",
                    "valvewarmth",
                    // an all-in-one voice processor, placed beside the other all-in-one (polish)
                    "vocalchain",
                ],
            },
            Sub { key: "distortion", name: "Distortion", ids: &["bassdrive", "gx-gx-distortion", "gx-mbd"] },
            Sub {
                key: "waveshapers-and-folders",
                name: "Waveshapers and folders",
                ids: &["gx-distortion2", "gx-mbclip", "slewdistortion", "wavefolder", "waveshaper"],
            },
            Sub {
                key: "lo-fi-and-bit-reduction",
                name: "Lo-fi and bit reduction",
                ids: &["bitcrush", "calf-crusher", "gx-bitdowner", "vinyllofi"],
            },
        ],
    },
    Cat {
        key: "guitar",
        name: "Guitar and bass",
        subs: &[
            Sub {
                key: "amps-and-preamps",
                name: "Amps and preamps",
                ids: &[
                    "ampandir",
                    "amplifikation",
                    "kuassa-lite",
                    "capsamp",
                    "gx-amp-tonestack",
                    "gx-ampmodul",
                    "gx-ampstack",
                    "gx-poweramp",
                ],
            },
            Sub { key: "cabinets-and-impulse-responses", name: "Cabinets and IR", ids: &["capscab", "gx-cab", "gx-ir", "gx-pre"] },
            Sub {
                key: "pedals",
                name: "Pedals",
                ids: &[
                    "gx-aclipper",
                    "gx-astrofuzz",
                    "gx-axface",
                    "gx-bfuzz",
                    "gx-bmp",
                    "gx-bossds1",
                    "gx-buzz",
                    "gx-coverd",
                    "gx-crybaby",
                    "gx-cstbt1",
                    "gx-eldist",
                    "gx-ffreak",
                    "gx-foxeylady",
                    "gx-fumaster",
                    "gx-fuzzdrive",
                    "gx-fuzzface",
                    "gx-fuzzfacefm",
                    "gx-fuzzfacerm",
                    "gx-gcb-95",
                    "gx-hornet",
                    "gx-muff",
                    "gx-mxrdis",
                    "gx-overdrive",
                    "gx-rolandwah",
                    "gx-ruin",
                    "gx-thick-distortion",
                    "gx-ts9sim",
                    "gx-wah",
                    "ts808",
                    "klon",
                    "ocd",
                    "bd2",
                    "ce2",
                    "phase90",
                    "dynacomp",
                    "dd3",
                ],
            },
            Sub {
                key: "boosters-and-buffers",
                name: "Boosters and buffers",
                ids: &[
                    "gx-bboom",
                    "gx-buffb",
                    "gx-hfb",
                    "gx-highbooster",
                    "gx-hogsfoot",
                    "gx-lpbboost",
                    "gx-mole",
                    "gx-rangem",
                    "gx-scream",
                    "gx-trbuff",
                ],
            },
        ],
    },
    Cat {
        key: "modulation",
        name: "Modulation",
        subs: &[
            Sub {
                key: "chorus-and-ensemble",
                name: "Chorus and ensemble",
                ids: &["calf-multichorus", "chorus", "chorusfamily", "doubler", "gx-chorus", "gx-chorus-mono", "gx-mbchor"],
            },
            Sub {
                key: "flanger",
                name: "Flanger",
                ids: &["calf-flanger", "flanger", "flangerfamily", "gx-flanger", "gx-flanger-mono", "gx-flanger-mono-gx"],
            },
            Sub {
                key: "phaser-and-vibe",
                name: "Phaser and vibe",
                ids: &["calf-phaser", "gx-phaser", "gx-phaser-mono", "gx-univibe", "gx-univibe-mono", "phaselab", "phaser"],
            },
            Sub {
                key: "tremolo-vibrato-and-rotary",
                name: "Tremolo, vibrato and rotary",
                ids: &[
                    "calf-pulsator",
                    "calf-rotaryspeaker",
                    "gx-tremolo",
                    "rotarycab",
                    "tremolo",
                    "tremolopan",
                    "vibratodoppler",
                ],
            },
            Sub {
                key: "ring-shift-and-vocoder",
                name: "Ring, shift and vocoder",
                ids: &[
                    "bodeshifter",
                    "calf-ringmodulator",
                    "calf-vocoder",
                    "frequencyshifter",
                    "gx-ring-modulator",
                    "gx-ringmodulatorst",
                    "modulatorfamily",
                    "vocoder16",
                ],
            },
        ],
    },
    Cat {
        key: "delay",
        name: "Delay and echo",
        subs: &[
            Sub { key: "tape-and-analog", name: "Tape and analog echo", ids: &["echofamily", "gx-echo", "tapeecho"] },
            Sub {
                key: "digital-and-multi-tap",
                name: "Digital and multi-tap",
                ids: &[
                    "calf-vintagedelay",
                    "delay",
                    "delaylab",
                    "gx-delay",
                    "gx-dide",
                    "gx-didest",
                    "gx-duckdelay",
                    "gx-duckdelayst",
                    "gx-mbdel",
                    "gx-mbe",
                    "gx-stereodelay",
                    "gx-stereoecho",
                    "multitapecho",
                ],
            },
            Sub {
                key: "reverse-granular-and-special",
                name: "Reverse, granular and special",
                ids: &["calf-reversedelay", "gx-reversedelay", "scatterdelay"],
            },
        ],
    },
    Cat {
        key: "reverb",
        name: "Reverb",
        subs: &[
            Sub {
                key: "room-and-hall",
                name: "Room and hall",
                ids: &["calf-reverb", "gx-freeverb", "gx-stereoverb", "gx-zita-rev1", "reverbsc", "roomreverbs"],
            },
            Sub {
                key: "plate-and-spring",
                name: "Plate and spring",
                ids: &["gx-dattorros-progenitor", "platefamily", "platereverb", "springreverb"],
            },
        ],
    },
    Cat {
        key: "stereo",
        name: "Stereo and spatial",
        subs: &[
            Sub {
                key: "width-and-enhancers",
                name: "Width and enhancers",
                ids: &[
                    "binauralpan",
                    "calf-haasenhancer",
                    "calf-multispread",
                    "gx-panoram-enhancer",
                    "stereoenhancer",
                    "stereoimage",
                ],
            },
            Sub {
                key: "mid-side-and-routing",
                name: "Mid/side and routing",
                ids: &["calf-monoinput", "calf-stereotools", "stereomatrix"],
            },
        ],
    },
    Cat {
        key: "pitch",
        name: "Pitch",
        subs: &[Sub {
            key: "pitch-shifting-and-octave",
            name: "Pitch shifting and octave",
            ids: &["granularpitchshifter", "gx-smbpitchshift", "pitchfamily", "suboctave"],
        }],
    },
    Cat {
        key: "utility",
        name: "Utility and analysis",
        subs: &[
            Sub {
                key: "analysis-and-meters",
                name: "Analysis and meters",
                ids: &["calf-analyzer", "oscilloscope", "spectrumanalyzer", "vectorscope"],
            },
            Sub {
                key: "gain-delay-compensation-and-repair",
                name: "Gain, delay compensation and repair",
                ids: &["amplifier", "calf-compensationdelay", "gx-gain", "restoration"],
            },
        ],
    },
];
/// The instruments
pub(crate) const INSTRUMENTS: &[Cat] = &[
    Cat {
        key: "synth",
        name: "Synths",
        subs: &[
            Sub {
                key: "subtractive",
                name: "Subtractive",
                ids: &["cmtanalogue", "lb302", "monstro", "tripleoscillator"],
            },
            Sub {
                key: "wavetable-additive-and-formula",
                name: "Wavetable, additive and formula",
                ids: &["bitinvader", "cmtphasemod", "organic", "watsyn", "xpressive"],
            },
            Sub { key: "additive-subtractive-and-pad", name: "Additive, subtractive and PAD", ids: &["zyn"] },
            Sub { key: "organs-and-keys", name: "Organs and keys", ids: &["cmtorgan"] },
            Sub { key: "chaos", name: "Chaos", ids: &["chaososc"] },
        ],
    },
    Cat {
        key: "sampler",
        name: "Samplers and drums",
        subs: &[
            Sub { key: "samplers", name: "Samplers and players", ids: &["sampler", "slicert"] },
            Sub { key: "drum-synths", name: "Drum synths", ids: &["kicker", "syndrum"] },
            Sub { key: "drum-kits", name: "Drum kits", ids: &[] },
        ],
    },
    Cat {
        key: "chip",
        name: "Chip and retro",
        subs: &[
            Sub { key: "chip-emulations", name: "Chip emulations", ids: &["freeboy", "nes", "opulenz", "sid"] },
            Sub { key: "sound-effect-generators", name: "Sound-effect generators", ids: &["sfxr"] },
        ],
    },
    Cat {
        key: "physical",
        name: "Physical models",
        subs: &[
            Sub { key: "strings-and-mallets", name: "Strings and mallets", ids: &["mallets", "vibed"] },
            Sub { key: "basses", name: "Basses", ids: &["baixo-lm"] },
        ],
    },
];

/// The note effects, in their own explorer
pub(crate) const NOTE_EFFECTS: &[Cat] = &[
    Cat {
        key: "midi-notes",
        name: "Notes",
        subs: &[
            Sub { key: "arpeggiators", name: "Arpeggiators", ids: &["arpeggiator"] },
            Sub { key: "chords", name: "Chords", ids: &["chords"] },
        ],
    },
    Cat { key: "midi-pitch", name: "Pitch", subs: &[Sub { key: "scales", name: "Scales", ids: &["scale"] }] },
    Cat {
        key: "midi-dynamics",
        name: "Dynamics",
        subs: &[Sub { key: "velocity", name: "Velocity", ids: &["velocity"] }],
    },
];

/// Test fixtures: never shown
pub(crate) const HIDDEN: &[&str] = &["testsine", "modeling-test"];

/// The place of a plugin that is not in the tables
pub const OTHER: Place = Place {
    category: "other",
    category_name: "Other",
    sub: "other",
    sub_name: "Other",
    category_order: u16::MAX,
    sub_order: 0,
};

static PLACES: LazyLock<HashMap<&'static str, Place>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    // the effects, the instruments and the note effects each count their categories from 0; the explorers show
    // one kind at a time, so the orders never meet
    for table in [EFFECTS, INSTRUMENTS, NOTE_EFFECTS] {
        for (c, cat) in table.iter().enumerate() {
            for (s, sub) in cat.subs.iter().enumerate() {
                for id in sub.ids {
                    let place = Place {
                        category: cat.key,
                        category_name: cat.name,
                        sub: sub.key,
                        sub_name: sub.name,
                        category_order: c as u16,
                        sub_order: s as u16,
                    };
                    map.insert(*id, place);
                }
            }
        }
    }
    for id in HIDDEN {
        map.insert(*id, Place { category: "hidden", category_name: "Hidden", sub: "test", sub_name: "Test", ..OTHER });
    }
    map
});

/// The place of a plugin of the program; [`OTHER`] for one the tables do not know
pub fn place_of(id: &str) -> Place {
    PLACES.get(id).copied().unwrap_or(OTHER)
}

/// The place of a subcategory of the Sampler's kinds of source (they are entries of the instrument explorer)
pub fn place_in(table: &[Cat], category: &str, sub: &str) -> Option<Place> {
    let c = table.iter().position(|c| c.key == category)?;
    let s = table[c].subs.iter().position(|s| s.key == sub)?;
    Some(Place {
        category: table[c].key,
        category_name: table[c].name,
        sub: table[c].subs[s].key,
        sub_name: table[c].subs[s].name,
        category_order: c as u16,
        sub_order: s as u16,
    })
}

/// Where a unit comes from, when that tells something: `"classic"` (a real piece of gear by its own name), `"calf"`,
/// `"guitarix"`, `"ladspa"` (a port of a LADSPA set, with its own identity)
pub fn origin_of(id: &str) -> Option<&'static str> {
    /// The units ported from the LADSPA sets (swh, cmt, caps, tap)
    const LADSPA: &[&str] = &[
        "isolator",
        "curvedynamics",
        "scdynamics",
        "roomreverbs",
        "valvewarmth",
        "restoration",
        "doubler",
        "delaylab",
        "echofamily",
        "vinyllofi",
        "harmonicgen",
        "filterlab",
        "hermesfilter",
        "scatterdelay",
        "wavefolder",
        "vibratodoppler",
        "binauralpan",
        "suboctave",
        "parameqfamily",
        "graphiceqfamily",
        "filterbank",
        "maximizer",
        "dynstrip",
        "chorusfamily",
        "flangerfamily",
        "phaselab",
        "platefamily",
        "pitchfamily",
        "bodeshifter",
        "stereoimage",
        "tremolopan",
        "modulatorfamily",
        "vocoder16",
        "rotarycab",
        "resonator",
        "detaildyn",
        "capsamp",
        "capscab",
        "gong",
        "cmtorgan",
        "cmtanalogue",
        "cmtphasemod",
        "syndrum",
        "chaososc",
    ];
    /// The classic units that sit in a family of their own (the pedals), not in the Analog classics folder
    const CLASSIC_PEDALS: &[&str] = &["ts808", "klon", "ocd", "bd2", "ce2", "phase90", "dynacomp", "dd3"];
    if id.starts_with("calf-") {
        Some("calf")
    } else if id.starts_with("gx-") {
        Some("guitarix")
    } else if LADSPA.contains(&id) {
        Some("ladspa")
    } else if place_of(id).category == "classics" || CLASSIC_PEDALS.contains(&id) {
        Some("classic")
    } else {
        None
    }
}

/// The English name of an origin
pub fn origin_name(origin: &str) -> &'static str {
    match origin {
        "classic" => "Classic",
        "calf" => "Calf",
        "guitarix" => "Guitarix",
        "ladspa" => "LADSPA port",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm_plugin::PluginKind;

    fn table_of(kind: PluginKind) -> &'static [Cat] {
        match kind {
            PluginKind::Effect => EFFECTS,
            PluginKind::Instrument => INSTRUMENTS,
            PluginKind::NoteEffect => NOTE_EFFECTS,
        }
    }

    /// Every plugin of the program has a place of its own kind, none in "Other" (the test fixtures are hidden)
    #[test]
    fn every_registered_plugin_has_a_place() {
        let mut missing = Vec::new();
        for d in crate::session::internal_descriptors() {
            if HIDDEN.contains(&d.id) {
                assert_eq!(place_of(d.id).category, "hidden");
                continue;
            }
            let place = place_of(d.id);
            if place == OTHER {
                missing.push(d.id);
            } else if !table_of(d.kind).iter().any(|c| c.key == place.category) {
                panic!("{}: its place is in another kind's table: {place:?}", d.id);
            }
        }
        assert!(missing.is_empty(), "plugins without a place (they would land in Other): {missing:?}");
    }

    /// The tables name only plugins that exist, once each, and every subcategory has its place in the order
    #[test]
    fn the_tables_hold_real_plugins_once() {
        let registered: std::collections::HashSet<&str> =
            crate::session::internal_descriptors().iter().map(|d| d.id).collect();
        let mut seen = std::collections::HashSet::new();
        for table in [EFFECTS, INSTRUMENTS, NOTE_EFFECTS] {
            for cat in table {
                assert!(!cat.subs.is_empty(), "{}", cat.name);
                for sub in cat.subs {
                    for id in sub.ids {
                        assert!(registered.contains(id), "{id} is not registered");
                        assert!(seen.insert(*id), "{id} is in two places");
                    }
                }
            }
        }
    }

    #[test]
    fn the_decisions_of_the_user_hold() {
        // the pedals are under the guitar, the classics have a folder, the boosters are a subcategory
        for id in ["gx-ts9sim", "gx-fuzzface", "gx-crybaby", "gx-bossds1"] {
            assert_eq!(place_of(id).sub, "pedals", "{id}");
            assert_eq!(place_of(id).category, "guitar", "{id}");
        }
        assert_eq!(place_of("gx-rangem").sub, "boosters-and-buffers");
        for id in
            ["la2a", "urei1176", "fairchild670", "dbx160x", "pultec-eqp1a", "dbx231", "re201", "emt140", "maletomp"]
        {
            assert_eq!(place_of(id).category, "classics", "{id}");
        }
        assert_eq!(place_of("calf-compressor").category, "dynamics");
        assert_eq!(origin_of("calf-compressor"), Some("calf"));
        assert_eq!(place_of("exciter").category, "distortion");
    }

    #[test]
    fn the_sampler_s_kinds_of_source_are_listed() {
        let v = crate::browser::sampler_variants();
        let names: Vec<&str> = v.iter().map(|v| v.name.as_str()).collect();
        for n in [
            "SoundFont Player",
            "SFZ Player",
            "GIG Player",
            "Patch Player (.pat)",
            "Audio Sampler",
            "Sample Pads",
            "Black Pearl",
            "TR-808",
        ] {
            assert!(names.contains(&n), "{n}: {names:?}");
        }
        assert_eq!(v.len(), 6 + lm_plugins_sampler::kits::AVL_KITS.len() + lm_plugins_sampler::kits::DM_KITS.len());
        let kit = v.iter().find(|v| v.name == "TR-808").unwrap();
        assert_eq!(kit.place.sub, "drum-kits");
        assert_eq!(kit.state.get("kit").and_then(lm_state::Value::as_text), Some("tr808"));
        assert_eq!(kit.state.get("format").and_then(lm_state::Value::as_text), Some("kit"));
    }
}

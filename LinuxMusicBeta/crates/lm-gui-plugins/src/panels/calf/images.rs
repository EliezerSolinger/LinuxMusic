//! The files of Calf's default style (`gui/styles/Calf_Default`) and every unit's GUI description
//! (`gui/gui/<unit>.xml`), embedded: the program does not read `legado/` at run time.
//! (Generated from the folder by listing it; a new file is one more line here.)

use crate::asset;
use crate::assets::Asset;

static BACKGROUND_PLUGIN: Asset = asset!("calf/background_plugin.png");
static COMBO_ARROW: Asset = asset!("calf/combo_arrow.png");
static KNOB_1: Asset = asset!("calf/knob_1.png");
static KNOB_2: Asset = asset!("calf/knob_2.png");
static KNOB_3: Asset = asset!("calf/knob_3.png");
static KNOB_4: Asset = asset!("calf/knob_4.png");
static KNOB_5: Asset = asset!("calf/knob_5.png");
static NOTEBOOK_SCREW: Asset = asset!("calf/notebook_screw.png");
static SIDE_E: Asset = asset!("calf/side_e.png");
static SIDE_NE: Asset = asset!("calf/side_ne.png");
static SIDE_NW: Asset = asset!("calf/side_nw.png");
static SIDE_SE: Asset = asset!("calf/side_se.png");
static SIDE_SW: Asset = asset!("calf/side_sw.png");
static SIDE_W: Asset = asset!("calf/side_w.png");
static SLIDER_1_HORIZ: Asset = asset!("calf/slider_1_horiz.png");
static SLIDER_1_VERT: Asset = asset!("calf/slider_1_vert.png");
static SLIDER_2_HORIZ: Asset = asset!("calf/slider_2_horiz.png");
static SLIDER_2_VERT: Asset = asset!("calf/slider_2_vert.png");
static TAP_ACTIVE: Asset = asset!("calf/tap_active.png");
static TAP_INACTIVE: Asset = asset!("calf/tap_inactive.png");
static TAP_PRELIGHT: Asset = asset!("calf/tap_prelight.png");
static TOGGLE_0: Asset = asset!("calf/toggle_0.png");
static TOGGLE_1: Asset = asset!("calf/toggle_1.png");
static TOGGLE_2: Asset = asset!("calf/toggle_2.png");
static TOGGLE_2_BLOCK: Asset = asset!("calf/toggle_2_block.png");
static TOGGLE_2_BYPASS: Asset = asset!("calf/toggle_2_bypass.png");
static TOGGLE_2_BYPASS2: Asset = asset!("calf/toggle_2_bypass2.png");
static TOGGLE_2_CONNECT: Asset = asset!("calf/toggle_2_connect.png");
static TOGGLE_2_FAST: Asset = asset!("calf/toggle_2_fast.png");
static TOGGLE_2_GUI: Asset = asset!("calf/toggle_2_gui.png");
static TOGGLE_2_LISTEN: Asset = asset!("calf/toggle_2_listen.png");
static TOGGLE_2_LOGARITHMIC: Asset = asset!("calf/toggle_2_logarithmic.png");
static TOGGLE_2_MAGNETICAL: Asset = asset!("calf/toggle_2_magnetical.png");
static TOGGLE_2_MONO: Asset = asset!("calf/toggle_2_mono.png");
static TOGGLE_2_MUFFLE: Asset = asset!("calf/toggle_2_muffle.png");
static TOGGLE_2_MUTE: Asset = asset!("calf/toggle_2_mute.png");
static TOGGLE_2_PAUSEPLAY: Asset = asset!("calf/toggle_2_pauseplay.png");
static TOGGLE_2_PHASE: Asset = asset!("calf/toggle_2_phase.png");
static TOGGLE_2_SC_COMP: Asset = asset!("calf/toggle_2_sc_comp.png");
static TOGGLE_2_SC_FILTER: Asset = asset!("calf/toggle_2_sc_filter.png");
static TOGGLE_2_SOFTCLIP: Asset = asset!("calf/toggle_2_softclip.png");
static TOGGLE_2_SOLO: Asset = asset!("calf/toggle_2_solo.png");
static TOGGLE_2_SYNC: Asset = asset!("calf/toggle_2_sync.png");
static TOGGLE_2_VOID: Asset = asset!("calf/toggle_2_void.png");
static TUBEH1: Asset = asset!("calf/tubeH1.png");
static TUBEH2: Asset = asset!("calf/tubeH2.png");
static TUBEV1: Asset = asset!("calf/tubeV1.png");
static TUBEV2: Asset = asset!("calf/tubeV2.png");

/// A picture of the style by its file name without `.png` (`knob_5`, `toggle_2_bypass`)
pub fn image(name: &str) -> Option<&'static Asset> {
    Some(match name {
        "background_plugin" => &BACKGROUND_PLUGIN,
        "combo_arrow" => &COMBO_ARROW,
        "knob_1" => &KNOB_1,
        "knob_2" => &KNOB_2,
        "knob_3" => &KNOB_3,
        "knob_4" => &KNOB_4,
        "knob_5" => &KNOB_5,
        "notebook_screw" => &NOTEBOOK_SCREW,
        "side_e" => &SIDE_E,
        "side_ne" => &SIDE_NE,
        "side_nw" => &SIDE_NW,
        "side_se" => &SIDE_SE,
        "side_sw" => &SIDE_SW,
        "side_w" => &SIDE_W,
        "slider_1_horiz" => &SLIDER_1_HORIZ,
        "slider_1_vert" => &SLIDER_1_VERT,
        "slider_2_horiz" => &SLIDER_2_HORIZ,
        "slider_2_vert" => &SLIDER_2_VERT,
        "tap_active" => &TAP_ACTIVE,
        "tap_inactive" => &TAP_INACTIVE,
        "tap_prelight" => &TAP_PRELIGHT,
        "toggle_0" => &TOGGLE_0,
        "toggle_1" => &TOGGLE_1,
        "toggle_2" => &TOGGLE_2,
        "toggle_2_block" => &TOGGLE_2_BLOCK,
        "toggle_2_bypass" => &TOGGLE_2_BYPASS,
        "toggle_2_bypass2" => &TOGGLE_2_BYPASS2,
        "toggle_2_connect" => &TOGGLE_2_CONNECT,
        "toggle_2_fast" => &TOGGLE_2_FAST,
        "toggle_2_gui" => &TOGGLE_2_GUI,
        "toggle_2_listen" => &TOGGLE_2_LISTEN,
        "toggle_2_logarithmic" => &TOGGLE_2_LOGARITHMIC,
        "toggle_2_magnetical" => &TOGGLE_2_MAGNETICAL,
        "toggle_2_mono" => &TOGGLE_2_MONO,
        "toggle_2_muffle" => &TOGGLE_2_MUFFLE,
        "toggle_2_mute" => &TOGGLE_2_MUTE,
        "toggle_2_pauseplay" => &TOGGLE_2_PAUSEPLAY,
        "toggle_2_phase" => &TOGGLE_2_PHASE,
        "toggle_2_sc_comp" => &TOGGLE_2_SC_COMP,
        "toggle_2_sc_filter" => &TOGGLE_2_SC_FILTER,
        "toggle_2_softclip" => &TOGGLE_2_SOFTCLIP,
        "toggle_2_solo" => &TOGGLE_2_SOLO,
        "toggle_2_sync" => &TOGGLE_2_SYNC,
        "toggle_2_void" => &TOGGLE_2_VOID,
        "tubeH1" => &TUBEH1,
        "tubeH2" => &TUBEH2,
        "tubeV1" => &TUBEV1,
        "tubeV2" => &TUBEV2,
        _ => return None,
    })
}

/// The GUI descriptions: (the unit's Calf id, its XML)
pub static XMLS: &[(&str, &str)] = &[
    ("analyzer", include_str!("../../../assets/calf/gui/analyzer.xml")),
    ("bassenhancer", include_str!("../../../assets/calf/gui/bassenhancer.xml")),
    ("compdelay", include_str!("../../../assets/calf/gui/compdelay.xml")),
    ("compressor", include_str!("../../../assets/calf/gui/compressor.xml")),
    ("crusher", include_str!("../../../assets/calf/gui/crusher.xml")),
    ("deesser", include_str!("../../../assets/calf/gui/deesser.xml")),
    ("emphasis", include_str!("../../../assets/calf/gui/emphasis.xml")),
    ("envelopefilter", include_str!("../../../assets/calf/gui/envelopefilter.xml")),
    ("eq12", include_str!("../../../assets/calf/gui/eq12.xml")),
    ("eq30", include_str!("../../../assets/calf/gui/eq30.xml")),
    ("eq5", include_str!("../../../assets/calf/gui/eq5.xml")),
    ("eq8", include_str!("../../../assets/calf/gui/eq8.xml")),
    ("exciter", include_str!("../../../assets/calf/gui/exciter.xml")),
    ("filter", include_str!("../../../assets/calf/gui/filter.xml")),
    ("filterclavier", include_str!("../../../assets/calf/gui/filterclavier.xml")),
    ("flanger", include_str!("../../../assets/calf/gui/flanger.xml")),
    ("fluidsynth", include_str!("../../../assets/calf/gui/fluidsynth.xml")),
    ("gate", include_str!("../../../assets/calf/gui/gate.xml")),
    ("haasenhancer", include_str!("../../../assets/calf/gui/haasenhancer.xml")),
    ("limiter", include_str!("../../../assets/calf/gui/limiter.xml")),
    ("mono", include_str!("../../../assets/calf/gui/mono.xml")),
    ("monocompressor", include_str!("../../../assets/calf/gui/monocompressor.xml")),
    ("monosynth", include_str!("../../../assets/calf/gui/monosynth.xml")),
    ("multibandcompressor", include_str!("../../../assets/calf/gui/multibandcompressor.xml")),
    ("multibandenhancer", include_str!("../../../assets/calf/gui/multibandenhancer.xml")),
    ("multibandgate", include_str!("../../../assets/calf/gui/multibandgate.xml")),
    ("multibandlimiter", include_str!("../../../assets/calf/gui/multibandlimiter.xml")),
    ("multichorus", include_str!("../../../assets/calf/gui/multichorus.xml")),
    ("multispread", include_str!("../../../assets/calf/gui/multispread.xml")),
    ("organ", include_str!("../../../assets/calf/gui/organ.xml")),
    ("phaser", include_str!("../../../assets/calf/gui/phaser.xml")),
    ("pitch", include_str!("../../../assets/calf/gui/pitch.xml")),
    ("psyclipper", include_str!("../../../assets/calf/gui/psyclipper.xml")),
    ("pulsator", include_str!("../../../assets/calf/gui/pulsator.xml")),
    ("reverb", include_str!("../../../assets/calf/gui/reverb.xml")),
    ("reversedelay", include_str!("../../../assets/calf/gui/reversedelay.xml")),
    ("ringmodulator", include_str!("../../../assets/calf/gui/ringmodulator.xml")),
    ("rotaryspeaker", include_str!("../../../assets/calf/gui/rotaryspeaker.xml")),
    ("saturator", include_str!("../../../assets/calf/gui/saturator.xml")),
    ("sidechaincompressor", include_str!("../../../assets/calf/gui/sidechaincompressor.xml")),
    ("sidechaingate", include_str!("../../../assets/calf/gui/sidechaingate.xml")),
    ("sidechainlimiter", include_str!("../../../assets/calf/gui/sidechainlimiter.xml")),
    ("stereo", include_str!("../../../assets/calf/gui/stereo.xml")),
    ("tapesimulator", include_str!("../../../assets/calf/gui/tapesimulator.xml")),
    ("transientdesigner", include_str!("../../../assets/calf/gui/transientdesigner.xml")),
    ("vintagedelay", include_str!("../../../assets/calf/gui/vintagedelay.xml")),
    ("vinyl", include_str!("../../../assets/calf/gui/vinyl.xml")),
    ("vocoder", include_str!("../../../assets/calf/gui/vocoder.xml")),
    ("wavetable", include_str!("../../../assets/calf/gui/wavetable.xml")),
    ("xover2", include_str!("../../../assets/calf/gui/xover2.xml")),
    ("xover3", include_str!("../../../assets/calf/gui/xover3.xml")),
    ("xover4", include_str!("../../../assets/calf/gui/xover4.xml")),
];

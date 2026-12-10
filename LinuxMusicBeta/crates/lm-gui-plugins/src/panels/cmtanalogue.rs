//! Analogue Voice (`cmtanalogue`, the mono analogue voice of the Computer Music Toolkit): a late-70s mono synth face of an
//! invented maker, Vantera Audio Works, model VA-77 "Monovox". No artwork: a dark walnut-brown panel, cream silk-screen
//! legends, black skirted knobs with cream rings, the two oscillators' wave selectors, the LFO, the filter and the voice
//! mode of the instrument functions (poly, mono, legato) as three lamps in the top strip. Every parameter and field of
//! the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{KnobKind, RackKnob};
use crate::spec::{Bind, ComboItem, Control, PanelSpec, StaticText, Text, combo, knob, led};
use crate::widgets::{KnobStyle, LedColor};

pub const ID: &str = "cmtanalogue";

/// The walnut panel, its cream legends and the silk-screened headings
const FILL: u32 = 0x2b211b;
const CREAM: u32 = 0xe8dcc0;
const SILK: u32 = 0xc9b98f;

/// A black skirted knob with an indicator line (the kit's `Skirted`), of diameter `d`
fn skirt(d: u8) -> KnobStyle {
    KnobStyle::Rack(RackKnob::new(KnobKind::Skirted, d, 0x1a1a1a, 0xf1e8cf))
}

/// The room a knob of diameter `d` takes (its box, the kit's `RackKnob::size`)
fn box_of(d: u8) -> f32 {
    f32::from(d) + 10.0
}

fn legend(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 10.0, text: Text::new(text), color: CREAM, view: None }
}

fn heading(x: f32, text: &'static str) -> StaticText {
    StaticText { x, y: 44.0, px: 11.0, text: Text::new(text), color: SILK, view: None }
}

const WAVES: [(&str, &str); 6] = [
    ("sine", "Sine"),
    ("triangle", "Triangle"),
    ("square", "Square"),
    ("sawtooth", "Sawtooth"),
    ("rectified", "Rectified"),
    ("random", "Random"),
];

fn wave_items() -> Vec<ComboItem> {
    WAVES.iter().map(|(key, text)| ComboItem { key, text: Text::new(text), icon: None }).collect()
}

/// A knob at `x`, `y` with its legend under it
struct Knob {
    param: &'static str,
    step: f64,
    name: &'static str,
    unit: &'static str,
    legend: &'static str,
}

fn place(controls: &mut Vec<Control>, labels: &mut Vec<StaticText>, x: f32, y: f32, d: u8, k: Knob) {
    controls.push(knob(k.param, x, y, skirt(d), k.step, k.name, k.name, k.unit));
    labels.push(legend(x + 2.0, y + box_of(d) + 2.0, k.legend));
}

/// One oscillator's section at `x`: its wave, its octave, FM and PWM, and its envelope
fn oscillator(controls: &mut Vec<Control>, labels: &mut Vec<StaticText>, x: f32, dco: u8, keys: [&'static str; 7]) {
    let [oct, fm, pwm, att, dec, sus, rel] = keys;
    let wave = if dco == 1 { "dco1Wave" } else { "dco2Wave" };
    let name = if dco == 1 { "DCO 1 waveform" } else { "DCO 2 waveform" };
    controls.push(combo(wave, x, 64.0, 96.0, name, wave_items()));
    labels.push(heading(x, if dco == 1 { "DCO 1" } else { "DCO 2" }));
    let d = 28;
    let (row1, row2) = (104.0, 168.0);
    place(controls, labels, x, row1, d, Knob { param: oct, step: 0.1, name: "Octave", unit: "st", legend: "OCT" });
    place(
        controls,
        labels,
        x + 52.0,
        row1,
        d,
        Knob { param: fm, step: 0.05, name: "LFO frequency modulation", unit: "", legend: "FM" },
    );
    place(
        controls,
        labels,
        x + 104.0,
        row1,
        d,
        Knob { param: pwm, step: 0.05, name: "LFO pulse width modulation", unit: "", legend: "PWM" },
    );
    place(controls, labels, x, row2, d, Knob { param: att, step: 0.01, name: "Attack", unit: "s", legend: "A" });
    place(controls, labels, x + 52.0, row2, d, Knob { param: dec, step: 0.01, name: "Decay", unit: "s", legend: "D" });
    place(
        controls,
        labels,
        x + 104.0,
        row2,
        d,
        Knob { param: sus, step: 0.05, name: "Sustain", unit: "", legend: "S" },
    );
    place(
        controls,
        labels,
        x + 156.0,
        row2,
        d,
        Knob { param: rel, step: 0.05, name: "Release", unit: "s", legend: "R" },
    );
}

/// The diameter of the LFO's and the filter's knobs (the smaller ones)
const DS: u8 = 24;

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let mut labels = vec![
        StaticText { x: 16.0, y: 12.0, px: 16.0, text: Text::new("VANTERA  VA-77"), color: CREAM, view: None },
        StaticText { x: 540.0, y: 14.0, px: 11.0, text: Text::new("MONOVOX  ANALOGUE VOICE"), color: SILK, view: None },
        StaticText { x: 282.0, y: 15.0, px: 10.0, text: Text::new("VOICE"), color: SILK, view: None },
    ];

    oscillator(
        &mut controls,
        &mut labels,
        20.0,
        1,
        ["dco1Octave", "dco1Fm", "dco1Pwm", "dco1Attack", "dco1Decay", "dco1Sustain", "dco1Release"],
    );
    oscillator(
        &mut controls,
        &mut labels,
        240.0,
        2,
        ["dco2Octave", "dco2Fm", "dco2Pwm", "dco2Attack", "dco2Decay", "dco2Sustain", "dco2Release"],
    );

    // The LFO: its rate and its fade-in
    labels.push(heading(470.0, "LFO"));
    place(
        &mut controls,
        &mut labels,
        470.0,
        104.0,
        DS,
        Knob { param: "lfoFreq", step: 0.01, name: "LFO frequency", unit: "Hz", legend: "RATE" },
    );
    place(
        &mut controls,
        &mut labels,
        518.0,
        104.0,
        DS,
        Knob { param: "lfoFadeIn", step: 0.05, name: "LFO fade-in", unit: "s", legend: "FADE" },
    );

    // The filter: its envelope's modulation, the LFO's, the resonance, and its envelope
    labels.push(heading(580.0, "FILTER"));
    let (row1, row2) = (104.0, 168.0);
    place(
        &mut controls,
        &mut labels,
        580.0,
        row1,
        DS,
        Knob { param: "filtEnvMod", step: 0.1, name: "Filter envelope modulation", unit: "", legend: "ENV" },
    );
    place(
        &mut controls,
        &mut labels,
        626.0,
        row1,
        DS,
        Knob { param: "filtLfoMod", step: 0.05, name: "Filter LFO modulation", unit: "", legend: "LFO" },
    );
    place(
        &mut controls,
        &mut labels,
        672.0,
        row1,
        DS,
        Knob { param: "filtRes", step: 0.01, name: "Filter resonance", unit: "", legend: "RES" },
    );
    place(
        &mut controls,
        &mut labels,
        580.0,
        row2,
        DS,
        Knob { param: "filtAttack", step: 0.01, name: "Filter attack", unit: "s", legend: "A" },
    );
    place(
        &mut controls,
        &mut labels,
        626.0,
        row2,
        DS,
        Knob { param: "filtDecay", step: 0.01, name: "Filter decay", unit: "s", legend: "D" },
    );
    place(
        &mut controls,
        &mut labels,
        672.0,
        row2,
        DS,
        Knob { param: "filtSustain", step: 0.05, name: "Filter sustain", unit: "", legend: "S" },
    );
    place(
        &mut controls,
        &mut labels,
        718.0,
        row2,
        DS,
        Knob { param: "filtRelease", step: 0.05, name: "Filter release", unit: "s", legend: "R" },
    );

    // The voice mode of the instrument functions: three lamps in the top strip
    for (i, (key, text)) in [("poly", "Poly"), ("mono", "Mono"), ("legato", "Legato")].into_iter().enumerate() {
        controls.push(led(
            Bind::Choice { field: "voiceMode", key },
            ["modePoly", "modeMono", "modeLegato"][i],
            330.0 + 62.0 * i as f32,
            12.0,
            LedColor::Green,
            text,
            "Voice mode",
        ));
    }

    PanelSpec {
        plugin: ID,
        size: (760.0, 250.0),
        background: None,
        view_backgrounds: &[],
        fill: FILL,
        controls,
        labels,
        file_drop: None,
    }
});

//! The knob contract of every effect: a turned continuous knob reaches its value (the sound after the glide is
//! the sound of a unit built with that value) and does not click on the way (no step in the output larger than twice
//! the signal's own: the Calf ports schedule their knobs every 8 frames). The glide is 20 ms (`Knobs`); a unit whose own physical glide is longer (a
//! delay's pitch slide, a crossfade) is in `SLOW` with its documented time, and a knob whose turn changes the tone
//! itself in a way the unit's own tests measure is in `EXEMPT`.

mod measure;

use lm_plugin::{Descriptor, PluginKind};
use lm_state::{Scale, Value};
use measure::{Signal, change, render_with, rms};

const DESCRIPTORS: &[&Descriptor] = &[
    &lm_plugins_effects::amplifier::DESCRIPTOR,
    &lm_plugins_effects::bass_booster::DESCRIPTOR,
    &lm_plugins_effects::bass_drive::DESCRIPTOR,
    &lm_plugins_effects::binaural_pan::DESCRIPTOR,
    &lm_plugins_effects::bitcrush::DESCRIPTOR,
    &lm_plugins_effects::bode_shifter::DESCRIPTOR,
    &lm_plugins_effects::calf::analyzer::DESCRIPTOR,
    &lm_plugins_effects::calf::bass_enhancer::DESCRIPTOR,
    &lm_plugins_effects::calf::compensation_delay::DESCRIPTOR,
    &lm_plugins_effects::calf::compressor::DESCRIPTOR,
    &lm_plugins_effects::calf::crusher::DESCRIPTOR,
    &lm_plugins_effects::calf::deesser::DESCRIPTOR,
    &lm_plugins_effects::calf::emphasis::DESCRIPTOR,
    &lm_plugins_effects::calf::envelope_filter::DESCRIPTOR,
    &lm_plugins_effects::calf::equalizer12::DESCRIPTOR,
    &lm_plugins_effects::calf::equalizer30::DESCRIPTOR,
    &lm_plugins_effects::calf::equalizer5::DESCRIPTOR,
    &lm_plugins_effects::calf::equalizer8::DESCRIPTOR,
    &lm_plugins_effects::calf::exciter::DESCRIPTOR,
    &lm_plugins_effects::calf::filter::DESCRIPTOR,
    &lm_plugins_effects::calf::filterclavier::DESCRIPTOR,
    &lm_plugins_effects::calf::flanger::DESCRIPTOR,
    &lm_plugins_effects::calf::gate::DESCRIPTOR,
    &lm_plugins_effects::calf::haas_enhancer::DESCRIPTOR,
    &lm_plugins_effects::calf::limiter::DESCRIPTOR,
    &lm_plugins_effects::calf::mono_compressor::DESCRIPTOR,
    &lm_plugins_effects::calf::mono_input::DESCRIPTOR,
    &lm_plugins_effects::calf::multi_chorus::DESCRIPTOR,
    &lm_plugins_effects::calf::multi_spread::DESCRIPTOR,
    &lm_plugins_effects::calf::multiband_compressor::DESCRIPTOR,
    &lm_plugins_effects::calf::multiband_enhancer::DESCRIPTOR,
    &lm_plugins_effects::calf::multiband_gate::DESCRIPTOR,
    &lm_plugins_effects::calf::multiband_limiter::DESCRIPTOR,
    &lm_plugins_effects::calf::phaser::DESCRIPTOR,
    &lm_plugins_effects::calf::psy_clipper::DESCRIPTOR,
    &lm_plugins_effects::calf::pulsator::DESCRIPTOR,
    &lm_plugins_effects::calf::reverb::DESCRIPTOR,
    &lm_plugins_effects::calf::reverse_delay::DESCRIPTOR,
    &lm_plugins_effects::calf::ring_modulator::DESCRIPTOR,
    &lm_plugins_effects::calf::rotary_speaker::DESCRIPTOR,
    &lm_plugins_effects::calf::saturator::DESCRIPTOR,
    &lm_plugins_effects::calf::sidechain_compressor::DESCRIPTOR,
    &lm_plugins_effects::calf::sidechain_gate::DESCRIPTOR,
    &lm_plugins_effects::calf::sidechain_limiter::DESCRIPTOR,
    &lm_plugins_effects::calf::stereo_tools::DESCRIPTOR,
    &lm_plugins_effects::calf::tape_simulator::DESCRIPTOR,
    &lm_plugins_effects::calf::transient_designer::DESCRIPTOR,
    &lm_plugins_effects::calf::vintage_delay::DESCRIPTOR,
    &lm_plugins_effects::calf::vocoder::DESCRIPTOR,
    &lm_plugins_effects::calf::xover2band::DESCRIPTOR,
    &lm_plugins_effects::calf::xover3band::DESCRIPTOR,
    &lm_plugins_effects::calf::xover4band::DESCRIPTOR,
    &lm_plugins_effects::caps_amp::DESCRIPTOR,
    &lm_plugins_effects::caps_cab::DESCRIPTOR,
    &lm_plugins_effects::chorus::DESCRIPTOR,
    &lm_plugins_effects::chorus_family::DESCRIPTOR,
    &lm_plugins_effects::compressor::DESCRIPTOR,
    &lm_plugins_effects::crossover_eq::DESCRIPTOR,
    &lm_plugins_effects::curve_dynamics::DESCRIPTOR,
    &lm_plugins_effects::deesser::DESCRIPTOR,
    &lm_plugins_effects::delay::DESCRIPTOR,
    &lm_plugins_effects::delay_lab::DESCRIPTOR,
    &lm_plugins_effects::detail_dyn::DESCRIPTOR,
    &lm_plugins_effects::dispersion::DESCRIPTOR,
    &lm_plugins_effects::doubler::DESCRIPTOR,
    &lm_plugins_effects::dual_filter::DESCRIPTOR,
    &lm_plugins_effects::dyn_strip::DESCRIPTOR,
    &lm_plugins_effects::dynamics_processor::DESCRIPTOR,
    &lm_plugins_effects::echo_family::DESCRIPTOR,
    &lm_plugins_effects::eq::DESCRIPTOR,
    &lm_plugins_effects::exciter::DESCRIPTOR,
    &lm_plugins_effects::filter_bank::DESCRIPTOR,
    &lm_plugins_effects::filter_lab::DESCRIPTOR,
    &lm_plugins_effects::flanger::DESCRIPTOR,
    &lm_plugins_effects::flanger_family::DESCRIPTOR,
    &lm_plugins_effects::frequency_shifter::DESCRIPTOR,
    &lm_plugins_effects::gong::DESCRIPTOR,
    &lm_plugins_effects::granular_pitch_shifter::DESCRIPTOR,
    &lm_plugins_effects::graphic_eq::DESCRIPTOR,
    &lm_plugins_effects::graphic_eq_family::DESCRIPTOR,
    &lm_plugins_effects::harmonic_gen::DESCRIPTOR,
    &lm_plugins_effects::hermes_filter::DESCRIPTOR,
    &lm_plugins_effects::isolator::DESCRIPTOR,
    &lm_plugins_effects::juicy_compressor::DESCRIPTOR,
    &lm_plugins_effects::juicy_limiter::DESCRIPTOR,
    &lm_plugins_effects::lomm::DESCRIPTOR,
    &lm_plugins_effects::maletomp::DESCRIPTOR,
    &lm_plugins_effects::maximizer::DESCRIPTOR,
    &lm_plugins_effects::modulator_family::DESCRIPTOR,
    &lm_plugins_effects::multitap_echo::DESCRIPTOR,
    &lm_plugins_effects::noise_gate::DESCRIPTOR,
    &lm_plugins_effects::oscilloscope::DESCRIPTOR,
    &lm_plugins_effects::param_eq_family::DESCRIPTOR,
    &lm_plugins_effects::peak_limiter::DESCRIPTOR,
    &lm_plugins_effects::phase_lab::DESCRIPTOR,
    &lm_plugins_effects::phaser::DESCRIPTOR,
    &lm_plugins_effects::pitch_family::DESCRIPTOR,
    &lm_plugins_effects::plate_family::DESCRIPTOR,
    &lm_plugins_effects::plate_reverb::DESCRIPTOR,
    &lm_plugins_effects::polish::DESCRIPTOR,
    &lm_plugins_effects::resonator::DESCRIPTOR,
    &lm_plugins_effects::restoration::DESCRIPTOR,
    &lm_plugins_effects::reverb_sc::DESCRIPTOR,
    &lm_plugins_effects::room_reverbs::DESCRIPTOR,
    &lm_plugins_effects::rotary_cab::DESCRIPTOR,
    &lm_plugins_effects::sc_dynamics::DESCRIPTOR,
    &lm_plugins_effects::scatter_delay::DESCRIPTOR,
    &lm_plugins_effects::slew_distortion::DESCRIPTOR,
    &lm_plugins_effects::spectrum_analyzer::DESCRIPTOR,
    &lm_plugins_effects::spring_reverb::DESCRIPTOR,
    &lm_plugins_effects::stereo_enhancer::DESCRIPTOR,
    &lm_plugins_effects::stereo_image::DESCRIPTOR,
    &lm_plugins_effects::stereo_matrix::DESCRIPTOR,
    &lm_plugins_effects::sub_octave::DESCRIPTOR,
    &lm_plugins_effects::tape_echo::DESCRIPTOR,
    &lm_plugins_effects::tremolo::DESCRIPTOR,
    &lm_plugins_effects::tremolo_pan::DESCRIPTOR,
    &lm_plugins_effects::valve_warmth::DESCRIPTOR,
    &lm_plugins_effects::vectorscope::DESCRIPTOR,
    &lm_plugins_effects::vibrato_doppler::DESCRIPTOR,
    &lm_plugins_effects::vinyl_lofi::DESCRIPTOR,
    &lm_plugins_effects::vocoder16::DESCRIPTOR,
    &lm_plugins_effects::wave_folder::DESCRIPTOR,
    &lm_plugins_effects::wave_shaper::DESCRIPTOR,
];

/// (unit, parameter or `*`, the seconds the unit takes, why)
const SLOW: &[(&str, &str, f64, &str)] = &[
    ("calf-reversedelay", "window", -1.0, "the reversed window is a physical length that never settles to a steady level"),
    ("chorusfamily", "stereoFeedback", -1.0, "a loop gain of 1: the level has no steady value"),
    ("doubler", "time", -1.0, "the delay wanders (a random walk), so no steady value"),
    ("filterlab", "wahQ", -1.0, "a resonance at the edge of self-oscillation: no steady value"),
    ("granularpitchshifter", "density", -1.0, "grains are drawn at random: no steady value"),
    ("reverbsc", "inputGain", 8.0, "the tail of the 3 s of loud tone before the turn takes seconds to die"),
    ("flanger", "feedback", -1.0, "a loop gain of 1: the level has no steady value"),
    ("tapeecho", "repeat", -1.0, "a feedback of 600 %: the level has no steady value"),
];
/// (unit, parameter or `*`, why): not held to the click bound
const EXEMPT: &[(&str, &str, &str)] = &[
    ("calf-haasenhancer", "s_delay2", "a delay's change is a pitch slide"),
    ("echofamily", "tapLeftTime", "a delay's change is a pitch slide"),
    ("delaylab", "leftDelay", "a delay's change is a pitch slide"),
    ("calf-reversedelay", "window", "the reversed window's length is a physical slide"),
    ("calf-vintagedelay", "bpm", "the delay's time follows the tempo: a pitch slide"),
    ("calf-flanger", "min_delay", "a delay's change is a pitch slide"),
    ("calf-limiter", "attack", "the look-ahead's length is the delay of the signal: a slide"),
    ("juicy-limiter", "limitAttack", "the look-ahead's length is the delay of the signal: a slide (its taps move with it)"),
    ("calf-multibandlimiter", "attack", "the look-ahead's length is the delay of the signal: a slide"),
    ("calf-multibandgate", "freq1", "a crossover moving carries a band's energy into the next band's detector"),
    ("calf-multibandcompressor", "freq1", "a crossover moving carries a band's energy into the next band's detector"),
    ("calf-multibandenhancer", "freq1", "a crossover moving carries a band's energy into the next band's exciter"),
    ("calf-multibandlimiter", "freq1", "a crossover moving carries a band's energy into the next band's limiter"),
    ("calf-phaser", "base_freq", "the notches sweep through the tone's own frequency: its phase turns by the sweep"),
    ("calf-multibandenhancer", "drive2", "the harmonics' amount is the tone's own change"),
    ("multitapecho", "stepLength", "a delay's change is a pitch slide, its own physical glide"),
    ("delaylab", "centreDelay", "a delay's change is a pitch slide"),
    ("delaylab", "rightDelay", "a delay's change is a pitch slide"),
    ("chorusfamily", "stereoDelay", "a delay's change is a pitch slide"),
    ("stereoimage", "panTime", "a delay's change is a pitch slide"),
    ("flanger", "feedback", "a loop gain: the recirculating tone itself changes"),
    ("bitcrush", "levels", "the quantiser's steps are the signal's own change"),
    ("granularpitchshifter", "density", "grains are drawn at random"),
    ("compressor", "threshold", "the detector reacts to the tone: its gain change is the effect"),
];

fn is(entry: &str, id: &str) -> bool {
    entry == id || entry.strip_suffix('*').is_some_and(|prefix| id.starts_with(prefix))
}

/// The extra seconds a knob takes (negative: it has no steady value to reach)
fn slow(id: &str, key: &str) -> f64 {
    SLOW.iter().find(|(i, k, _, _)| is(i, id) && (*k == key || *k == "*")).map_or(0.0, |s| s.2)
}

fn exempt(id: &str, key: &str) -> bool {
    EXEMPT.iter().any(|(i, k, _)| is(i, id) && (*k == key || *k == "*"))
}

fn plain(d: &'static Descriptor) -> bool {
    if d.kind != PluginKind::Effect {
        return false;
    }
    let ports = (d.ports)(&Value::empty_object());
    ports.outputs.is_empty() && ports.sidechains.is_empty()
}

fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// The continuous parameters (key, from the default to the far end)
fn knobs(d: &'static Descriptor) -> Vec<(String, f64, f64)> {
    d.schema()
        .params
        .iter()
        .filter(|p| p.automatable && p.scale != Scale::Stepped)
        .map(|p| {
            let to = if (p.max - p.def).abs() >= (p.def - p.min).abs() { p.max } else { p.min };
            (p.key.to_string(), p.def, to)
        })
        .filter(|(_, from, to)| (to - from).abs() > f64::EPSILON)
        .collect()
}

const FRAMES: usize = 96_000;
const AT: u64 = 24_000;

fn tone() -> Signal {
    Signal::at(1000.0, -26.0)
}

#[test]
fn a_turned_knob_reaches_its_value() {
    let mut failures = Vec::new();
    for d in DESCRIPTORS.iter().copied().filter(|d| plain(d)) {
        for (key, _from, to) in knobs(d) {
            let secs = slow(d.id, &key);
            if secs < 0.0 {
                continue;
            }
            // (the last 200 ms: the glide is long over, a physical glide of `secs` more)
            let frames = FRAMES + (secs * 48_000.0) as usize;
            let moved = render_with(d, 2, &[], tone(), frames, &[change(d, &key, to as f32, AT)]);
            let built = render_with(d, 2, &[(&key, to)], tone(), frames, &[]);
            let from = frames - 9_600;
            let (a, b) = (rms(&moved[0], from), rms(&built[0], from));
            let ratio = if a.max(b) < 1.0e-4 { 1.0 } else { (a / b.max(1.0e-9)).max(b / a.max(1.0e-9)) };
            if ratio > 1.26 {
                failures.push(format!("{} {key} -> {to}: {a:e} against a unit built with it {b:e}", d.id));
            }
        }
    }
    assert!(failures.is_empty(), "{} knobs do not reach their value:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn a_turned_knob_does_not_click() {
    let mut failures = Vec::new();
    for d in DESCRIPTORS.iter().copied().filter(|d| plain(d)) {
        for (key, from, far) in knobs(d) {
            if exempt(d.id, &key) {
                continue;
            }
            // (a turn of an eighth of the range, as far as a hand turns a knob at once without driving a gain
            // stage into its clip: the clip's own edges are not the glide's)
            let to = from + (far - from) * 0.125;
            let steady_a = render_with(d, 2, &[], tone(), FRAMES / 2, &[]);
            let steady_b = render_with(d, 2, &[(&key, to)], tone(), FRAMES, &[]);
            // (the same stretch of both steady renders: what comes into it, an echo's first arrival, is theirs too)
            let w = AT as usize - 8..AT as usize + 4_800;
            let own = max_step(&steady_a[0][w.clone()]).max(max_step(&steady_b[0][w]));
            let moved = render_with(d, 2, &[], tone(), FRAMES, &[change(d, &key, to as f32, AT)]);
            let turn = max_step(&moved[0][AT as usize - 8..AT as usize + 4_800]);
            if turn > 2.0 * own + 1.0e-4 {
                failures.push(format!("{} {key} {from} -> {to}: a step of {turn:e} against the signal's own {own:e}", d.id));
            }
        }
    }
    assert!(failures.is_empty(), "{} knobs click:\n{}", failures.len(), failures.join("\n"));
}

//! A project saved before the 4000 G desk opens with the old settings kept where they have a place (I-23.11)

use lm_doc::schemas::project_registry;
use lm_state::Value;

fn r(v: f64) -> Value {
    Value::real(v).unwrap()
}

fn old_rack() -> Value {
    Value::object([
        ("tube", Value::object([("on", Value::bool(true)), ("lowCut", Value::bool(true))])),
        (
            "eq",
            Value::object([
                ("on", Value::bool(true)),
                ("highPass", r(60.0)),
                ("lowPass", r(15000.0)),
                ("monoBass", r(50.0)),
                ("monoBassFrequency", r(100.0)),
                ("low", r(6.0)),
                ("lowMid", r(-3.0)),
                ("highMid", r(4.0)),
                ("high", r(9.0)),
            ]),
        ),
    ])
}

#[test]
fn the_rack_loses_lcut_for_a_hpf_and_keeps_the_old_order() {
    let reg = project_registry().unwrap();
    let rack = reg.upgrade("rack", 1, old_rack()).unwrap();
    let f = rack.get("filters").expect("filters");
    // LCUT (100 Hz) is higher than the old HPF (60 Hz): the HPF takes its frequency
    assert_eq!(f.get("highPassIn").and_then(Value::as_bool), Some(true));
    assert_eq!(f.get("highPass").and_then(Value::as_real), Some(100.0));
    assert_eq!(f.get("lowPassIn").and_then(Value::as_bool), Some(true));
    assert_eq!(f.get("lowPass").and_then(Value::as_real), Some(15000.0));
    assert_eq!(f.get("monoBass").and_then(Value::as_real), Some(50.0));
    // filters before the dynamics, as the old order had them (and PRE EQ is set by the dynamics' upgrade)
    assert_eq!(f.get("split").and_then(Value::as_bool), Some(true));
}

#[test]
fn the_eq_is_zeroed_and_the_dynamics_go_before_it() {
    let reg = project_registry().unwrap();
    let eq = reg.upgrade("rack.eq", 1, old_rack().get("eq").unwrap().clone()).unwrap();
    for k in ["hfGain", "hmfGain", "lmfGain", "lfGain"] {
        assert_eq!(eq.get(k).and_then(Value::as_real), Some(0.0), "{k}");
    }
    assert_eq!(eq.get("series").and_then(Value::as_text), Some("g"));
    assert!(eq.get("low").is_none() && eq.get("highPass").is_none());
    reg.validate("rack.eq", &eq).unwrap();

    let old_dynamics = Value::object([
        ("on", Value::bool(true)),
        ("compModel", Value::text("ssl")),
        ("compAmount", r(0.5)),
        ("compRatio", r(0.5)),
        ("compSpeed", Value::text("norm")),
        ("compRelease", r(0.5)),
        ("gateThreshold", r(-50.0)),
        ("gateRange", r(60.0)),
        ("gateMode", Value::text("kick")),
    ]);
    let d = reg.upgrade("rack.dynamics", 1, old_dynamics).unwrap();
    assert_eq!(d.get("preEq").and_then(Value::as_bool), Some(true));
    // the SSL threshold keeps its dB: +4 - 15 = -11 dBu was 0.5; now 10 - 30 x 0.7
    assert!((d.get("compAmount").and_then(Value::as_real).unwrap() - 0.7).abs() < 1e-9);
    assert_eq!(d.get("gateThreshold").and_then(Value::as_real), Some(-30.0));
    assert_eq!(d.get("gateRange").and_then(Value::as_real), Some(40.0));
    // the kick mode's fast attack and 0.1 s release become the knobs
    assert_eq!(d.get("gateFast").and_then(Value::as_bool), Some(true));
    assert_eq!(d.get("gateRelease").and_then(Value::as_real), Some(0.1));
    assert_eq!(d.get("gateExpander").and_then(Value::as_bool), Some(false));
    reg.validate("rack.dynamics", &d).unwrap();
}

#[test]
fn the_first_four_returns_become_the_fx_slots() {
    let reg = project_registry().unwrap();
    let ch = |ret: bool| Value::object([("return", Value::bool(ret))]);
    let mixer = Value::object([("channels", Value::list([ch(true), ch(false), ch(true)]))]);
    let up = reg.upgrade("mixer", 1, mixer).unwrap();
    let fx: Vec<Option<i64>> =
        up.get("channels").unwrap().items().map(|c| c.get("fx").and_then(Value::as_int)).collect();
    assert_eq!(fx, [Some(1), None, Some(2)]);
}

/// The "5532" gain stage model is gone (it never sounded apart from the "5534"): a project that used it opens on
/// the "5534", and the others keep theirs
#[test]
fn the_5532_gain_stage_becomes_the_5534() {
    let reg = project_registry().unwrap();
    let old = Value::object([
        ("on", Value::bool(true)),
        ("model", Value::text("5532")),
        ("drive", r(0.4)),
        ("realistic", Value::bool(false)),
    ]);
    let tube = reg.upgrade("rack.tube", 2, old).unwrap();
    assert_eq!(tube.get("model").and_then(Value::as_text), Some("5534"));
    assert_eq!(tube.get("drive").and_then(Value::as_real), Some(0.4));
    reg.validate("rack.tube", &tube).unwrap();
    let other = Value::object([("on", Value::bool(true)), ("model", Value::text("tl072"))]);
    let tube = reg.upgrade("rack.tube", 2, other).unwrap();
    assert_eq!(tube.get("model").and_then(Value::as_text), Some("tl072"));
    // and the key is no longer a choice
    let bad = Value::object([
        ("on", Value::bool(true)),
        ("model", Value::text("5532")),
        ("drive", r(0.25)),
        ("realistic", Value::bool(false)),
    ]);
    assert!(reg.validate("rack.tube", &bad).is_err());
}

/// The analog desk's channels are mono unless marked `stereo` (channel v4): the channels of older projects were
/// stereo and open marked so
#[test]
fn the_channels_of_older_projects_stay_stereo() {
    let reg = project_registry().unwrap();
    let old = Value::object([("id", Value::text("c:1")), ("name", Value::text("Bass"))]);
    let ch = reg.upgrade("mixer.channel", 3, old).unwrap();
    assert_eq!(ch.get("stereo").and_then(Value::as_bool), Some(true));
    assert_eq!(ch.get("name").and_then(Value::as_text), Some("Bass"));
}

/// The desk has one mode now: the mixer of an older project loses its `mode`, whatever it was, and stays valid
#[test]
fn the_mixer_loses_its_mode() {
    let reg = project_registry().unwrap();
    for mode in ["analog", "digital"] {
        let old = Value::object([("mode", Value::text(mode)), ("channels", Value::list([]))]);
        let up = reg.upgrade("mixer", 3, old).unwrap();
        assert!(up.get("mode").is_none(), "{mode}");
    }
}

/// `recordWet` became a record mode (track v7): after the inserts is "input-fx", the rest is "input"
#[test]
fn a_track_recorded_after_its_effects_becomes_the_input_fx_mode() {
    let reg = project_registry().unwrap();
    let wet = reg.upgrade("track", 6, Value::object([("recordWet", Value::bool(true))])).unwrap();
    assert_eq!(wet.get("recordMode").and_then(Value::as_text), Some("input-fx"));
    assert!(wet.get("recordWet").is_none());
    let dry = reg.upgrade("track", 6, Value::object([("recordWet", Value::bool(false))])).unwrap();
    assert_eq!(dry.get("recordMode").and_then(Value::as_text), Some("input"));
    let none = reg.upgrade("track", 6, Value::object([("name", Value::text("x"))])).unwrap();
    assert_eq!(none.get("recordMode").and_then(Value::as_text), Some("input"));
}

//! The panel (F9): layout covers the 40 parameters once, no two controls overlap, and mouse input changes the values
//! through `Panel::handle` (the handler the window's X events call) with the texts following.

use lm_clap_strip::panel::{self, Action, Input, Panel, Widget};
use lm_clap_strip::params::{self, id, defaults, value_text, PARAM_COUNT, PARAMS};

fn center(p: &Panel, param: usize) -> (f32, f32) {
    let c = p.layout.controls.iter().find(|c| c.id == param).expect("control in layout");
    (c.rect.x + c.rect.w / 2.0, c.rect.y + c.rect.h / 2.0)
}

/// Applies the actions to a value store, as the window does (Set writes the value)
fn apply(values: &mut [f64; PARAM_COUNT], actions: &[Action]) {
    for a in actions {
        if let Action::Set(i, v) = *a {
            values[i] = params::normalize(i, v);
        }
    }
}

fn check_gestures(actions: &[Action]) {
    // every change is inside a gesture: Begin, then the sets, then End, for the same parameter
    if actions.is_empty() {
        return;
    }
    let Action::Begin(first) = actions[0] else { panic!("no Begin: {actions:?}") };
    let Action::End(last) = *actions.last().unwrap() else { panic!("no End: {actions:?}") };
    assert_eq!(first, last, "gesture ends on another parameter");
    assert!(actions[1..actions.len() - 1].iter().all(|a| matches!(a, Action::Set(i, _) if *i == first)));
}

#[test]
fn layout_has_every_parameter_once_and_no_overlap() {
    let p = Panel::new();
    let mut seen = [0u32; PARAM_COUNT];
    for c in &p.layout.controls {
        seen[c.id] += 1;
    }
    assert!(seen.iter().all(|&n| n == 1), "every parameter once: {seen:?}");
    assert_eq!(p.layout.controls.len(), PARAM_COUNT);
    assert!(panel::any_overlap(&p.layout).is_none(), "overlapping controls");
    for c in &p.layout.controls {
        let r = c.rect;
        assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= p.layout.width && r.y + r.h <= p.layout.height, "control {} outside", c.label);
    }
    // the widget kinds follow the parameter kinds: faders for the EQ gains, knobs for floats, switches for bools
    for c in &p.layout.controls {
        match PARAMS[c.id].kind {
            params::Kind::Float if matches!(c.id, id::HF_GAIN | id::HMF_GAIN | id::LMF_GAIN | id::LF_GAIN) => {
                assert_eq!(c.widget, Widget::Fader)
            }
            params::Kind::Float => assert_eq!(c.widget, Widget::Knob, "{}", c.label),
            params::Kind::Bool => assert_eq!(c.widget, Widget::Switch, "{}", c.label),
            params::Kind::Choice(_) => assert_eq!(c.widget, Widget::Choice, "{}", c.label),
        }
    }
}

#[test]
fn value_and_position_round_trip_on_linear_and_log_scales() {
    for i in 0..PARAM_COUNT {
        let d = &PARAMS[i];
        if matches!(d.kind, params::Kind::Float) {
            for p in [0.0, 0.3, 1.0] {
                let v = panel::pos_to_value(i, p);
                assert!(v >= d.min - 1e-9 && v <= d.max + 1e-9, "{} out of range", d.name);
                assert!((panel::value_to_pos(i, v) - p).abs() < 1e-9, "{} pos {p}", d.name);
            }
        }
    }
}

#[test]
fn drag_on_a_knob_changes_the_value_and_its_text() {
    let mut p = Panel::new();
    let mut values = defaults();
    let (x, y) = center(&p, id::HIGH_PASS);
    let before_text = value_text(id::HIGH_PASS, values[id::HIGH_PASS]);
    assert_eq!(before_text, "16Hz");

    // press, drag 60 px up (towards the top = more), release: the same calls the X events make
    let mut all = Vec::new();
    let a = p.handle(Input::Press { x, y, time_ms: 1000, shift: false }, &values);
    apply(&mut values, &a);
    all.extend(a);
    for step in 1..=12 {
        let a = p.handle(Input::Motion { x, y: y - 5.0 * step as f32, shift: false }, &values);
        apply(&mut values, &a);
        all.extend(a);
    }
    let a = p.handle(Input::Release { x, y: y - 60.0 }, &values);
    apply(&mut values, &a);
    all.extend(a);

    assert!(values[id::HIGH_PASS] > 16.0 + 1.0, "value rose: {}", values[id::HIGH_PASS]);
    let after_text = value_text(id::HIGH_PASS, values[id::HIGH_PASS]);
    assert_ne!(after_text, before_text, "text follows the value");
    assert!(after_text.ends_with("Hz"));
    check_gestures(&all);
    assert_eq!(p.dragging(), None, "gesture ended");
}

#[test]
fn drag_down_lowers_and_clamps_at_the_minimum() {
    let mut p = Panel::new();
    let mut values = defaults();
    values[id::GATE_THRESHOLD] = -10.0;
    let (x, y) = center(&p, id::GATE_THRESHOLD);
    let a = p.handle(Input::Press { x, y, time_ms: 0, shift: false }, &values);
    apply(&mut values, &a);
    let a = p.handle(Input::Motion { x, y: y + 2000.0, shift: false }, &values);
    apply(&mut values, &a);
    let a = p.handle(Input::Release { x, y: y + 2000.0 }, &values);
    apply(&mut values, &a);
    assert_eq!(values[id::GATE_THRESHOLD], -30.0, "clamped to the minimum");
    assert_eq!(value_text(id::GATE_THRESHOLD, values[id::GATE_THRESHOLD]), "-30.00dB");
}

#[test]
fn shift_drag_is_finer_than_a_plain_drag() {
    let mut p = Panel::new();
    let values = defaults();
    let (x, y) = center(&p, id::LOW_PASS);
    let delta = |p: &mut Panel, shift: bool, t: u32| {
        p.handle(Input::Press { x, y, time_ms: t, shift: false }, &values);
        let a = p.handle(Input::Motion { x, y: y + 20.0, shift }, &values);
        p.handle(Input::Release { x, y: y + 20.0 }, &values);
        match a[0] {
            Action::Set(_, v) => v,
            other => panic!("{other:?}"),
        }
    };
    let coarse = delta(&mut p, false, 0);
    let fine = delta(&mut p, true, 5000);
    // LPF is at its top (22 kHz): a drag down moves it, the fine drag less
    assert!(coarse < 22000.0 && fine < 22000.0, "{coarse} {fine}");
    assert!(22000.0 - fine < 22000.0 - coarse);
    assert!(22000.0 - fine > 0.0);
}

#[test]
fn double_click_resets_to_the_default() {
    let mut p = Panel::new();
    let mut values = defaults();
    values[id::COMP_RATIO] = 0.8;
    let (x, y) = center(&p, id::COMP_RATIO);
    let a = p.handle(Input::Press { x, y, time_ms: 500, shift: false }, &values);
    apply(&mut values, &a);
    p.handle(Input::Release { x, y }, &values);
    let a = p.handle(Input::Press { x, y, time_ms: 700, shift: false }, &values);
    apply(&mut values, &a);
    p.handle(Input::Release { x, y }, &values);
    assert_eq!(values[id::COMP_RATIO], PARAMS[id::COMP_RATIO].default);
}

#[test]
fn switch_click_toggles_and_choice_click_cycles() {
    let mut p = Panel::new();
    let mut values = defaults();
    let (x, y) = center(&p, id::PAD);
    let a = p.handle(Input::Press { x, y, time_ms: 0, shift: false }, &values);
    apply(&mut values, &a);
    p.handle(Input::Release { x, y }, &values);
    assert_eq!(values[id::PAD], 1.0);
    assert_eq!(value_text(id::PAD, values[id::PAD]), "on");

    // DRIVE starts at index 1 ("4558 op-amp"); a click moves to 2, and the last choice wraps to the first
    let (x, y) = center(&p, id::DRIVE);
    let a = p.handle(Input::Press { x, y, time_ms: 0, shift: false }, &values);
    apply(&mut values, &a);
    p.handle(Input::Release { x, y }, &values);
    assert_eq!(value_text(id::DRIVE, values[id::DRIVE]), "TL072 op-amp");
    values[id::DRIVE] = 8.0;
    let a = p.handle(Input::Press { x, y, time_ms: 0, shift: false }, &values);
    apply(&mut values, &a);
    p.handle(Input::Release { x, y }, &values);
    assert_eq!(values[id::DRIVE], 0.0);
}

#[test]
fn fader_drag_moves_the_eq_gain_in_db() {
    let mut p = Panel::new();
    let mut values = defaults();
    let (x, y) = center(&p, id::HF_GAIN);
    let a = p.handle(Input::Press { x, y, time_ms: 0, shift: false }, &values);
    apply(&mut values, &a);
    let a = p.handle(Input::Motion { x, y: y - 40.0, shift: false }, &values);
    apply(&mut values, &a);
    p.handle(Input::Release { x, y: y - 40.0 }, &values);
    assert!(values[id::HF_GAIN] > 0.0, "raised: {}", values[id::HF_GAIN]);
    assert!(value_text(id::HF_GAIN, values[id::HF_GAIN]).ends_with("dB"));
}

#[test]
fn wheel_steps_a_knob_and_a_click_outside_does_nothing() {
    let mut p = Panel::new();
    let values = defaults();
    let (x, y) = center(&p, id::MONO_BASS);
    let a = p.handle(Input::Wheel { x, y, up: true, shift: false }, &values);
    check_gestures(&a);
    let Action::Set(i, v) = a[1] else { panic!("{a:?}") };
    assert_eq!(i, id::MONO_BASS);
    assert!(v > 0.0 && v <= 100.0);
    // the meter area and the header are not controls
    let m = p.layout.meter;
    assert!(p.handle(Input::Press { x: m.x + 5.0, y: m.y + 5.0, time_ms: 0, shift: false }, &values).is_empty());
    assert!(p.handle(Input::Press { x: 2.0, y: 2.0, time_ms: 0, shift: false }, &values).is_empty());
}

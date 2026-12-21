//! The windows of the five mastering plugins: every parameter is on the panel once, no control overlaps another, and
//! the mouse changes the values through `Panel::handle` (the handler the X events call in `gui.rs`).

use lm_clap_master::engine::{Kind, MAX_PARAMS};
use lm_clap_master::ui::panel::{self, Action, Input, Panel, Widget};
use lm_clap_master::ui::specs;
use lm_clap_master::value_text;

const KINDS: [Kind; 5] = [Kind::Ssl, Kind::Pultec, Kind::Limiter, Kind::Maximizer, Kind::Master];

/// The parameter values of a kind, padded to the window's array size
fn values_of(kind: Kind) -> [f64; MAX_PARAMS] {
    let mut v = [0.0; MAX_PARAMS];
    for (i, d) in kind.defaults().iter().enumerate() {
        v[i] = *d;
    }
    v
}

/// The centre of a control of the panel
fn centre(p: &Panel, id: usize) -> (f32, f32) {
    let c = p.layout.controls.iter().find(|c| c.id == id).expect("control of the parameter");
    (c.rect.x + c.rect.w / 2.0, c.rect.y + c.rect.h / 2.0)
}

/// A mouse drag on a knob or fader: press, motion `dy` pixels up, release. Applies the actions to `values` as the
/// instance would and returns them.
fn drag(p: &mut Panel, values: &mut [f64; MAX_PARAMS], id: usize, dy: f32) -> Vec<Action> {
    let (x, y) = centre(p, id);
    let mut all = Vec::new();
    let run = |p: &mut Panel, values: &mut [f64; MAX_PARAMS], input: Input, all: &mut Vec<Action>| {
        let acts = p.handle(input, values);
        for a in &acts {
            if let Action::Set(i, v) = *a {
                values[i] = v;
            }
        }
        all.extend(acts);
    };
    run(p, values, Input::Press { x, y, time_ms: 10_000, shift: false }, &mut all);
    for s in 1..=12 {
        run(p, values, Input::Motion { x, y: y - dy * s as f32 / 12.0, shift: false }, &mut all);
    }
    run(p, values, Input::Release { x, y: y - dy }, &mut all);
    all
}

fn assert_drag_changed(kind: Kind, id: usize, dy: f32) {
    let mut p = Panel::new(kind);
    let mut values = values_of(kind);
    let before = values[id];
    let text_before = value_text(kind, id, before);
    let acts = drag(&mut p, &mut values, id, dy);
    assert_eq!(acts.first(), Some(&Action::Begin(id)), "a gesture begins on the parameter");
    assert_eq!(acts.last(), Some(&Action::End(id)), "the gesture ends");
    assert!(acts.iter().any(|a| matches!(a, Action::Set(i, _) if *i == id)), "values are set");
    assert!(values[id] > before, "dragging up raises the value: {before} -> {}", values[id]);
    let text_after = value_text(kind, id, values[id]);
    assert_ne!(text_before, text_after, "the value text changes with the drag");
    assert!(p.dragging().is_none(), "the drag is over after the release");
}

#[test]
fn every_parameter_is_on_its_window_once_and_nothing_overlaps() {
    for kind in KINDS {
        let l = specs::layout(kind);
        let n = kind.params().len();
        let mut ids: Vec<usize> = l.controls.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..n).collect::<Vec<_>>(), "{kind:?}: each parameter once");
        assert_eq!(panel::any_overlap(&l), None, "{kind:?}: no two controls overlap");
        for c in &l.controls {
            assert!(c.rect.x >= 0.0 && c.rect.y >= 0.0, "{kind:?}: {} starts on the window", c.label);
            assert!(c.rect.x + c.rect.w <= l.width && c.rect.y + c.rect.h <= l.height, "{kind:?}: {} is inside", c.label);
        }
        for s in &l.sections {
            assert!(s.rect.x + s.rect.w <= l.width + 0.5 && s.rect.y + s.rect.h <= l.height + 0.5, "{kind:?}: {} section inside", s.title);
        }
    }
}

#[test]
fn ssl_drag_on_threshold_changes_value_and_text() {
    assert_drag_changed(Kind::Ssl, 0, 60.0);
}

#[test]
fn pultec_drag_on_low_boost_changes_value_and_text() {
    assert_drag_changed(Kind::Pultec, 1, 60.0);
}

#[test]
fn limiter_drag_on_release_changes_value_and_text() {
    // a logarithmic knob (20 to 2000 ms): the text goes from 200 ms to another
    assert_drag_changed(Kind::Limiter, 2, 60.0);
}

#[test]
fn maximizer_drag_on_release_changes_value_and_text() {
    // a logarithmic knob (0.01 to 2 s)
    assert_drag_changed(Kind::Maximizer, 2, 60.0);
}

#[test]
fn master_drag_on_mono_bass_changes_value_and_text() {
    assert_drag_changed(Kind::Master, 1, 60.0);
}

#[test]
fn faders_and_fine_drag_follow_the_same_rules() {
    // a fader (the limiter's ceiling, -20 to 0 dB) starts at -10 dB, so that neither drag reaches an end. Shift makes
    // the drag a tenth as far: 60 px is 8.2 dB, 6 px is 0.82 dB
    let mut start = values_of(Kind::Limiter);
    start[1] = -10.0;
    let mut p = Panel::new(Kind::Limiter);
    let mut coarse = start;
    drag(&mut p, &mut coarse, 1, 60.0);
    let mut fine_v = start;
    let (x, y) = centre(&p, 1);
    p.handle(Input::Press { x, y, time_ms: 5000, shift: true }, &fine_v);
    for s in 1..=12 {
        let acts = p.handle(Input::Motion { x, y: y - 60.0 * s as f32 / 12.0, shift: true }, &fine_v);
        for a in acts {
            if let Action::Set(i, v) = a {
                fine_v[i] = v;
            }
        }
    }
    p.handle(Input::Release { x, y: y - 60.0 }, &fine_v);
    let d_coarse = coarse[1] - start[1];
    let d_fine = fine_v[1] - start[1];
    assert!(d_coarse > 7.0 && d_coarse < 9.0, "coarse drag moves about 8.2 dB: {d_coarse}");
    assert!((d_fine - d_coarse * 0.1).abs() < 0.02, "fine drag is a tenth of the coarse one: {d_fine} vs {d_coarse}");
}

#[test]
fn switches_toggle_and_choices_cycle_on_click_and_wheel() {
    for kind in KINDS {
        let mut p = Panel::new(kind);
        let mut values = values_of(kind);
        for c in p.layout.controls.clone() {
            let (x, y) = (c.rect.x + c.rect.w / 2.0, c.rect.y + c.rect.h / 2.0);
            match c.widget {
                Widget::Switch => {
                    let before = values[c.id];
                    let acts = p.handle(Input::Press { x, y, time_ms: 1, shift: false }, &values);
                    for a in acts {
                        if let Action::Set(i, v) = a {
                            values[i] = v;
                        }
                    }
                    assert_ne!(before, values[c.id], "{kind:?}: switch {} toggles", c.label);
                    p.handle(Input::Release { x, y }, &values);
                }
                Widget::Choice(names) => {
                    let before = values[c.id];
                    let wheel = p.handle(Input::Wheel { x, y, up: false, shift: false }, &values);
                    for a in wheel {
                        if let Action::Set(i, v) = a {
                            values[i] = v;
                        }
                    }
                    let n = names.len() as f64;
                    assert_eq!(values[c.id], (before + 1.0).rem_euclid(n), "{kind:?}: wheel steps choice {}", c.label);
                    assert!(!names[values[c.id] as usize].is_empty());
                }
                _ => {}
            }
        }
    }
}

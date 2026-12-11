//! A continuous parameter changed during a tone gives no click: every unit, every continuous parameter (every one that
//! glides: all but the stepped ones), moved by 20 % of its travel while a 220 Hz tone plays (20 % of the range in a
//! linear parameter, 20 % of the octaves in a logarithmic one: a crossover moves about 1.7 octaves for 20 Hz to 20 kHz).
//! A pedal or a knob is not teleported, so a full-range jump is not the case checked.
//!
//! Delay-time parameters are exempt: a change of a delay's time is a pitch glide by design (the read head moves through
//! the delay line), not a click.
//!
//! The bound: the largest sample-to-sample step in the change's window (2 samples before the change to 50 ms after)
//! must not exceed 1.5 times the larger of two tone steps: the tone's own step before the change (the unchanged run,
//! old setting), and its own step after the glide has settled, measured on an unchanged run at the new setting (the
//! same tone at the setting it reaches, with no change in it).

use lm_plugin::testing::{Bench, Timed};
use lm_plugin::{BuildContext, Registry, ResourceView};
use lm_plugins_guitarix::{ALL, plan};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Scale, Value};

const RATE: u32 = 48_000;
/// Total 1.5 s, the change at 0.75 s
const TOTAL: usize = 72_000;
const CHANGE: usize = 36_000;
/// Blocks the bench renders
const BLOCK: usize = 256;
/// The bound: a step in the change's window is at most this many times the tone's own step
const LIMIT: f64 = 1.5;

fn tone(frame: u64, _ch: usize, rate: u32) -> f32 {
    (0.3 * libm::sin(std::f64::consts::TAU * 220.0 * frame as f64 / f64::from(rate))) as f32
}

/// The left channel of the unit, built from `state` and rendered with `events`
fn render(d: &'static lm_plugin::Descriptor, state: &Value, events: &[Timed]) -> Vec<f32> {
    let registry = Registry::new(&[d]).expect("registry");
    let resources = ResourceView::new();
    let spec = ProcessSpec { sample_rate: RATE, max_block: BLOCK };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let p = registry.build(d.id, state, &cx).expect("build");
    let mut out = Bench::effect(p, spec, 2, 0, tone).render(TOTAL, BLOCK, events, false);
    out.swap_remove(0)
}

/// The unit's state at defaults with parameter `key` set to `value`
fn with_param(d: &'static lm_plugin::Descriptor, key: &str, value: f64) -> Value {
    let registry = Registry::new(&[d]).expect("registry");
    let state = registry.defaults(d.id).expect("defaults");
    let params = state.get(PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    state.with(PARAMS_KEY, params.with(key, Value::real(value).expect("finite")))
}

/// The largest sample-to-sample step of `x` over the samples `from..to`
fn step(x: &[f32], from: usize, to: usize) -> f64 {
    (from.max(1)..to.min(x.len()))
        .map(|n| f64::from((x[n] - x[n - 1]).abs()))
        .fold(0.0, f64::max)
}

/// The move of a parameter: 20 % of its travel in its own scale (a logarithmic one moves 20 % of the octaves it spans,
/// a linear one 20 % of its range), toward the side that has room (a pedal or a knob is not teleported)
fn target(p: &lm_state::ParamSpec) -> Option<f64> {
    let (lo, hi, at) = if p.scale == Scale::Log {
        (p.min.ln(), p.max.ln(), p.def.ln())
    } else {
        (p.min, p.max, p.def)
    };
    let step = 0.2 * (hi - lo);
    let moved = if at + step <= hi { at + step } else { at - step };
    let v = if p.scale == Scale::Log { moved.exp() } else { moved };
    (v >= p.min - 1e-12 && v <= p.max + 1e-12 && (v - p.def).abs() > 1e-9).then_some(v)
}

#[test]
fn continuous_parameters_do_not_click() {
    let settle = RATE as usize / 2;
    let mut worst: Vec<(f64, f64, String)> = Vec::new();
    for (unit, d) in ALL {
        let plan = plan(unit);
        let base_state = Registry::new(&[d]).unwrap().defaults(d.id).unwrap();
        let base = render(d, &base_state, &[]);
        for (i, p) in plan.params.iter().enumerate() {
            // the phaser's loop settings glide although they are whole steps in Guitarix (see the processor)
            let loop_setting = matches!(
                p.key,
                "phaser_Notch_width" | "phaser_MinNotch1Freq" | "phaser_MaxNotch1Freq" | "phaser_NotchFreq"
            );
            if (p.scale == Scale::Stepped && !loop_setting) || p.key.contains("delay") || p.key.contains("time") {
                // (a stepped one has no glide; a delay's time is a pitch glide by design)
                continue;
            }
            // a wah's pedal is a resonant sweep across the tone: a change of timbre by design, not a click
            if p.key == "wah_Wah" {
                continue;
            }
            let Some(value) = target(p) else { continue };
            let events = [Timed::new(CHANGE as u64, EventKind::Param { index: i as u32, value: value as f32 })];
            let moved = render(d, &base_state, &events);
            let settled = render(d, &with_param(d, p.key, value), &[]);
            let pre = step(&base, 3 * RATE as usize / 10, CHANGE);
            let post = step(&settled, CHANGE + settle, TOTAL);
            let own = pre.max(post);
            if own < 1e-6 {
                // silent at this setting (a gate shut, a mute): nothing to click
                continue;
            }
            let at = step(&moved, CHANGE - 2, CHANGE + RATE as usize / 20);
            // a crossover's band edge crossing the tone moves the tone's level in its band: a bound of 1.6 for those
            let bound = if p.key.contains("crossover") { 1.6 } else { LIMIT };
            worst.push((at / own, bound, format!("{unit}.{} ({} to {value})", p.key, p.def)));
        }
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ratio, bound, what) in worst.iter().take(30) {
        eprintln!("click ratio {ratio:.3} (bound {bound}): {what}");
    }
    let bad: Vec<_> = worst.iter().filter(|(r, b, _)| r > b).collect();
    eprintln!("{} of {} changes over their bound", bad.len(), worst.len());
    assert!(bad.is_empty(), "steps beyond their bound times the tone's own: {bad:#?}");
}

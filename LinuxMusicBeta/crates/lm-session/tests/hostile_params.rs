//! A project file is JSON: a delay of a year, a buffer of 10^15 frames or an impulse response of 10^12 samples is
//! schema-valid only if it is inside the parameter's range. Every plugin is built with each parameter at its maximum
//! and minimum (and all at the maximum at once), which must never request a single block over `CAP` or hang; and with
//! values just past the range (or non-finite), which the registry must refuse (`state.schema.*`) and never build.
//! `cargo test --release -p lm-session --test hostile_params -- --nocapture`

#![allow(clippy::print_stderr)]

use lm_plugin::testing::test_resources;
use lm_plugin::{BuildContext, PluginKind, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use lm_sys_memtrap::{Report, Trap, measure};
use std::sync::Arc;

/// The largest single request a build may make: 1 GiB
const CAP: usize = 1 << 30;
const HANG: std::time::Duration = std::time::Duration::from_secs(30);

#[global_allocator]
static A: Trap = Trap;

#[test]
fn sized_parameters_at_and_past_their_range_never_allocate_gigabytes() {
    let descriptors = lm_session::internal_descriptors();
    let registry = Arc::new(Registry::new(&descriptors).unwrap());
    let mut bad: Vec<String> = Vec::new();
    let mut cases = 0usize;
    let mut worst = (0usize, String::new());
    for d in &descriptors {
        let Some(params) = registry.params(d.id) else { continue };
        let Ok(base) = registry.complete(d.id, &Value::empty_object()) else { continue };
        let channels: u16 = if d.kind == PluginKind::Effect { 2 } else { 0 };
        let resources = Arc::new(test_resources(registry.schemas(), &d.type_name(), &base, 48_000));
        // (label, state, must the registry refuse it)
        let mut states: Vec<(String, Value, bool)> = Vec::new();
        let set = |state: &Value, key: &str, v: f64| -> Option<Value> {
            let mut p = state.get("params").cloned().unwrap_or_else(Value::empty_object);
            p = p.with(key, Value::real(v).ok()?);
            Some(state.with("params", p))
        };
        let mut all_max = base.clone();
        let mut all_min = base.clone();
        for p in params {
            for (name, v) in [("max", p.max), ("min", p.min)] {
                if let Some(s) = set(&base, p.key, v) {
                    states.push((format!("{}={name}", p.key), s, false));
                }
            }
            for (name, v) in [
                ("past_max", p.max + (p.max - p.min).abs().max(1.0) * 1000.0),
                ("past_min", p.min - (p.max - p.min).abs().max(1.0) * 1000.0),
                ("huge", 1.0e15),
                ("huge_neg", -1.0e15),
                ("max_f64", f64::MAX),
            ] {
                if let Some(s) = set(&base, p.key, v) {
                    states.push((format!("{}={name}", p.key), s, true));
                }
            }
            all_max = set(&all_max, p.key, p.max).unwrap_or(all_max);
            all_min = set(&all_min, p.key, p.min).unwrap_or(all_min);
        }
        states.push(("all=max".into(), all_max, false));
        states.push(("all=min".into(), all_min, false));
        for (label, state, must_refuse) in states {
            cases += 1;
            let (tx, rx) = std::sync::mpsc::channel();
            let (registry, resources, id) = (registry.clone(), resources.clone(), d.id);
            std::thread::spawn(move || {
                let spec = ProcessSpec { sample_rate: 48_000, max_block: 256 };
                let cx = BuildContext { spec, resources: &resources, channels, offline: false };
                let r = measure(CAP, || registry.build(id, &state, &cx).map(|_| ()));
                let _ = tx.send(r);
            });
            let Ok((r, Report { max, refused, .. })) = rx.recv_timeout(HANG) else {
                bad.push(format!("{} {label}: HANG", d.id));
                continue;
            };
            if max > worst.0 && !must_refuse {
                worst = (max, format!("{} {label}", d.id));
            }
            match &r {
                None => bad.push(format!("{} {label}: PANIC (a request over CAP, or a panic)", d.id)),
                Some(Ok(())) if must_refuse => bad.push(format!("{} {label}: built a state past the range", d.id)),
                Some(Err(e)) if !must_refuse && e.key() == "plugin.build.panicked" => {
                    bad.push(format!("{} {label}: panicked in build", d.id));
                }
                _ => {}
            }
            if refused > 0 || max > CAP / 4 {
                bad.push(format!("{} {label}: largest request {:.2} GiB", d.id, max as f64 / (1u64 << 30) as f64));
            }
        }
    }
    eprintln!("cases={cases} largest valid request {:.3} GiB by {}", worst.0 as f64 / (1u64 << 30) as f64, worst.1);
    for b in bad.iter().take(60) {
        eprintln!("BAD {b}");
    }
    assert!(bad.is_empty(), "{} offenders; first {:?}", bad.len(), bad.first());
}

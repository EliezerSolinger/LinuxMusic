//! A bug report: "LinuxMusic sometimes opens and uses 200 GB of memory". Every plugin of the program is built with the
//! values a missing, aggregate or changing audio device can hand over (rates 1..u32::MAX, blocks 1..u32::MAX, channels
//! 1..64) under a counting allocator: no single request may pass `CAP` (a request above it is refused by unwinding, which
//! the registry's `catch_unwind` turns into `plugin.build.panicked`, and is recorded here as an offender).
//! `cargo test --release -p lm-session --test hostile_alloc -- --nocapture`

#![allow(clippy::print_stderr, clippy::print_stdout)]

use lm_plugin::testing::test_resources;
use lm_plugin::{BuildContext, PluginKind, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use lm_sys_memtrap::{Report, Trap, measure};

/// The largest single request a build may make: 1 GiB (the biggest valid one at 48 kHz is far below)
const CAP: usize = 1 << 30;

#[global_allocator]
static A: Trap = Trap;

fn gib(n: usize) -> f64 {
    n as f64 / (1u64 << 30) as f64
}

/// Longest a build may take before it counts as a hang (the thread is left behind; the test exits the process)
const HANG: std::time::Duration = std::time::Duration::from_secs(20);

#[test]
fn every_plugin_with_hostile_specs_never_requests_a_huge_block() {
    use std::sync::Arc;
    let descriptors = lm_session::internal_descriptors();
    let registry = Arc::new(Registry::new(&descriptors).unwrap());
    let rates: Vec<u32> = match std::env::var("HOSTILE_RATES") {
        Ok(v) => v.split(',').filter_map(|x| x.parse().ok()).collect(),
        Err(_) => vec![1, 8000, 48_000, 768_000, u32::MAX],
    };
    let blocks: &[usize] = &[1, 256, 1 << 20, u32::MAX as usize];
    let mut bad = Vec::new();
    let mut baseline_max = (0usize, String::new());
    let only = std::env::var("HOSTILE_ID").ok();
    for d in &descriptors {
        if only.as_deref().is_some_and(|o| o != d.id) {
            continue;
        }
        let Ok(complete) = registry.complete(d.id, &Value::empty_object()) else { continue };
        let channel_sets: &[u16] = if d.kind == PluginKind::Effect { &[1, 2, 64] } else { &[0] };
        let mut hangs = 0;
        for &rate in &rates {
            let resources = Arc::new(test_resources(registry.schemas(), &d.type_name(), &complete, rate.min(768_000)));
            for &block in blocks {
                for &ch in channel_sets {
                    if hangs > 0 {
                        continue;
                    }
                    let t = std::time::Instant::now();
                    eprintln!("CASE {} rate={rate} block={block} ch={ch}", d.id);
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (registry, complete, resources, id) =
                        (registry.clone(), complete.clone(), resources.clone(), d.id);
                    std::thread::spawn(move || {
                        let spec = ProcessSpec { sample_rate: rate, max_block: block };
                        let cx = BuildContext { spec, resources: &resources, channels: ch, offline: false };
                        let r = measure(CAP, || registry.build(id, &complete, &cx).map(|_| ()));
                        let _ = tx.send(r);
                    });
                    let Ok((r, Report { max, total, refused: off })) = rx.recv_timeout(HANG) else {
                        hangs += 1;
                        eprintln!("BAD {} rate={rate} block={block} ch={ch}: HANG over {HANG:?}", d.id);
                        bad.push(format!("{} rate={rate} block={block} ch={ch}: HANG over {HANG:?}", d.id));
                        continue;
                    };
                    let secs = t.elapsed().as_secs_f64();
                    let status = match &r {
                        Some(Ok(())) => "ok",
                        Some(Err(_)) => "err",
                        None => "PANIC",
                    };
                    if rate == 48_000 && block == 256 && max > baseline_max.0 {
                        baseline_max = (max, d.id.to_string());
                    }
                    if off > 0 || max > CAP / 4 || total > 8 * CAP || secs > 5.0 || status == "PANIC" {
                        eprintln!("BAD {} rate={rate} block={block} ch={ch}: {status} max={:.2}GiB total={:.2}GiB offender={:.2}GiB {secs:.1}s", d.id, gib(max), gib(total), gib(off));
                        bad.push(format!(
                            "{} rate={rate} block={block} ch={ch}: {status} max={:.2}GiB total={:.2}GiB offender={:.2}GiB {secs:.1}s",
                            d.id,
                            gib(max),
                            gib(total),
                            gib(off)
                        ));
                    }
                }
            }
        }
    }
    eprintln!("BASELINE (48k/256) largest single request: {:.3} GiB by {}", gib(baseline_max.0), baseline_max.1);
    let hung = bad.iter().any(|b| b.contains("HANG"));
    if hung {
        // hung threads would keep the process alive
        eprintln!("hang(s): leaving the process");
        if let Ok(secs) = std::env::var("HOSTILE_SLEEP") {
            // time to attach `sample <pid>` to the stuck thread
            std::thread::sleep(std::time::Duration::from_secs(secs.parse().unwrap_or(0)));
        }
        std::process::exit(1);
    }
    assert!(bad.is_empty(), "{} hostile builds: first {:?}", bad.len(), bad.first());
}

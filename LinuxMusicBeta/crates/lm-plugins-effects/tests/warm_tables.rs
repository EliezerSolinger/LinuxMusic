//! The shared tables (tanh, sine) are built where a plugin is built, never on the audio thread: each plugin that uses
//! them runs its first block under the allocation trap in a process of its own (in one process the first plugin to
//! use a table would hide the others' fault, and the contract suites, which share a process, saw it as a flaky abort
//! of one run in four)

#![allow(clippy::print_stdout)]

use std::process::Command;

use lm_plugin::Descriptor;
use lm_plugins_effects as fx;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: lm_plugin::testing::AllocDisabler = lm_plugin::testing::AllocDisabler;

fn plugins() -> Vec<(&'static str, &'static Descriptor)> {
    vec![
        ("peak_limiter", &fx::peak_limiter::DESCRIPTOR),
        ("polish", &fx::polish::DESCRIPTOR),
        ("maximizer", &fx::maximizer::DESCRIPTOR),
        ("bass_drive", &fx::bass_drive::DESCRIPTOR),
        ("exciter", &fx::exciter::DESCRIPTOR),
        ("maletomp", &fx::maletomp::DESCRIPTOR),
        ("dual_filter", &fx::dual_filter::DESCRIPTOR),
        ("phaser", &fx::phaser::DESCRIPTOR),
        ("tape_echo", &fx::tape_echo::DESCRIPTOR),
        ("plate_reverb", &fx::plate_reverb::DESCRIPTOR),
        ("spring_reverb", &fx::spring_reverb::DESCRIPTOR),
        ("bitcrush", &fx::bitcrush::DESCRIPTOR),
        ("bass_booster", &fx::bass_booster::DESCRIPTOR),
        ("tremolo", &fx::tremolo::DESCRIPTOR),
    ]
}

/// The child: one plugin, named by the environment, built and then run under the trap (a no-op in the parent run)
#[test]
fn child_runs_one_plugin() {
    let Ok(name) = std::env::var("LM_WARM_PLUGIN") else { return };
    let (_, d) = plugins().into_iter().find(|(n, _)| *n == name).expect("a known plugin");
    lm_plugin::testing::param_sweep(d);
}

#[test]
fn each_plugin_in_a_fresh_process_never_allocates_on_first_use() {
    let exe = std::env::current_exe().unwrap();
    for (name, _) in plugins() {
        let out = Command::new(&exe)
            .args(["child_runs_one_plugin", "--exact", "--test-threads=1"])
            .env("LM_WARM_PLUGIN", name)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{name}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

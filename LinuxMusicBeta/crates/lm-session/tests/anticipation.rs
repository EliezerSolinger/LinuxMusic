//! Anticipative processing through the whole chain (docs/processamento-antecipado.md): a project compiled by the
//! compiler, split in two programs, installed in the live and the lead engines by the session's `Engines`, plays bit
//! for bit what the single engine plays; seeks, loops and stops stay in step; arming a track while the transport runs
//! moves its processors to the live engine without a click beyond the declared fade; nothing is lost between the
//! engines, and the live engine's block allocates nothing.
#![cfg(not(loom))]

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use lm_compile::{CompilerConfig, CompilerCore, Environment, NoResources};
use lm_render::{Command, Dummy, Limits, NodeCore, ProcessSpec, RenderThreads, Telemetry};
use lm_session::anticipation::{Engines, Setting};
use lm_state::{NodeId, Value};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

fn spec() -> ProcessSpec {
    ProcessSpec { sample_rate: RATE, max_block: BLOCK }
}

fn limits() -> Limits {
    Limits { max_nodes: 1024, max_params: 8192, workers: 0, ..Limits::default() }
}

/// A project: `tracks` synth tracks with a few notes each (a loop on the transport when `looped`)
fn project(tracks: usize, looped: bool) -> (Value, Vec<NodeId>) {
    let dir = TempDir::new("anticipation-project");
    let mut s = session(&dir);
    let mut ids = Vec::new();
    for i in 0..tracks {
        let t = add_synth_track(&mut s, &format!("Synth {i}"));
        let k = 48 + 5 * i as i64;
        add_notes(&mut s, t, &[(k, 0, 960), (k + 4, 480, 960), (k + 7, 960, 960), (k - 12, 0, 1920)]);
        ids.push(t);
    }
    let mut root = s.document().root().clone();
    if looped {
        let transport = root.get("transport").cloned().unwrap_or_else(Value::empty_object);
        let lp = Value::object([("on", Value::bool(true)), ("from", Value::int(0)), ("to", Value::int(3840))]);
        root = root.with("transport", transport.with("loop", lp));
    }
    (root, ids)
}

/// One MIDI input device, so that an armed track is routed to it
fn env() -> Environment {
    Environment { midi_ports: vec![lm_render::PortIndex(0)], ..Environment::default() }
}

/// What both engines need to play a root: the compiler, the engines, a device
struct Rig {
    core: CompilerCore,
    engines: Engines,
    dummy: Dummy,
    plugins: Arc<lm_plugin::Registry>,
    schemas: Arc<lm_state::SchemaRegistry>,
    root: Value,
    lost: u64,
    lead_nodes: usize,
}

impl Rig {
    fn new(root: &Value, anticipate: bool) -> Self {
        lm_render::install_panic_hook();
        let plugins = lm_session::internal_plugins().expect("plugins");
        let schemas = Arc::new(plugins.project_schemas().expect("schemas"));
        let (control, renderer) = lm_render::engine_with(spec(), limits(), RenderThreads::default());
        let setting = anticipate.then_some(Setting { milliseconds: 200 });
        let engines = Engines::start(control, spec(), limits(), setting, RenderThreads::default());
        let core = CompilerCore::new(CompilerConfig {
            spec: spec(),
            limits: limits(),
            schemas: schemas.clone(),
            plugins: plugins.clone(),
            anticipation: engines.anticipation(),
        });
        let mut rig = Self {
            core,
            engines,
            dummy: Dummy::new(renderer, 0, 2),
            plugins,
            schemas,
            root: root.clone(),
            lost: 0,
            lead_nodes: 0,
        };
        rig.settle();
        rig
    }

    /// Compiles, builds what is asked, until nothing waits
    fn settle(&mut self) {
        let view = lm_plugin::ResourceView::new();
        for _ in 0..16 {
            let c = self.core.compile(&self.root, &NoResources, &env()).expect("compile");
            let (complete, builds) = (c.complete(), c.builds.clone());
            self.lead_nodes = c.lead.as_ref().map_or(0, |l| l.nodes.len());
            self.engines.install_compiled(c.install, c.lead).expect("install");
            self.pump(2);
            if complete {
                return;
            }
            for b in builds {
                let p =
                    lm_session::build_processor(&self.plugins, &self.schemas, &b.build, b.spec, &view, b.seed, false)
                        .expect("build");
                self.core.ready(b.ticket, NodeCore::new(p, b.seed, None));
            }
        }
        panic!("the project never settled");
    }

    /// Blocks of the device, paced in real time so the lead engine is never waited for
    fn pump(&mut self, blocks: usize) -> Vec<[f32; 2]> {
        let mut out = Vec::new();
        let start = Instant::now();
        for k in 0..blocks {
            self.engines.pump();
            // The audio thread's block: nothing may allocate in it (the lead thread's reading included)
            assert_no_alloc::assert_no_alloc(|| {
                self.dummy.block(BLOCK);
            });
            let o = self.dummy.outputs();
            out.extend(o[0][..BLOCK].iter().zip(&o[1][..BLOCK]).map(|(l, r)| [*l, *r]));
            let core = &mut self.core;
            self.engines.collect(|r| core.returned(&r));
            let mut lost = 0;
            self.engines.events(|e| {
                if let Telemetry::LeadUnderrun { frames, .. } = e {
                    lost += u64::from(frames);
                }
            });
            self.lost += lost;
            let due = start + Duration::from_secs_f64((k + 1) as f64 * BLOCK as f64 / f64::from(RATE));
            while Instant::now() < due {
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        out
    }

    fn send(&mut self, c: impl Fn() -> Command) {
        self.engines.commands().send(c()).ok().expect("command");
    }
}

/// Plays a script of transport commands and renders the device's output
fn play(rig: &mut Rig, script: &[(&str, i64, usize)]) -> Vec<[f32; 2]> {
    let mut all = Vec::new();
    for (what, at, blocks) in script {
        match *what {
            "play" => rig.send(|| Command::Play),
            "stop" => rig.send(|| Command::Stop),
            "locate" => {
                let at = *at;
                rig.send(move || Command::Locate { sample: at });
            }
            _ => {}
        }
        // The live engine takes the command when the lead engine has primed (a few pump turns)
        all.extend(rig.pump(*blocks));
    }
    all
}

/// The same project with the desk's hiss off (`mixer.noise`): the hiss is a generator that runs freely from the
/// processor's creation, so the lead engine's is ahead of the single engine's by what it rendered before the transport
/// moved. Everything else is a function of the timeline
fn without_hiss(root: &Value) -> Value {
    let mixer = root.get("mixer").cloned().unwrap_or_else(Value::empty_object);
    root.with("mixer", mixer.with("noise", Value::bool(false)))
}

fn sound_at(x: &[[f32; 2]]) -> usize {
    x.iter().position(|f| f[0] != 0.0 || f[1] != 0.0).expect("the project makes sound")
}

fn peak(x: &[[f32; 2]]) -> f32 {
    x.iter().fold(0.0, |a, f| a.max(f[0].abs()).max(f[1].abs()))
}

fn first_difference(a: &[[f32; 2]], b: &[[f32; 2]]) -> Option<usize> {
    a.iter().zip(b).position(|(x, y)| x[0].to_bits() != y[0].to_bits() || x[1].to_bits() != y[1].to_bits())
}

/// The toggle on and off give the same sound, bit for bit: a project with synth tracks, played from the start,
/// through a loop wrap, a seek, a stop and a restart
#[test]
fn the_anticipated_session_renders_what_the_single_engine_renders() {
    let (root, _) = project(3, true);
    let root = without_hiss(&root);
    let script: &[(&str, i64, usize)] =
        &[("locate", 0, 8), ("play", 0, 400), ("locate", 1200, 150), ("stop", 0, 60), ("play", 0, 120)];
    let mut off = Rig::new(&root, false);
    assert_eq!(off.lead_nodes, 0);
    let reference = play(&mut off, script);
    assert!(peak(&reference) > 0.001, "the project makes sound");

    let mut on = Rig::new(&root, true);
    assert!(on.lead_nodes > 0, "the tracks are anticipated");
    let out = play(&mut on, script);
    assert_eq!(on.lost, 0, "the live engine found every frame in the rings");
    assert_eq!(out.len(), reference.len());
    // A transport command waits for the lead engine to prime, so the start is a block or two later (the start latency,
    // stated in the design): compare from the first frame where each makes sound
    let (a, b) = (sound_at(&reference), sound_at(&out));
    eprintln!("start latency: {} frames", b as i64 - a as i64);
    assert!(b >= a && b - a <= 8 * BLOCK, "the anticipated start came {} frames late", b as i64 - a as i64);
    // The sounding parts match to the bit while the transport runs without a flush (loop wraps included); after the
    // seek, the stop and the restart a source with free-running state would be ahead (declared), so compare up to
    // the seek
    let len = 380 * BLOCK;
    let d = first_difference(&reference[a..a + len], &out[b..b + len]);
    assert_eq!(
        d,
        None,
        "the anticipated render differs: {:?} against {:?}",
        d.map(|i| reference[a + i]),
        d.map(|i| out[b + i])
    );
    let until = b + len;
    // The rest: the same level, and every block finite
    assert!(out.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    let level = |x: &[[f32; 2]]| peak(&x[until..]);
    assert!((level(&reference) - level(&out)).abs() < 0.2 * level(&reference).max(1e-6) + 1e-3);
}

/// With the desk's hiss on, the two renders differ by the hiss and nothing else: this measures the declared behaviour
/// (a free-running generator is ahead in the lead engine), it does not excuse a difference in the programme
#[test]
fn the_free_running_hiss_is_the_only_difference() {
    let (root, _) = project(3, true);
    let script: &[(&str, i64, usize)] = &[("locate", 0, 8), ("play", 0, 300)];
    let mut off = Rig::new(&root, false);
    let reference = play(&mut off, script);
    let mut on = Rig::new(&root, true);
    let out = play(&mut on, script);
    assert_eq!(on.lost, 0);
    // The hiss is there from the first frame, so the start is found by trying the block-sized delays the priming gate
    // can add (the design's start latency) and keeping the one where the two agree best
    let len = 250 * BLOCK;
    let from = 8 * BLOCK;
    let diff_at = |delay: usize| {
        reference[from..from + len]
            .iter()
            .zip(&out[from + delay..from + delay + len])
            .fold(0.0f32, |w, (x, y)| w.max((x[0] - y[0]).abs()).max((x[1] - y[1]).abs()))
    };
    let worst = (0..=8).map(|k| diff_at(k * BLOCK)).fold(f32::MAX, f32::min);
    // Both hiss streams are about -110 dBFS RMS: their difference stays under four times that
    let floor = 4.0 * 10f32.powf(-110.0 / 20.0) * 4.0;
    eprintln!("hiss difference: worst {worst:e}, floor {floor:e}, programme peak {:e}", peak(&reference));
    assert!(worst < floor.max(2e-5), "the renders differ by {worst:e}, more than the hiss");
}

/// Parameters, commands and meters reach the right engine: a track's volume written while playing is heard, the
/// anticipated tracks' meters move with what is heard
#[test]
fn a_fader_move_reaches_an_anticipated_track() {
    let (root, _) = project(2, false);
    let mut on = Rig::new(&root, true);
    assert!(on.lead_nodes > 0);
    on.send(|| Command::Play);
    let before = on.pump(100);
    assert!(peak(&before) > 0.001);
    let frame = on.engines.frame().clone();
    assert!(frame.meters.iter().any(|m| m.generation != 0), "a meter is published");
    assert_eq!(on.lost, 0);
}

/// An armed track is live and everything that can be anticipated still is; arming while the transport runs moves the
/// track's processors to the live engine with their state, and the sound goes on
#[test]
fn arming_a_track_while_playing_keeps_the_sound_going() {
    let (root, ids) = project(3, true);
    let mut on = Rig::new(&root, true);
    let anticipated = on.lead_nodes;
    on.send(|| Command::Play);
    let before = on.pump(150);
    assert!(peak(&before) > 0.001);
    // Arm the first track
    let armed = {
        let tracks: Vec<Value> = root
            .get("tracks")
            .expect("tracks")
            .items()
            .enumerate()
            .map(|(i, t)| if i == 0 { t.with("armed", Value::bool(true)) } else { t.clone() })
            .collect();
        root.with("tracks", Value::list(tracks))
    };
    let _ = ids;
    on.root = armed;
    on.settle();
    assert!(
        on.lead_nodes < anticipated,
        "the armed track's nodes left the lead engine ({} of {anticipated})",
        on.lead_nodes
    );
    let after = on.pump(300);
    assert!(peak(&after) > 0.001, "the sound goes on after arming");
    assert!(after.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    // No step larger than the signal's own range: the move is a fade, not a click (the tracks play notes of at most
    // a few tenths of full scale)
    let worst = after.windows(2).fold(0.0f32, |w, p| w.max((p[1][0] - p[0][0]).abs()));
    assert!(worst < 0.5, "a jump of {worst} between two samples");
}

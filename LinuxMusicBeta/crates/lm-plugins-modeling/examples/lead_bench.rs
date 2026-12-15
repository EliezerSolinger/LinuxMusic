//! CPU benchmark of anticipative processing (docs/processamento-antecipado.md, section 8): N tracks of real, costly
//! plugins (Baixo LM and ZynAddSubFX instruments playing a MIDI line, an analog compressor or channel strip on
//! each), rendered by the plain engine and by the live + lead engines, paced in real time. For every N it reports
//! the live callback's mean, 99th percentile and worst load (compute time over the block's duration) and the
//! blocks that ran over (xruns) or the frames the live engine did not find in the lead rings (underruns).
//!
//! `cargo run --release -p lm-plugins-modeling --example lead_bench -- <out file> [block] [seconds] [n,n,...]`
//! Refuses to run when the machine's 1-minute load average is 5 or more (`LM_BENCH_FORCE=1` overrides it, and the
//! numbers are then marked). Run it under `scratchpad/tools/watch.sh` (it writes to the file, not to stdout).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lm_plugin::testing::test_resources;
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::*;
use lm_state::Value;
use lm_time::{Bpm, Ppq, TempoMap, TimeSignature};

const RATE: u32 = 48_000;
const LEAD_BLOCK: usize = 2048;

fn tempo() -> TempoMap {
    TempoMap::constant(RATE, Ppq::DEFAULT, Bpm::from_integer(120).unwrap(), TimeSignature::COMMON).unwrap()
}

fn limits(workers: usize) -> Limits {
    Limits { workers, max_nodes: 1024, max_params: 4096, ..Limits::default() }
}

fn load_average() -> f64 {
    let out = std::process::Command::new("uptime").output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.rsplit("averages:").next().or_else(|| text.rsplit("average:").next()).and_then(|s| {
        s.trim().split([' ', ',']).find(|t| !t.is_empty()).map(|t| t.replace(',', ".")).and_then(|t| t.parse().ok())
    })
    .unwrap_or(f64::NAN)
}

struct Kit {
    registry: Arc<Registry>,
    bass: &'static Descriptor,
    zyn: &'static Descriptor,
    comp: &'static Descriptor,
    eq: &'static Descriptor,
}

impl Kit {
    fn new() -> Self {
        let bass = &lm_plugins_modeling::bass::DESCRIPTOR;
        let zyn = &lm_plugins_zyn::DESCRIPTOR;
        let comp = &lm_plugins_analog::la2a::DESCRIPTOR;
        let eq = &lm_plugins_analog::neve1073::DESCRIPTOR;
        Self { registry: Registry::new(&[bass, zyn, comp, eq]).expect("registry"), bass, zyn, comp, eq }
    }

    /// The processor and its output channels
    fn build(&self, d: &'static Descriptor, spec: ProcessSpec, channels: u16) -> (Box<dyn Processor>, u16) {
        let state = self.registry.complete(d.id, &Value::empty_object()).expect("defaults");
        let outputs = (d.ports)(&state).outputs.first().map_or(2, |p| p.channels as u16);
        let resources = test_resources(self.registry.schemas(), &d.type_name(), &state, spec.sample_rate);
        let cx = BuildContext { spec, resources: &resources, channels, offline: false };
        (self.registry.build(d.id, &state, &cx).expect("build"), outputs)
    }
}

fn line(seconds: u32) -> Arc<MidiItem> {
    let ticks_per_s = 960 * 2; // 120 bpm
    let mut ev = Vec::new();
    for k in 0..seconds * 4 {
        let at = i64::from(k) * i64::from(ticks_per_s) / 4;
        let key = 28 + (k % 7) as u8 * 2;
        ev.push(ItemEvent { tick: at, kind: ItemEventKind::NoteOn { n: k, channel: 0, key, velocity: 0.8 } });
        ev.push(ItemEvent { tick: at + i64::from(ticks_per_s) / 5, kind: ItemEventKind::NoteOff { n: k } });
    }
    Arc::new(MidiItem::new(7, ev).expect("item"))
}

fn inst(t: u32) -> NodeIndex {
    NodeIndex::new(10 + 3 * t, 1)
}
fn chan(t: u32) -> NodeIndex {
    NodeIndex::new(11 + 3 * t, 1)
}
fn fx(t: u32) -> NodeIndex {
    NodeIndex::new(12 + 3 * t, 1)
}

/// Track `t`'s anticipatable nodes: instrument, its desk channel, its effect (the boundary)
fn track(kit: &Kit, b: &mut ProgramBuilder, spec: ProcessSpec, t: u32, seconds: u32) -> Vec<(NodeIndex, Box<NodeCore>)> {
    let (source, effect) = if t % 2 == 0 { (kit.bass, kit.comp) } else { (kit.zyn, kit.eq) };
    let (p, outs) = kit.build(source, spec, 0);
    let (e, _) = kit.build(effect, spec, 2);
    b.node(NodeDesc::processor(inst(t), 0, outs));
    b.node(NodeDesc::sum(chan(t), 2));
    b.node(NodeDesc::insert(fx(t), 2).with_strip(Strip { gain: HostParam::fixed(0.5), pan: None }));
    let mut feed = Feed::new(inst(t), chan(t), outs.min(2));
    if outs == 1 {
        feed.mix = ChannelMix::UpMix { to: 2 };
    }
    b.feed(feed);
    b.feed(Feed::new(chan(t), fx(t), 2));
    b.midi_items(inst(t), vec![line(seconds)]);
    vec![(inst(t), NodeCore::new(p, u64::from(t) + 1, None)), (fx(t), NodeCore::new(e, 99 + u64::from(t), None))]
}

fn master(b: &mut ProgramBuilder) -> NodeIndex {
    let m = NodeIndex::new(0, 1);
    b.node(NodeDesc::sum(m, 2));
    b.master(m);
    for c in 0..2 {
        b.output(OutputRoute { node: m, channel: c, device_channel: c });
    }
    m
}

#[derive(Default)]
struct Stats {
    times: Vec<f64>,
    over: u64,
    underrun_frames: u64,
    seconds: f64,
}

impl Stats {
    fn report(&mut self, budget: f64) -> String {
        self.times.sort_by(f64::total_cmp);
        let n = self.times.len().max(1);
        let mean = self.times.iter().sum::<f64>() / n as f64;
        let p99 = self.times.get((n * 99 / 100).min(n - 1)).copied().unwrap_or(0.0);
        let max = self.times.last().copied().unwrap_or(0.0);
        format!(
            "mean {:5.1}%  p99 {:5.1}%  worst {:6.1}%  xruns {:4}  lead underrun frames {:7}",
            100.0 * mean / budget,
            100.0 * p99 / budget,
            100.0 * max / budget,
            self.over,
            self.underrun_frames
        )
    }
}

/// Runs `blocks` device blocks paced in real time, timing each `render`
fn run(dummy: &mut Dummy, block: usize, blocks: usize, warm: usize, control: &mut EngineControl) -> Stats {
    let budget = Duration::from_secs_f64(block as f64 / f64::from(RATE));
    let mut stats = Stats::default();
    let start = Instant::now();
    for k in 0..blocks {
        let t0 = Instant::now();
        dummy.block(block);
        let dt = t0.elapsed();
        if k >= warm {
            stats.times.push(dt.as_secs_f64());
            stats.over += u64::from(dt > budget);
        }
        control.events(|e| {
            if let Telemetry::LeadUnderrun { frames, .. } = e {
                stats.underrun_frames += u64::from(frames);
            }
        });
        let due = start + budget * (k as u32 + 1);
        while Instant::now() < due {
            if due - Instant::now() > Duration::from_micros(300) {
                std::thread::sleep(Duration::from_micros(100));
            } else {
                std::hint::spin_loop();
            }
        }
    }
    stats.seconds = (blocks - warm) as f64 * block as f64 / f64::from(RATE);
    stats
}

fn plain(kit: &Kit, n: u32, block: usize, seconds: u32, workers: usize) -> Stats {
    let spec = ProcessSpec { sample_rate: RATE, max_block: block };
    let (mut control, renderer) = engine(spec, limits(workers));
    let mut b = ProgramBuilder::new(ProgramGen(1), spec, &limits(workers), tempo());
    let m = master(&mut b);
    let mut cores = Vec::new();
    for t in 0..n {
        cores.extend(track(kit, &mut b, spec, t, seconds + 4));
        b.feed(Feed::new(fx(t), m, 2));
    }
    let mut i = Install::new(b.build().expect("program"));
    for (node, c) in cores {
        i.add(node, c);
    }
    control.install(i).expect("install");
    let mut dummy = Dummy::new(renderer, 0, 2);
    control.commands().send(Command::Play).ok();
    let blocks = (seconds as usize * RATE as usize).div_ceil(block);
    run(&mut dummy, block, blocks, blocks / 8, &mut control)
}

fn anticipated(kit: &Kit, n: u32, block: usize, seconds: u32, lead_workers: usize) -> Stats {
    let spec = ProcessSpec { sample_rate: RATE, max_block: block };
    let config = LeadConfig::from_millis(RATE, 200, LEAD_BLOCK);
    let (mut lead, readers) =
        lead_engine(spec, limits(lead_workers), RenderThreads::default(), config, &vec![2; n as usize]);
    let lead_spec = ProcessSpec { max_block: LEAD_BLOCK, ..spec };
    let mut lb = ProgramBuilder::new(ProgramGen(1), lead_spec, &limits(lead_workers), tempo());
    let mut lead_install_cores = Vec::new();
    for t in 0..n {
        lead_install_cores.extend(track(kit, &mut lb, lead_spec, t, seconds + 4));
        for c in 0..2u16 {
            lb.output(OutputRoute { node: fx(t), channel: c, device_channel: (lead.first_channel(t as usize) as u16) + c });
        }
    }
    let mut i = Install::new(lb.build().expect("lead program"));
    for (node, c) in lead_install_cores {
        i.add(node, c);
    }
    lead.control().install(i).expect("install lead");

    let (mut control, renderer) = engine(spec, limits(0));
    let mut b = ProgramBuilder::new(ProgramGen(1), spec, &limits(0), tempo());
    let m = master(&mut b);
    for (t, r) in readers.into_iter().enumerate() {
        b.node(NodeDesc::sum(fx(t as u32), 2));
        b.lead_input(fx(t as u32), r);
        b.feed(Feed::new(fx(t as u32), m, 2));
    }
    control.install(Install::new(b.build().expect("live program"))).expect("install live");
    let mut dummy = Dummy::new(renderer, 0, 2);
    // The session's order: the lead engine first, the live engine once the rings hold the new epoch
    lead.send(Command::Locate { sample: 0 }).ok();
    lead.send(Command::Play).ok();
    let until = Instant::now() + Duration::from_secs(60);
    while !lead.primed(2, 2 * LEAD_BLOCK) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    control.commands().send(Command::Locate { sample: 0 }).ok();
    control.commands().send(Command::Play).ok();
    let blocks = (seconds as usize * RATE as usize).div_ceil(block);
    let stats = run(&mut dummy, block, blocks, blocks / 8, &mut control);
    lead.stop();
    stats
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).expect("usage: lead_bench <out file> [block] [seconds] [n,n,...]");
    let block: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(128);
    let seconds: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(6);
    let counts: Vec<u32> = args
        .get(4)
        .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_else(|| vec![2, 4, 8, 12, 16, 24, 32, 48]);
    let load = load_average();
    let forced = std::env::var("LM_BENCH_FORCE").is_ok();
    if !(load < 5.0) && !forced {
        std::fs::write(out, format!("refused: load average {load} is not below 5\n")).ok();
        eprintln!("refused: load average {load} is not below 5");
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let mut text = format!(
        "block {block} frames ({:.2} ms), {seconds} s per run, {cores} cores, load average at start {load}{}\n",
        1000.0 * block as f64 / f64::from(RATE),
        if forced { " (FORCED: numbers are not clean)" } else { "" }
    );
    let kit = Kit::new();
    let budget = block as f64 / f64::from(RATE);
    for (name, lead_mode) in [("plain (level pool)", false), ("anticipated (live + lead)", true)] {
        let _ = writeln!(text, "\n{name}");
        for &n in &counts {
            let mut s = if lead_mode {
                anticipated(&kit, n, block, seconds, cores.saturating_sub(2))
            } else {
                plain(&kit, n, block, seconds, cores.saturating_sub(1))
            };
            let line = s.report(budget);
            let _ = writeln!(text, "  N={n:3}  {line}");
            std::fs::write(out, &text).ok();
            if s.over > 0 || s.underrun_frames > 0 {
                let _ = writeln!(text, "  first failing N: {n}");
                break;
            }
        }
    }
    let _ = writeln!(text, "\nload average at end {}", load_average());
    std::fs::write(out, &text).ok();
}

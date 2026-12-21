//! Anticipative processing (docs/processamento-antecipado.md): the live engine plus the lead engine give, bit for bit,
//! the output of the one engine that renders everything on time; seeks, loops and stops flush and re-prime; a
//! parameter edit on an anticipated node is heard within the anticipation; the live path allocates nothing.
#![cfg(not(loom))]

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

use std::time::{Duration, Instant};

use common::*;
use lm_render::*;

const TRACKS: u32 = 4;
const PRIME: usize = 2048;
/// The lead engine's rate of work is not under test, only its output: the live side waits for the frames
const PATIENCE: Duration = Duration::from_secs(20);

/// A source whose output is a function of the timeline only (silent while stopped): a lead engine that is ahead
/// and was flushed by a seek has the same output as one that was never ahead. `noise` is a hash of the sample
struct Timeline {
    freq: f64,
    gain: f32,
    noise: bool,
}

impl Processor for Timeline {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let (playing, pos, rate) = (cx.transport.playing, cx.transport.position, f64::from(cx.transport.sample_rate));
        for k in 0..cx.frames {
            let at = pos + k as i64;
            let v = if !playing {
                0.0
            } else if self.noise {
                let mut x = (at as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                x ^= x >> 29;
                x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                ((x >> 40) as f32 / (1u32 << 24) as f32 - 0.5) * 2.0 * self.gain
            } else {
                ((std::f64::consts::TAU * self.freq * at as f64 / rate).sin() as f32) * self.gain
            };
            for ch in 0..cx.buffers.outputs() {
                cx.buffers.output(ch)[k] = v;
            }
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// An effect with memory: parameter 0 is a gain (applied at the event's sample), followed by a one-pole low-pass
struct SmoothGain {
    gain: f32,
    state: [f32; 2],
}

impl Processor for SmoothGain {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let mut g = self.gain;
        let mut state = self.state;
        let (_, mut io, _) = cx.buffers.split();
        segments(cx.events, frames, |e, a, b| {
            if let Some(e) = e {
                if let EventKind::Param { index: 0, value } = e.kind {
                    g = value;
                }
            } else {
                for (ch, s) in state.iter_mut().enumerate() {
                    for x in &mut io.get_mut(ch)[a..b] {
                        *s += 0.2 * (*x * g - *s);
                        *x = *s;
                    }
                }
            }
        });
        self.gain = g;
        self.state = state;
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn inst(t: u32) -> NodeIndex {
    n(10 + 2 * t)
}
fn strip(t: u32) -> NodeIndex {
    n(11 + 2 * t)
}

fn curve(points: &[(i64, f32, f32)]) -> Curve {
    Curve::new(points.iter().map(|&(sample, value, shape)| CurvePoint { sample, value, shape }).collect()).unwrap()
}

fn transport() -> TransportSettings {
    TransportSettings { loop_range: Some((12_000, 60_000)), ..TransportSettings::default() }
}

/// The anticipated part of the project: each track's instrument and its strip (an effect with an automated
/// parameter and an automated gain and pan)
fn track_nodes(b: &mut ProgramBuilder, t: u32) {
    b.node(NodeDesc::processor(inst(t), 0, 2).with_strip(Strip { gain: HostParam::fixed(0.7), pan: None }));
    b.node(NodeDesc::insert(strip(t), 2).with_strip(Strip {
        gain: HostParam::slot(ParamSlot(10 + t), 0.9).automated(curve(&[
            (0, 0.2, 0.0),
            (20_000, 1.0, 0.3),
            (60_000, 0.5, -0.4),
        ])),
        pan: Some(HostParam::fixed(t as f32 / TRACKS as f32 * 2.0 - 1.0)),
    }));
    b.feed(Feed::new(inst(t), strip(t), 2));
    b.param(
        ParamSlot(30 + t),
        strip(t),
        0,
        ParamInfo { rate: Rate::Block, discrete: false, initial: 1.0 },
        Some(curve(&[(0, 1.0, 0.0), (30_000, 0.3, 0.0), (80_000, 0.8, 0.5)])),
    );
}

/// `stateful`: the strips have memory (a seek makes such a node differ from a plain render for a few samples,
/// since its lead state was ahead: only the continuous scripts use them)
fn track_cores(t: u32, stateful: bool) -> Vec<(NodeIndex, Box<NodeCore>)> {
    let source = core(Timeline { freq: 110.0 * (1.0 + f64::from(t) * 0.25), gain: 0.1, noise: t % 2 == 1 });
    let fx = if stateful { core(SmoothGain { gain: 1.0, state: [0.0; 2] }) } else { core(Gain(1.0)) };
    vec![(inst(t), source), (strip(t), fx)]
}

/// The live part: the armed track's instrument, a bus with a send, and the master; `strips(t)` is what stands for
/// track `t`'s strip (the node itself in the plain program, a placeholder in the live one)
fn live_nodes(b: &mut ProgramBuilder) {
    let m = master(b);
    let bus = n(1);
    let live = n(2);
    b.node(NodeDesc::sum(bus, 2));
    b.node(NodeDesc::processor(live, 0, 2).with_strip(Strip { gain: HostParam::fixed(0.6), pan: None }));
    for t in 0..TRACKS {
        b.feed(Feed::new(strip(t), m, 2));
        if t % 2 == 0 {
            b.feed(Feed::new(strip(t), bus, 2).gain(HostParam::fixed(0.3)));
        }
    }
    b.feed(Feed::new(live, m, 2));
    b.feed(Feed::new(live, bus, 2));
    b.feed(Feed::new(bus, m, 2));
}

fn live_cores() -> Vec<(NodeIndex, Box<NodeCore>)> {
    vec![(n(2), core(Sine::new(220.0, 0.2)))]
}

/// The whole project in one builder (what the compiler would make): the live part pins itself live with a MIDI port
/// route on the armed track's instrument
fn project(spec: ProcessSpec, stateful: bool) -> (ProgramBuilder, Vec<(NodeIndex, Box<NodeCore>)>) {
    let mut b = ProgramBuilder::new(ProgramGen(1), spec, &limits(0), tempo(120));
    b.transport(transport());
    live_nodes(&mut b);
    b.port(PortRoute { port: PortIndex(1), channel: None, node: n(2), fixed_velocity: None });
    let mut cores = live_cores();
    for t in 0..TRACKS {
        track_nodes(&mut b, t);
        cores.extend(track_cores(t, stateful));
    }
    (b, cores)
}

fn plain_program(stateful: bool) -> (Box<Program>, Vec<(NodeIndex, Box<NodeCore>)>) {
    let (b, cores) = project(spec(), stateful);
    (b.build().expect("plain program"), cores)
}

/// Two engines: the live one (a driven `Dummy`) and the lead one
struct Pair {
    control: EngineControl,
    dummy: Dummy,
    lead: LeadEngine,
    epoch: u64,
    consumed: usize,
}

fn pair(block: usize, workers: usize, stateful: bool) -> Pair {
    install_panic_hook();
    let config = LeadConfig::from_millis(RATE, 200, block);
    let mut lead = lead_engine(spec(), limits(workers), RenderThreads::default(), config);
    let mut rings = LeadRings::new(config.capacity());
    let (builder, cores) = project(spec(), stateful);
    let split = builder.split(&mut rings, lead.spec());
    let lead_nodes: std::collections::HashSet<NodeIndex> = split.lead_nodes.iter().copied().collect();
    assert_eq!(lead_nodes.len(), 2 * TRACKS as usize, "every track is anticipated, nothing else");
    let (mut lead_cores, mut live_cores) = (Vec::new(), Vec::new());
    for (node, c) in cores {
        if lead_nodes.contains(&node) { lead_cores.push((node, c)) } else { live_cores.push((node, c)) }
    }
    install_new(lead.control(), split.lead.expect("a lead program").build().expect("lead program"), lead_cores);
    let (mut control, renderer) = engine_with(spec(), limits(workers), checked_threads());
    install_new(&mut control, split.live.build().expect("live program"), live_cores);
    Pair { control, dummy: Dummy::new(renderer, 2, 2), lead, epoch: 0, consumed: 0 }
}

impl Pair {
    /// A transport command goes to the lead engine first and to the live engine once the rings hold the new epoch
    fn send(&mut self, make: impl Fn() -> Command) {
        self.lead.send(make()).ok().expect("lead command");
        self.epoch += 1;
        let until = Instant::now() + PATIENCE;
        while !self.lead.primed(self.epoch, PRIME) {
            assert!(Instant::now() < until, "the lead engine never primed epoch {}", self.epoch);
            std::thread::sleep(Duration::from_micros(200));
        }
        self.control.commands().send(make()).ok().expect("live command");
        self.consumed = 0;
    }

    fn render(&mut self, total: usize, size: usize) -> Vec<Vec<f32>> {
        let mut out = vec![Vec::with_capacity(total); 2];
        let mut done = 0;
        while done < total {
            let n = size.min(total - done);
            let until = Instant::now() + PATIENCE;
            while !self.lead.primed(self.epoch, self.consumed + n) {
                assert!(Instant::now() < until, "the lead engine fell behind");
                std::thread::sleep(Duration::from_micros(100));
            }
            block(&mut self.dummy, n);
            self.consumed += n;
            for (o, c) in out.iter_mut().zip(self.dummy.outputs()) {
                o.extend_from_slice(&c[..n]);
            }
            done += n;
        }
        out
    }

    fn underruns(&mut self) -> u64 {
        let mut frames = 0;
        self.control.events(|e| {
            if let Telemetry::LeadUnderrun { frames: f, .. } = e {
                frames += u64::from(f);
            }
        });
        frames
    }
}

/// The script both runs follow: play, wrap the loop, seek, stop (tails), play again, seek during playback
#[derive(Clone, Copy)]
enum Script {
    /// Play, wrap the loop, seek, stop, restart: every transport command flushes the lead ring
    Flush,
    /// Play and let the loop wrap three times: nothing flushes
    Continuous,
}

fn run_script(
    which: Script,
    size: usize,
    mut cmd: impl FnMut(&dyn Fn() -> Command),
    mut render: impl FnMut(usize, usize) -> Vec<Vec<f32>>,
) -> Vec<Vec<f32>> {
    let mut all = vec![Vec::new(), Vec::new()];
    let mut push = |o: Vec<Vec<f32>>| {
        for (a, b) in all.iter_mut().zip(o) {
            a.extend(b);
        }
    };
    // The start of the first epoch: both engines have their programs by then
    cmd(&|| Command::Locate { sample: 0 });
    push(render(7_000, size));
    cmd(&|| Command::Play);
    if matches!(which, Script::Continuous) {
        push(render(180_000, size));
        return all;
    }
    push(render(100_000, size));
    cmd(&|| Command::Locate { sample: 30_000 });
    push(render(50_000, size));
    cmd(&|| Command::Stop);
    push(render(30_000, size));
    cmd(&|| Command::Locate { sample: 5_000 });
    cmd(&|| Command::Play);
    push(render(40_000, size));
    all
}

fn plain(size: usize, stateful: bool, script: Script) -> Vec<Vec<f32>> {
    let (mut control, mut dummy) = make(0);
    let (p, cores) = plain_program(stateful);
    install_new(&mut control, p, cores);
    let control = std::cell::RefCell::new(control);
    let dummy = std::cell::RefCell::new(&mut dummy);
    run_script(
        script,
        size,
        |c| control.borrow_mut().commands().send(c()).ok().expect("command"),
        |total, size| render(&mut dummy.borrow_mut(), total, size),
    )
}

fn split(size: usize, block: usize, workers: usize, stateful: bool, script: Script) -> (Vec<Vec<f32>>, u64) {
    let p = std::cell::RefCell::new(pair(block, workers, stateful));
    let out = run_script(script, size, |c| p.borrow_mut().send(c), |total, size| p.borrow_mut().render(total, size));
    let lost = p.borrow_mut().underruns();
    (out, lost)
}

fn bits(o: &[Vec<f32>]) -> Vec<Vec<u32>> {
    o.iter().map(|c| c.iter().map(|x| x.to_bits()).collect()).collect()
}

fn first_difference(a: &[Vec<f32>], b: &[Vec<f32>]) -> Option<(usize, usize)> {
    for (ch, (x, y)) in a.iter().zip(b).enumerate() {
        if let Some(i) = x.iter().zip(y).position(|(p, q)| p.to_bits() != q.to_bits()) {
            return Some((ch, i));
        }
    }
    None
}

/// The whole point: anticipation changes nothing in the sound (every block size of the live engine against every
/// block of the lead engine). `Flush`: seeks, a loop wrap, a stop and a restart, with timeline-driven sources (a
/// flush drops the frames the lead engine had rendered ahead, so a source with free-running state would be that far
/// ahead of the plain render: declared in the design). `Continuous`: nothing is flushed, and the strips have memory
#[test]
fn the_anticipated_render_is_bit_identical_to_the_plain_one() {
    for (script, stateful) in [(Script::Flush, false), (Script::Continuous, true)] {
        let reference = plain(1024, stateful, script);
        assert!(peak(&reference[0]) > 0.05, "the reference is not silent");
        for size in [32, 64, 100, 441, 1024] {
            assert_eq!(
                first_difference(&reference, &plain(size, stateful, script)),
                None,
                "the plain render changes with block {size}"
            );
            for block in [1024, 2048, 4096] {
                let (out, lost) = split(size, block, 0, stateful, script);
                assert_eq!(lost, 0, "underruns with live block {size}, lead block {block}");
                assert_eq!(
                    first_difference(&reference, &out),
                    None,
                    "live block {size}, lead block {block}: the anticipated render differs from the plain one"
                );
                assert_eq!(bits(&reference), bits(&out));
            }
        }
    }
}

/// With workers in both engines (the multicore path) the result is the same
#[test]
fn workers_in_both_engines_change_nothing() {
    let reference = plain(256, true, Script::Continuous);
    let (out, lost) = split(256, 2048, 3, true, Script::Continuous);
    assert_eq!(lost, 0);
    assert_eq!(first_difference(&reference, &out), None);
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, b| a.max(b.abs()))
}

/// A seek or a stop while the transport plays is a flush and a re-prime, never a stale frame: after a locate the
/// first frames are those of the new position (the identity test shows it bit for bit); here, the cost of the
/// start is bounded and no frame of the old epoch is heard
#[test]
fn a_seek_flushes_and_the_start_is_primed_quickly() {
    let mut p = pair(2048, 0, false);
    p.send(|| Command::Play);
    let _ = p.render(48_000, 256);
    let started = Instant::now();
    p.send(|| Command::Locate { sample: 20_000 });
    let primed_in = started.elapsed();
    let out = p.render(4_096, 256);
    assert!(peak(&out[0]) > 0.0);
    assert_eq!(p.underruns(), 0);
    assert!(primed_in < Duration::from_secs(2), "priming took {primed_in:?}");
    eprintln!("seek priming: {primed_in:?}");
}

/// A parameter written to an anticipated node is heard within the anticipation (the lead engine is that far ahead),
/// not before the rings' backlog has played
#[test]
fn a_parameter_edit_on_an_anticipated_node_is_heard_within_the_anticipation() {
    install_panic_hook();
    let lead_block = 1024;
    let config = LeadConfig::from_millis(RATE, 200, lead_block);
    let mut lead = lead_engine(spec(), limits(0), RenderThreads::default(), config);
    let (writer, reader) = lead.link(2);
    let lead_spec = ProcessSpec { max_block: lead_block, ..spec() };
    let mut b = ProgramBuilder::new(ProgramGen(1), lead_spec, &limits(0), tempo(120));
    let (src, fx) = (n(1), n(2));
    b.node(NodeDesc::processor(src, 0, 2));
    b.node(NodeDesc::insert(fx, 2));
    b.feed(Feed::new(src, fx, 2));
    b.param(ParamSlot(3), fx, 0, ParamInfo { rate: Rate::Sample, discrete: false, initial: 1.0 }, None);
    b.lead_output(fx, writer);
    install_new(lead.control(), b.build().unwrap(), vec![(src, core(Constant(1.0))), (fx, core(Gain(1.0)))]);

    let (mut control, renderer) = engine_with(spec(), limits(0), checked_threads());
    let mut b = ProgramBuilder::new(ProgramGen(1), spec(), &limits(0), tempo(120));
    let m = master(&mut b);
    b.node(NodeDesc::sum(fx, 2));
    b.lead_input(fx, reader);
    b.feed(Feed::new(fx, m, 2));
    install_new(&mut control, b.build().unwrap(), vec![]);
    let mut dummy = Dummy::new(renderer, 0, 2);

    let mut consumed = 0usize;
    let mut heard = |lead: &LeadEngine, d: &mut Dummy, frames: usize| {
        let mut v = Vec::new();
        let mut done = 0;
        while done < frames {
            let k = 128.min(frames - done);
            let until = Instant::now() + PATIENCE;
            while !lead.primed(0, consumed + k) && Instant::now() < until {
                std::thread::sleep(Duration::from_micros(200));
            }
            block(d, k);
            consumed += k;
            v.extend_from_slice(&d.outputs()[0][..k]);
            done += k;
        }
        v
    };
    // Wait until the lead thread has read the install and rendered at least one block.
    // Before that, primed() is true trivially and the ring is still empty.
    let until = Instant::now() + PATIENCE;
    while lead.blocks() == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_micros(200));
    }
    assert!(lead.blocks() > 0, "the lead engine never rendered after the install");
    // The lead engine is already ahead: the ring holds about the anticipation
    let before = heard(&lead, &mut dummy, 4_800);
    assert!(before.iter().all(|x| *x == 1.0));
    lead.control().param_write(ParamSlot(3), 0.5);
    let mut at = None;
    let mut played = 0usize;
    while at.is_none() && played < 4 * 9_600 {
        let v = heard(&lead, &mut dummy, 128);
        if let Some(k) = v.iter().position(|x| *x != 1.0) {
            at = Some(played + k);
        }
        played += 128;
    }
    let at = at.expect("the edit was never heard");
    let bound = config.anticipation + 2 * lead_block;
    eprintln!(
        "parameter edit heard after {at} frames ({:.0} ms); bound {bound} frames",
        at as f64 * 1000.0 / f64::from(RATE)
    );
    assert!(at <= bound, "heard after {at} frames, the bound is {bound}");
    assert!(dummy.outputs()[0].iter().all(|x| x.is_finite()));
}

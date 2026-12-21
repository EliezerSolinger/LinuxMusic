//! The lead thread parks while there is no lead ring (`anticipate.rs`, `run`): a ring made later must start where the
//! transport is. Stopped: the first block starts at the located sample. Playing: it starts at the located sample plus
//! the frames the transport has moved since Play (the live engine is paced by the device, so this is the playhead).
#![cfg(not(loom))]

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

use std::time::{Duration, Instant};

use common::*;
use lm_render::*;

/// The lead engine's own pool is not under test: the ring is read with a bounded wait
const PATIENCE: Duration = Duration::from_secs(20);
const BLOCK: usize = 1024;

/// Writes the transport position of each frame: a sample of the output says where the playhead was when it was rendered
struct Stamp;

impl Processor for Stamp {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let pos = cx.transport.position;
        for ch in 0..cx.buffers.outputs() {
            let out = cx.buffers.output(ch);
            for (k, x) in out.iter_mut().enumerate().take(cx.frames) {
                *x = (pos + k as i64) as f32;
            }
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A lead engine whose program has no ring yet (no boundary node): nothing it renders can be read
fn lead_without_ring() -> LeadEngine {
    install_panic_hook();
    let config = LeadConfig::from_millis(RATE, 200, BLOCK);
    let mut lead = lead_engine(spec(), limits(0), RenderThreads::default(), config);
    let mut b = ProgramBuilder::new(ProgramGen(1), lead.spec(), &limits(0), tempo(120));
    b.node(NodeDesc::processor(n(1), 0, 2));
    install_new(lead.control(), b.build().expect("lead program"), vec![(n(1), core(Stamp))]);
    lead
}

/// Installs the same node with a ring, waits for its first block, then reads it in the epoch the lead is in. The
/// epoch is the newest one the engine reports (`primed(e, 0)` holds for every `e` up to it)
fn ring_later(lead: &mut LeadEngine) -> Vec<f32> {
    let (writer, reader) = lead.link(2);
    let mut b = ProgramBuilder::new(ProgramGen(2), lead.spec(), &limits(0), tempo(120));
    b.node(NodeDesc::processor(n(1), 0, 2));
    b.lead_output(n(1), writer);
    install_new(lead.control(), b.build().expect("lead program with a ring"), vec![(n(1), core(Stamp))]);
    let until = Instant::now() + PATIENCE;
    while !lead.primed(0, BLOCK) || !reader.flowing() {
        assert!(
            Instant::now() < until,
            "the lead engine never rendered into the new ring (blocks {}, primed(0,0) {}, flowing {}, queued {})",
            lead.blocks(),
            lead.primed(0, 0),
            reader.flowing(),
            lead.queued()
        );
        std::thread::sleep(Duration::from_micros(200));
    }
    let epoch = (0..=64u64).filter(|e| lead.primed(*e, 0)).max().expect("an epoch");
    let mut buf = vec![0.0f32; 2 * BLOCK];
    let missing = reader.read(epoch, BLOCK, &mut buf, |c| c * BLOCK);
    assert_eq!(missing, 0, "the ring had no frames of epoch {epoch}");
    buf[..BLOCK].to_vec()
}

/// Stopped: a Locate with no ring for 50 ms, then the ring. The first block starts at the located sample
#[test]
fn ring_created_while_stopped_starts_at_the_located_sample() {
    const LOCATE: i64 = 96_000;
    let mut lead = lead_without_ring();
    lead.send(Command::Locate { sample: LOCATE }).ok().expect("locate");
    std::thread::sleep(Duration::from_millis(50));
    let first = ring_later(&mut lead);
    eprintln!("stopped: first frame {}, located at {LOCATE}", first[0]);
    assert_eq!(first[0], LOCATE as f32, "the first block starts at {} but the transport is at {LOCATE}", first[0]);
    for (k, x) in first.iter().enumerate() {
        assert_eq!(*x, (LOCATE + k as i64) as f32, "frame {k} is not in sequence");
    }
}

/// Playing: a Locate and Play with no ring for 50 ms, then the ring. The first block starts where the transport
/// is: the located sample plus the frames played since Play (within one block of the moment the ring was read)
#[test]
fn ring_created_while_playing_starts_at_the_transport_position() {
    const LOCATE: i64 = 96_000;
    let mut lead = lead_without_ring();
    lead.send(Command::Locate { sample: LOCATE }).ok().expect("locate");
    lead.send(Command::Play).ok().expect("play");
    let played = Instant::now();
    std::thread::sleep(Duration::from_millis(50));
    // Frames the transport has moved by the time the ring is made (at least 50 ms at the device's rate)
    let slept = (played.elapsed().as_secs_f64() * f64::from(RATE)) as i64;
    let first = ring_later(&mut lead);
    let elapsed = (played.elapsed().as_secs_f64() * f64::from(RATE)) as i64;
    let at = first[0] as i64;
    let moved = at - LOCATE;
    eprintln!("playing: first frame {at}, located at {LOCATE}, moved {moved}, slept {slept}, elapsed {elapsed}");
    assert!(
        moved >= slept - 1,
        "the first block starts {moved} frames after the Locate, but the transport had moved at least {slept}"
    );
    assert!(
        moved <= elapsed + BLOCK as i64,
        "the first block starts {moved} frames after the Locate, the transport had moved about {elapsed}"
    );
}

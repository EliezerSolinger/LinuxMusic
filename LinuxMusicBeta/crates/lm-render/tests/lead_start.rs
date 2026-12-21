//! Latency of the lead thread from a stopped transport with full rings: time from `Play` (or `Locate`) until the
//! lead engine has primed the new epoch. Guards the idle park of the "no room in the ring" branch: a stopped thread
//! that sleeps must still start at once when a transport command arrives (`send` unparks it).
#![cfg(not(loom))]

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

use std::time::{Duration, Instant};

use common::*;
use lm_render::*;

const PATIENCE: Duration = Duration::from_secs(20);
const BLOCK: usize = 1024;

struct Stamp;

impl Processor for Stamp {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let pos = cx.transport.position;
        for ch in 0..cx.buffers.outputs() {
            for (k, x) in cx.buffers.output(ch).iter_mut().enumerate().take(cx.frames) {
                *x = (pos + k as i64) as f32;
            }
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn newest_epoch(lead: &LeadEngine) -> u64 {
    (0..=4096u64).filter(|e| lead.primed(*e, 0)).max().expect("an epoch")
}

#[test]
fn play_from_stopped_with_full_ring_is_primed_quickly() {
    install_panic_hook();
    let config = LeadConfig::from_millis(RATE, 200, BLOCK);
    let mut lead = lead_engine(spec(), limits(0), RenderThreads::default(), config);
    let (writer, reader) = lead.link(2);
    let mut b = ProgramBuilder::new(ProgramGen(1), lead.spec(), &limits(0), tempo(120));
    b.node(NodeDesc::processor(n(1), 0, 2));
    b.lead_output(n(1), writer);
    install_new(lead.control(), b.build().expect("program"), vec![(n(1), core(Stamp))]);
    // Wait until the ring is full and nothing reads it: the "no room" branch
    let until = Instant::now() + PATIENCE;
    while lead.queued() < config.anticipation || !reader.flowing() {
        assert!(Instant::now() < until, "the ring never filled");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut times = Vec::new();
    for i in 0..30 {
        // Let the thread settle into its idle wait
        std::thread::sleep(Duration::from_millis(150));
        let e0 = newest_epoch(&lead);
        let t = Instant::now();
        let cmd = if i % 2 == 0 { Command::Play } else { Command::Stop };
        lead.send(cmd).ok().expect("send");
        while !lead.primed(e0 + 1, BLOCK) {
            assert!(t.elapsed() < PATIENCE, "never primed after the command");
            std::hint::spin_loop();
        }
        times.push(t.elapsed());
    }
    times.sort();
    eprintln!("LEAD_START median {:?} p90 {:?} max {:?}", times[15], times[27], times[29]);
    assert!(times[29] < Duration::from_millis(100), "start latency {:?}", times[29]);
}

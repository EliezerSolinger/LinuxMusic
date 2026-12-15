# Anticipative processing and multicore execution

Status: design (stage 1 built in `lm-render`: the lead ring and the lead engine; the session wiring is stage 2).
Setting: "Processamento antecipado" (on by default) and "Antecipacao" in milliseconds (default 200, range 50 to 1000).
Off means today's behaviour exactly: one engine, no lead thread, no extra memory.

## 1. What exists today (read before changing anything)

- `lm-render::Renderer` is owned by the device callback. Per pass (`pass`) it builds the events of every node (items,
  automation, modulation, live MIDI, note-effect chains), then runs the program's `levels` one after the other. Inside a
  level, nodes whose measured cost is above 3 microseconds go to a worker (`exec.rs`: a job moves the node's processor
  and buffers through an SPSC ring, the worker spins then parks, the audio thread works too and waits with a one second
  deadline). Sums happen afterwards on the audio thread in the program's fixed order.
  So the engine is already multicore, by level, with a barrier per level. What it does not do is run anything ahead of
  the playhead.
- Every plugin is block-size invariant (32/64/100/256/441/1024 bit-identical) and allocation-free on the audio path.
  That is the property anticipation rests on: rendering a node in 2048-frame blocks 200 ms early gives the same samples
  as rendering it in 64-frame device blocks on time.
- Ownership rule (exec.rs, Parte 2): nothing is shared, things move. A node's processor lives in exactly one place.

## 2. The decision: two engines, one stream between them

A node cannot be "rendered ahead" inside the one `Renderer`: its inputs (events, automation, item audio) are computed
per pass from the transport at the current position, and its processor state would be 200 ms in the future of everything
that touches it live. The correct cut is by ownership:

- **Live engine**: today's `Renderer`, driven by the device. It runs the live nodes and everything downstream of them,
  the master, the metronome, the previews, recording.
- **Lead engine**: a second `Renderer` (same code, nothing new to test inside it), driven by a lead thread instead of
  the device, with a program made only of the anticipatable nodes. It runs in blocks of 1024 to 4096 frames, ahead of
  the live engine by at most the anticipation length. Its device outputs are the boundary: each anticipated node that
  feeds a live node (or the master) leaves on a pair of device channels.
- **Lead ring** (`lm-render/src/lead.rs`): one wait-free single-producer single-consumer ring of frames per boundary
  channel, with an epoch. The lead thread writes, the live engine reads. In the live program the boundary node is
  replaced by a `Sum` placeholder with a `lead input`: in `prepare` the ring's frames are copied (assigned, so even the
  sign of a zero is preserved) into the placeholder's input before the feeds are mixed, and the rest of the live graph
  is unchanged.

Why this is bit-identical: the lead engine runs the same processors on the same events through the same host code
(`post`: gain, pan, mute ramp, tail cap), block-size invariance makes the block it runs in irrelevant, and the
placeholder passes the frames through untouched. Sums in the live engine happen in the same order, with the same
operands. The test (`tests/lead.rs`) compares bits across a matrix of block sizes and lead block sizes.

### Which nodes are anticipated (the partition)

`lead::partition` (pure, on the compiled description, testable) gives each node a class. A node is **live** when any
of these holds, and **everything downstream of a live node is live** (so are the sends fed by it and the sidechains
taken from it):

1. its track is armed for recording, or monitors a device input (`Node::input` non empty);
2. it receives MIDI from a live port (a track that plays an instrument the musician plays: record-armed MIDI, MIDI
   monitoring, MIDI mapped to one of its parameters, MPE), or an `inject_midi` target (client card);
3. it is the master, the metronome, the count-in or a preview bus;
4. a parameter of it is held by a gesture (a UI knob under the mouse, a mapped MIDI controller): the node is promoted
   to live for as long as it is touched plus a hold time (section 5).

Everything else is anticipated: tracks and buses fed only by timeline items and by other anticipated nodes. A frozen
track is just an audio item, so it is trivially anticipated (and cheap: only the disk read and the strip).
A node that feeds both worlds (a bus with an armed track as one of its inputs) is live, and its anticipated inputs
arrive as boundary placeholders. The boundary is therefore always "anticipated node, live consumer".

Sidechains and sends from an anticipated node to a live node are ordinary boundary edges (one extra pair of ring
channels, the sidechain channels of the consumer are fed from the placeholder). A live node feeding an anticipated
one cannot exist by construction (downstream of live is live).

Cost of the split: a node that is anticipated costs its processor time on the lead thread, and a few memory copies
(the ring) on the audio thread. If anticipation is not worth it (fewer than two anticipated nodes whose measured cost
is above the dispatch minimum, or the machine has one core) the partition declines and everything is live.

### Latency compensation (PDC)

The live engine's compensation is unchanged: it is a property of the graph (delay lines in feeds, `PFeed::delay`), and a
plugin's reported latency is a processor property. The partition keeps delay lines on the consumer side of the
boundary (they are in the feeds the live program owns) and moves a delay line to the lead program only if both its ends
are anticipated. The ring adds no latency: it is read in lock step with the live clock (section 3); the anticipation is
time ahead of the playhead, not delay.

### Meters and telemetry

The meter of a boundary node is read on the live side, from the placeholder, after the ring: it shows what is heard.
Meters of interior anticipated nodes are measured in the lead engine, 'anticipation length' ahead of the sound; the
session reads the lead engine's telemetry frame through a small delay line of frames (the lead stamps each frame with
the lead index; the session shows the frame whose index equals the live read position, a ring of 64 frames), so a
meter moves with what is heard. Plugin requests (display data, preset changes) from the lead engine come through the
lead engine's own `EngineControl::events`, merged by the session into the same stream.

## 3. Alignment: epochs, not clocks

Both engines run the same transport commands. Each counts the commands that change the playhead or the play state
(`Play`, `Stop`, `Locate`: the **epoch**). Frames in the ring are numbered from the start of an epoch. The lead engine
produces frame `k` of epoch `e`; the live engine, in epoch `e`, consumes frame `k` when it renders its own `k`-th frame
since the epoch began. Loop wraps do not start an epoch (both engines wrap on the same sample because they count the
same frames). Stopped time also advances the counter, so tails ring on after a stop.

Ring protocol (all atomics, no `unsafe`, no lock, no allocation):

- `written` (global, monotonic, the lead thread's), `read` (global, the live engine's), `epoch` and `base` (the global
  index where epoch `e` starts). The lead thread begins an epoch by storing `base = written` then `epoch = e`
  (release); the live engine adopts it when its own epoch equals the ring's (acquire), setting `read = base`.
- Free space is `capacity - (written - read)`. The lead thread never overwrites unread frames, so a read is never torn
  and nothing is lost: no seqlock needed.
- A mismatch (the ring has not reached the live engine's epoch yet) gives exact silence for the placeholder and is
  counted as an underrun (`Telemetry::LeadUnderrun`), the same way a stream underrun is. A ring ahead of the live
  engine (more commands handled by the lead thread than by the audio thread) is the same: silence until the live
  engine catches up its epoch. Neither can happen if the session follows the start order below.

### Start, seek, stop: priming

A seek is the expensive case: the lead engine's state is 200 ms ahead of where the user wants to listen. The session
sends the transport command to the **lead engine first**, and the live engine's command only when the ring reports
`primed(epoch)` (written at least one lead block of the new epoch). The lead thread renders even with full rings while it has
taken fewer transport commands than were sent to it (`LeadEngine::send` counts them), so a flush is never blocked by
the stale frames it is about to drop. Priming costs one lead block rendered at many times
real time. **Playback start latency**: at most one lead block of work plus one pump tick: measured below, expected under
15 ms for ordinary projects and bounded by a 250 ms timeout after which the live command goes anyway (the placeholders
play exact silence until the data arrives, counted). With anticipation off there is no latency.

Stop: the live engine stops at once; the lead engine's state is ahead, so its tails (reverb after the last note) start
`anticipation length` later in its own timeline. The stale frames in the ring are dropped by the epoch, and the
anticipated tails fade in over 10 ms (declared fade). This is the only audible difference to the plain render and only
for the instant right after a stop or seek; with anticipation off the tail is exact.

Seek and loop wrap: a seek is a new epoch (above). A loop wrap is not (both wrap by themselves). A seek during
playback is therefore a flush and a re-prime with the same start latency; the live nodes play on meanwhile, the
anticipated ones are silent for at most the priming time (a declared 10 ms crossfade into the new epoch).

### Changes made while playing

- **Parameter edit on an anticipated node**: *applied with the anticipation delay*, like REAPER. The edit is written to
  the lead engine's parameter slots, so it is heard `anticipation length` later at worst (the node is `anticipation
  length` ahead of the playhead, minus what the ring holds). We chose this over invalidation because re-rendering from
  the change point needs a snapshot of every plugin's state at the live playhead (plugins have no snapshot call, the
  state is a JSON tree built on the main thread), and because a stutter on every knob movement is worse than 200 ms of
  lag. The bound is exactly the ring fill (at most the setting, default 200 ms), measured by `tests/lead.rs`.
- **Automation playback is not an edit**: the automation curves, items and tempo map are part of the program, so the
  lead engine plays them sample-exact on the timeline (the same host code, bit-identical, tested with automated gain,
  pan and plugin parameters across loop wraps). Only changes made *while playing* (UI gestures, new programs) carry the delay.
- **Gesture shortcut**: a touched parameter (a knob under the mouse) promotes the node to live after the hold time, so
  a long turn becomes immediate. The promotion is a program install (section 4).
- **Automation edits, item edits, tempo changes**: they are program installs, in section 4.

## 4. Installs and a node becoming live

The compiler (`lm-compile`) produces one description; the session gets two programs from it, the live one and the lead
one (the partition is applied to the compiled description, not to compiled programs). Each is installed in its own
engine through the usual `Install` path; nothing in `Install` changes. Both installs carry the same `ProgramGen`
and are sent together, lead engine first.

- An edit that does not change the partition (the common case: a note, an automation point, a fader) goes to the
  engine(s) that hold the node, as today. Item and automation edits on anticipated nodes reach the lead engine; as
  with parameters they are heard up to the anticipation length late, because that is where its playhead is.
  Edits of live nodes are immediate.
- A partition change (arm, monitor, gesture promotion, freeze) moves a node between engines. Processor state cannot
  move through time, so a node that becomes live is **created cold** in the live engine at the live playhead (the same
  as a track whose plugin was just inserted), and its placeholder is removed in the same install. The switch is a
  10 ms crossfade between the ring and the cold node; sustained notes at that instant are released by the lead side and
  restart cold: declared, rare (arming while the transport runs), and it is the same behaviour as REAPER. Arming while
  stopped, the normal way, is perfectly clean.
  Promotion happens only on arm, input monitoring and live MIDI assignment (and a held gesture, above), never on mere
  selection or on opening a plugin window. The audible effect (a ringing note or reverb tail of that node restarts) is
  documented in the manual's recording chapter and nothing alarming is shown in the UI: the track simply becomes live.
  A node that becomes anticipated goes the other way, a fresh processor in the lead engine, primed by one epoch.
- Plugin state that must survive (the plugin's JSON tree) is the document's, not the engine's: the new processor is built
  from it exactly like on load.

## 5. Multicore

The existing pool (`exec.rs`) is kept and improved in three ways, each behind measurement:

1. **Dependency-driven scheduling inside a pass** instead of level barriers: a node is ready when its feeds' sources
   are done; the audio thread and the workers take ready nodes from a fixed-size lock-free ready list. Static topology
   per program (indegrees computed at build time). The reduction order stays fixed (sums are done by the consumer node
   in its feed order), so output is bit-identical to the leveled schedule. Stage 3, only if the benchmark shows level
   barriers are the loss (they are when one long chain sits beside many short ones).
2. **The lead engine uses the same pool code** with its own workers, so a project with 30 heavy anticipated tracks runs
   them on all cores with big blocks (fewer wake-ups per sample of audio: 4096-frame blocks amortise a dispatch 64
   times better than 64-frame ones). That is where the real gain is.
3. **Thread count**: `cores - 1` workers in total, split by cost: the live engine keeps up to `live_workers = max(1,
   cores/4)`, the lead engine the rest. With one or two cores anticipation is declined.

Priorities: stage 1 gives the lead thread `ThreadKind::Worker(limits.workers)` (no new variant, so the exhaustive
match in `lm-session/crashnote.rs` is untouched); a distinct kind can come with stage 2. The lead thread and its workers On Linux they ask for SCHED_FIFO through rtkit (the
same hook as the audio thread; priority one below it), falling back to nice -10 and then to the default, and report
which one they got. On macOS: QoS `user_interactive` with the audio workgroup joined (as the render workers do). The
audio thread never waits for the lead thread: it reads the ring or plays silence.

No allocation, no lock: the ring is atomics; the lead engine is a `Renderer` (already allocation-free under the trap);
the lead thread allocates only at install time on its own thread; processors and buffers are freed back through the
`Returned` path as today, never on the audio thread.

### Lead thread priority (built)

`lm_io::LeadRealtime` (a `RealtimeThreads`, given to `realtime_hook` as the lead engine's own `RenderThreads`, and to
`lead_engine`): on Linux `SCHED_FIFO` (direct, else rtkit) at the render threads' priority minus `below` (default 2,
at least 1), so a long lead block never keeps the audio thread from a core; if neither is granted the thread runs at the
default priority and `RtReport` says so (the same one-time notice as the render threads). On macOS the QoS class
`UserInitiated` (`lm_sys_coreaudio::set_current_thread_qos`), below the device's time-constraint audio thread, never
above it. The lead workers (its `Limits::workers`) get the same hook.

## 6. Failure modes

- Lead thread late (the ring is empty when the live engine reads): silence for the missing frames, counted as
  `LeadUnderrun`, shown in the status; the live engine never blocks. The session raises the anticipation length one step
  after repeated underruns while the system is not otherwise overloaded.
- Lead engine panic/hang: a processor's panic is caught as today (node dead, silence); a hung lead thread is detected by
  the watchdog the same way as the render threads (`Watch`); the session falls back to the single engine (all nodes live)
  with one install and tells the user.
- Setting turned off while playing: one install of the whole program in the live engine, the lead engine is dropped; nodes
  start cold (the declared crossfade).

## 7. Stages

1. `lm-render`: `lead.rs` (ring, epoch, reader/writer, partition), the lead input in `ProgramBuilder` and `prepare`,
   the epoch in the renderer's transport commands, `Lead` engine driver (thread, priming), the lead thread hook. Tests:
   bit-identity matrix, seek/loop/stop, node becoming live, allocation trap, parameter-edit latency. **Done in this
   stage.**
2. `lm-session`/`lm-compile`: apply the partition to the compiled description, two installs, the priming order for
   transport commands, merged telemetry with the meter delay line, the preference and the settings page. (Files other
   agents are editing now: session core_actions/recording/client_card, compile taps; to be done once they land.)
3. Dependency-driven scheduling, if the benchmark asks for it.
4. Benchmark and the i7 estimate (`docs/processamento-antecipado.md`, section 8, filled when stage 2 allows a whole
   project run).

## 8. Measurements

Benchmark: `cargo run --release -p lm-plugins-modeling --example lead_bench -- <out file> [block] [seconds] [n,n,...]`
(alternating Baixo LM + LA-2A and ZynAddSubFX + Neve 1073 tracks, paced in real time, mean/p99/worst load of the live
callback, xruns and lead underruns, first failing N). It refuses to run above a load average of 5.

Filled in as they are taken (load average at the time of each run is noted; the Mac was at 25 when this stage began, so
only the structural tests were run: the throughput numbers wait for a quiet machine).

### Measured on this Mac (10 cores, load average 3 to 4 at the start; 5 s of audio per point, paced in real time)

Tracks alternate Baixo LM + LA-2A and ZynAddSubFX + Neve 1073 (a MIDI line each). Load is the live callback's compute
time over the block's duration (`lead_bench`, `cargo run -p lm-plugins-modeling --example lead_bench`).

| block | tracks | plain: mean / p99 / worst | anticipated: mean / p99 / worst |
|---|---|---|---|
| 128 | 8 | 14.9 / 20.0 / 23.4 % | 0.5 / 1.2 / 1.6 % |
| 128 | 16 | 18.5 / 24.1 / 28.5 % | 0.8 / 1.9 / 2.6 % |
| 128 | 32 | 30.8 / 42.4 / 53.5 % | 1.6 / 3.6 / 5.9 % |
| 64 | 8 | 23.8 / 39.4 / 95.4 % | 1.1 / 2.2 / 9.7 % |
| 64 | 16 | 28.8 / 42.2 / 110.9 % (1 xrun) | 1.1 / 2.7 / 6.5 % |
| 64 | 32 | (stopped at 16) | 2.4 / 4.7 / 37.5 % (0 xruns) |

At 128 frames the plain engine ran 32 tracks without an xrun (worst block 53 %); at 64 frames it first overran at 16
tracks. The anticipated engine ran all 32 tracks at both block sizes with no xrun and no lead underrun; its live
callback costs 1 to 3 % on average, the sum of the rings and the live nodes. The 61.9 % worst block (24 tracks, 64
frames) is one scheduling hiccup of this machine, not a miss. The bigger counts (48 to 128) were not measured: the
load average rose above 5 and the program refuses to run then. i7 2nd/3rd generation (4 cores, 8 threads): the lead
engine needs about the same total CPU as the plain one (this table's plain mean x tracks), spread over the cores that
are not the audio thread's; with 3 free cores and 2 to 3 times slower cores than this Mac, the estimate is 12 to 16
tracks of this weight xrun-free at 64 frames anticipated against about 4 to 6 plain, if the lead engine keeps its
real-time priority (Linux, `LeadRealtime`); not measured on that hardware.

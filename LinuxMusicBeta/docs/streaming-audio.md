# Audio streaming between server and client (`lm-netaudio`)

Status: designed and implemented 15/12 (crates `lm-netaudio` and `lm-sys-opus`). This is the explicit exception to
I-20.4's "Ouvir remotamente: não há": the user decided the client's card can be heard and played.

Target machines: client = AMD E1-1200 (2 Bobcat cores at 1.4 GHz, no SSE4.1/AVX), Linux, ALSA; server = Intel i7 2nd/3rd
generation, Linux. Networks, in the order of the work: wired LAN, Wi-Fi, the internet through an SSH tunnel. Linux/ALSA
first, macOS second (the code is the same; only the client's device differs). Baseline x86-64 build, no CPU flags.

## 0. The client's card is an extra device; the server's card is the clock

**The server's card is the main one**: monitoring, recording and playback normally happen on it, and it is the engine's
clock. The client's card is an **optional extra device**, used for one thing or another: previewing samples and
presets on the client's headphones, a cue/monitor mix or one track, an occasional input from the client's microphone,
the full mix when away from the studio. It never replaces the server's card.

1. **The client card is a set of extra channels of the engine**, shown in the routing as "Placa do cliente" with its
   output and input channels, assignable like any device channel (master, a cue bus, a track's output, the preview
   channel; an input of a track). With no client connected they show "desconectado" and the project keeps its routing
   (the rule of U12). Order of the work: **(a) preview and cue bus to the client, (b) the full mix, (c) the client's
   input.**
2. **The engine's clock is the server card's.** Each stream is buffered and resampled against it (section 5).
3. **Secondary use tolerates more delay** (defaults, `Network::defaults`): wired LAN 5 ms, Wi-Fi 20 ms, internet 60 ms;
   playing live through the server takes 3 / 12 / 40 ms.
4. A server with no card of its own runs the engine on the Dummy backend and tees as usual; the earlier idea of a
   `RemoteBackend` that renders on the client's clock was dropped (it contradicts the rule above).

### The isolation rule: the client can never disturb the server

What the engine's callback does for the client, and nothing else:

- **Downlink**: `try_push` of the routed channels into a preallocated lock-free ring (`rtrb`). A full ring (client slow,
  network stalled, nobody reading) drops the frames **on the client's side** and counts them; no wait, no lock, no
  retry, no allocation; the work is a copy of `frames x client channels`, fixed by configuration, not by the client's
  health. With no client connected it is a flag check.
- **Uplink**: the engine pops from the uplink's own ring through the playout; an underrun is a fade to silence, never a
  wait.
- **No system call in the callback by default**: the sender thread polls its ring every 1 ms (`WakeMode::Poll`); the
  client's uplink uses `Thread::unpark` (a futex wake, wait-free) for the lowest latency (`WakeMode::Unpark`).
- The network threads (accept, handshake, sender, receiver, control) run at **normal priority** and their CPU is
  bounded: the receiver wakes every 2 ms at most when idle, the sender sleeps when its ring is empty, a datagram
  budget per second (6000 on the server) puts a flooded receiver to sleep 1 ms per excess datagram, at most 4
  handshakes at once, every blocking socket call has a timeout (1 ms writes, 2 ms reads).
- A frozen client: non-blocking-style writes with a bounded backlog (`max_backlog_ms`), drops whole packets beyond it, and
  ends the session after `stall_timeout` (5 s). A hostile client: a bad MAC, session, field or size is counted and
  dropped; nothing in a datagram sizes an allocation or a loop (every count is bounded by the format).
- **The GUI protocol**: the same rule (telemetry sampled from rings and sent by the network thread). Nothing here
  edits `lm-remote`; its server pump already runs on the main thread with the network on its own threads. What to check
  there is listed in section 10.

Verified by `tests/isolation.rs`: the server's card gets the same samples, bit for bit (900 blocks of 128 frames per
scenario), with no client, a client playing, a TCP client that connects and never reads (its session is dropped by the
stall timeout), a client flooding the UDP port and the control port while another plays, and a client that
disconnects and reconnects. The callback's median cost was 3 us for the engine alone, 15 us with a client (the copy),
the largest block 41 us; the stalled client's median was 4 us (619 packets and frames dropped on its side).

## 1. Parts and where they live

| Part | Crate | Notes |
|---|---|---|
| libopus binding | `lm-sys-opus` | safe binding to the system libopus (pkg-config `opus`, >= 1.3), same pattern and safety sheet as `lm-sys-samplerate`. `libopus-dev` / `brew install opus` (already in `ci/system-deps`). |
| streaming | `lm-netaudio` | everything below. Depends on `lm-base`, `lm-render`, `lm-io` (the `DeviceCallback` trait), `lm-sys-samplerate`, `blake3`, and optionally `lm-sys-opus` |

**Opus is optional at build time** (cargo feature `opus`, default on). Without it (a machine with no libopus: the build of
`lm-sys-opus` fails with the install hint, so build `lm-netaudio` with `--no-default-features`) only the PCM and lossless
codecs exist, a request for Opus is refused (`netaudio.opus.unavailable`) and the `Internet` defaults use lossless.
Nothing Opus-related was in `Cargo.lock`; the pure-Rust options are decoders only or immature, so libopus itself,
found by pkg-config like libsamplerate and libsndfile.

`lm-remote` is **not edited**. The streaming has its own control port (section 3).

## 2. Data flow

```
 server (i7)                                                      client (E1-1200)
 ───────────                                                      ────────────────
 engine ─end_block─▶ ring ─▶ sender thread ──UDP / TCP──▶ receiver thread ─▶ ring ─▶ Playout ─▶ ALSA out
 (tee, or ClientDevice)      packetize, encode, MAC        reorder, decode, conceal      DLL + resampler, fades
 engine ◀─begin_block─ Playout ◀─ ring ◀─ receiver ◀──UDP / TCP── sender ◀─ ring ◀─ ALSA in (+ MIDI)
```

- **Outbound** (`outbound.rs`): the callback copies interleaved `f32` into a preallocated SPSC ring and writes a mark
  (position, `heard`); a thread cuts packets of the configured size (the callback's block size is irrelevant),
  encodes, signs and sends. Opus and lossless encoding run there, never in the callback.
- **Inbound** (`inbound.rs`): a thread reads datagrams, checks MAC and session, reorders in a window of 8, decodes,
  conceals losses, and writes a continuous `f32` stream with a mark per packet into a preallocated ring. Sans I/O:
  the same code runs on a virtual clock in the tests.
- **Playout** (`playout.rs`): in the consumer's audio callback. Reads the ring, resamples with a ratio steered by a
  delay-locked loop on the fill level, tracks the **position and `heard` of every output frame** through the
  resampler, fades on underrun, crossfades on overrun.
- The server **renders on its own clock and the client does not pull**: pull designs add a full round trip to every
  block and make the engine wait for the network.

## 3. Control connection and session

A dedicated TCP connection (`TCP_NODELAY`), default port 48080, to `AudioServer` (bound to 127.0.0.1 by default: another
machine comes through an SSH tunnel; a LAN address is an explicit choice). It carries the handshake, the goodbye and,
in TCP transport mode, the audio itself (frames of `u16` length + datagram).

1. server: `Challenge { nonce_s }`;
2. client: `Hello { nonce_c, name, proof, params }` with `proof = keyed_blake3(derive_key("lm-netaudio v1 auth", token),
   nonce_s || nonce_c || name || params)`; the server compares against every token in constant time (the pairing
   tokens of I-20.6);
3. server: `Accept { session, udp_port, params }` (the negotiated parameters) or `Refuse { key }`:
   `netaudio.auth`, `.version`, `.rate`, `.channels`, `.busy`, `.opus.unavailable`, `.opus.rate`, `.opus.frame`.

`params`: project rate, channels each way, transport, both codecs (+ Opus bit rate, FEC), packet frames, the client's UDP
port and its device latencies (frames). The datagram key is `derive_key("lm-netaudio v1 packets", token || nonce_s ||
nonce_c)`. One seat: a new authenticated connection replaces the session (changes of session are serialized, so the
rings always go back before they are lent again). Channels: the server fixes how many the engine sees
(`HubConfig::out_channels/in_channels`); a client with fewer gets fewer on the wire, the rest are silence.

## 4. Datagrams and codecs

Little endian; header `0xA7, kind, flags, codec, session u32, seq u32`, a body, then an **8-byte MAC** (truncated keyed
BLAKE3 over the datagram: authenticity, not secrecy; the SSH tunnel encrypts on the internet path). Datagrams are at most
1252 bytes (no fragmentation on Ethernet). `Audio`: `pos u64` (media position of the first frame), `heard i64`,
`frames u16`, `channels u8`, payload. `Midi`: `heard i64` + up to 32 events (`delta u16`, length, 3 bytes). `Ping`/`Pong`.
`pos` counts frames, so a gap tells how many were lost whatever the packet sizes. The parser checks every field
(zero frames, channel count, payload size per codec) and never panics (tested with random bytes and every flipped bit).

| Codec | Use | Notes |
|---|---|---|
| `PcmF32` | exact `f32` bits | 8 bytes per stereo frame |
| `PcmS24` | **wired LAN default** | 6 bytes per stereo frame. Quantizes the float to a 24-bit converter's grid (error at most 2^-24, -144 dBFS, no dither needed at that depth) |
| `Lossless` | **Wi-Fi default** | our own, `lossless.rs`, below |
| `PcmS16` | reserved | 4 bytes per stereo frame |
| `Opus` | **internet only, off unless chosen**, cargo feature | restricted low-delay (2.5 ms look-ahead), CBR, 2.5/5/10 ms frames; needs a 48 kHz project; FEC (`StreamSpec::fec`) switches the encoder to the non-low-delay mode, about 4 ms more delay |

### The lossless codec

FLAC's "fixed" scheme cut down for blocks of 64 to 192 frames and written to allocate nothing once made: the float is
taken to 24-bit integers (`round(x * 2^23)`); per block and per channel pair the stereo mode is chosen among L/R, L/S, S/R
and M/S by the smallest residual; per channel a fixed polynomial predictor of order 0 to 4 (smallest sum of absolute
residuals), residuals zigzag-folded and Rice-coded in 1, 2, 4 or 8 partitions with a parameter each (31 = an all-zero
partition, so silence costs a few bits); a channel that would grow is stored verbatim, so a packet is never larger than the raw
samples plus a few bytes (`lossless::max_frames` keeps the worst case inside a datagram). The decoder checks every length and
bit count, bounds its unary runs, and never panics on hostile data. **Bit exact in the 24-bit domain**: a float on the
24-bit grid (everything a 24-bit card or file produces) comes back identical, bit for bit; any other float comes back
rounded to the grid. A stream that needs exact `f32` bits uses `PcmF32`.

Measured (`examples/client_cost.rs`), share of the raw 24-bit PCM that is sent:

| Material | block 64 | block 128 | block 192 |
|---|---|---|---|
| bass guitar, a real 24-bit recording (IDMT-SMT-Bass), made stereo by a level difference | 48.0 % | 46.6 % | 46.2 % |
| drums, a 16-bit file widened to 24 bits (kind to the codec) | 38.0 % | 37.7 % | 37.5 % |
| white noise at nearly full scale (the worst case) | | 100.9 % | |

So a typical mix is about half; the noise case shows the packet-size ceiling is real (verbatim fallback plus headers).

## 5. Clocking, drift, jitter

**The delay-locked loop.** The playout measures the ring's fill (frames waiting plus the resampler's carry) at each
callback, filters it, and compares it with the target. A second-order loop (critically damped, `kp = 2w`, `ki = w^2`)
gives the resample ratio `1 / (1 + adj)`, clamped to +-0.5 %. The integral term converges to the clocks' difference.
**Two bandwidths**: 0.3 Hz for the first 10 s after a start and 4 s after an underrun, then **0.03 Hz**. The fill carries a
sawtooth from the packets' arrival that beats against the callback's period at the clocks' difference (a fraction of a
hertz at 100 to 400 ppm); with the loop at 0.1 Hz that beat reached the ratio as thousands of ppm of noise, with the slow
loop it is a few hundred ppm at a fraction of a hertz (under a cent of pitch, inaudible). The resampler is
`lm-sys-samplerate`'s (sinc, "fastest" 97 dB by default, `Medium`/`Best` selectable).

**Position tracking.** libsamplerate takes input ahead of the output it produces, so "frames read minus frames written" is
not the position. The playout follows the position of the next output frame by the frames it output times the ratio they
ran at (the mean of the two ends of the glide), re-anchored at each start. The impulse test puts the position of an impulse
at its true value within 2 frames, with +-200 ppm of drift.

**Jitter buffer** (`BufferMode`): `Fixed(frames)`, or `Auto { min, max }` following a decaying peak of the packets'
lateness (grows at once, shrinks 1 frame per second; an underrun also raises it). **The target never goes below
`InboundConfig::target_floor` = two packets plus the reorder wait**: a lost packet is noticed when the next one arrives
and then waits, and the concealment must be ready before the buffer empties. Defaults by network: `Network::defaults`.

**Underrun**: the signal fades out over 64 frames from where it was, silence, then re-prime and fade in over 64 frames
(counted). **Overrun** (fill beyond target + 50 ms, e.g. after a TCP stall): skip frames under a 64-frame equal-power
crossfade (counted).

Measured on the virtual clocks (`tests/sim.rs`, 60 s each): drift of +-200 ppm in every combination of the two clocks,
with 0.6 ms of jitter: no underrun, no skip, no concealment, the loop's integral term within 60 ppm of the drift, no
step in the signal larger than 1.02x the sine's own.

## 6. Packet loss and concealment

The reorder window holds 8 packets; a hole is declared lost when a later packet has waited `reorder_wait` or the window
fills; a packet that comes after its hole was concealed is dropped (`late`). A jump of the position with consecutive
sequence numbers (the sender dropped frames) is concealed as well.

**PCM concealment** (`conceal.rs`): the signal's own period (the lag with the best normalized correlation of the last 384
frames, among 24 to 640) repeated, at full level for 4 ms, then faded to silence by 20 ms; the history includes what was
concealed, so losses close together do not splice holes. **No step larger than the signal's plus a bounded term, by
construction** (the argument is in the module's header and the bound is `conceal::step_bound`): the first concealed
sample is the linear extrapolation of the last two real ones (the copy of the period is corrected by the difference, and
the correction fades over 64 frames as part of the repeated period, so every wrap of the period is a join as well); the
fade is slower than 1/768 of a half cosine per frame; the return to real data is a linear crossfade over 128 frames, over as
many packets as it takes, and a new loss during it starts again from what was output. For a 440 Hz sine of 0.5 the bound is
0.061 (2.1x the sine's own step of 0.0288) and the test holds the output to it (losses 1 to 10 %, bursts of 3); over 59 seeds
of 3 % random loss (1500 packets each) the worst step measured was 0.0303, 1.05x.
**Opus**: the decoder's own loss concealment, or the next packet's FEC when on. **TCP**: no loss.

## 7. Latency: budget, measurement, display

**Measured, not estimated: `heard`.** Every uplink packet and MIDI event carries the downlink position the client's DAC was
playing when it was captured (`client position - input latency - output latency`, the latencies from the device's
`DeviceInfo`). The engine, when it pulls that frame at downlink position `S`, has `lag = S - heard`: the delay between the
engine rendering a position and the engine receiving the input captured when the musician heard it, **every buffer, device,
resampler and hop included, drift-proof** (a difference of positions of one stream's counter, no clocks compared). It is
what the recorder needs, and the monitoring round trip is `lag` plus the engine's block (the input is processed within it).

Verified on real sockets and threads (`tests/e2e.rs`): a pulse sent down at position P returns through a cable from the
client's output to its input (declared as 64 frames of input latency); `S1 - lag` places it at P exactly (error 0 to 2 frames
in the runs; the test allows 16) and the monitor's figure agrees with the round trip the pulse took within 6 ms.

Round trip measured on this Mac while it was loaded (load average 30 to 70, so the numbers are pessimistic): engine blocks of
128 frames, client blocks of 64, targets 5 ms each way: **18.5 ms**; targets 30 ms: 63.5 ms. The budget for the wired
target, 48 kHz, 64-frame blocks, PCM:

| Segment | ms |
|---|---|
| Client capture period (ADC to the program) | 1.3 to 2.7 |
| Uplink packet (64 frames) | 1.3 |
| Network | 0.1 to 0.3 |
| Server input buffer target | 3 |
| Server block | 1.3 |
| Network | 0.1 to 0.3 |
| Client buffer target | 3 |
| Client playback period | 1.3 to 2.7 |
| **Round trip** | **about 13 to 17** |

`LatencyMonitor::report()` (atomics, read by the interface at 10 Hz) gives the network round trip (ping once a second,
smoothed toward the smallest), the input lag, the jitter target and fill, the client device latencies, the packet period,
the codec delay and the monitoring round trip.

## 8. Interface to the engine and the recorder

For the engine (all real-time safe, `session.rs`):

```rust
let (server, device) = audio_hub(HubConfig::new(rate, out_channels, in_channels, token))?;   // device: ClientDevice
// in the engine's callback, around the render:
let input = device.begin_block(frames, &mut client_inputs);   // fills the client's inputs; InputBlock below
/* render */
device.end_block(frames, &channels_routed_to_the_client);      // master, cue bus, a track, the preview
// or one call: device.block(frames, Some(&outs), Some(&mut ins));  device.midi() -> Consumer<RemoteMidi>
// or, to add the client's card to an existing DeviceCallback: TeeCallback::new(inner, device, tap_channels, max_block)
pub struct InputBlock { connected: bool, lag_frames: Option<i64> /* this block */, lag_smooth: Option<i64> /* ~1 s EMA */, damaged: bool }
pub struct RemoteMidi { bytes: [u8; 3], len: u8, heard: i64 }     // `heard`: downlink position (device.position() domain)
```

What the recording design must do with it (the owner of `recording.rs` / the renderer; nothing there was edited):

1. A remote input block's frame `i` belongs on the timeline `lag_smooth` frames before the timeline position of the
   block it arrived in (the same compensation as a card's `input_latency`, but measured and per block). `lag_smooth`
   moves by a few frames at most; apply it as a median of the last second and change it only when it differs by more
   than a packet, as a visible marker, so the take stays sample-continuous.
2. `damaged` is a hole in the take (like a capture xrun, C2). Disconnect (`connected` false) is U11: the take ends, the
   session carries on with the server card.
3. MIDI: record at `timeline_of(heard)` (the instant the musician heard when playing); sound at once on the next block.
   `heard` is stamped with sample accuracy by the client from the event's time (`MidiSender::send(bytes, host_ns)`, the
   `host_time` clock of the client's card blocks).
4. `DeviceInfo::inputs` of the engine's device grows by `ClientDevice::in_channels()`; the client's channels are the last.

For the client's program (the one that opens the ALSA device): `AudioClient::connect(ClientConfig::for_network(...))`,
`take_audio()` gives `ClientAudio` (a `DeviceCallback`: capture to the uplink, playout from the downlink; or
`process_block(inputs, outputs, frames, host_ns)`), `take_midi()` a `MidiSender`, `latency()` and the counters for the
display. Set `in_latency` / `out_latency` from the ALSA `DeviceInfo` (frames): they enter `heard`.

## 9. Client CPU (E1-1200)

Measured by `examples/client_cost.rs` (release build) on this Mac while it was loaded, ms of one core per second of 48 kHz
stereo in and out (the client does one receive and one send per packet period: the syscall column is the measured
loopback send+receive pair, 12 us, times the packet rate):

| Codec / packet / resampler | down: MAC + decode | pull: resample | up: encode + MAC | syscalls | total | % of a core here |
|---|---|---|---|---|---|---|
| PCM f32 / 64 / fastest | 0.71 | 2.62 | 0.69 | 9.12 | 13.1 | 1.3 |
| **PCM 24-bit / 64 / fastest (LAN)** | 0.64 | 2.97 | 0.77 | 9.12 | 13.5 | 1.35 |
| PCM 24-bit / 64 / medium | 0.57 | 4.79 | 0.78 | 9.12 | 15.3 | 1.5 |
| **Lossless / 64 / fastest (Wi-Fi)** | 2.09 | 4.65 | 2.60 | 9.12 | 18.5 | 1.85 |
| Lossless / 128 / fastest | 1.08 | 1.25 | 2.92 | 4.56 | 9.8 | 1.0 |
| Opus / 120 / fastest | 1.80 | 1.12 | 6.45 | 4.87 | 14.2 | 1.4 |

(The pull column varies between 1.1 and 3 ms from run to run on a loaded machine: it is the same work in every row.)
The syscalls dominate, so **larger packets cost less CPU and more latency**: 128-frame packets halve them. Estimate for a Bobcat
core taken at 6 to 8 times slower per core than this one: PCM 24-bit at 64 frames about **8 to 11 %** of one of its two cores;
lossless at 128 frames about 6 to 8 %, at 64 frames 11 to 15 %; Opus 9 to 11 %. The server's sender (encode, MAC, send, one core
of an i7 2nd/3rd generation, 2 to 3 times slower than this Mac) is under 1 % of a core in every row. The client's work per
sample is the resampler and a copy; everything else is per packet.

## 10. For the owner of `lm-remote` and the GUI

- To start "listen here" from the connection dialog: after `--connect`, call `AudioClient::connect(ClientConfig::for_network(
  host:48080, token, rate, network, live))`. Over the internet: `ssh -L 48080:127.0.0.1:48080 ...` and `Network::Internet`
  (TCP). On a LAN: bind the server on its LAN address (`HubConfig::bind`).
- Preferences (Admin): the audio bind address and port, the pairing tokens (reuse I-20.6's), the codec and buffer per
  network, "Placa do cliente" channel names.
- To check in the GUI protocol's pump (not edited here): nothing the audio thread does may reach a socket (telemetry sampled
  from rings by the network thread), and per-client state is freed on disconnect, as here.

## 11. Tests (all in `lm-netaudio` unless noted)

| File | What |
|---|---|
| `tests/sim.rs` | virtual-clock simulation: drift +-200 ppm x 7 combinations (60 s), heavy jitter, auto buffer, loss 1-10 % with bursts under the derived step bound, reorder and duplicates, lossless and Opus streaming (with 3 % loss), position and `heard` of every frame through the resampler |
| `tests/net.rs` | real UDP and TCP sockets: PCM f32, 24-bit and lossless arrive **bit for bit** (600 blocks) |
| `tests/e2e.rs` | hub + client on loopback with real threads: both directions over UDP pcm24, f32, lossless and TCP lossless and Opus (peak within 1 %, no step over 1.03x the sine's); lag placement of a pulse; MIDI `heard`, order and bytes |
| `tests/isolation.rs` | the server's card unchanged with no, a playing, a stalled, a flooding, a reconnecting client; 66 connect/disconnect cycles leave the thread count and (within 2 MB) the memory where they were |
| `tests/memory.rs` | 25 minutes of simulated lossy stream (1.1 million packets, tens of thousands lost): resident memory 9040 KB after 30 s, 9536 KB after 1500 s; every per-packet path (push, pump, feed, tick, with loss and concealment, all codecs) under the allocation trap |
| `tests/realtime.rs` | `TeeCallback::process`, `ClientAudio::process_block` (so `Playout::pull` and `OutPush::push`) and `MidiSender::send` under the allocation trap, over UDP and TCP, all codecs |
| unit | packet parser (round trips, every flipped byte, random bytes), PCM, lossless (bit exact, 1-6 channels, silence, extremes, worst case fits a datagram, hostile payloads), concealment, Params, network defaults |
| `lm-sys-opus/tests` | quality at every frame size, loss concealment, FEC, bad arguments |

The e2e tests repeat a run in which the test's own threads starved on a busy machine (underruns), up to four times: a code
fault fails every attempt; and they use 30 ms buffers, because they check what the signal goes through, not how little delay
it has (that is `the_measured_lag...`'s round trip and section 7's numbers).

## 12. Decisions taken

- Server card = clock; client card = optional extra device with routing (user, 15/12).
- Own channel and failure policy (drop, never queue) instead of the JSON protocol.
- UDP + MAC without encryption on a LAN; the internet goes through SSH.
- `heard` instead of clock synchronisation: exact and drift-proof. Ping/pong is only for display.
- libsamplerate (already vetted) over a hand-written interpolator: a cubic one modulates the high frequencies at slowly
  varying fractional phases.
- Lossless = our own FLAC-fixed-style codec on 24-bit integers; f32 exactness is `PcmF32`.
- Opus is optional (feature) and for the internet; it needs a 48 kHz project (`netaudio.opus.rate`, never resampled twice).
- One seat per server.
- Parked: encryption of the UDP, several clients, rtkit priority for the client's network threads, an ALSA-seq reader for the
  client's MIDI (the sender takes bytes and a host time).

## 13. What was not verified

- Nothing was run on the ThinkPad or on an E1-1200: the Bobcat figures are an estimate from this Mac.
- The latency figures were taken on a loaded loopback, not on a wired LAN or Wi-Fi.
- The engine integration (routing UI, the recorder's use of `lag_smooth`) belongs to the other agents.

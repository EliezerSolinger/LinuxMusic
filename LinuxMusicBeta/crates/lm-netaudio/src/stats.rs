//! Counters and the latency numbers, as atomics the interface reads without blocking anyone.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};

/// What a stream's receiver and sender counted
#[derive(Debug, Default)]
pub struct Counters {
    pub packets: AtomicU64,
    pub bytes: AtomicU64,
    /// Datagrams refused (bad MAC, session, field, size)
    pub rejected: AtomicU64,
    /// Packets that came after their hole was concealed, or twice
    pub late: AtomicU64,
    /// Packets declared lost
    pub lost_packets: AtomicU64,
    /// Frames made up by concealment
    pub concealed_frames: AtomicU64,
    /// Times the stream's position jumped and the receiver started again
    pub resyncs: AtomicU64,
    /// Playout starved (the signal was faded out)
    pub underruns: AtomicU64,
    /// Playout skipped frames to bring the latency back
    pub skips: AtomicU64,
    /// Frames the receiver could not write (the ring was full)
    pub overflow_frames: AtomicU64,
    /// Frames the sender dropped (its ring was full: a slow network or no reader)
    pub dropped_frames: AtomicU64,
    /// Packets the sender did not send (a stalled TCP backlog, a full socket)
    pub unsent_packets: AtomicU64,
    pub sent_packets: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CounterSnapshot {
    pub packets: u64,
    pub bytes: u64,
    pub rejected: u64,
    pub late: u64,
    pub lost_packets: u64,
    pub concealed_frames: u64,
    pub resyncs: u64,
    pub underruns: u64,
    pub skips: u64,
    pub overflow_frames: u64,
    pub dropped_frames: u64,
    pub unsent_packets: u64,
    pub sent_packets: u64,
}

impl Counters {
    pub fn add(c: &AtomicU64, n: u64) {
        c.fetch_add(n, Relaxed);
    }

    pub fn snapshot(&self) -> CounterSnapshot {
        CounterSnapshot {
            packets: self.packets.load(Relaxed),
            bytes: self.bytes.load(Relaxed),
            rejected: self.rejected.load(Relaxed),
            late: self.late.load(Relaxed),
            lost_packets: self.lost_packets.load(Relaxed),
            concealed_frames: self.concealed_frames.load(Relaxed),
            resyncs: self.resyncs.load(Relaxed),
            underruns: self.underruns.load(Relaxed),
            skips: self.skips.load(Relaxed),
            overflow_frames: self.overflow_frames.load(Relaxed),
            dropped_frames: self.dropped_frames.load(Relaxed),
            unsent_packets: self.unsent_packets.load(Relaxed),
            sent_packets: self.sent_packets.load(Relaxed),
        }
    }
}

/// The latency numbers (docs/streaming-audio.md, section 7)
#[derive(Debug)]
pub struct LatencyMonitor {
    pub rate: AtomicU32,
    /// Smallest of the last pings' round trips, nanoseconds; 0 until the first
    rtt_ns: AtomicU64,
    /// `now - heard`, in frames, smoothed; `i64::MIN` until the first measurement
    lag_frames: AtomicI64,
    /// The playout's jitter target and its current filtered fill, in frames
    target_frames: AtomicU32,
    fill_frames: AtomicU32,
    /// Latency the client's device reported (frames)
    client_in: AtomicU32,
    client_out: AtomicU32,
    /// The packet period in frames and the codec's own delay in frames
    packet_frames: AtomicU32,
    codec_delay: AtomicU32,
    /// The engine's block (frames) as last pulled: the input is processed within it
    engine_block: AtomicU32,
    connected: AtomicBool,
}

impl Default for LatencyMonitor {
    fn default() -> Self {
        Self {
            rate: AtomicU32::new(48000),
            rtt_ns: AtomicU64::new(0),
            lag_frames: AtomicI64::new(i64::MIN),
            target_frames: AtomicU32::new(0),
            fill_frames: AtomicU32::new(0),
            client_in: AtomicU32::new(0),
            client_out: AtomicU32::new(0),
            packet_frames: AtomicU32::new(0),
            codec_delay: AtomicU32::new(0),
            engine_block: AtomicU32::new(0),
            connected: AtomicBool::new(false),
        }
    }
}

/// What the interface shows
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatencyReport {
    pub rate: u32,
    pub network_rtt_ms: Option<f64>,
    /// How long after the musician heard a position the matching input reaches the renderer (everything included)
    pub input_lag_ms: Option<f64>,
    pub jitter_target_ms: f64,
    pub jitter_fill_ms: f64,
    pub client_input_ms: f64,
    pub client_output_ms: f64,
    pub packet_ms: f64,
    pub codec_delay_ms: f64,
    /// Play-and-hear-it-processed time: the input lag is the delay between the engine rendering a position and the
    /// engine receiving the input captured when the musician heard it (the downlink and the uplink with every buffer
    /// and device in them), and the input is processed within the engine's block
    pub monitor_round_trip_ms: Option<f64>,
}

impl LatencyMonitor {
    pub fn set_rtt_ns(&self, v: u64) {
        self.rtt_ns.store(v, Relaxed);
    }
    pub fn rtt_ns(&self) -> u64 {
        self.rtt_ns.load(Relaxed)
    }
    pub fn set_lag(&self, frames: i64) {
        self.lag_frames.store(frames, Relaxed);
    }
    pub fn lag(&self) -> Option<i64> {
        let v = self.lag_frames.load(Relaxed);
        (v != i64::MIN).then_some(v)
    }
    pub fn set_playout(&self, target: u32, fill: u32) {
        self.target_frames.store(target, Relaxed);
        self.fill_frames.store(fill, Relaxed);
    }
    pub fn set_client(&self, input: u32, output: u32) {
        self.client_in.store(input, Relaxed);
        self.client_out.store(output, Relaxed);
    }
    pub fn set_stream(&self, rate: u32, packet_frames: u32, codec_delay: u32) {
        self.rate.store(rate, Relaxed);
        self.packet_frames.store(packet_frames, Relaxed);
        self.codec_delay.store(codec_delay, Relaxed);
    }
    pub fn set_engine_block(&self, frames: u32) {
        self.engine_block.store(frames, Relaxed);
    }
    pub fn set_connected(&self, c: bool) {
        self.connected.store(c, Relaxed);
        if !c {
            self.lag_frames.store(i64::MIN, Relaxed);
            self.rtt_ns.store(0, Relaxed);
        }
    }
    pub fn connected(&self) -> bool {
        self.connected.load(Relaxed)
    }

    pub fn report(&self) -> LatencyReport {
        let rate = f64::from(self.rate.load(Relaxed).max(1));
        let ms = |frames: u32| f64::from(frames) * 1000.0 / rate;
        let rtt = self.rtt_ns.load(Relaxed);
        let network_rtt_ms = (rtt > 0).then(|| rtt as f64 / 1e6);
        let input_lag_ms = self.lag().map(|l| l as f64 * 1000.0 / rate);
        LatencyReport {
            rate: rate as u32,
            network_rtt_ms,
            input_lag_ms,
            jitter_target_ms: ms(self.target_frames.load(Relaxed)),
            jitter_fill_ms: ms(self.fill_frames.load(Relaxed)),
            client_input_ms: ms(self.client_in.load(Relaxed)),
            client_output_ms: ms(self.client_out.load(Relaxed)),
            packet_ms: ms(self.packet_frames.load(Relaxed)),
            codec_delay_ms: ms(self.codec_delay.load(Relaxed)),
            monitor_round_trip_ms: input_lag_ms.map(|l| l + ms(self.engine_block.load(Relaxed))),
        }
    }
}

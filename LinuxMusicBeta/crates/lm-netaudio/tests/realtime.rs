//! The audio-side calls neither allocate nor lock nor wait (docs/streaming-audio.md, section 11): the engine's tee, the
//! client's callback, the producer's push and the playout's pull run under the allocation trap (any allocation
//! aborts) while the network threads move the data between them.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use std::time::{Duration, Instant};

use lm_base::HostTime;
use lm_io::DeviceCallback;
use lm_netaudio::inbound::BufferMode;
use lm_netaudio::{AudioClient, ClientConfig, HubConfig, StreamSpec, TeeCallback, Transport, audio_hub};
use lm_render::DeviceBlock;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

struct Inner;
impl DeviceCallback for Inner {
    fn process(&mut self, block: DeviceBlock<'_, '_>) {
        for o in block.outputs.iter_mut() {
            for (f, x) in o[..block.frames].iter_mut().enumerate() {
                *x = (f as f32 * 0.05).sin() * 0.3;
            }
        }
    }
    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

#[test]
fn the_audio_side_calls_allocate_nothing() {
    for (transport, spec) in [
        (Transport::Udp, StreamSpec::pcm24(64)),
        (Transport::Udp, StreamSpec::lossless(64)),
        (Transport::Tcp, StreamSpec::f32(64)),
        #[cfg(feature = "opus")]
        (Transport::Udp, StreamSpec::opus(128_000, 120)),
    ] {
        let mut hub = HubConfig::new(48000, 2, 2, "tok");
        hub.bind = "127.0.0.1:0".parse().unwrap();
        hub.buffer_up = BufferMode::Fixed(480);
        let (server, device) = audio_hub(hub).unwrap();
        let mut cfg = ClientConfig::new(server.local_addr(), "tok", 48000);
        cfg.transport = transport;
        cfg.down = spec;
        cfg.up = spec;
        cfg.buffer = BufferMode::Fixed(480);
        let mut client = AudioClient::connect(cfg).unwrap();
        let mut audio = client.take_audio().unwrap();
        let mut midi = client.take_midi().unwrap();
        let mut tee = TeeCallback::new(Box::new(Inner), device, 2, 256);

        let silent = vec![0.1f32; 128];
        let mut eout = [vec![0.0f32; 128], vec![0.0f32; 128]];
        let cin = vec![vec![0.2f32; 64]; 2];
        let mut cout = vec![vec![0.0f32; 64]; 2];
        let t0 = Instant::now();
        let mut next = Instant::now();
        let mut played = 0;
        for n in 0..1500u64 {
            // The engine's block, every other iteration (128 against the client's 64)
            if n % 2 == 0 {
                let ins: [&[f32]; 2] = [&silent, &silent];
                let mut o: Vec<&mut [f32]> = eout.iter_mut().map(|v| &mut v[..]).collect();
                let block = DeviceBlock {
                    frames: 128,
                    host_time: HostTime::now(),
                    inputs: &ins,
                    outputs: &mut o,
                    capture_lost: 0,
                    late_by: 0,
                };
                assert_no_alloc(|| tee.process(block));
            }
            let i: Vec<&[f32]> = cin.iter().map(|v| &v[..]).collect();
            let mut o: Vec<&mut [f32]> = cout.iter_mut().map(|v| &mut v[..]).collect();
            let host = t0.elapsed().as_nanos() as u64;
            let info = assert_no_alloc(|| audio.process_block(&i, &mut o, 64, host));
            if info.state == lm_netaudio::playout::PlayState::Playing {
                played += 1;
            }
            // MIDI is sent from another thread in the program; its push is allocation-free too
            if n % 100 == 0 {
                assert_no_alloc(|| midi.send(&[0x90, 60, 100], host));
            }
            next += Duration::from_secs_f64(64.0 / 48000.0);
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            }
        }
        assert!(played > 500, "{transport:?} {spec:?}: the client only played {played} blocks");
        assert!(cout[0].iter().any(|x| x.abs() > 0.01), "{transport:?}: the client's output is silent");
    }
}

use lm_sys_opus::{Application, Decoder, Encoder, EncoderConfig, is_valid_frame};

fn music(n: usize, ch: usize, start: usize) -> Vec<f32> {
    (0..n * ch)
        .map(|i| {
            let t = (start + i / ch) as f32 / 48000.0;
            0.3 * (2.0 * std::f32::consts::PI * 440.0 * t).sin() + 0.2 * (2.0 * std::f32::consts::PI * 1250.0 * t).sin()
        })
        .collect()
}

fn snr_db(reference: &[f32], got: &[f32]) -> f64 {
    let (mut s, mut e) = (0.0f64, 0.0f64);
    for (a, b) in reference.iter().zip(got) {
        s += f64::from(*a).powi(2);
        e += f64::from(*a - *b).powi(2);
    }
    10.0 * (s / e.max(1e-30)).log10()
}

#[test]
fn frame_sizes_follow_the_rate() {
    for f in [120, 240, 480, 960] {
        assert!(is_valid_frame(48000, f));
    }
    assert!(!is_valid_frame(48000, 128));
    assert!(!is_valid_frame(44100, 441));
}

#[test]
fn roundtrip_keeps_the_signal_at_every_frame_size() {
    for frame in [120usize, 240, 480] {
        let mut enc = Encoder::new(48000, 2, EncoderConfig::default()).unwrap();
        let mut dec = Decoder::new(48000, 2).unwrap();
        let look = enc.lookahead();
        assert!(look > 0 && look <= 480, "lookahead {look}");
        let mut got = Vec::new();
        let total = frame * 200;
        let src = music(total, 2, 0);
        let mut buf = [0u8; 1276];
        let mut out = vec![0.0f32; frame * 2];
        for k in 0..200 {
            let n = enc.encode(&src[k * frame * 2..(k + 1) * frame * 2], frame, &mut buf).unwrap();
            assert!(n > 2);
            let m = dec.decode(&buf[..n], &mut out, frame, false).unwrap();
            assert_eq!(m, frame);
            got.extend_from_slice(&out);
        }
        // Align by the codec's own delay and compare the second half
        let from = total / 2;
        let best = (0..2 * look + 64)
            .map(|d| snr_db(&src[from * 2..(from + 4000) * 2], &got[(from + d) * 2..(from + 4000 + d) * 2]))
            .fold(f64::MIN, f64::max);
        assert!(best > 20.0, "frame {frame}: SNR {best:.1} dB");
    }
}

#[test]
fn loss_is_concealed_and_fec_recovers() {
    let cfg = EncoderConfig {
        application: Application::Audio,
        fec: true,
        expected_loss: 20,
        cbr: false,
        ..Default::default()
    };
    let mut enc = Encoder::new(48000, 2, cfg).unwrap();
    let mut dec = Decoder::new(48000, 2).unwrap();
    let frame = 480;
    let src = music(frame * 30, 2, 0);
    let mut buf = [0u8; 1276];
    let mut out = vec![0.0f32; frame * 2];
    let mut packets = Vec::new();
    for k in 0..30 {
        let n = enc.encode(&src[k * frame * 2..(k + 1) * frame * 2], frame, &mut buf).unwrap();
        packets.push(buf[..n].to_vec());
    }
    for (k, p) in packets.iter().enumerate().take(10) {
        let _ = k;
        dec.decode(p, &mut out, frame, false).unwrap();
    }
    // Packet 10 is lost: conceal it
    assert_eq!(dec.decode_lost(&mut out, frame).unwrap(), frame);
    assert!(out.iter().all(|x| x.is_finite() && x.abs() < 1.0));
    // And with FEC: packet 12 lost, 13 carries its redundancy
    for p in &packets[11..12] {
        dec.decode(p, &mut out, frame, false).unwrap();
    }
    let n = dec.decode(&packets[13], &mut out, frame, true).unwrap();
    assert_eq!(n, frame);
    assert!(out.iter().any(|x| x.abs() > 0.01), "FEC frame is silent");
}

#[test]
fn bad_arguments_are_refused() {
    assert_eq!(Encoder::new(44100, 2, EncoderConfig::default()).unwrap_err().key(), "opus.bad_rate");
    let mut enc = Encoder::new(48000, 2, EncoderConfig::default()).unwrap();
    let mut buf = [0u8; 100];
    assert_eq!(enc.encode(&[0.0; 256], 128, &mut buf).unwrap_err().key(), "opus.bad_frame");
    let mut dec = Decoder::new(48000, 2).unwrap();
    let mut out = [0.0f32; 960];
    assert!(dec.decode(&[], &mut out, 480, false).is_err());
    // Garbage is an error or a short decode, never a crash
    let _ = dec.decode(&[0xff; 7], &mut out, 480, false);
}

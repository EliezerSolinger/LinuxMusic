//! The plain HG-2's renders are bit-identical to those recorded (the default `air_amount` is the +4 dB the hardware's
//! AIR always had).
//!
//! RE-RECORDED 2026-12-15, an intentional sound change: the stages' curves were `z|z|`-asymmetric (an ODD function: no
//! even harmonics) and are now the static curves of real tube circuits (6U8A pentode, 12AX7 triode stages from
//! `tube.rs` and `circuit/devices.rs`), with AC coupling after the stages. The hashes before (hex), for the record:
//! 4a4178be823dd828 e831f58f82f997a6 0e5a20e54575d2c7 342dbb63e050d846 3bd17c3653002cce 23e6e29b3d88b712.

use lm_dsp::analog::bad_hg2::{Hg2, Hg2Settings, SatFreq};

fn fnv(h: &mut u64, v: u32) {
    for b in v.to_le_bytes() {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x100000001b3);
    }
}

fn render(s: Hg2Settings) -> u64 {
    let mut u = Hg2::new(48000.0, 2);
    u.set(&s);
    let mut h = 0xcbf29ce484222325u64;
    for i in 0..9600 {
        let t = i as f32 / 48000.0;
        let a = 0.3 * (2.0 * std::f32::consts::PI * 997.0 * t).sin() + 0.1 * (2.0 * std::f32::consts::PI * 12000.0 * t).sin();
        let b = 0.4 * (2.0 * std::f32::consts::PI * 83.0 * t).sin();
        let mut f = [a, b];
        u.process(&mut f);
        fnv(&mut h, f[0].to_bits());
        fnv(&mut h, f[1].to_bits());
    }
    h
}

#[test]
fn old_renders_are_bit_identical() {
    let d = Hg2Settings::default();
    let cases = [
        d,
        Hg2Settings { air: true, ..d },
        Hg2Settings { air: true, pentode: 1.0, triode: 1.0, output: 1.0, ..d },
        Hg2Settings { sat_on: true, saturation: 1.0, sat_freq: SatFreq::Low, ..d },
        Hg2Settings { sat_on: true, saturation: 0.7, sat_freq: SatFreq::High, alt: true, air: true, ..d },
        Hg2Settings { trim_db: [0.2, -0.2], ..d },
    ];
    let got: Vec<u64> = cases.iter().map(|c| render(*c)).collect();
    let want: [u64; 6] = [
        0x1177b02a759c6f71,
        0x837fe142f3dd3c1f,
        0x5f1dce29ebf69ecc,
        0x48afe7ee6e91fecf,
        0x846ca4c8f6e12ac5,
        0xffafe7199568aa81,
    ];
    assert_eq!(got, want);
}

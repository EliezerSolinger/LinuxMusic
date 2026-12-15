//! Strum planning (control/strum.rs): direction, spread, velocity decay, ghost strums.

use lm_modeling::control::strum::*;
fn all(cfg: &StrumConfig, dir: Direction, strings: usize, sounding: u32, v: f32) -> Vec<StrumPluck> {
    let mut out = [StrumPluck { string: 0, offset_s: 0.0, velocity: 0.0, muted: false }; 16];
    let n = plan(cfg, dir, strings, sounding, v, &mut out);
    out[..n].to_vec()
}

/// Standard E chord: every string but none muted: all six sounding
const ALL6: u32 = 0b11_1111;

#[test]
fn a_down_strum_hits_low_to_high_with_the_spread() {
    let cfg = StrumConfig::default();
    let p = all(&cfg, Direction::Down, 6, ALL6, 0.5);
    let strings: Vec<u8> = p.iter().map(|x| x.string).collect();
    assert_eq!(strings, vec![0, 1, 2, 3, 4, 5], "low to high");
    assert!(p.windows(2).all(|w| w[0].offset_s < w[1].offset_s), "in time order");
    assert_eq!(p[0].offset_s, 0.0, "the stroke starts on the lowest string");
    let spread = spread_s(&cfg, 0.5);
    assert!((p[5].offset_s - spread).abs() < 1e-6, "the last string at the spread");
}

#[test]
fn an_up_strum_hits_high_to_low() {
    let cfg = StrumConfig::default();
    let p = all(&cfg, Direction::Up, 6, ALL6, 0.5);
    let strings: Vec<u8> = p.iter().map(|x| x.string).collect();
    assert_eq!(strings, vec![5, 4, 3, 2, 1, 0], "high to low");
    assert!(p.windows(2).all(|w| w[0].offset_s < w[1].offset_s));
}

#[test]
fn the_spread_scales_with_its_parameters_and_the_velocity() {
    let mut cfg = StrumConfig::default();
    let soft = all(&cfg, Direction::Down, 6, ALL6, 0.0);
    let hard = all(&cfg, Direction::Down, 6, ALL6, 1.0);
    assert!((soft[5].offset_s - 0.040).abs() < 1e-6, "lightest stroke takes the max spread");
    assert!((hard[5].offset_s - 0.005).abs() < 1e-6, "hardest stroke takes the min spread");
    // doubling the max spread doubles the stroke at the same velocity
    cfg.max_spread_s *= 2.0;
    cfg.min_spread_s *= 2.0;
    let double = all(&cfg, Direction::Down, 6, ALL6, 0.5);
    let base = all(&StrumConfig::default(), Direction::Down, 6, ALL6, 0.5);
    assert!((double[5].offset_s - 2.0 * base[5].offset_s).abs() < 1e-6);
}

#[test]
fn velocity_decays_along_the_stroke() {
    let cfg = StrumConfig::default();
    let p = all(&cfg, Direction::Down, 6, ALL6, 0.8);
    assert!((p[0].velocity - 0.8).abs() < 1e-6, "the first string is the loudest");
    assert!(p.windows(2).all(|w| w[1].velocity < w[0].velocity), "each string softer");
    assert!((p[1].velocity - 0.8 * cfg.decay).abs() < 1e-6);
}

#[test]
fn a_chord_on_some_strings_plucks_only_those() {
    // open A chord: strings 1..=5 sounding, string 0 silent
    let cfg = StrumConfig::default();
    let p = all(&cfg, Direction::Down, 6, 0b11_1110, 0.5);
    let strings: Vec<u8> = p.iter().map(|x| x.string).collect();
    assert_eq!(strings, vec![1, 2, 3, 4, 5]);
    assert!(p.iter().all(|x| !x.muted));
    // the offsets run over the sounding strings alone
    assert!((p[4].offset_s - spread_s(&cfg, 0.5)).abs() < 1e-6);
}

#[test]
fn a_ghost_strum_grazes_the_silent_strings_muted() {
    let cfg = StrumConfig { ghost: true, ..StrumConfig::default() };
    // only strings 1 and 4 sound on a 6-string instrument: the stroke touches all six, four of them muted
    let p = all(&cfg, Direction::Down, 6, 0b01_0010, 0.6);
    assert_eq!(p.len(), 6);
    let muted: Vec<u8> = p.iter().filter(|x| x.muted).map(|x| x.string).collect();
    assert_eq!(muted, vec![0, 2, 3, 5]);
    let ghost = p.iter().find(|x| x.muted).unwrap();
    assert!(ghost.velocity < 0.6 * 0.3, "a ghost is soft: {}", ghost.velocity);
    // the offsets span the whole string set, the first and the last at its ends
    assert_eq!(p[0].offset_s, 0.0);
    assert!((p[5].offset_s - spread_s(&cfg, 0.6)).abs() < 1e-6);
}

#[test]
fn output_stops_at_the_slice_and_an_empty_chord_plucks_nothing() {
    let cfg = StrumConfig::default();
    let mut small = [StrumPluck { string: 0, offset_s: 0.0, velocity: 0.0, muted: false }; 2];
    assert_eq!(plan(&cfg, Direction::Down, 6, ALL6, 0.5, &mut small), 2);
    let mut out = [StrumPluck { string: 0, offset_s: 0.0, velocity: 0.0, muted: false }; 6];
    assert_eq!(plan(&cfg, Direction::Down, 6, 0, 0.5, &mut out), 0);
}

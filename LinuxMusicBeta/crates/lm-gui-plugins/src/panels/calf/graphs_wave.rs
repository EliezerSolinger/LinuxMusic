//! The graphs that show the signal: they are drawn from the plugin's live frame, where the port publishes the data.
//! The transient designer's frame carries its waveform (120 bins of five series: the input, the output, the envelope, the
//! attack and the release); the other units' frames carry meters only, so their waveform and analyzer screens keep the
//! grid.

use super::graphs::{Curve, Env, GRAPH_DEFAULT, Line, Scene, Seg, freq_grid, grid};
use super::reg::{GraphKind, Wd};
use crate::spec::SurfaceCx;

/// The floats before the bins in the transient designer's frame (the meters, their clips, the gain's range) and the
/// series of a bin
const HEAD: usize = 10;
const SERIES: usize = 5;
/// What Calf adds to a level before it takes the logarithm: it keeps silence on the screen
const FLOOR: f32 = 2.51e-10;

pub fn hook(unit: &str, param: &str) -> Option<GraphKind> {
    Some(GraphKind(match (unit, param) {
        ("transientdesigner", "sustain_threshold") => transient_waveform,
        ("analyzer", "analyzer_level") => analyzer_spectrum,
        ("analyzer", "gonio_display") => analyzer_gonio,
        _ => return None,
    }))
}

/// `transientdesigner_audio_module::get_gridline`: 16 lines from 24 dB down, 6 dB apart, over a screen of `128` and
/// an offset of 0.6; the legends are on the even ones
fn waveform_grid() -> Vec<Line> {
    (0..16)
        .map(|s| {
            let pos = grid(16.0 / (1u32 << s) as f32, 128.0, 0.6);
            let legend = if s % 2 == 0 && s > 0 { format!("{} dB", 24 - 6 * s) } else { String::new() };
            Line {
                vertical: false,
                pos,
                rgba: [0.0, 0.0, 0.0, if s & 1 == 1 { 0.1 } else { 0.2 }],
                dash: false,
                legend,
            }
        })
        .collect()
}

/// The bins of a series in a pixel row of the screen, as grid values
fn series(frame: &[f32], series: usize, n: usize) -> Vec<f32> {
    let bins = frame.len().saturating_sub(HEAD) / SERIES;
    (0..n)
        .map(|i| {
            let v = if bins == 0 { 0.0 } else { frame[HEAD + (i * bins / n).min(bins - 1) * SERIES + series] };
            let v = if v.is_finite() { v.abs() } else { 0.0 };
            grid(v + FLOOR, 128.0, 0.6)
        })
        .collect()
}

/// The waveform: the input as a filled area, dim, and the view's curve (the output, the envelope, the attack or the
/// release) as a thin line
fn transient_waveform(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = waveform_grid();
    let n = s.sx;
    s.curves.push(Curve { data: series(cx.frame, 0, n), rgba: [0.15, 0.2, 0.0, 0.2], width: 1.5, mode: 1 });
    let view = e.choice("view").min(3);
    s.curves.push(Curve { data: series(cx.frame, 1 + view, n), rgba: GRAPH_DEFAULT, width: 0.75, mode: 0 });
    s
}

// ---- the analyzer ---------------------------------------------------------------------------------------------------

/// The analyzer's frame: the columns of a series, the header and where the goniometer starts
const A_POINTS: usize = 256;
const A_SERIES: usize = 16;
const A_GONIO: usize = A_SERIES + 4 * (A_POINTS + 1);

/// The colour of a series where Calf sets one (`paint_color` of the port)
fn analyzer_color(series: usize, mode: usize) -> [f32; 4] {
    if (series == 1 && mode < 3) || (series > 1 && mode == 4) {
        return [0.15, 0.2, 0.0, 0.2];
    }
    match (series, mode) {
        (0, 3) => [0.25, 0.10, 0.0, 0.33],
        (1, 3) => [0.05, 0.25, 0.0, 0.33],
        (2, 3) => [0.45, 0.30, 0.2, 0.2],
        (3, 3) => [0.25, 0.45, 0.2, 0.2],
        (1, 9) => [0.35, 0.1, 0.0, 0.4],
        (0, 9) => [0.15, 0.35, 0.0, 0.4],
        _ => GRAPH_DEFAULT,
    }
}

/// The spectrum screen: the grid of the mode (`analyzer::get_gridline`; the stereo modes' dB lines are the frequency
/// screen's) and the series of the frame, each in Calf's line-graph mode
fn analyzer_spectrum(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    let mode = cx.live(7, 0.0).round().clamp(0.0, 10.0) as usize;
    let level = e.f("analyzer_level");
    let (res, ofs) = match mode {
        4 => (64f32.powf(level * 1.75), 1.0),
        5 => {
            let o = if level > 1.0 { 1.0 + (level - 1.0) / 4.0 } else { level };
            (64f32.powf(2.0 * o), o)
        }
        _ => (64f32.powf(level), 0.75),
    };
    match mode {
        6..=9 => {
            s.lines = freq_grid(res, ofs).into_iter().filter(|l| l.vertical).collect();
            for l in &mut s.lines {
                l.rgba = [0.0, 0.0, 0.0, if l.legend.is_empty() { 0.2 } else { 0.33 }];
                l.dash = false;
            }
        }
        10 => {
            for half in 0..2 {
                for l in freq_grid(res, ofs).into_iter().filter(|l| l.vertical) {
                    let mut l = l;
                    l.pos = l.pos / 2.0 + half as f32 * 0.5;
                    l.rgba = [0.0, 0.0, 0.0, if l.legend.is_empty() { 0.2 } else { 0.33 }];
                    l.dash = false;
                    s.lines.push(l);
                }
            }
        }
        _ => s.lines = freq_grid(res, ofs),
    }
    for series in 0..4 {
        if cx.live(8 + series, 0.0) < 0.5 {
            continue;
        }
        let m = cx.live(12 + series, 0.0).round() as i32;
        let data: Vec<f32> = (0..s.sx)
            .map(|i| {
                let v = cx
                    .frame
                    .get(A_SERIES + series * (A_POINTS + 1) + i * A_POINTS / s.sx)
                    .copied()
                    .unwrap_or(f32::INFINITY);
                if v.is_nan() { f32::INFINITY } else { v }
            })
            .collect();
        let mode_drawn = if m < 0 { 7 } else { m as u8 };
        s.curves.push(Curve { data, rgba: analyzer_color(series, mode), width: 1.5, mode: mode_drawn });
    }
    s
}

/// The goniometer (`ctl_phasegraph.cpp`): the axes, and every `12 - 2 * accuracy`-th pair of the ring as a point (a
/// dot, a field or a line) at its angle and radius, rotated a quarter of 90 degrees
fn analyzer_gonio(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let mut s = Scene::new(d);
    let (w, h) = (d.w - 2.0, d.h - 2.0);
    let sx = (w.floor() as i32 + (w.floor() as i32 % 2) - 1).max(2) as f32;
    let sy = (h.floor() as i32 + (h.floor() as i32 % 2) - 1).max(2) as f32;
    let (ox, oy) = (1.0f32, 1.0f32);
    let (cxp, cyp) = (ox + (sx / 2.0).floor(), oy + (sy / 2.0).floor());
    let rad = (sx / 2.0).floor();
    let axis = [0.35, 0.4, 0.2, 1.0];
    let dim = [0.0, 0.0, 0.0, 0.2];
    for (a, b, c) in [
        ((ox, oy + sy * 0.5), (ox + sx, oy + sy * 0.5), axis),
        ((ox + sx * 0.5, oy), (ox + sx * 0.5, oy + sy), axis),
        ((ox, oy), (ox + sx, oy + sy), dim),
        ((ox, oy + sy), (ox + sx, oy), dim),
    ] {
        s.segs.push(Seg { a, b, rgba: c, width: 1.0 });
    }
    if sx > 128.0 && sy > 128.0 {
        s.labels.push((cxp + 5.0, oy + 12.0, "M".into()));
        s.labels.push((ox + 5.0, cyp - 5.0, "S".into()));
        s.labels.push((ox + 18.0, oy + 12.0, "L".into()));
        s.labels.push((ox + sx - 22.0, oy + 12.0, "R".into()));
    }
    let f = |i: usize| cx.live(A_GONIO + i, 0.0);
    if cx.frame.len() < A_GONIO + 8 || f(7) < 0.5 {
        return s;
    }
    let length = f(0).max(0.0) as usize;
    let gmode = f(3).round() as i32;
    let accuracy = (12 - 2 * f(6).round() as i32).max(1) as usize;
    let ring = &cx.frame[A_GONIO + 8..];
    let col = [0.35, 0.4, 0.2, 1.0];
    let mut last: Option<(f32, f32)> = None;
    let pi = std::f32::consts::PI;
    for i in (0..length.min(ring.len().saturating_sub(1))).step_by(accuracy) {
        let (l, r) = (ring[i], ring[i + 1]);
        if l == 0.0 && r == 0.0 {
            continue;
        }
        let a = if r == 0.0 && l > 0.0 {
            pi / 2.0
        } else if r == 0.0 && l < 0.0 {
            3.0 * pi / 2.0
        } else {
            let t = (l / r).atan();
            if l >= 0.0 && r >= 0.0 {
                t
            } else if (l >= 0.0 && r < 0.0) || (l < 0.0 && r < 0.0) {
                pi + t
            } else {
                2.0 * pi + t
            }
        } + pi / 4.0;
        let rr = l.hypot(r);
        let (x, y) = (-rr * a.cos() * rad + cxp, rr * a.sin() * rad + cyp);
        match gmode {
            0 => s.rects.push(([x, y, 1.0, 1.0], col)),
            1 => s.rects.push(([x - 0.25, y - 0.25, 1.5, 1.5], col)),
            2 => s.rects.push(([x - 0.5, y - 0.5, 2.0, 2.0], col)),
            _ => {
                if let Some(p) = last {
                    s.segs.push(Seg { a: p, b: (x, y), rgba: col, width: if gmode == 4 { 0.5 } else { 1.0 } });
                }
                last = Some((x, y));
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::super::graphs::{grid_inv, tests_scene};

    #[test]
    fn the_waveform_follows_the_frames_bins() {
        let mut frame = vec![0.0f32; 10 + 120 * 5];
        // the output series (1) is 0.5 in the bins 60 on
        for b in 60..120 {
            frame[10 + b * 5 + 1] = 0.5;
        }
        let s = tests_scene("transientdesigner", "sustain_threshold", &[], &[("view", "output")], &frame);
        let out = &s.curves[1].data;
        let level = |v: f32| grid_inv(v, 128.0, 0.6);
        assert!(level(out[s.sx / 4]) < 1e-6);
        assert!((level(out[s.sx * 3 / 4]) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn the_analyzer_draws_the_frames_series_and_gonio() {
        let mut frame = vec![0.0f32; 9244];
        frame[7] = 0.0;
        frame[8] = 1.0;
        frame[12] = 2.0;
        for c in 0..=256 {
            frame[16 + c] = if c % 2 == 0 { -0.2 } else { f32::INFINITY };
        }
        frame[1044] = 400.0;
        frame[1044 + 3] = 2.0;
        frame[1044 + 6] = 5.0;
        frame[1044 + 7] = 1.0;
        for i in 0..200 {
            frame[1052 + 2 * i] = 0.5;
            frame[1053 + 2 * i] = 0.2;
        }
        let s = tests_scene("analyzer", "analyzer_level", &[], &[], &frame);
        assert_eq!(s.curves.len(), 1);
        assert_eq!(s.curves[0].mode, 2);
        let g = tests_scene("analyzer", "gonio_display", &[], &[], &frame);
        assert!(!g.rects.is_empty());
        assert!(g.rects.iter().all(|(r, _)| r[0].is_finite() && r[1].is_finite()));
    }

    #[test]
    fn an_empty_frame_draws_the_floor() {
        let s = tests_scene("transientdesigner", "sustain_threshold", &[], &[], &[]);
        assert!(s.curves.iter().all(|c| c.data.iter().all(|v| v.is_finite())));
    }
}

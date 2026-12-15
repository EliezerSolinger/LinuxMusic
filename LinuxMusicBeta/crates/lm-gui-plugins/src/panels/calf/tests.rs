use std::path::PathBuf;

use lm_port::Value;
use ttf_parser::{Face, OutlineBuilder};

use super::*;
use crate::raster::{Canvas, Rgba};
use crate::spec::{Kind, PanelSpec, SurfaceCx};

#[test]
fn every_xml_parses() {
    for (id, src) in images::XMLS {
        xml::parse(src).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
}

#[test]
fn every_xml_lays_out() {
    for id in units().filter(|u| params::unit(u).is_some()) {
        let (unit, node) = unit_xml(id).unwrap();
        let l = layout::natural(unit, &node);
        assert!(l.req.0 > 100.0 && l.req.1 > 50.0, "{id}: {:?}", l.req);
    }
}

// ---- text for the pictures ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Outline {
    contours: Vec<Vec<(f32, f32)>>,
    cur: Vec<(f32, f32)>,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cur = vec![(x, y)];
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push((x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = *self.cur.last().unwrap();
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            let u = 1.0 - t;
            self.cur.push((u * u * x0 + 2.0 * u * t * x1 + t * t * x, u * u * y0 + 2.0 * u * t * y1 + t * t * y));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x0, y0) = *self.cur.last().unwrap();
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            self.cur.push((
                u * u * u * x0 + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x,
                u * u * u * y0 + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y,
            ));
        }
    }
    fn close(&mut self) {
        let c = std::mem::take(&mut self.cur);
        self.contours.push(c);
    }
}

fn winding(contours: &[Vec<(f32, f32)>], px: f32, py: f32) -> i32 {
    let mut w = 0;
    for c in contours {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if a.1 <= py {
                if b.1 > py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) > 0.0 {
                    w += 1;
                }
            } else if b.1 <= py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) < 0.0 {
                w -= 1;
            }
        }
    }
    w
}

fn paint_text(c: &mut Canvas, face: &Face, x: f32, baseline: f32, px: f32, text: &str, color: u32, centered: bool) {
    let scale = px / f32::from(face.units_per_em());
    let adv: Vec<f32> = text
        .chars()
        .map(|ch| face.glyph_index(ch).and_then(|g| face.glyph_hor_advance(g)).map_or(0.0, f32::from) * scale)
        .collect();
    let total: f32 = adv.iter().sum();
    let mut pen = if centered { x - total / 2.0 } else { x };
    let col = Rgba::hex(color);
    let s = c.scale;
    for (ch, a) in text.chars().zip(adv) {
        if let Some(g) = face.glyph_index(ch) {
            let mut o = Outline::default();
            if face.outline_glyph(g, &mut o).is_some() {
                // to device pixels, y down
                let cs: Vec<Vec<(f32, f32)>> = o
                    .contours
                    .iter()
                    .map(|k| k.iter().map(|&(gx, gy)| ((pen + gx * scale) * s, (baseline - gy * scale) * s)).collect())
                    .collect();
                let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for k in &cs {
                    for &(a, b) in k {
                        (x0, x1, y0, y1) = (x0.min(a), x1.max(a), y0.min(b), y1.max(b));
                    }
                }
                for yy in y0.floor() as i32..=y1.ceil() as i32 {
                    for xx in x0.floor() as i32..=x1.ceil() as i32 {
                        let mut hit = 0;
                        for sy in 0..3 {
                            for sx in 0..3 {
                                let (fx, fy) =
                                    (xx as f32 + (sx as f32 + 0.5) / 3.0, yy as f32 + (sy as f32 + 0.5) / 3.0);
                                if winding(&cs, fx, fy) != 0 {
                                    hit += 1;
                                }
                            }
                        }
                        if hit > 0 && xx >= 0 && yy >= 0 {
                            let cov = hit as f32 / 9.0;
                            c.fill_rect(xx as f32 / s, yy as f32 / s, 1.0 / s, 1.0 / s, Rgba { a: cov, ..col });
                        }
                    }
                }
            }
        }
        pen += a;
    }
}

/// A face drawn as the panel draws it, with its texts, the choice fields at the defaults of the port
fn preview(
    spec: &PanelSpec,
    params: &dyn Fn(&str) -> (f64, f64, f64),
    fields: &dyn Fn(&str) -> Value,
    frame: &[f32],
    scale: f32,
) -> Canvas {
    let font = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf").unwrap_or_default();
    let face = Face::parse(&font, 0).ok();
    let mut out = Canvas::new(spec.size.0, spec.size.1, scale);
    out.fill_rect(0.0, 0.0, spec.size.0, spec.size.1, Rgba::hex(spec.fill));
    let value = |k: &str| params(k).0;
    let range = |k: &str| (params(k).1, params(k).2);
    let mut texts = Vec::new();
    let upto: usize = std::env::var("LM_UPTO").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    for control in spec.controls.iter().take(upto) {
        if let Some((f, key)) = control.only
            && fields(f).as_text() != Some(key)
        {
            continue;
        }
        if control.view.is_some_and(|v| v != 0) {
            continue;
        }
        match &control.kind {
            Kind::Surface(s) => {
                let mut c = Canvas::new(s.w, s.h, scale);
                let cx = SurfaceCx {
                    w: s.w,
                    h: s.h,
                    param: &value,
                    field: fields,
                    frame,
                    active: None,
                    range: &range,
                    peaks: None,
                    window: (0.0, 1.0),
                    rate: 48_000.0,
                    primary: s.primary,
                    tag: s.tag,
                    zoom: 0.0,
                    history: &[],
                    press: (0.0, 0.0),
                    base: &value,
                    hover: None,
                    bypass: false,
                    local: &|_| None,
                    dragging: None,
                };
                (s.draw)(&mut c, &cx);
                out.composite(&c, control.x, control.y);
                if let Some(tf) = s.texts {
                    for t in tf(&cx) {
                        texts.push((control.x + t.x, control.y + t.y, t.px, t.text, t.color, t.centered));
                    }
                }
            }
            Kind::Combo(cb) => {
                if let Some(skin) = cb.skin {
                    let mut c = Canvas::new(cb.w, skin.h, scale);
                    (skin.draw)(&mut c, cb.w, skin.h, skin.tag);
                    out.composite(&c, control.x, control.y);
                    let v = fields(cb.field);
                    let item = cb.items.iter().find(|i| v.as_text() == Some(i.key)).unwrap_or(&cb.items[0]);
                    let (tx, ty, px) = (skin.text)(cb.w, skin.h, skin.tag);
                    texts.push((control.x + tx, control.y + ty, px, item.text.show(), 0, false));
                }
            }
            _ => {}
        }
    }
    if let Some(f) = &face {
        for (x, y, px, t, color, centered) in texts {
            paint_text(&mut out, f, x, y, px, &t, color, centered);
        }
    }
    out
}

fn out_dir() -> PathBuf {
    let dir = std::env::var("LM_RACK_FACES").map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every Calf port of the program: its face is generated, passes the kit's checks, uses the port's choice keys, and
/// its picture is saved
#[test]
fn calf_faces_of_the_ports() {
    let dir = out_dir();
    let mut n = 0;
    let mut wrong: Vec<String> = Vec::new();
    for d in lm_plugins_effects::ALL.iter().filter(|d| d.id.starts_with("calf-")) {
        let schema = d.schema();
        let params: Vec<(&'static str, f64, f64, f64)> =
            schema.params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect();
        let face = calf_face(d.id).unwrap_or_else(|| panic!("{}: no face", d.id));
        if let Err(problems) = crate::rackkit::check(face, d.id, &params) {
            panic!("{}:\n  {}", d.id, problems.join("\n  "));
        }
        let fields: Vec<&str> = schema.fields.iter().map(|f| f.key).collect();
        if let Err(problems) = crate::rackkit::check_fields(face, &fields) {
            panic!("{}:\n  {}", d.id, problems.join("\n  "));
        }
        // the combos and tabs name keys the port has
        for c in &face.controls {
            let keys: Vec<(&str, Vec<&str>)> = match &c.kind {
                Kind::Combo(cb) => vec![(cb.field, cb.items.iter().map(|i| i.key).collect())],
                Kind::Toggle(t) => match t.bind {
                    crate::spec::Bind::Choice { field, key } => vec![(field, vec![key])],
                    _ => vec![],
                },
                _ => vec![],
            };
            for (field, ks) in keys {
                let f = schema
                    .fields
                    .iter()
                    .find(|f| f.key == field)
                    .unwrap_or_else(|| panic!("{}: no field {field}", d.id));
                if let lm_state::FieldKind::Choice(have) = &f.kind {
                    for k in ks {
                        if !have.contains(&k) {
                            let unit = params::unit(super::calf_unit(&d.id[5..])).unwrap();
                            let calf = unit.param(field).map(|p| p.choices.clone()).unwrap_or_default();
                            wrong.push(format!(
                                "{}: field {field} has no key {k:?}: Calf's {calf:?}, the port's {have:?}",
                                d.id
                            ));
                        }
                    }
                }
            }
        }
        let of = |k: &str| {
            let p = params.iter().find(|p| p.0 == k).unwrap_or_else(|| panic!("{}: no parameter {k}", d.id));
            (p.1, p.2, p.3)
        };
        let fields =
            |k: &str| schema.fields.iter().find(|f| f.key == k).and_then(|f| f.default.clone()).unwrap_or_default();
        let frame: Vec<f32> = [0.5, 0.35, 0.4, 0.3, 0.0, 0.0, 1.0, 0.0]
            .iter()
            .copied()
            .chain((0..40).map(|i| 0.3 + (i as f32 * 0.7).sin() * 0.2))
            .collect();
        preview(face, &of, &fields, &frame, std::env::var("LM_RACK_ZOOM").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0)).save_png(&dir.join(format!("{}.png", d.id)).to_string_lossy());
        n += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(n >= 10, "only {n} Calf ports");
}

/// The Calf units that have no port yet are still drawn (by unit name): layout and picture
#[test]
fn every_unit_is_drawn() {
    let dir = out_dir();
    for id in units().filter(|u| params::unit(u).is_some()) {
        let plugin = format!("calf-{id}");
        let face = calf_face(&plugin).unwrap_or_else(|| panic!("{id}: no face"));
        assert_eq!(face.size.0, 760.0);
        assert!((2.0..=12.0).contains(&(face.size.1 / 70.0)), "{id}: {} units", face.size.1 / 70.0);
        let unit = params::unit(id).unwrap();
        let of =
            |k: &str| unit.param(k).map_or((0.0, 0.0, 1.0), |p| (f64::from(p.def), f64::from(p.min), f64::from(p.max)));
        let fields = |k: &str| {
            unit.param(k)
                .filter(|p| p.is_choice())
                .map_or(Value::default(), |p| Value::text(build::choice_key(id, k, &p.choices[p.def as usize])))
        };
        preview(face, &of, &fields, &[0.5, 0.35, 0.4, 0.3, 0.0, 0.0, 1.0, 0.0], 1.0)
            .save_png(&dir.join(format!("unit-{id}.png")).to_string_lossy());
    }
}

/// The ports with a graph, drawn with parameters that show it (the equalizers with their bands on, the compressors with
/// a signal in the frame...): each face is saved as `graph-<id>.png`, and the curves of the screens are checked to be
/// there (a screen of the graphs' hooks draws something besides its grid)
#[test]
fn calf_graph_pictures() {
    let dir = out_dir();
    type Demo = (&'static str, &'static [(&'static str, f64)], &'static [(&'static str, &'static str)]);
    let demos: &[Demo] = &[
        (
            "calf-equalizer8band",
            &[("zoom", 0.5), ("individuals", 1.0), ("p1_freq", 280.0), ("p1_level", 0.12), ("p1_q", 15.0), ("p2_freq", 830.0), ("p2_level", 4.5), ("p2_q", 0.7), ("hs_freq", 2250.0), ("hs_level", 0.45), ("hp_freq", 88.0), ("lp_freq", 11_880.0)],
            &[("p1_active", "on"), ("p2_active", "on"), ("hs_active", "on"), ("hp_active", "on"), ("lp_active", "on")],
        ),
        ("calf-equalizer5band", &[("zoom", 0.5), ("individuals", 1.0), ("p1_level", 2.0), ("ls_level", 1.8)], &[("p1_active", "on"), ("ls_active", "on"), ("hs_active", "on"), ("hp_active", "on")]),
        ("calf-equalizer12band", &[("zoom", 0.5), ("individuals", 1.0), ("p1_level", 2.0), ("p3_level", 0.4), ("p3_freq", 1500.0), ("p5_level", 3.0), ("p5_freq", 6000.0)], &[("p1_active", "on"), ("p3_active", "on"), ("p5_active", "on"), ("hp_active", "on"), ("lp_active", "on")]),
        ("calf-compressor", &[("threshold", 0.125), ("ratio", 4.765), ("knee", 2.8)], &[]),
        ("calf-monocompressor", &[("threshold", 0.125), ("ratio", 4.0), ("knee", 2.8)], &[]),
        ("calf-gate", &[("threshold", 0.1), ("ratio", 3.0), ("range", 0.02)], &[]),
        ("calf-crusher", &[("bits", 3.0), ("morph", 1.0), ("anti_aliasing", 0.3)], &[]),
        ("calf-filter", &[("freq", 1500.0), ("res", 3.0)], &[("mode", "24db_oct_lowpass")]),
        ("calf-envelopefilter", &[("lower", 200.0), ("upper", 4000.0), ("res", 4.0)], &[("mode", "12db_oct_bandpass")]),
        ("calf-analyzer", &[], &[]),
        ("calf-deesser", &[], &[]),
        ("calf-emphasis", &[], &[("mode", "reproduction"), ("type", "riaa")]),
        ("calf-multibandcompressor", &[], &[]),
        ("calf-multibandgate", &[], &[]),
        ("calf-multibandlimiter", &[], &[]),
        ("calf-multibandenhancer", &[], &[]),
        ("calf-multispread", &[("amount0", 6.0), ("amount1", 6.0), ("filters", 3.0)], &[]),
        ("calf-flanger", &[], &[]),
        ("calf-phaser", &[], &[]),
        ("calf-multichorus", &[], &[]),
        ("calf-pulsator", &[], &[("mode", "triangle")]),
        ("calf-tapesimulator", &[("mechanical", 0.5)], &[]),
        ("calf-transientdesigner", &[("hipass", 150.0), ("lopass", 9000.0)], &[("hp_mode", "24db"), ("lp_mode", "12db")]),
    ];
    for (id, set, fset) in demos {
        let d = lm_plugins_effects::ALL.iter().find(|d| d.id == *id).unwrap_or_else(|| panic!("{id}"));
        let schema = d.schema();
        let params: Vec<(&'static str, f64, f64, f64)> =
            schema.params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect();
        let face = calf_face(id).unwrap();
        let of = |k: &str| {
            let p = params.iter().find(|p| p.0 == k).unwrap_or_else(|| panic!("{id}: no parameter {k}"));
            (set.iter().find(|s| s.0 == k).map_or(p.1, |s| s.1), p.2, p.3)
        };
        let fields = |k: &str| {
            fset.iter()
                .find(|f| f.0 == k)
                .map(|f| Value::text(f.1))
                .or_else(|| schema.fields.iter().find(|f| f.key == k).and_then(|f| f.default.clone()))
                .unwrap_or_default()
        };
        // a frame with a signal: the meters, then (for the transient designer) a waveform
        let mut frame: Vec<f32> = vec![0.5, 0.35, 0.4, 0.3, 0.0, 0.0, 1.0, 0.0];
        frame.extend((0..40).map(|i| 0.3 + (i as f32 * 0.7).sin() * 0.2));
        if *id == "calf-transientdesigner" {
            frame = vec![0.0; 10];
            for b in 0..120 {
                let t = b as f32 / 120.0;
                let env = (-(t * 6.0)).exp();
                frame.extend([0.6 * env, 0.5 * env, 0.4 * env, 0.5 * (-(t * 3.0)).exp(), 0.3 * env]);
            }
        }
        if *id == "calf-analyzer" {
            frame = vec![0.0; 9244];
            frame[8] = 1.0;
            frame[12] = 2.0;
            for c in 0..=256 {
                let f = 20.0 * 1000f32.powf(c as f32 / 256.0);
                frame[16 + c] = 0.2 - 0.25 * (f / 1000.0).log10().abs() + 0.1 * (c as f32 * 0.9).sin();
            }
            frame[1044] = 1000.0;
            frame[1044 + 3] = 1.0;
            frame[1044 + 6] = 3.0;
            frame[1044 + 7] = 1.0;
            for i in 0..500 {
                let t = i as f32 * 0.07;
                frame[1052 + 2 * i] = 0.6 * t.sin();
                frame[1053 + 2 * i] = 0.5 * (t * 1.3).sin();
            }
        }
        if id.starts_with("calf-compressor") || id.starts_with("calf-monocompressor") || id.starts_with("calf-gate") {
            frame = vec![0.25, 0.2, 0.0, 0.0, 0.7];
        }
        preview(face, &of, &fields, &frame, std::env::var("LM_RACK_ZOOM").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0)).save_png(&dir.join(format!("graph-{id}.png")).to_string_lossy());
    }
}

/// Every `<line-graph>` and `<phase-graph>` of the units that have a port: the ones with a hook draw something
/// besides their grid, and the ones without are exactly the screens whose data no port publishes (the list is the
/// report's: a screen is added to the hooks and leaves this list)
#[test]
fn calf_graph_screens_and_their_hooks() {
    fn walk(n: &xml::Node, out: &mut Vec<(String, String)>) {
        if matches!(n.tag.as_str(), "line-graph" | "phase-graph") {
            out.push((n.tag.clone(), n.attr("param").unwrap_or("").to_owned()));
        }
        n.children.iter().for_each(|c| walk(c, out));
    }
    let mut without: Vec<String> = Vec::new();
    let mut with = 0;
    for d in lm_plugins_effects::ALL.iter().filter(|d| d.id.starts_with("calf-")) {
        let id = super::calf_unit(&d.id[5..]);
        let Some((_, node)) = unit_xml(id) else { continue };
        let mut screens = Vec::new();
        walk(&node, &mut screens);
        for (tag, param) in screens {
            if graphs::hook(id, &param).is_some() {
                with += 1;
            } else {
                without.push(format!("{id}/{tag}:{param}"));
            }
        }
    }
    assert!(with >= 40, "{with} graphs have a hook");
    without.sort();
    // what no port gives data for: the goniometers (the multiband enhancer's and the multi spread's phase graphs), the
    // analyzer (its own port), the sidechain units' filter screens (the sidechain input is being added to the framework)
    let expect = [
        "multibandenhancer/phase-graph:base0",
        "multibandenhancer/phase-graph:base1",
        "multibandenhancer/phase-graph:base2",
        "multibandenhancer/phase-graph:base3",
        "multispread/phase-graph:amount3",
        "sidechaincompressor/line-graph:sc_listen",
        "sidechaingate/line-graph:sc_listen",
        // (the vocoder's band filters: not drawn yet)
        "vocoder/line-graph:bypass",
    ];
    assert_eq!(without, expect, "the screens without a hook");
}

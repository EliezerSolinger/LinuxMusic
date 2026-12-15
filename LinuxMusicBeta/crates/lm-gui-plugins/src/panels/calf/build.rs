//! A unit's face from its XML: the layout of [`super::layout`], each widget a control of the program's panel system
//! (surfaces drawn by [`super::draw`], combo boxes, the clickable tabs), the plate and the ears around it as one rack
//! unit.

use std::collections::HashMap;

use super::draw;
use super::layout::{self, L, LABEL_PX, line_h};
use super::params::{PF_CTLMASK, PF_ENUM, PF_TYPEMASK, Param, Unit};
use super::reg::{self, Backdrop, ScreenKind, Txt, Wd, Wk};
use super::xml::Node;
use crate::panels::amplifikation::draw_nothing;
use crate::spec::{Bind, ComboItem, ComboSkin, Control, Kind, PanelSpec, SurfaceSpec, Text, combo, surface, toggle};
use crate::{RACK_U, RACK_W};

/// The ears' width and the content's padding in Calf's window (`decorate`: images of 56 pixels, a table cell with
/// 15 and 5 pixels of padding)
const EAR: f32 = 56.0;
const PAD_X: f32 = 15.0;
const PAD_Y: f32 = 5.0;

/// The Calf ports with the `lowLatency` choice field: their face gets the LOW LAT lever
pub const LOW_LATENCY: &[&str] =
    &["calf-limiter", "calf-multibandlimiter", "calf-sidechainlimiter", "calf-psyclipper"];

/// A built face and where the rack's bypass switch goes on it
#[derive(Debug)]
pub struct Face {
    pub spec: PanelSpec,
    pub power: Option<(f32, f32)>,
}

/// The parameters Calf's GUI shows that a port leaves out: (unit, parameter). `on` and `bypass` are the rack's
/// (the face draws their switch and the rack's bypass sits on it); a port that does not carry another parameter of
/// the GUI adds its line here
pub const NOT_PORTED: &[(&str, &str)] = &[
    // (the tempo of Sync is the transport's, not a parameter)
    ("pulsator", "bpm_host"),
    ("vintagedelay", "bpm_host"),
    ("vintagedelay", "pbeats"),
    ("vintagedelay", "pfrag"),
    ("vintagedelay", "fragmentation"),
];

/// The boolean parameters of Calf that a port keeps as boolean fields: (unit, parameter)
pub const FLAG_FIELDS: &[(&str, &str)] =
    &[("tapesimulator", "magnetical"), ("tapesimulator", "post"), ("pulsator", "mono")];

/// The port's key for a choice of a Calf parameter: the choice's text in lower case, each run of anything but letters
/// and digits one `_` (`Saw up` is `saw_up`), but for the ones a port named otherwise
pub const KEY_OVERRIDES: &[(&str, &str, &str, &str)] = &[
    ("vintagedelay", "mix_mode", "Ping-Pong", "pingpong"),
    ("vintagedelay", "mix_mode", "L then R", "lr"),
    ("vintagedelay", "mix_mode", "R then L", "rl"),
    ("vintagedelay", "medium", "Old Tape", "oldtape"),
    ("reverb", "room_size", "Tunnel-like", "tunnel"),
    ("pulsator", "pulsewidth", "8 Periods", "periods_8"),
    ("pulsator", "pulsewidth", "4 Periods", "periods_4"),
    ("pulsator", "pulsewidth", "2 Periods", "periods_2"),
    ("pulsator", "pulsewidth", "1 Period", "period_1"),
];

pub fn choice_key(unit: &str, param: &str, text: &str) -> &'static str {
    if let Some(o) = KEY_OVERRIDES.iter().find(|o| o.0 == unit && o.1 == param && o.2 == text) {
        return o.3;
    }
    // the equalizers' band switches (" " is off) and pass slopes (`12dB/oct` is `12db`)
    if unit.starts_with("eq") {
        if text == " " {
            return "off";
        }
        if let Some(n) = text.strip_suffix("dB/oct") {
            return lm_port::intern(&format!("{n}db"));
        }
    }
    // the envelope filter's modes: `12dB/oct Lowpass` is `12db_lp`
    if unit == "envelopefilter"
        && let Some((n, kind)) = text.split_once("dB/oct ")
    {
        let k = match kind {
            "Lowpass" => "lp",
            "Highpass" => "hp",
            "Bandpass" => "bp",
            _ => "br",
        };
        return leak(format!("{n}db_{k}"));
    }
    let mut key = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            key.extend(c.to_lowercase());
        } else if !key.ends_with('_') && !key.is_empty() {
            key.push('_');
        }
    }
    leak(key.trim_end_matches('_').to_owned())
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn leak_slice(v: Vec<&'static str>) -> &'static [&'static str] {
    Box::leak(v.into_boxed_slice())
}

/// Which page of a notebook a control belongs to
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Page {
    Always,
    Choice(&'static str, &'static str),
    View(u8),
}

struct B {
    plugin: &'static str,
    unit: &'static Unit,
    k: f32,
    dy: f32,
    size: (f32, f32),
    controls: Vec<Control>,
    bd: Backdrop,
    texts: HashMap<Page, Vec<Txt>>,
    power: Option<(f32, f32)>,
    views: u8,
    count: usize,
}

impl B {
    fn fx(&self, x: f32) -> f32 {
        (EAR + PAD_X + x) * self.k
    }

    fn fy(&self, y: f32) -> f32 {
        self.dy + (PAD_Y + y) * self.k
    }

    fn param(&self, n: &Node) -> Option<&'static Param> {
        let key = n.attr("param")?;
        if matches!(key, "on" | "bypass") || NOT_PORTED.iter().any(|(u, p)| *u == self.unit.id && *p == key) {
            return None;
        }
        self.unit.param(key)
    }

    fn id(&mut self, what: &str) -> &'static str {
        self.count += 1;
        leak(format!("{what}-{}", self.count))
    }

    fn place(&mut self, mut c: Control, page: Page) {
        match page {
            Page::Always => {}
            Page::Choice(f, k) => c.only = Some((f, k)),
            Page::View(v) => c.view = Some(v),
        }
        self.controls.push(c);
    }

    fn surface(
        &mut self,
        l: &L,
        kind: Wk,
        what: &str,
        primary: &'static str,
        interactive: Option<Interact>,
        live: bool,
        page: Page,
    ) {
        let (x, y, w, h) = l.rect;
        let tag = reg::add(Wd { kind, k: self.k, w, h, unit: self.unit });
        let reads: &'static [&'static str] = if primary.is_empty() { &[] } else { leak_slice(vec![primary]) };
        let spec = SurfaceSpec {
            w: w * self.k,
            h: h * self.k,
            primary,
            reads,
            field_reads: &[],
            draw: draw::draw,
            texts: Some(draw::texts),
            handles: interactive.map(|_| draw::handles as _),
            drag: interactive.map(|_| draw::drag as _),
            grab: f32::INFINITY,
            set_on_press: interactive == Some(Interact::Slider),
            live,
            wheel: false,
            wheel_edit: None,
            wheel_at: interactive.map(|_| draw::wheel_at as _),
            peaks: None,
            tag,
            markers: None,
        };
        let id = self.id(what);
        let name: &'static str = self.unit.param(primary).map_or("", |p| p.name.as_str());
        let c = surface(spec, id, self.fx(x), self.fy(y), name);
        self.place(c, page);
    }

    fn text(&mut self, page: Page, x: f32, y: f32, px: f32, text: String, centered: bool) {
        let t = Txt { x, y, px, text, color: 0xffffff, centered };
        if page == Page::Always {
            self.bd.texts.push(t);
        } else {
            self.texts.entry(page).or_default().push(t);
        }
    }

    fn walk(&mut self, l: &L, page: Page) {
        let n = &l.node;
        let (x, y, w, h) = l.rect;
        let k = self.k;
        match n.tag.as_str() {
            "vbox" | "hbox" | "table" | "align" => {
                for c in &l.kids {
                    self.walk(c, page);
                }
            }
            "frame" => {
                let label = n.attr("label").unwrap_or("").to_owned();
                let (wx, wy) = (EAR + PAD_X + x, PAD_Y + y);
                self.bd.frames.push((wx, wy, w, h, label.clone()));
                if !label.is_empty() {
                    let (tx, ty) = (self.fx(x + 6.0 + 4.0 + 0.5), self.fy(y + 8.5));
                    self.text(page, tx, ty, 10.0 * k, label, false);
                }
                for c in &l.kids {
                    self.walk(c, page);
                }
            }
            "notebook" => self.notebook(l, page),
            "label" => {
                let text = layout::label_text(n, self.unit);
                if text.is_empty() {
                    return;
                }
                let px = LABEL_PX * k;
                let left = n.float("align-x", 0.5) < 0.25;
                let tx = if left { self.fx(x) } else { self.fx(x + w / 2.0) };
                let ty = self.fy(y + h / 2.0) + 0.34 * px;
                self.text(page, tx, ty, px, text, !left);
            }
            "value" => {
                if let Some(p) = self.param(n) {
                    if p.is_output() {
                        // an output of the unit (a value Calf computes, such as a band's gain in dB): its text is
                        // read from the live frame at the output's index, every block
                        let idx = self.unit.frame_index(&p.key);
                        self.surface(l, Wk::Value { param: p, idx }, "value", "", None, true, page);
                    } else {
                        self.surface(l, Wk::Value { param: p, idx: None }, "value", "", None, false, page);
                        // the text follows the parameter: the surface reads it
                        if let Some(Control { kind: Kind::Surface(s), .. }) = self.controls.last_mut() {
                            s.reads = leak_slice(vec![p.key.as_str()]);
                        }
                    }
                }
            }
            "knob" => {
                if let Some(p) = self.param(n) {
                    let size = n.int("size", 2);
                    let ty = n.int("type", 0);
                    let ticks = match n.vector("ticks") {
                        Some(v) => v,
                        None => match ty {
                            1 => vec![f64::from(p.min), p.from_01(0.5), f64::from(p.max)],
                            3 => vec![
                                f64::from(p.min),
                                p.from_01(0.25),
                                p.from_01(0.5),
                                p.from_01(0.75),
                                f64::from(p.max),
                            ],
                            _ => vec![f64::from(p.min), f64::from(p.max)],
                        },
                    };
                    let mut ticks: Vec<f64> = ticks.iter().map(|t| p.to_01(*t)).collect();
                    ticks.sort_by(f64::total_cmp);
                    self.surface(
                        l,
                        Wk::Knob { param: p, size, ty, ticks },
                        "knob",
                        p.key.as_str(),
                        Some(Interact::Knob),
                        false,
                        page,
                    );
                }
            }
            "toggle" => self.toggle(l, page),
            "led" => {
                let idx = n.attr("param").and_then(|p| self.unit.frame_index(p));
                self.surface(l, Wk::Led { idx, mode: n.int("mode", 0) }, "led", "", None, true, page);
            }
            "vumeter" => {
                let idx = n.attr("param").and_then(|p| self.unit.frame_index(p));
                let kind = Wk::Vu {
                    idx,
                    mode: n.int("mode", 0),
                    hold: n.float("hold", 0.0),
                    falloff: n.float("falloff", 0.0),
                    position: n.int("position", 0),
                };
                self.surface(l, kind, "vu", "", None, true, page);
            }
            "meterscale" => {
                let markers = n.vector("marker").unwrap_or_else(|| vec![0.0, 0.5, 1.0]);
                let dots = n.int("dots", 0);
                let (wx, wy) = (EAR + PAD_X + x, PAD_Y + y);
                self.bd.scales.push((wx, wy, w, h, markers.clone(), dots, n.int("position", 0)));
                let (xthick, text_m, text_w) = (5.0, 3.0, 29.0);
                let (bar_x, bar_w) = (x + xthick, w - text_w - 2.0 * xthick - 2.0 * text_m);
                let bar_y = match dots {
                    1 => y + 2.0 + 2.0 + 6.0,
                    2 => y + h - 4.0 - 6.0,
                    3 => y + h / 2.0 + 3.0,
                    _ => y + h / 2.0,
                };
                for m in markers {
                    let v = (1.0 + m * 9.0).log10() as f32;
                    let label = if v < 1.0 / 32768.0 {
                        "-inf".to_owned()
                    } else {
                        format!("{:.0}", super::params::amp_to_db(m))
                    };
                    let tw = layout::text_w(&label, 8.0) / 1.12 * 1.0;
                    let cx = (bar_x + bar_w * v).clamp(x + tw / 2.0, x + w - tw / 2.0);
                    let (tx, ty) = (self.fx(cx), self.fy(bar_y));
                    self.text(page, tx, ty, 8.0 * k, label, true);
                }
            }
            "hscale" | "vscale" => {
                if let Some(p) = self.param(n) {
                    let horiz = n.tag == "hscale";
                    let kind =
                        Wk::Slider { param: p, horiz, size: n.int("size", 2), inverted: n.int("inverted", 0) > 0 };
                    self.surface(l, kind, "slider", p.key.as_str(), Some(Interact::Slider), false, page);
                }
            }
            "combo" => self.combo(l, page),
            "tap" => self.surface(l, Wk::Tap, "tap", "", None, false, page),
            "button" => {
                let label = n.attr("param").and_then(|p| self.unit.param(p)).map_or(String::new(), |p| p.name.clone());
                self.surface(l, Wk::Button { label }, "button", "", None, false, page);
            }
            "line-graph" | "phase-graph" | "tuner" | "pattern" | "curve" => {
                let kind = if n.attr("freqhandles").is_some() { ScreenKind::Frequency } else { ScreenKind::Level };
                let graph = super::graphs::hook(self.unit.id.as_str(), n.attr("param").unwrap_or(""))
                    .or_else(|| super::graphs::default_for(kind));
                self.surface(l, Wk::Screen { kind, graph }, "screen", "", None, true, page);
            }
            _ => {}
        }
    }

    fn toggle(&mut self, l: &L, page: Page) {
        let n = &l.node;
        let size = n.int("size", 2);
        let key = n.attr("param").unwrap_or("");
        let icon = n.attr("icon").map(str::to_owned);
        if matches!(key, "on" | "bypass") {
            // the rack's bypass: drawn fixed, the rack puts its switch over it
            let name = draw::toggle_name(size, icon.as_deref());
            let (x, y, w, h) = l.rect;
            self.bd.fixed.push((EAR + PAD_X + x, PAD_Y + y, w, h, name.to_owned(), key == "on"));
            self.power = Some((self.fx(x + w / 2.0), self.fy(y + h / 2.0)));
            return;
        }
        let Some(p) = self.param(n) else { return };
        let flag = FLAG_FIELDS.iter().any(|(u, k)| *u == self.unit.id && *k == p.key);
        if flag || (p.flags & PF_TYPEMASK == PF_ENUM && p.choices.len() == 2) {
            // a switch between two named choices: the picture follows the field, the two halves select
            let field: &'static str = p.key.as_str();
            let keys: Vec<&'static str> = if flag {
                Vec::new()
            } else {
                p.choices.iter().map(|c| choice_key(&self.unit.id, &p.key, c)).collect()
            };
            let (x, y, w, h) = l.rect;
            let tag = reg::add(Wd {
                kind: if flag {
                    Wk::FlagToggle { field, icon, size }
                } else {
                    Wk::ChoiceToggle { field, keys: keys.clone(), icon, size }
                },
                k: self.k,
                w,
                h,
                unit: self.unit,
            });
            let spec = SurfaceSpec {
                w: w * self.k,
                h: h * self.k,
                primary: "",
                reads: &[],
                field_reads: leak_slice(vec![field]),
                draw: draw::draw,
                texts: Some(draw::texts),
                handles: None,
                drag: None,
                grab: 0.0,
                set_on_press: false,
                live: false,
                wheel: false,
                wheel_edit: None,
                wheel_at: None,
                peaks: None,
                tag,
                markers: None,
            };
            let id = self.id("choice-toggle");
            let c = surface(spec, id, self.fx(x), self.fy(y), "");
            self.place(c, page);
            if flag {
                let id = self.id("flag");
                let c = toggle(
                    Bind::Flag { field },
                    id,
                    self.fx(x),
                    self.fy(y),
                    w * self.k,
                    h * self.k,
                    draw_nothing,
                    p.name.as_str(),
                );
                self.place(c, page);
                return;
            }
            for (i, key) in keys.iter().enumerate() {
                let id = self.id("choice-half");
                let (hy, hh) = if i == 1 { (y, h / 2.0) } else { (y + h / 2.0, h / 2.0) };
                let c = toggle(
                    Bind::Choice { field, key },
                    id,
                    self.fx(x),
                    self.fy(hy),
                    w * self.k,
                    hh * self.k,
                    draw_nothing,
                    p.name.as_str(),
                );
                self.place(c, page);
            }
            return;
        }
        self.surface(
            l,
            Wk::Toggle { param: p, icon, size },
            "toggle",
            p.key.as_str(),
            Some(Interact::Toggle),
            false,
            page,
        );
    }

    fn combo(&mut self, l: &L, page: Page) {
        let n = &l.node;
        let Some(p) = self.param(n) else { return };
        if p.flags & PF_TYPEMASK != PF_ENUM || p.choices.is_empty() {
            return;
        }
        let (x, y, w, h) = l.rect;
        let items: Vec<ComboItem> = p
            .choices
            .iter()
            .map(|c| ComboItem {
                key: choice_key(&self.unit.id, &p.key, c),
                text: Text::new(leak(c.clone())),
                icon: None,
            })
            .collect();
        let tag = reg::add(Wd { kind: Wk::Combo, k: self.k, w, h, unit: self.unit });
        let field: &'static str = p.key.as_str();
        let mut c = combo(field, self.fx(x), self.fy(y), w * self.k, p.name.as_str(), items);
        if let Kind::Combo(cb) = &mut c.kind {
            cb.skin = Some(ComboSkin { h: h * self.k, tag, draw: draw::skin_draw, text: draw::skin_text });
        }
        c.id = self.id("combo");
        self.place(c, page);
    }

    fn notebook(&mut self, l: &L, page: Page) {
        let n = &l.node;
        let (x, y, w, h) = l.rect;
        let k = self.k;
        self.bd.notebooks.push((EAR + PAD_X + x, PAD_Y + y, w, h));
        let labels: Vec<String> = l.kids.iter().map(|c| c.node.attr("page").unwrap_or("").to_owned()).collect();
        let spans = draw::tab_spans(&labels);
        let choice = n
            .attr("param")
            .and_then(|p| self.unit.param(p))
            .filter(|p| p.flags & PF_TYPEMASK == PF_ENUM && !p.choices.is_empty());
        let (field, keys): (Option<&'static str>, Vec<&'static str>) = match choice {
            Some(p) => (
                Some(p.key.as_str()),
                (0..labels.len())
                    .map(|i| p.choices.get(i).map_or("", |c| choice_key(&self.unit.id, &p.key, c)))
                    .collect(),
            ),
            None => (None, (0..labels.len()).map(|_| "").collect()),
        };
        let view_base = self.views;
        if field.is_none() {
            self.views += labels.len() as u8;
        }
        // the tabs: their picture follows the choice
        let tabs_l = L { rect: (x, y, w, TAB_BAR), ..l.clone() };
        let tag = reg::add(Wd {
            kind: Wk::Tabs { field, labels: labels.clone(), keys: keys.clone() },
            k,
            w,
            h: TAB_BAR,
            unit: self.unit,
        });
        let spec = SurfaceSpec {
            w: w * k,
            h: TAB_BAR * k,
            primary: "",
            reads: &[],
            field_reads: field.map_or(&[], |f| leak_slice(vec![f])),
            draw: draw::draw,
            texts: Some(draw::texts),
            handles: None,
            drag: None,
            grab: 0.0,
            set_on_press: false,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            tag,
            markers: None,
        };
        let id = self.id("tabs");
        let c = surface(spec, id, self.fx(tabs_l.rect.0), self.fy(y), "");
        self.place(c, page);
        // a hit area on each tab
        for (i, (tx, tw)) in spans.iter().enumerate() {
            let bind = match field {
                Some(f) => Bind::Choice { field: f, key: keys[i] },
                None => Bind::View(view_base + i as u8),
            };
            let id = self.id("tab");
            let c = toggle(
                bind,
                id,
                self.fx(x + tx),
                self.fy(y),
                tw * k,
                TAB_BAR * k,
                draw_nothing,
                leak(labels[i].clone()),
            );
            self.place(c, page);
        }
        for (i, c) in l.kids.iter().enumerate() {
            let sub = match field {
                Some(f) => Page::Choice(f, keys[i]),
                None => Page::View(view_base + i as u8),
            };
            self.walk(c, sub);
        }
    }
}

const TAB_BAR: f32 = layout::TAB_H + 2.0 * layout::NOTEBOOK_Y;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interact {
    Knob,
    Slider,
    Toggle,
}

/// Builds the face of `plugin` (`calf-vintagedelay`) from its unit's XML
pub fn build(plugin: &'static str, unit: &'static Unit, xml: &Node) -> Face {
    let l = layout::natural(unit, xml);
    let (cw, ch) = l.req;
    let (tw, th) = (cw + 2.0 * PAD_X + 2.0 * EAR, ch + 2.0 * PAD_Y);
    let k = RACK_W / tw;
    let units = ((th * k) / RACK_U).ceil().max(1.0);
    let height = units * RACK_U;
    let dy = (height - th * k) / 2.0;
    let mut b = B {
        plugin,
        unit,
        k,
        dy,
        size: (RACK_W, height),
        controls: Vec::new(),
        bd: Backdrop { window: (tw, th), face_h: height, dy, ear: EAR, ..Backdrop::default() },
        texts: HashMap::new(),
        power: None,
        views: 0,
        count: 0,
    };
    b.walk(&l, Page::Always);
    // the backdrop first, then the page texts, then the rest in the order of the XML
    let bd_tag = reg::add(Wd { kind: Wk::Backdrop(b.bd.clone()), k, w: tw, h: th, unit });
    let backdrop = surface(
        SurfaceSpec {
            w: RACK_W,
            h: height,
            primary: "",
            reads: &[],
            field_reads: &[],
            draw: draw::draw,
            texts: Some(draw::texts),
            handles: None,
            drag: None,
            grab: 0.0,
            set_on_press: false,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            tag: bd_tag,
            markers: None,
        },
        "face",
        0.0,
        0.0,
        "",
    );
    let mut controls = vec![backdrop];
    let mut pages: Vec<(Page, Vec<Txt>)> = b.texts.drain().collect();
    pages.sort_by_key(|(p, _)| format!("{p:?}"));
    for (page, texts) in pages {
        let tag = reg::add(Wd { kind: Wk::Texts(texts), k, w: tw, h: th, unit });
        let spec = SurfaceSpec {
            w: RACK_W,
            h: height,
            primary: "",
            reads: &[],
            field_reads: &[],
            draw: draw::draw,
            texts: Some(draw::texts),
            handles: None,
            drag: None,
            grab: 0.0,
            set_on_press: false,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            tag,
            markers: None,
        };
        let id = leak(format!("texts-{}", controls.len()));
        let c = surface(spec, id, 0.0, 0.0, "");
        let mut c = c;
        match page {
            Page::Always => {}
            Page::Choice(f, key) => c.only = Some((f, key)),
            Page::View(v) => c.view = Some(v),
        }
        controls.push(c);
    }
    controls.append(&mut b.controls);
    if LOW_LATENCY.contains(&plugin) {
        // the LOW LAT lever, in the silver left ear (its own rack-kit toggle: the face's XML has no such control)
        controls.extend(crate::rackkit::low_latency(
            EAR * k / 2.0,
            height / 2.0,
            crate::rackkit::SwitchKind::MiniToggle,
            0x3c4452,
            false,
        ));
    }
    let _ = (b.plugin, b.size, PF_CTLMASK, line_h(1.0));
    Face {
        spec: PanelSpec {
            plugin,
            size: (RACK_W, height),
            background: None,
            view_backgrounds: &[],
            fill: 0x2c3a4c,
            controls,
            labels: Vec::new(),
            file_drop: None,
        },
        power: b.power,
    }
}

//! The two faces of the Zyn instrument, as scenes: the simple one (preset display, eight macros, volume and pan)
//! and the editor with its six tabs. The coordinates are the approved mockup's (1100 x 744).

use lm_port::Value;

use super::art::{ODIM, OORANGE, OTEXT, What};
use super::calc;
use super::doc::{self, Doc};
use super::scene::*;
use crate::i18n::tr;

fn text_v(s: &str) -> Value {
    Value::text(s)
}

pub fn build(d: &Doc, u: &UiState, building: &Building, phase: f32) -> Scene {
    let mut b = B { s: Scene::default(), d, u, building, phase };
    b.p(0.0, 0.0, W, H, What::Chassis);
    if u.editing {
        editor(&mut b);
    } else {
        simple(&mut b);
    }
    finish(b)
}

impl B<'_> {
    fn item(&self) -> String {
        item(self.u)
    }

    fn engines(&self) -> [bool; 3] {
        let i = self.item();
        [self.d.has(&format!("{i}.add")), self.d.has(&format!("{i}.sub")), self.d.has(&format!("{i}.pad"))]
    }

    /// The knob of a part parameter
    #[allow(clippy::too_many_arguments)]
    fn pk(&mut self, cx: f32, cy: f32, d: u8, label: &'static str, key: &'static str, lo: f64, hi: f64, def: f64) {
        let v = self.d.param(key, def);
        let t = ((v - lo) / (hi - lo)) as f32;
        self.knob(cx, cy, d, t, label, Some(Act::Knob { t: Tgt::Param(key), lo, hi, int: false, def }));
    }

    fn title(&mut self, x: f32, base: f32, px: f32, sub: bool) {
        self.text(x, base, px, "ZynAddSubFX", 0xffffff, Al::L, true);
        if sub {
            self.silk(
                x + 6.4 * px * 0.55 * 2.0 + 24.0,
                base - 2.0,
                10.0,
                tr("Additive + subtractive + PAD synthesizer"),
                Al::L,
            );
        }
    }
}

// ---- the simple face ------------------------------------------------------------------------------------------------

fn simple(b: &mut B<'_>) {
    let (l, r) = (64.0, W - 64.0);
    b.title(l, 62.0, 34.0, true);
    let [add, sub, pad] = b.engines();
    for (i, (n, on)) in [("ADD", add), ("SUB", sub), ("PAD", pad)].into_iter().enumerate() {
        let x = r - (2 - i) as f32 * 58.0;
        b.led(x - 17.0, 50.0, on, None);
        b.silk(x - 8.0, 54.0, 10.5, n, Al::L);
    }
    let kit = b.d.len("items");
    b.silk(r, 70.0, 9.5, &format!("{} {}  ·  {} {}", tr("Part"), 1, tr("Items"), kit), Al::R);

    // volume and pan
    b.pk(128.0, 190.0, 56, "Volume", "volume", 0.0, 127.0, 96.0);
    b.pk(128.0, 340.0, 56, "Pan", "pan", 0.0, 127.0, 64.0);

    // the display
    let (dx, dy, dw, dh) = (216.0, 100.0, 668.0, 330.0);
    b.lcd(dx, dy, dw, dh);
    let pad_x = 18.0;
    let i = b.item();
    let kit_mode = b.d.text("kit_mode");
    let head = if kit_mode == "off" || kit == 1 {
        tr("Part 1").to_owned()
    } else {
        format!("{} {} / {}", tr("Item"), b.u.item + 1, kit)
    };
    b.text(dx + pad_x, dy + 26.0, 11.5, head.to_uppercase(), OORANGE, Al::L, true);
    let voices = (0..8).filter(|v| b.d.flag(&format!("{i}.add.voices.{v}.enabled"))).count();
    let mut eng = Vec::new();
    for (n, on) in [("ADD", add), ("SUB", sub), ("PAD", pad)] {
        if on {
            eng.push(n);
        }
    }
    let mut right = eng.join(" + ");
    if add {
        right.push_str(&format!("  ·  {} {}", voices, tr("voices")));
    }
    b.text(dx + dw - pad_x, dy + 26.0, 11.5, right.to_uppercase(), ODIM, Al::R, true);
    b.p(dx + pad_x, dy + 36.0, dw - 2.0 * pad_x, 1.0, What::Rule { light: false });
    let name = b.d.text("name");
    let shown = if name.is_empty() { tr("Untitled patch").to_owned() } else { name };
    b.text(dx + pad_x, dy + 86.0, 40.0, shown, OTEXT, Al::L, true);
    let macros: Vec<String> = (0..8).map(|k| b.d.text(&format!("macros.{k}.name"))).filter(|n| !n.is_empty()).collect();
    let sub_line = if macros.is_empty() {
        tr("No macros named in this patch").to_owned()
    } else {
        format!("{}: {}", tr("macros"), macros.join(", "))
    };
    b.text(dx + pad_x, dy + 108.0, 12.0, sub_line, ODIM, Al::L, false);

    // wave and spectrum of the first sounding engine
    let (gy, gh) = (dy + 148.0, 112.0);
    let (law_path, osc) = if add {
        let v = (0..8).find(|v| b.d.flag(&format!("{i}.add.voices.{v}.enabled"))).unwrap_or(0);
        (format!("{i}.add.voices.{v}.oscil.harmonic_mag_type"), Some(format!("{i}.add.voices.{v}.oscil")))
    } else if pad {
        (format!("{i}.pad.oscil.harmonic_mag_type"), Some(format!("{i}.pad.oscil")))
    } else {
        (String::new(), None)
    };
    b.text(dx + pad_x, gy - 3.0, 9.5, tr("WAVE").to_owned(), ODIM, Al::L, true);
    b.text(dx + 240.0, gy - 3.0, 9.5, tr("SPECTRUM").to_owned(), ODIM, Al::L, true);
    if let Some(osc) = osc {
        let w = calc::wave(b.d, &osc, &law_path, 160);
        let hs = calc::harmonics(b.d, &osc, &law_path);
        let hot = hs.iter().rposition(|v| *v > 0.02).map_or(0, |p| p + 1);
        b.p(dx + pad_x, gy + 2.0, 190.0, gh, What::Wave { vals: w });
        b.p(dx + 240.0, gy + 2.0, dw - 240.0 - pad_x, gh, What::Bars { vals: hs, hot, cursor: None });
    } else if sub {
        let law = b.d.int(&format!("{i}.sub.harmonic_mag_type"));
        let hs: Vec<f32> =
            b.d.list(&format!("{i}.sub.harmonic_mag")).iter().take(64).map(|v| calc::sub_magnitude(*v, law)).collect();
        b.p(dx + 240.0, gy + 2.0, dw - 240.0 - pad_x, gh, What::Bars { vals: hs, hot: 64, cursor: None });
    }
    // the macro last touched
    let m = b.u.last_macro.min(7);
    let my = dy + dh - 26.0;
    b.p(dx + pad_x, my - 20.0, dw - 2.0 * pad_x, 1.0, What::Rule { light: false });
    b.text(dx + pad_x, my + 2.0, 12.5, macro_name(b.d, m).to_uppercase(), OTEXT, Al::L, true);
    let v = b.d.param(MACROS[m], 0.5) as f32;
    b.p(dx + pad_x + 120.0, my - 8.0, dw - 2.0 * pad_x - 120.0 - 70.0, 8.0, What::Meter { v });
    b.text(dx + dw - pad_x, my + 2.0, 15.0, format!("{:.0} %", v * 100.0), OTEXT, Al::R, true);
    b.glass(dx, dy, dw, dh);

    // the preset and bank keys, search and edit
    let kx = 928.0;
    b.silk(kx + 54.0, 106.0, 9.5, tr("Preset"), Al::C);
    b.arrow_key(kx, 114.0, 50.0, 40.0, false, "Previous preset", Act::Event(Ev::Preset(-1)));
    b.arrow_key(kx + 58.0, 114.0, 50.0, 40.0, true, "Next preset", Act::Event(Ev::Preset(1)));
    b.silk(kx + 54.0, 186.0, 9.5, tr("Bank"), Al::C);
    b.arrow_key(kx, 194.0, 50.0, 40.0, false, "Previous bank", Act::Event(Ev::Bank(-1)));
    b.arrow_key(kx + 58.0, 194.0, 50.0, 40.0, true, "Next bank", Act::Event(Ev::Bank(1)));
    b.key(kx, 262.0, 108.0, 26.0, "Search", false, 10.5, Some(Act::Event(Ev::Browse)));
    b.key(kx, 320.0, 108.0, 90.0, "Edit", true, 17.0, Some(Act::Ui(Ui::Edit)));

    // the macros
    let (gx, gy2, gw, gh2) = (l - 20.0, 470.0, r - l + 40.0, 244.0);
    b.group(gx, gy2, gw, gh2, "Macros");
    let pitch = gw / 8.0;
    for k in 0..8 {
        let cx = gx + pitch * (k as f32 + 0.5);
        let v = b.d.param(MACROS[k], 0.5);
        let name = macro_name(b.d, k);
        b.p(cx - 36.0, gy2 + 106.0 - 36.0, 72.0, 72.0, What::Knob { d: 60, v: v as f32 });
        b.silk(cx, gy2 + 106.0 + 30.0 + 22.0, 11.0, &name, Al::C);
        b.silk(cx, gy2 + 106.0 + 30.0 + 40.0, 9.0, &format!("{}", k + 1), Al::C);
        let r = 72.0;
        b.hit(
            cx - r / 2.0,
            gy2 + 106.0 - r / 2.0,
            r,
            r,
            &name,
            Act::Knob { t: Tgt::Param(MACROS[k]), lo: 0.0, hi: 1.0, int: false, def: 0.5 },
        );
    }
}

pub const MACROS: [&str; 8] = ["macro_1", "macro_2", "macro_3", "macro_4", "macro_5", "macro_6", "macro_7", "macro_8"];

// ---- the editor -----------------------------------------------------------------------------------------------------

fn editor(b: &mut B<'_>) {
    // the header: title, the preset's name on a small display, volume, pan, back
    b.title(64.0, 52.0, 26.0, false);
    b.lcd(292.0, 24.0, 330.0, 36.0);
    b.text(304.0, 40.0, 9.0, tr("PRESET").to_owned(), ODIM, Al::L, true);
    let name = b.d.text("name");
    let shown = if name.is_empty() { tr("Untitled patch").to_owned() } else { name };
    b.text(356.0, 50.0, 18.0, shown, OTEXT, Al::L, true);
    if b.building.active {
        b.p(603.0, 35.0, 14.0, 14.0, What::Spinner { phase: b.phase });
    }
    b.glass(292.0, 24.0, 330.0, 36.0);
    b.pk_small(690.0, 41.0, "Volume", "volume", 0.0, 127.0, 96.0);
    b.pk_small(820.0, 41.0, "Pan", "pan", 0.0, 127.0, 64.0);
    b.key(W - 64.0 - 108.0, 28.0, 108.0, 32.0, "Back", false, 11.5, Some(Act::Ui(Ui::Back)));

    // the tabs, and the items of a kit
    let names = ["ADD", "SUB", "PAD", "Envelopes · LFO", "Filters", "Effects"];
    let widths = [92.0, 92.0, 92.0, 186.0, 118.0, 118.0];
    let mut x = 64.0;
    for (i, t) in Tab::ALL.iter().enumerate() {
        b.key(x, 84.0, widths[i], 34.0, names[i], b.u.tab == *t, 11.5, Some(Act::Ui(Ui::Tab(*t))));
        x += widths[i] + 10.0;
    }
    let items = b.d.len("items").min(8);
    if items > 1 {
        b.silk(840.0, 106.0, 9.5, tr("Item"), Al::R);
        for k in 0..items {
            let label: &'static str = ITEM_LABELS[k];
            b.key(850.0 + k as f32 * 22.0, 92.0, 20.0, 26.0, label, k == b.u.item, 9.5, Some(Act::Ui(Ui::Item(k))));
        }
    }
    match b.u.tab {
        Tab::Add => tab_add(b),
        Tab::Sub => tab_sub(b),
        Tab::Pad => tab_pad(b),
        Tab::Env => tab_env(b),
        Tab::Filters => tab_filters(b),
        Tab::Effects => tab_effects(b),
    }
}

const ITEM_LABELS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];

impl B<'_> {
    fn pk_small(&mut self, cx: f32, cy: f32, label: &'static str, key: &'static str, lo: f64, hi: f64, def: f64) {
        let v = self.d.param(key, def);
        let t = ((v - lo) / (hi - lo)) as f32;
        let (x, y, side) = super::art::Prim::knob_box(cx, cy, 30);
        self.p(x, y, side, side, What::Knob { d: 30, v: t });
        self.silk(cx + 30.0, cy + 4.0, 10.5, tr(label), Al::L);
        self.hit(cx - 22.0, cy - 22.0, 44.0, 44.0, label, Act::Knob { t: Tgt::Param(key), lo, hi, int: false, def });
    }

    /// The message of an engine that is off, and the key that turns it on
    fn engine_off(&mut self, engine: &'static str) {
        let (dx, dy, dw, dh) = (176.0, 146.0, 560.0, 276.0);
        self.lcd(dx, dy, dw, dh);
        self.text(
            dx + dw / 2.0,
            dy + 120.0,
            22.0,
            tr("This engine is off in this item").to_owned(),
            OTEXT,
            Al::C,
            true,
        );
        self.text(
            dx + dw / 2.0,
            dy + 146.0,
            12.0,
            tr("Turn it on to edit it; the sound of the item adds it").to_owned(),
            ODIM,
            Al::C,
            false,
        );
        self.glass(dx, dy, dw, dh);
        let path = format!("{}.{}", self.item(), engine);
        self.key(
            dx + dw / 2.0 - 70.0,
            dy + 170.0,
            140.0,
            40.0,
            "Turn on",
            true,
            13.0,
            Some(Act::Set { t: Tgt::Path(path), v: doc::engine(engine) }),
        );
    }

    /// A group of knobs in a row on the paths `base.key`
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        x: f32,
        y: f32,
        title: &'static str,
        h: f32,
        pitch: f32,
        d: u8,
        knobs: &[(&'static str, String, f64, f64)],
    ) -> f32 {
        let w = pitch * knobs.len() as f32 + 8.0;
        self.group(x, y, w, h, title);
        for (i, (label, path, lo, hi)) in knobs.iter().enumerate() {
            self.kp(x + 4.0 + pitch * (i as f32 + 0.5), y + 58.0, d, label, path, *lo, *hi, true);
        }
        x + w
    }

    fn sel_label(&mut self, x: f32, y: f32, s: &'static str) {
        self.silk(x, y, 9.5, tr(s), Al::C);
    }
}

fn tab_add(b: &mut B<'_>) {
    let i = b.item();
    if !b.d.has(&format!("{i}.add")) {
        return b.engine_off("add");
    }
    let v = b.u.voice.min(7);
    let vp = format!("{i}.add.voices.{v}");
    let top = 146.0;
    b.sel_label(98.0, top - 8.0, "VOICE");
    for k in 0..8 {
        let y = top + k as f32 * 34.5;
        let label: &'static str = ITEM_LABELS[k];
        b.key(64.0, y, 68.0, 28.0, label, k == v, 13.0, Some(Act::Ui(Ui::Voice(k))));
        let on = b.d.flag(&format!("{i}.add.voices.{k}.enabled"));
        b.led(
            148.0,
            y + 14.0,
            on,
            Some(("Voice on", Act::Toggle { t: Tgt::Path(format!("{i}.add.voices.{k}.enabled")) })),
        );
    }
    // the oscillator's display
    let (dx, dy, dw, dh) = (176.0, top, 560.0, 276.0);
    b.lcd(dx, dy, dw, dh);
    let osc = format!("{vp}.oscil");
    let law = format!("{osc}.harmonic_mag_type");
    b.text(
        dx + 16.0,
        dy + 24.0,
        11.5,
        format!("{} {}  ·  {}", tr("VOICE"), v + 1, tr("OSCILLATOR")),
        OORANGE,
        Al::L,
        true,
    );
    let hs = calc::harmonics(b.d, &osc, &law);
    let nh = hs.iter().filter(|m| **m > 0.02).count();
    let unison = b.d.int(&format!("{vp}.unison_size"));
    b.text(
        dx + dw - 16.0,
        dy + 24.0,
        11.5,
        format!("{} {}  ·  {} {}", nh, tr("HARMONICS"), tr("UNISON"), unison),
        ODIM,
        Al::R,
        true,
    );
    b.p(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, What::Rule { light: false });
    b.text(dx + 16.0, dy + 52.0, 9.5, tr("WAVE (THE HARMONICS ADDED)").to_owned(), ODIM, Al::L, true);
    let w = calc::wave(b.d, &osc, &law, 220);
    b.p(dx + 16.0, dy + 58.0, dw - 32.0, 96.0, What::Wave { vals: w });
    b.text(dx + 16.0, dy + 176.0, 9.5, tr("HARMONICS 1 – 64 (DRAG TO DRAW)").to_owned(), ODIM, Al::L, true);
    let hot = hs.iter().rposition(|m| *m > 0.02).map_or(0, |p| p + 1);
    b.p(dx + 16.0, dy + 182.0, dw - 32.0, 72.0, What::Bars { vals: hs, hot, cursor: None });
    b.hit(
        dx + 16.0,
        dy + 182.0,
        dw - 32.0,
        72.0,
        "Harmonics",
        Act::Bars { path: format!("{osc}.harmonic_mag"), n: 64, hi: 127.0, centered: true },
    );
    b.glass(dx, dy, dw, dh);
    // the amplitude envelope of the voice
    env_display(
        b,
        772.0,
        top,
        264.0,
        118.0,
        &format!("{vp}.amp_env"),
        &format!("{} {}  ·  {}", tr("VOICE"), v + 1, tr("AMP. ENVELOPE")),
    );
    // the unison
    b.row(
        772.0,
        top + 146.0,
        "Unison",
        130.0,
        64.0,
        42,
        &[
            ("Voices", format!("{vp}.unison_size"), 1.0, 50.0),
            ("Spread", format!("{vp}.unison_frequency_spread"), 0.0, 127.0),
            ("Stereo", format!("{vp}.unison_stereo_spread"), 0.0, 127.0),
            ("Vibrato", format!("{vp}.unison_vibrato"), 0.0, 127.0),
        ],
    );
    let (gy, gh) = (446.0, 124.0);
    let x1 = b.row(
        64.0,
        gy,
        "Oscillator",
        gh,
        72.0,
        42,
        &[
            ("Base", format!("{osc}.base_function"), 0.0, 127.0),
            ("Base par.", format!("{osc}.base_function_par"), 0.0, 127.0),
            ("Modulation", format!("{osc}.mod_par.0"), 0.0, 127.0),
            ("Waveshape", format!("{osc}.waveshaping"), 0.0, 127.0),
            ("Osc. filter", format!("{osc}.filter_par1"), 0.0, 127.0),
        ],
    );
    let gx2 = x1 + 14.0;
    b.group(gx2, gy, 360.0, gh, "Voice modulation");
    let modes = [("Off", "off"), ("Morph", "morph"), ("Ring", "ring"), ("PM", "phase"), ("FM", "frequency")];
    let items: Vec<(&'static str, Value)> = modes.iter().map(|(l, k)| (*l, text_v(k))).collect();
    let now = text_v(&b.d.text(&format!("{vp}.fm_mode")));
    b.selector(gx2 + 14.0, gy + 20.0, 332.0, &items, &format!("{vp}.fm_mode"), &now);
    for (k, (label, path, lo, hi)) in [
        ("Source", format!("{vp}.fm_voice"), -1.0, 6.0),
        ("Volume", format!("{vp}.fm_volume"), 0.0, 127.0),
        ("Detune", format!("{vp}.fm_detune"), 0.0, 16383.0),
        ("Damping", format!("{vp}.fm_volume_damp"), 0.0, 127.0),
    ]
    .iter()
    .enumerate()
    {
        b.kp(gx2 + 14.0 + 44.0 + 83.0 * k as f32, gy + 82.0, 38, label, path, *lo, *hi, true);
    }
    let gx3 = gx2 + 360.0 + 14.0;
    b.row(
        gx3,
        gy,
        "Amplitude",
        gh,
        64.0,
        42,
        &[
            ("Volume", format!("{vp}.volume"), 0.0, 127.0),
            ("Pan", format!("{vp}.panning"), 0.0, 127.0),
            ("Delay", format!("{vp}.delay"), 0.0, 127.0),
        ],
    );
    let gy2 = gy + gh + 16.0;
    let x4 = b.row(
        64.0,
        gy2,
        "Tuning",
        gh,
        72.0,
        42,
        &[
            ("Detune", format!("{vp}.detune"), 0.0, 16383.0),
            ("Coarse", format!("{vp}.coarse_detune"), 0.0, 16383.0),
            ("Fixed", format!("{vp}.fixed_freq_et"), 0.0, 127.0),
            ("Vel. sense", format!("{vp}.amp_velocity_sense"), 0.0, 127.0),
        ],
    );
    let x5 = b.row(
        x4 + 14.0,
        gy2,
        "Voice LFO",
        gh,
        72.0,
        42,
        &[
            ("Freq.", format!("{vp}.freq_lfo.freq"), 0.0, 1.0),
            ("Depth", format!("{vp}.freq_lfo.intensity"), 0.0, 127.0),
            ("Delay", format!("{vp}.freq_lfo.delay"), 0.0, 127.0),
            ("Random", format!("{vp}.freq_lfo.randomness"), 0.0, 127.0),
        ],
    );
    // (the frequency knob of the LFO is a real number, not a count)
    b.fix_real(&format!("{vp}.freq_lfo.freq"));
    b.row(
        x5 + 14.0,
        gy2,
        "Voice filter",
        gh,
        72.0,
        42,
        &[
            ("Cutoff", format!("{vp}.filter.freq"), 0.0, 127.0),
            ("Reso.", format!("{vp}.filter.q"), 0.0, 127.0),
            ("Key track", format!("{vp}.filter.freq_track"), 0.0, 127.0),
            ("Env.", format!("{vp}.filter_env.s_val"), 0.0, 127.0),
        ],
    );
}

impl B<'_> {
    /// The knob on `path` counts in reals, not whole numbers
    fn fix_real(&mut self, path: &str) {
        for h in self.s.hits.iter_mut().rev() {
            if let Act::Knob { t: Tgt::Path(p), int, .. } = &mut h.act {
                if p == path {
                    *int = false;
                    break;
                }
            }
        }
    }
}

/// A small display with an envelope's plot (the points of a free envelope are handles)
fn env_display(b: &mut B<'_>, x: f32, y: f32, w: f32, h: f32, env: &str, title: &str) {
    b.lcd(x, y, w, h);
    b.text(x + 12.0, y + 20.0, 10.5, title.to_owned(), OORANGE, Al::L, true);
    let pts = calc::envelope(b.d, env);
    let free = b.d.flag(&format!("{env}.free_mode"));
    let (px, py, pw, ph) = (x + 12.0, y + 30.0, w - 24.0, h - 44.0);
    b.p(px, py, pw, ph, What::Plot { pts: pts.clone(), dots: true, grid: (8, 3) });
    if free {
        for (i, p) in pts.iter().enumerate() {
            b.hit(
                px + p.0 * pw - 7.0,
                py + (1.0 - p.1) * ph - 7.0,
                14.0,
                14.0,
                "Envelope point",
                Act::Point { path: env.to_owned(), i },
            );
        }
    }
    b.glass(x, y, w, h);
}

fn tab_sub(b: &mut B<'_>) {
    let i = b.item();
    let sp = format!("{i}.sub");
    if !b.d.has(&sp) {
        return b.engine_off("sub");
    }
    let (dx, dy, dw, dh) = (176.0, 146.0, 560.0, 276.0);
    b.lcd(dx, dy, dw, dh);
    let law = b.d.int(&format!("{sp}.harmonic_mag_type"));
    let hs: Vec<f32> =
        b.d.list(&format!("{sp}.harmonic_mag")).iter().take(64).map(|v| calc::sub_magnitude(*v, law)).collect();
    let rel: Vec<f32> =
        b.d.list(&format!("{sp}.harmonic_relbw")).iter().take(64).map(|v| (*v / 127.0) as f32).collect();
    b.text(dx + 16.0, dy + 24.0, 11.5, format!("SUB  ·  {}", tr("BAND FILTERS")), OORANGE, Al::L, true);
    let stages = b.d.int(&format!("{sp}.num_stages"));
    b.text(dx + dw - 16.0, dy + 24.0, 11.5, format!("{stages} {}", tr("STAGES")), ODIM, Al::R, true);
    b.p(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, What::Rule { light: false });
    b.text(dx + 16.0, dy + 52.0, 9.5, tr("HARMONICS 1 – 64 (DRAG TO DRAW)").to_owned(), ODIM, Al::L, true);
    let hot = hs.iter().rposition(|m| *m > 0.02).map_or(0, |p| p + 1);
    b.p(dx + 16.0, dy + 58.0, dw - 32.0, 96.0, What::Bars { vals: hs, hot, cursor: None });
    b.hit(
        dx + 16.0,
        dy + 58.0,
        dw - 32.0,
        96.0,
        "Harmonics",
        Act::Bars { path: format!("{sp}.harmonic_mag"), n: 64, hi: 127.0, centered: false },
    );
    b.text(dx + 16.0, dy + 176.0, 9.5, tr("BANDWIDTH OF EACH HARMONIC (DRAG TO DRAW)").to_owned(), ODIM, Al::L, true);
    b.p(dx + 16.0, dy + 182.0, dw - 32.0, 72.0, What::Bars { vals: rel, hot: 64, cursor: None });
    b.hit(
        dx + 16.0,
        dy + 182.0,
        dw - 32.0,
        72.0,
        "Bandwidth",
        Act::Bars { path: format!("{sp}.harmonic_relbw"), n: 64, hi: 127.0, centered: false },
    );
    b.glass(dx, dy, dw, dh);
    b.sel_label(110.0, 138.0, "START");
    let starts = [("Zero", "zero"), ("Random", "random"), ("Ones", "ones")];
    for (k, (label, v)) in starts.iter().enumerate() {
        let on = b.d.text(&format!("{sp}.start")) == *v;
        b.key(
            64.0,
            146.0 + k as f32 * 46.0,
            92.0,
            38.0,
            label,
            on,
            10.5,
            Some(Act::Set { t: Tgt::Path(format!("{sp}.start")), v: text_v(v) }),
        );
    }
    b.flag(64.0, 300.0, 92.0, 30.0, "Stereo", &format!("{sp}.stereo"));
    b.flag(64.0, 340.0, 92.0, 30.0, "Fixed", &format!("{sp}.fixed_freq"));
    b.row(
        772.0,
        146.0,
        "Band",
        276.0,
        64.0,
        42,
        &[
            ("Bandwidth", format!("{sp}.bandwidth"), 0.0, 127.0),
            ("Scale", format!("{sp}.bandwidth_scale"), 0.0, 127.0),
            ("Stages", format!("{sp}.num_stages"), 1.0, 5.0),
            ("Law", format!("{sp}.harmonic_mag_type"), 0.0, 4.0),
        ],
    );
    let (gy, gh) = (446.0, 124.0);
    let x1 = b.row(
        64.0,
        gy,
        "Amplitude",
        gh,
        64.0,
        42,
        &[
            ("Volume", format!("{sp}.volume"), 0.0, 127.0),
            ("Pan", format!("{sp}.panning"), 0.0, 127.0),
            ("Vel. sense", format!("{sp}.amp_velocity_sense"), 0.0, 127.0),
        ],
    );
    let x2 = b.row(
        x1 + 14.0,
        gy,
        "Tuning",
        gh,
        72.0,
        42,
        &[
            ("Detune", format!("{sp}.detune"), 0.0, 16383.0),
            ("Coarse", format!("{sp}.coarse_detune"), 0.0, 16383.0),
            ("Fixed", format!("{sp}.fixed_freq_et"), 0.0, 127.0),
        ],
    );
    b.row(
        x2 + 14.0,
        gy,
        "Filter velocity",
        gh,
        72.0,
        42,
        &[
            ("Scale", format!("{sp}.filter_velocity_scale"), 0.0, 127.0),
            ("Function", format!("{sp}.filter_velocity_func"), 0.0, 127.0),
        ],
    );
    let gy2 = gy + gh + 16.0;
    b.group(64.0, gy2, 560.0, gh, "Modulation");
    b.flag(84.0, gy2 + 24.0, 150.0, 28.0, "Frequency envelope", &format!("{sp}.freq_env_enabled"));
    b.flag(244.0, gy2 + 24.0, 150.0, 28.0, "Bandwidth envelope", &format!("{sp}.bandwidth_env_enabled"));
    b.flag(404.0, gy2 + 24.0, 150.0, 28.0, "Filter", &format!("{sp}.filter_enabled"));
    b.text(
        84.0,
        gy2 + 84.0,
        10.5,
        tr("The envelopes and the filter are edited in their tabs").to_owned(),
        WHITE_T,
        Al::L,
        false,
    );
}

const WHITE_T: u32 = 0xffe9d6;

fn tab_pad(b: &mut B<'_>) {
    let i = b.item();
    let pp = format!("{i}.pad");
    if !b.d.has(&pp) {
        return b.engine_off("pad");
    }
    b.sel_label(110.0, 138.0, "MODE");
    for (k, (label, v)) in
        [("Bandwidth", "bandwidth"), ("Discrete", "discrete"), ("Continuous", "continuous")].iter().enumerate()
    {
        let on = b.d.text(&format!("{pp}.mode")) == *v;
        b.key(
            64.0,
            146.0 + k as f32 * 46.0,
            92.0,
            38.0,
            label,
            on,
            10.0,
            Some(Act::Set { t: Tgt::Path(format!("{pp}.mode")), v: text_v(v) }),
        );
    }
    b.sel_label(110.0, 310.0, "RESONANCE");
    b.flag(64.0, 318.0, 92.0, 30.0, "On", &format!("{pp}.resonance.enabled"));
    let (dx, dy, dw, dh) = (176.0, 146.0, 560.0, 276.0);
    b.lcd(dx, dy, dw, dh);
    b.text(dx + 16.0, dy + 24.0, 11.5, format!("PAD  ·  {}", tr("HARMONIC PROFILE")), OORANGE, Al::L, true);
    let q = b.d.int(&format!("{pp}.quality.sample_size"));
    b.text(
        dx + dw - 16.0,
        dy + 24.0,
        11.5,
        format!("{} {}  ·  {} {}", tr("SAMPLE"), q, tr("OCTAVES"), b.d.int(&format!("{pp}.quality.octaves"))),
        ODIM,
        Al::R,
        true,
    );
    b.p(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, What::Rule { light: false });
    let osc = format!("{pp}.oscil");
    let hs = calc::harmonics(b.d, &osc, &format!("{osc}.harmonic_mag_type"));
    let (gx, gy, gw, gh) = (dx + 16.0, dy + 62.0, dw - 32.0, 104.0);
    b.text(gx, gy - 4.0, 9.5, tr("HARMONICS AND THE BAND OF EACH (DRAG TO DRAW)").to_owned(), ODIM, Al::L, true);
    let hot = hs.iter().rposition(|m| *m > 0.02).map_or(0, |p| p + 1);
    b.p(gx, gy, gw, gh, What::Bars { vals: hs, hot, cursor: None });
    b.p(
        gx,
        gy,
        gw,
        gh,
        What::Plot { pts: calc::pad_profile(b.d, &format!("{pp}.profile"), 120), dots: false, grid: (1, 1) },
    );
    b.hit(
        gx,
        gy,
        gw,
        gh,
        "Harmonics",
        Act::Bars { path: format!("{osc}.harmonic_mag"), n: 64, hi: 127.0, centered: true },
    );
    if b.building.active {
        let ly = dy + 186.0;
        b.p(dx + 12.0, ly - 10.0, dw - 24.0, 78.0, What::Plate);
        b.p(dx + 18.0, ly - 4.0, 48.0, 48.0, What::Spinner { phase: b.phase });
        b.text(dx + 76.0, ly + 8.0, 13.0, tr("BUILDING THE TABLES").to_owned(), OTEXT, Al::L, true);
        let pr = b.building.progress;
        let label = pr.map_or_else(String::new, |p| format!("{:.0} %", p * 100.0));
        b.text(dx + dw - 28.0, ly + 8.0, 15.0, label, OORANGE, Al::R, true);
        let cells = 64;
        let done = pr.map_or(0, |p| (p * cells as f32) as usize);
        b.p(dx + 76.0, ly + 18.0, dw - 76.0 - 28.0, 14.0, What::Cells { done, total: cells });
        b.text(
            dx + 76.0,
            ly + 48.0,
            10.0,
            tr("THE PREVIOUS SOUND KEEPS PLAYING UNTIL THE TABLE IS READY").to_owned(),
            ODIM,
            Al::L,
            true,
        );
    } else {
        b.text(
            dx + 16.0,
            dy + 206.0,
            12.0,
            tr("The tables are ready; a change of the profile builds them again, in the background").to_owned(),
            ODIM,
            Al::L,
            false,
        );
    }
    b.glass(dx, dy, dw, dh);
    // the build's state
    let (ex, ey, ew, eh) = (772.0, 146.0, 264.0, 118.0);
    b.lcd(ex, ey, ew, eh);
    b.text(ex + 12.0, ey + 20.0, 10.5, tr("TABLE STATE").to_owned(), OORANGE, Al::L, true);
    let state = if b.building.active { tr("Building") } else { tr("Ready") };
    b.text(ex + 12.0, ey + 58.0, 28.0, state.to_owned(), OTEXT, Al::L, true);
    b.glass(ex, ey, ew, eh);
    if b.building.cancellable {
        b.key(772.0, 280.0, 126.0, 40.0, "Cancel", false, 12.0, Some(Act::Cancel));
    }
    for (k, t) in [tr("A CHANGE OF THE PROFILE"), tr("REBUILDS THE TABLES BY ITSELF,"), tr("IN THE BACKGROUND.")]
        .iter()
        .enumerate()
    {
        b.silk(772.0, 346.0 + 14.0 * k as f32, 9.5, t, Al::L);
    }
    let (gy0, gh0) = (446.0, 124.0);
    let pr = format!("{pp}.profile");
    let x1 = b.row(
        64.0,
        gy0,
        "Profile",
        gh0,
        78.0,
        42,
        &[
            ("Width", format!("{pr}.base_par1"), 0.0, 127.0),
            ("Scale", format!("{pr}.freq_mult"), 0.0, 127.0),
            ("Modulation", format!("{pr}.mod_par1"), 0.0, 127.0),
            ("Mod. freq.", format!("{pr}.mod_freq"), 0.0, 127.0),
            ("Spread", format!("{pr}.width"), 0.0, 127.0),
        ],
    );
    let ql = format!("{pp}.quality");
    let x2 = b.row(
        x1 + 14.0,
        gy0,
        "Quality",
        gh0,
        78.0,
        42,
        &[
            ("Sample size", format!("{ql}.sample_size"), 0.0, 6.0),
            ("Octaves", format!("{ql}.octaves"), 0.0, 7.0),
            ("Per octave", format!("{ql}.samples_per_octave"), 0.0, 6.0),
            ("Base note", format!("{ql}.base_note"), 0.0, 11.0),
        ],
    );
    b.row(
        x2 + 14.0,
        gy0,
        "Amplitude",
        gh0,
        64.0,
        42,
        &[("Volume", format!("{pp}.global.volume"), 0.0, 127.0), ("Pan", format!("{pp}.global.panning"), 0.0, 127.0)],
    );
    let gy2 = gy0 + gh0 + 16.0;
    let x4 = b.row(
        64.0,
        gy2,
        "Tuning",
        gh0,
        72.0,
        42,
        &[
            ("Detune", format!("{pp}.global.detune"), 0.0, 16383.0),
            ("Coarse", format!("{pp}.global.coarse_detune"), 0.0, 16383.0),
            ("Band width", format!("{pp}.bandwidth"), 0.0, 1000.0),
            ("Band scale", format!("{pp}.bandwidth_scale"), 0.0, 127.0),
        ],
    );
    let kinds = [("Gauss", 0), ("Square", 1), ("Double exp.", 2)];
    b.group(x4 + 14.0, gy2, 360.0, gh0, "Profile shape");
    for (k, (label, v)) in kinds.iter().enumerate() {
        let on = b.d.int(&format!("{pr}.base_type")) == *v;
        b.key(
            x4 + 14.0 + 14.0 + k as f32 * 114.0,
            gy2 + 22.0,
            104.0,
            28.0,
            label,
            on,
            10.0,
            Some(Act::Set { t: Tgt::Path(format!("{pr}.base_type")), v: Value::int(*v) }),
        );
    }
    b.flag(x4 + 28.0, gy2 + 70.0, 150.0, 28.0, "Autoscale", &format!("{pr}.autoscale"));
    b.flag(x4 + 190.0, gy2 + 70.0, 150.0, 28.0, "Fixed frequency", &format!("{pp}.fixed_freq"));
}

// ---- envelopes and LFOs ---------------------------------------------------------------------------------------------

/// The owners of envelopes: ADD's global part, the selected ADD voice, SUB, and PAD's global part
fn env_owner_path(b: &B<'_>) -> Option<String> {
    let i = b.item();
    match b.u.env_owner {
        0 => Some(format!("{i}.add.global")),
        1 => Some(format!("{i}.add.voices.{}", b.u.voice.min(7))),
        2 => Some(format!("{i}.sub")),
        _ => Some(format!("{i}.pad.global")),
    }
}

/// The key of the owner's envelope and LFO of a kind, `None` where it has none
fn env_keys(owner: usize, kind: usize) -> (Option<&'static str>, Option<&'static str>) {
    match (owner, kind) {
        (2, 0) => (Some("amp_env"), None),
        (2, 1) => (Some("freq_env"), None),
        (2, 2) => (Some("bandwidth_env"), None),
        (2, _) => (Some("filter_env"), None),
        (_, 0) => (Some("amp_env"), Some("amp_lfo")),
        (_, 1) => (Some("freq_env"), Some("freq_lfo")),
        _ => (Some("filter_env"), Some("filter_lfo")),
    }
}

fn tab_env(b: &mut B<'_>) {
    let i = b.item();
    let owners = [("ADD · Global", "add"), ("ADD · Voice", "add"), ("SUB", "sub"), ("PAD", "pad")];
    b.sel_label(110.0, 138.0, "OWNER");
    for (k, (label, eng)) in owners.iter().enumerate() {
        let present = b.d.has(&format!("{i}.{eng}"));
        b.key(
            64.0,
            146.0 + k as f32 * 46.0,
            92.0,
            38.0,
            label,
            b.u.env_owner == k,
            9.5,
            present.then_some(Act::Ui(Ui::EnvOwner(k))),
        );
    }
    let owner = b.u.env_owner.min(3);
    let kinds: &[&'static str] = if owner == 2 {
        &["Amplitude", "Frequency", "Bandwidth", "Filter"]
    } else {
        &["Amplitude", "Frequency", "Filter"]
    };
    let kind = b.u.env_kind.min(kinds.len() - 1);
    for (k, label) in kinds.iter().enumerate() {
        b.key(176.0 + k as f32 * 124.0, 128.0, 116.0, 28.0, label, k == kind, 10.0, Some(Act::Ui(Ui::EnvKind(k))));
    }
    let Some(base) = env_owner_path(b) else { return };
    if !b.d.has(&base) {
        return b.engine_off(["add", "add", "sub", "pad"][owner]);
    }
    let (env_key, lfo_key) = env_keys(owner, kind);
    let env = format!("{base}.{}", env_key.unwrap_or("amp_env"));
    env_display(b, 176.0, 170.0, 560.0, 252.0, &env, &tr_kind(kind, owner));
    let free = b.d.flag(&format!("{env}.free_mode"));
    let mode = b.d.int(&format!("{env}.mode"));
    // the envelope's controls
    let gy = 446.0;
    let gh = 124.0;
    let mut knobs: Vec<(&'static str, String, f64, f64)> = Vec::new();
    if free {
        knobs.push(("Points", format!("{env}.points"), 1.0, 40.0));
        knobs.push(("Sustain at", format!("{env}.sustain"), 0.0, 39.0));
        knobs.push(("Stretch", format!("{env}.stretch"), 0.0, 127.0));
    } else {
        knobs.push(("Attack", format!("{env}.a_dt"), 0.0, 127.0));
        knobs.push(("Decay", format!("{env}.d_dt"), 0.0, 127.0));
        knobs.push(("Sustain", format!("{env}.s_val"), 0.0, 127.0));
        knobs.push(("Release", format!("{env}.r_dt"), 0.0, 127.0));
        // (the amplitude envelopes, modes 1 and 2, start and end at silence; an ASR has no peak)
        if mode >= 3 {
            knobs.push(("Start", format!("{env}.a_val"), 0.0, 127.0));
            if mode == 4 {
                knobs.push(("Peak", format!("{env}.d_val"), 0.0, 127.0));
            }
            knobs.push(("End", format!("{env}.r_val"), 0.0, 127.0));
        }
    }
    let x1 = b.row(64.0, gy, "Envelope", gh, 66.0, 42, &knobs);
    b.group(x1 + 14.0, gy, 232.0, gh, "Envelope mode");
    b.flag(x1 + 28.0, gy + 22.0, 98.0, 26.0, "Free", &format!("{env}.free_mode"));
    b.flag(x1 + 134.0, gy + 22.0, 98.0, 26.0, "Linear", &format!("{env}.linear"));
    b.flag(x1 + 28.0, gy + 58.0, 98.0, 26.0, "Forced release", &format!("{env}.forced_release"));
    b.kp(x1 + 190.0, gy + 90.0, 30, "Stretch", &format!("{env}.stretch"), 0.0, 127.0, true);
    // the switch of the envelope in its owner
    if let Some(sw) = enabled_flag(owner, kind, true, &base) {
        b.flag(x1 + 28.0, gy + 90.0, 120.0, 26.0, "Envelope on", &sw);
    }
    // the LFO
    let gy2 = gy + gh + 16.0;
    match lfo_key {
        None => {
            b.group(64.0, gy2, 560.0, gh, "LFO");
            b.text(84.0, gy2 + 70.0, 12.0, tr("SUB has no LFO").to_owned(), WHITE_T, Al::L, false);
        }
        Some(k) => {
            let lfo = format!("{base}.{k}");
            let x = b.row(
                64.0,
                gy2,
                "LFO",
                gh,
                66.0,
                42,
                &[
                    ("Freq.", format!("{lfo}.freq"), 0.0, 1.0),
                    ("Depth", format!("{lfo}.intensity"), 0.0, 127.0),
                    ("Phase", format!("{lfo}.start_phase"), 0.0, 127.0),
                    ("Delay", format!("{lfo}.delay"), 0.0, 127.0),
                    ("Random", format!("{lfo}.randomness"), 0.0, 127.0),
                    ("Freq. random", format!("{lfo}.freq_random"), 0.0, 127.0),
                    ("Stretch", format!("{lfo}.stretch"), 0.0, 127.0),
                ],
            );
            b.fix_real(&format!("{lfo}.freq"));
            let shapes = ["sine", "triangle", "square", "ramp_up", "ramp_down", "exp_down_1", "exp_down_2"];
            let labels = ["Sine", "Triangle", "Square", "Ramp up", "Ramp down", "Exp. 1", "Exp. 2"];
            let now = b.d.text(&format!("{lfo}.shape"));
            b.group(x + 14.0, gy2, 330.0, gh, "LFO shape");
            for (n, (s, l)) in shapes.iter().zip(labels).enumerate() {
                let (cx, cy) = ((n % 4) as f32, (n / 4) as f32);
                b.key(
                    x + 28.0 + cx * 76.0,
                    gy2 + 22.0 + cy * 32.0,
                    70.0,
                    26.0,
                    l,
                    now == *s,
                    9.0,
                    Some(Act::Set { t: Tgt::Path(format!("{lfo}.shape")), v: text_v(s) }),
                );
            }
            b.flag(x + 28.0 + 3.0 * 76.0, gy2 + 54.0, 70.0, 26.0, "Continuous", &format!("{lfo}.continuous"));
            if let Some(sw) = enabled_flag(owner, kind, false, &base) {
                b.flag(x + 28.0, gy2 + 86.0, 120.0, 26.0, "LFO on", &sw);
            }
            // a small display with the shape
            let (sx, sy, sw, sh) = (x + 14.0 + 330.0 + 14.0, gy2 + 4.0, 130.0, 66.0);
            b.lcd(sx, sy, sw, sh);
            b.p(
                sx + 8.0,
                sy + 6.0,
                sw - 16.0,
                sh - 12.0,
                What::Plot { pts: calc::lfo(&now, 80), dots: false, grid: (4, 2) },
            );
            b.glass(sx, sy, sw, sh);
        }
    }
}

fn tr_kind(kind: usize, owner: usize) -> String {
    let k = if owner == 2 {
        ["AMPLITUDE", "FREQUENCY", "BANDWIDTH", "FILTER"][kind.min(3)]
    } else {
        ["AMPLITUDE", "FREQUENCY", "FILTER"][kind.min(2)]
    };
    format!("{}  ·  {}", tr(["ADD · GLOBAL", "ADD · VOICE", "SUB", "PAD"][owner.min(3)]), tr(k))
}

/// The flag that turns an envelope or an LFO on in its owner (the voice's and SUB's have one; the global parts are on)
fn enabled_flag(owner: usize, kind: usize, env: bool, base: &str) -> Option<String> {
    let part = ["amp", "freq", "filter"][kind.min(2)];
    match owner {
        1 => Some(format!("{base}.{part}_{}_enabled", if env { "env" } else { "lfo" })),
        2 if env => Some(format!("{base}.{}_enabled", ["", "freq_env", "bandwidth_env", "filter"][kind.min(3)]))
            .filter(|_| kind > 0),
        _ => None,
    }
}

// ---- filters --------------------------------------------------------------------------------------------------------

fn tab_filters(b: &mut B<'_>) {
    let i = b.item();
    let owners = [("ADD · Global", "add"), ("ADD · Voice", "add"), ("SUB", "sub"), ("PAD", "pad")];
    b.sel_label(110.0, 138.0, "OWNER");
    for (k, (label, eng)) in owners.iter().enumerate() {
        let present = b.d.has(&format!("{i}.{eng}"));
        b.key(
            64.0,
            146.0 + k as f32 * 46.0,
            92.0,
            38.0,
            label,
            b.u.filter_owner == k,
            9.5,
            present.then_some(Act::Ui(Ui::FilterOwner(k))),
        );
    }
    let owner = b.u.filter_owner.min(3);
    let f = match owner {
        0 => format!("{i}.add.global.filter"),
        1 => format!("{i}.add.voices.{}.filter", b.u.voice.min(7)),
        2 => format!("{i}.sub.filter"),
        _ => format!("{i}.pad.global.filter"),
    };
    if !b.d.has(&f) {
        return b.engine_off(["add", "add", "sub", "pad"][owner]);
    }
    let (dx, dy, dw, dh) = (176.0, 146.0, 560.0, 276.0);
    b.lcd(dx, dy, dw, dh);
    let cat = b.d.text(&format!("{f}.category"));
    let cat_name = match cat.as_str() {
        "formant" => tr("FORMANT"),
        "state_variable" => tr("STATE VARIABLE"),
        _ => tr("ANALOG"),
    };
    b.text(
        dx + 16.0,
        dy + 24.0,
        11.5,
        format!("{}  ·  {}", tr(["ADD · GLOBAL", "ADD · VOICE", "SUB", "PAD"][owner]), cat_name),
        OORANGE,
        Al::L,
        true,
    );
    let fc = calc::hz(b.d.real(&format!("{f}.freq")));
    b.text(dx + dw - 16.0, dy + 24.0, 11.5, format!("{fc:.0} HZ"), ODIM, Al::R, true);
    b.p(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, What::Rule { light: false });
    b.p(
        dx + 16.0,
        dy + 48.0,
        dw - 32.0,
        dh - 76.0,
        What::Plot { pts: calc::filter_response(b.d, &f, 160), dots: false, grid: (6, 6) },
    );
    for (k, hz) in [("100", 100.0f32), ("1K", 1000.0), ("10K", 10000.0)].iter().enumerate() {
        let _ = k;
        let x = dx + 16.0 + (dw - 32.0) * (hz.1 / 20.0).log10() / 3.0;
        b.text(x, dy + dh - 10.0, 9.5, hz.0.to_owned(), ODIM, Al::C, true);
    }
    b.glass(dx, dy, dw, dh);
    // category and type
    b.group(772.0, 146.0, 264.0, 276.0, "Kind");
    for (k, (label, v)) in
        [("Analog", "analog"), ("Formant", "formant"), ("State variable", "state_variable")].iter().enumerate()
    {
        b.key(
            790.0,
            170.0 + k as f32 * 36.0,
            228.0,
            28.0,
            label,
            cat == *v,
            10.0,
            Some(Act::Set { t: Tgt::Path(format!("{f}.category")), v: text_v(v) }),
        );
    }
    let types = [
        ("LP1", 0),
        ("HP1", 1),
        ("LP2", 2),
        ("HP2", 3),
        ("BP", 4),
        ("Notch", 5),
        ("Peak", 6),
        ("L.shelf", 7),
        ("H.shelf", 8),
    ];
    let now = b.d.int(&format!("{f}.type"));
    let max = if cat == "analog" {
        9
    } else if cat == "state_variable" {
        4
    } else {
        0
    };
    for (k, (label, v)) in types.iter().take(max).enumerate() {
        let (cx, cy) = ((k % 3) as f32, (k / 3) as f32);
        b.key(
            790.0 + cx * 78.0,
            284.0 + cy * 34.0,
            72.0,
            26.0,
            label,
            now == *v,
            9.0,
            Some(Act::Set { t: Tgt::Path(format!("{f}.type")), v: Value::int(*v) }),
        );
    }
    let (gy, gh) = (446.0, 124.0);
    let x1 = b.row(
        64.0,
        gy,
        "Filter",
        gh,
        72.0,
        42,
        &[
            ("Cutoff", format!("{f}.freq"), 0.0, 127.0),
            ("Reso.", format!("{f}.q"), 0.0, 127.0),
            ("Stages", format!("{f}.stages"), 0.0, 4.0),
            ("Key track", format!("{f}.freq_track"), 0.0, 127.0),
            ("Gain", format!("{f}.gain"), 0.0, 127.0),
        ],
    );
    if cat == "formant" {
        b.row(
            x1 + 14.0,
            gy,
            "Formants",
            gh,
            72.0,
            42,
            &[
                ("Formants", format!("{f}.num_formants"), 1.0, 12.0),
                ("Slowness", format!("{f}.formant_slowness"), 0.0, 127.0),
                ("Clearness", format!("{f}.vowel_clearness"), 0.0, 127.0),
                ("Center", format!("{f}.center_freq"), 0.0, 127.0),
                ("Octaves", format!("{f}.octaves_freq"), 0.0, 127.0),
            ],
        );
        b.row(
            64.0,
            gy + gh + 16.0,
            "Vowel sequence",
            gh,
            72.0,
            42,
            &[
                ("Length", format!("{f}.sequence_size"), 1.0, 8.0),
                ("Stretch", format!("{f}.sequence_stretch"), 0.0, 127.0),
            ],
        );
        b.flag(240.0, gy + gh + 16.0 + 40.0, 120.0, 28.0, "Reversed", &format!("{f}.sequence_reversed"));
    }
    if owner == 1 {
        b.flag(
            64.0,
            gy + gh + 16.0 + if cat == "formant" { 0.0 } else { 20.0 },
            120.0,
            28.0,
            "Filter on",
            &format!("{}.filter_enabled", f.trim_end_matches(".filter")),
        );
    } else if owner == 2 {
        b.flag(
            64.0,
            gy + gh + 36.0,
            120.0,
            28.0,
            "Filter on",
            &format!("{}.filter_enabled", f.trim_end_matches(".filter")),
        );
    }
}

// ---- effects --------------------------------------------------------------------------------------------------------

const KINDS: [(&str, &str); 9] = [
    ("None", "none"),
    ("Reverb", "reverb"),
    ("Echo", "echo"),
    ("Chorus", "chorus"),
    ("Phaser", "phaser"),
    ("AlienWah", "alienwah"),
    ("Distortion", "distortion"),
    ("EQ", "eq"),
    ("Dyn. filter", "dynamic_filter"),
];

/// The names of an effect's parameters (the original's order), the ones the face names
fn fx_names(kind: &str) -> &'static [&'static str] {
    match kind {
        "reverb" => &[
            "Volume",
            "Pan",
            "Time",
            "Initial delay",
            "Delay feedback",
            "",
            "",
            "Low pass",
            "High pass",
            "Damping",
            "Type",
            "Room size",
            "Bandwidth",
        ],
        "echo" => &["Volume", "Pan", "Delay", "L/R delay", "L/R cross", "Feedback", "Damping"],
        "chorus" => &[
            "Volume",
            "Pan",
            "LFO freq.",
            "LFO random",
            "LFO type",
            "LFO stereo",
            "Depth",
            "Delay",
            "Feedback",
            "L/R cross",
            "Flanger",
            "Subtract",
        ],
        "phaser" => &[
            "Volume",
            "Pan",
            "LFO freq.",
            "LFO random",
            "LFO type",
            "LFO stereo",
            "Depth",
            "Feedback",
            "Stages",
            "L/R cross",
            "Subtract",
            "Phase",
            "Hyper",
            "Distortion",
        ],
        "alienwah" => &[
            "Volume",
            "Pan",
            "LFO freq.",
            "LFO random",
            "LFO type",
            "LFO stereo",
            "Depth",
            "Feedback",
            "Delay",
            "L/R cross",
            "Phase",
        ],
        "distortion" => &[
            "Volume",
            "Pan",
            "L/R cross",
            "Drive",
            "Level",
            "Type",
            "Negate",
            "Low pass",
            "High pass",
            "Stereo",
            "Pre-filter",
        ],
        "eq" => &[
            "Gain",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "Band 1 type",
            "Band 1 freq.",
            "Band 1 gain",
            "Band 1 Q",
            "Band 1 stages",
        ],
        "dynamic_filter" => &[
            "Volume",
            "Pan",
            "LFO freq.",
            "LFO random",
            "LFO type",
            "LFO stereo",
            "Depth",
            "Amp. sense",
            "Sense invert",
            "Smooth",
        ],
        _ => &[],
    }
}

fn tab_effects(b: &mut B<'_>) {
    let s = b.u.slot.min(2);
    let ep = format!("effects.{s}");
    b.sel_label(110.0, 138.0, "SLOT");
    for k in 0..3 {
        let kind = b.d.text(&format!("effects.{k}.kind"));
        let on = kind != "none" && !kind.is_empty();
        let label: &'static str = ITEM_LABELS[k];
        b.key(64.0, 146.0 + k as f32 * 46.0, 68.0, 38.0, label, k == s, 13.0, Some(Act::Ui(Ui::Slot(k))));
        b.led(148.0, 146.0 + k as f32 * 46.0 + 19.0, on, None);
    }
    let kind = b.d.text(&format!("{ep}.kind"));
    let (dx, dy, dw, dh) = (176.0, 146.0, 560.0, 130.0);
    b.lcd(dx, dy, dw, dh);
    let kind_label = KINDS.iter().find(|(_, k)| *k == kind).map_or("None", |(l, _)| *l);
    b.text(dx + 16.0, dy + 24.0, 11.5, format!("{} {}", tr("EFFECT"), s + 1), OORANGE, Al::L, true);
    let route = ["Next effect", "Part output", "Dry output"][(b.d.int(&format!("{ep}.route")).clamp(0, 2)) as usize];
    b.text(dx + dw - 16.0, dy + 24.0, 11.5, tr(route).to_uppercase(), ODIM, Al::R, true);
    b.p(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, What::Rule { light: false });
    b.text(dx + 16.0, dy + 84.0, 40.0, tr(kind_label).to_owned(), OTEXT, Al::L, true);
    if b.d.flag(&format!("{ep}.bypass")) {
        b.text(dx + dw - 16.0, dy + 84.0, 16.0, tr("BYPASSED").to_owned(), ODIM, Al::R, true);
    }
    b.glass(dx, dy, dw, dh);
    // the kind
    b.group(772.0, 146.0, 264.0, 130.0, "Route");
    for (k, (label, v)) in [("Next effect", 0), ("Part output", 1), ("Dry output", 2)].iter().enumerate() {
        b.key(
            790.0,
            168.0 + k as f32 * 32.0,
            228.0,
            26.0,
            label,
            b.d.int(&format!("{ep}.route")) == *v,
            9.5,
            Some(Act::Set { t: Tgt::Path(format!("{ep}.route")), v: Value::int(*v) }),
        );
    }
    for (k, (label, v)) in KINDS.iter().enumerate() {
        let (cx, cy) = ((k % 5) as f32, (k / 5) as f32);
        b.key(
            176.0 + cx * 112.0,
            296.0 + cy * 34.0,
            104.0,
            28.0,
            label,
            kind == *v,
            9.5,
            Some(Act::Set { t: Tgt::Path(format!("{ep}.kind")), v: text_v(v) }),
        );
    }
    b.flag(772.0, 296.0, 126.0, 28.0, "Bypass", &format!("{ep}.bypass"));
    // the parameters
    let names = fx_names(&kind);
    let gy = 392.0;
    if names.is_empty() {
        b.text(
            176.0,
            384.0 + 40.0,
            14.0,
            tr("Choose an effect to edit its parameters").to_owned(),
            WHITE_T,
            Al::L,
            false,
        );
        return;
    }
    b.group(64.0, gy, 972.0, 330.0, "Parameters");
    b.kp(130.0, gy + 70.0, 42, "Preset", &format!("{ep}.preset"), 0.0, 127.0, true);
    let shown: Vec<(usize, &'static str)> =
        names.iter().enumerate().filter(|(_, n)| !n.is_empty()).map(|(i, n)| (i, *n)).collect();
    for (k, (idx, name)) in shown.iter().enumerate() {
        let (cx, cy) = (k % 10, k / 10);
        b.kp(
            230.0 + cx as f32 * 88.0,
            gy + 70.0 + cy as f32 * 112.0,
            42,
            name,
            &format!("{ep}.par.{idx}"),
            0.0,
            127.0,
            true,
        );
    }
}

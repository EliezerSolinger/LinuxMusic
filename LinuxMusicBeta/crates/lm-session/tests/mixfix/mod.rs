//! Mixing regression helpers (from the mixing audit, docs/mixagem-auditoria.md): a session on a document, synthetic
//! audio tracks, channels, offline export; every measurement is in-process (no input to the system)
#![allow(dead_code)]
pub use crate::common::*;
use lm_base::{Cancel, Label, Progress};
use lm_session::export::{ExportTarget, export};
use lm_session::{Session};
use lm_state::{NodeId, PathStep, ROOT, Resource, Value};

pub const SR: usize = 48_000;
pub const TAU: f32 = std::f32::consts::TAU;

pub fn real(v: f64) -> Value {
    Value::real(v).expect("finite")
}
pub fn text_id(id: NodeId) -> Value {
    Value::text(id.to_string())
}

pub struct Rig {
    pub s: Session,
    pub dir: TempDir,
    pub n: usize,
}

impl Rig {
    /// `clean`: the desk's VCA colour and hiss off (plain arithmetic)
    pub fn new(name: &str, clean: bool) -> Rig {
        let dir = TempDir::new(name);
        let mut config = config(&dir);
        let all = lm_session::internal_descriptors();
        config.registry = lm_plugin::Registry::new(&all).expect("registry");
        let mut s = Session::new(config).expect("session");
        s.create(dir.join("mix")).expect("create");
        let mut r = Rig { s, dir, n: 0 };
        if clean {
            r.put(ROOT, &["mixer", "vca"], Value::bool(false));
            r.put(ROOT, &["mixer", "noise"], Value::bool(false));
        }
        r
    }

    pub fn put(&mut self, id: NodeId, path: &[&str], v: Value) {
        let steps: Vec<PathStep> = path.iter().map(|k| PathStep::key(k)).collect();
        self.s.document_mut().transact(Label::new("test"), |e| e.set(id, &steps, v)).expect("set");
        settle(&mut self.s);
    }
    pub fn putf(&mut self, id: NodeId, path: &[&str], v: f64) {
        self.put(id, path, real(v));
    }
    pub fn putb(&mut self, id: NodeId, path: &[&str], v: bool) {
        self.put(id, path, Value::bool(v));
    }

    pub fn nchan(&self) -> usize {
        self.s.document().root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len)
    }

    /// A mixer channel (mono as the desk's unless `stereo`), appended
    pub fn chan(&mut self, name: &str, stereo: bool, extra: &[(&str, Value)]) -> NodeId {
        let n = self.nchan();
        let mut fields = vec![("name", Value::text(name)), ("stereo", Value::bool(stereo))];
        for (k, v) in extra {
            fields.push((k, v.clone()));
        }
        let mut id = None;
        self.s
            .document_mut()
            .transact(Label::new("test.chan"), |e| {
                id = Some(e.insert(ROOT, "mixer.channels", n, Value::object(fields))?);
                Ok(())
            })
            .expect("chan");
        settle(&mut self.s);
        id.expect("id")
    }

    /// A track playing `l`/`r` (48 kHz) from tick 0 into channel `to`; returns the track
    pub fn audio(&mut self, name: &str, l: &[f32], r: &[f32], to: NodeId) -> NodeId {
        self.n += 1;
        let wav = self.dir.join(&format!("src{}.wav", self.n));
        let spec = lm_sys_sndfile::WriteSpec {
            format: lm_sys_sndfile::WriteFormat::Wav(lm_sys_sndfile::Sample::Float32),
            rate: SR as u32,
            channels: 2,
        };
        let mut w = lm_sys_sndfile::Writer::create(&wav, spec, lm_sys_sndfile::Existing::Fail).expect("wav");
        let data: Vec<f32> = l.iter().zip(r).flat_map(|(a, b)| [*a, *b]).collect();
        w.write_f32(&data).expect("write");
        w.close().expect("close");
        let imported = lm_io::import_file(
            &wav,
            self.s.project().folder.root(),
            SR as u32,
            &Cancel::new(),
            &Progress::new(),
        )
        .expect("import");
        let ticks = ((l.len() as f64) / (SR as f64) * 1920.0).round() as i64;
        let mut tr = None;
        self.s
            .document_mut()
            .transact(Label::new("test.track"), |e| {
                let n = e.find(ROOT).and_then(|r| r.get("tracks").map(Value::len)).unwrap_or(0);
                let t = e.insert(ROOT, "tracks", n, Value::object([("name", Value::text(name))]))?;
                let lane = Value::object([("source", Value::resource(Resource::new("audio", &imported.key)?))]);
                e.insert(
                    t,
                    "items",
                    0,
                    Value::object([
                        ("kind", Value::text("audio")),
                        ("start", Value::int(0)),
                        ("length", Value::int(ticks)),
                        ("lanes", Value::list([lane])),
                    ]),
                )?;
                tr = Some(t);
                Ok(())
            })
            .expect("item");
        settle(&mut self.s);
        let t = tr.expect("track");
        self.route_track(t, to);
        t
    }

    pub fn mono(&mut self, name: &str, x: &[f32], to: NodeId) -> NodeId {
        self.audio(name, x, x, to)
    }

    pub fn route_track(&mut self, t: NodeId, to: NodeId) {
        self.s
            .document_mut()
            .transact(Label::new("test.route"), |e| {
                let out =
                    e.find(t).and_then(|n| n.get("outputs").and_then(|l| l.at(0)).and_then(|o| o.get("id").cloned()));
                let out = NodeId::parse(out.and_then(|v| v.as_text().map(str::to_owned)).unwrap_or_default().as_str())?;
                e.set(out, &[PathStep::key("to")], text_id(to))
            })
            .expect("route");
        settle(&mut self.s);
    }

    pub fn route_channel(&mut self, c: NodeId, to: NodeId) {
        self.put(c, &["output"], text_id(to));
    }

    /// An insert on a channel (or the master) at `index`
    pub fn insert(&mut self, owner: NodeId, index: usize, plugin: &str, version: i64, params: &[(&str, f64)]) -> NodeId {
        let p: Vec<(&str, Value)> = params.iter().map(|(k, v)| (*k, real(*v))).collect();
        let state = Value::object([("params", Value::object(p))]);
        let node = Value::object([
            ("plugin", Value::text(plugin)),
            ("version", Value::int(version)),
            ("state", state),
        ]);
        let mut id = None;
        self.s
            .document_mut()
            .transact(Label::new("test.insert"), |e| {
                id = Some(e.insert(owner, "inserts", index, node)?);
                Ok(())
            })
            .expect("insert");
        settle(&mut self.s);
        id.expect("id")
    }

    pub fn render(&mut self, name: &str) -> (Vec<f32>, Vec<f32>) {
        let path = self.dir.join(&format!("{name}.wav"));
        export(self.s.export_job(), &ExportTarget::wav(path.clone()), &Cancel::new(), &Progress::new()).expect("export");
        read_stereo(&path)
    }
}

pub fn read_stereo(path: &std::path::Path) -> (Vec<f32>, Vec<f32>) {
    let mut r = lm_sys_sndfile::Reader::open(path).expect("open");
    let mut buf = vec![0.0f32; r.info().frames as usize * 2];
    let n = r.read_f32(&mut buf).expect("read");
    buf.truncate(n * 2);
    (buf.iter().step_by(2).copied().collect(), buf.iter().skip(1).step_by(2).copied().collect())
}

pub fn sine(f: f32, amp: f32, secs: f32) -> Vec<f32> {
    (0..(secs * SR as f32) as usize).map(|i| (i as f32 * f * TAU / SR as f32).sin() * amp).collect()
}
pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}
pub fn from_db(d: f32) -> f32 {
    10f32.powf(d / 20.0)
}
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |p, v| p.max(v.abs()))
}
pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len() as f64).sqrt() as f32
}
pub fn sl(x: &[f32], a: f32, b: f32) -> &[f32] {
    let (a, b) = ((a * SR as f32) as usize, (b * SR as f32) as usize);
    &x[a.min(x.len())..b.min(x.len())]
}
/// Amplitude of the component at `f` (Goertzel)
pub fn tone(x: &[f32], f: f32) -> f32 {
    let w = TAU * f / SR as f32;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let p = w as f64 * i as f64;
        re += *v as f64 * p.cos();
        im += *v as f64 * p.sin();
    }
    (2.0 * (re * re + im * im).sqrt() / x.len().max(1) as f64) as f32
}
/// True peak (4x, windowed sinc)
pub fn true_peak(x: &[f32]) -> f32 {
    let taps = 24i32;
    let mut best = peak(x);
    for i in taps as usize..x.len().saturating_sub(taps as usize) {
        if x[i].abs() < best * 0.5 {
            continue;
        }
        for ph in 1..4 {
            let frac = ph as f32 / 4.0;
            let mut acc = 0.0f32;
            for k in -taps + 1..=taps {
                let t = k as f32 - frac;
                let s = if t.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t) };
                let wn = 0.5 + 0.5 * (std::f32::consts::PI * t / taps as f32).cos();
                acc += x[(i as i32 + k) as usize] * s * wn;
            }
            best = best.max(acc.abs());
        }
    }
    best
}
pub fn first_above(x: &[f32], thr: f32) -> Option<usize> {
    x.iter().position(|v| v.abs() > thr)
}
/// Sweep of tone steps of `seg` seconds at each freq, amp
pub fn steps(freqs: &[f32], amp: f32, seg: f32) -> Vec<f32> {
    freqs.iter().flat_map(|f| sine(*f, amp, seg)).collect()
}
/// level (dB re 1) of the tone at f in the settled part of segment k
pub fn seg_level(x: &[f32], k: usize, seg: f32, f: f32) -> f32 {
    db(tone(sl(x, k as f32 * seg + seg * 0.5, (k + 1) as f32 * seg - 0.02), f))
}
pub fn report(tag: &str, msg: String) {
    eprintln!("AUDIT {tag}: {msg}");
}

//! Design tables kept between runs: a folder of files (one per table, written when a table is first built) and a
//! bundle shipped with the program (the factory configurations, made by a tool and embedded in the binary).
//!
//! A table is a pure function of its [`TableKey`] and of the design code, so what is stored is looked up by a hash of
//! the key's full text and of [`DESIGN_VERSION`], and checked on load three ways: the key text stored in the entry must
//! equal the asked key's, the version must be the current one, and a checksum over the entry must hold. An entry that
//! fails any of them is ignored (the table is then built, and a file rewritten). Every number is stored as its exact
//! bits, so a loaded table equals a built one bit for bit (a test holds that).
//!
//! Loading and saving happen where the table would be built: off the audio thread.

use super::{DesignTable, LoopDesign, TableKey};
use crate::resonate::dispersion::{BiquadFit, DispersionFit, MAX_BIQUADS};
use crate::resonate::loss::{LossFit, Section};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The version of the design code (the loop design, the dispersion and loss fits, the key's meaning). Bump it whenever
/// the algorithm or a constant it uses changes the designs: every stored table then stops matching and is built again.
/// `the_design_fingerprint_holds` fails when a change forgets to.
pub const DESIGN_VERSION: u32 = 2;

const ENTRY_MAGIC: &[u8; 4] = b"LMDT";
const BUNDLE_MAGIC: &[u8; 4] = b"LMDB";

/// Most bytes the folder of files may hold: past it the oldest files go when a new one is written.
const FOLDER_MAX_BYTES: u64 = 256 << 20;

/// FNV-1a, 64 bits: not a secure hash, a fingerprint against damage and against a stale file.
fn fnv64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The key's full text: the `Debug` of every field (a float prints as the shortest text that reads back to the same
/// bits, so equal texts are equal keys).
fn key_text(key: &TableKey) -> String {
    // a development build also names the design source it was built from (see `build.rs`), so that editing the design
    // never serves the tables the old code made; the tables shipped with the program are looked up by the plain key
    format!("{key:?}")
}

/// The text a table is looked up by in the folder.
fn folder_text(key: &TableKey) -> String {
    if cfg!(debug_assertions) || option_env!("LM_DESIGN_DEV").is_some() {
        format!("{key:?}|source={}", env!("LM_DESIGN_SOURCE_HASH"))
    } else {
        key_text(key)
    }
}

/// The hash a table is stored under.
fn key_hash(text: &str) -> u64 {
    fnv64(text.as_bytes()) ^ u64::from(DESIGN_VERSION).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
    fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.u64()?))
    }
}

fn put_design(w: &mut Writer, d: &LoopDesign) -> Option<()> {
    // the first-order dispersion is empty in a waveguide design: one byte
    let e = &d.dispersion;
    if e.a.to_bits() == 0 && e.sections == 0 && e.rms_cents.to_bits() == 0 && e.max_cents.to_bits() == 0 {
        w.u8(0);
    } else {
        w.u8(1);
        w.f64(e.a);
        w.u32(u32::try_from(e.sections).ok()?);
        w.f64(e.rms_cents);
        w.f64(e.max_cents);
    }
    let b = &d.biquad;
    if b.sections > MAX_BIQUADS || b.k1[b.sections..].iter().chain(&b.k2[b.sections..]).any(|v| v.to_bits() != 0) {
        return None;
    }
    w.u8(b.sections as u8);
    for j in 0..b.sections {
        w.f32(b.k1[j]);
    }
    for j in 0..b.sections {
        w.f32(b.k2[j]);
    }
    w.f64(b.rms_cents);
    w.f64(b.max_cents);
    w.f64(b.delay0);
    w.f64(d.loss.g);
    for s in &d.loss.sec {
        s.n.iter().chain(&s.d).for_each(|&v| w.f64(v));
    }
    w.f64(d.loss.rms_rel_err);
    d.tau_eff.iter().chain(&d.read_delay).for_each(|&v| w.f64(v));
    w.u8(u8::try_from(d.lines).ok()?);
    w.f64(d.period);
    w.f64(d.tau_filters);
    Some(())
}

fn get_design(r: &mut Reader) -> Option<LoopDesign> {
    let dispersion = match r.u8()? {
        0 => DispersionFit { a: 0.0, sections: 0, rms_cents: 0.0, max_cents: 0.0 },
        1 => DispersionFit { a: r.f64()?, sections: r.u32()? as usize, rms_cents: r.f64()?, max_cents: r.f64()? },
        _ => return None,
    };
    let sections = usize::from(r.u8()?);
    if sections > MAX_BIQUADS {
        return None;
    }
    let mut biquad = BiquadFit::NONE;
    biquad.sections = sections;
    for j in 0..sections {
        biquad.k1[j] = r.f32()?;
    }
    for j in 0..sections {
        biquad.k2[j] = r.f32()?;
    }
    biquad.rms_cents = r.f64()?;
    biquad.max_cents = r.f64()?;
    biquad.delay0 = r.f64()?;
    let g = r.f64()?;
    let mut sec = [Section::UNITY; crate::resonate::loss::LOSS_SECTIONS];
    for s in &mut sec {
        s.n = [r.f64()?, r.f64()?];
        s.d = [r.f64()?, r.f64()?];
    }
    let loss = LossFit { g, sec, rms_rel_err: r.f64()? };
    let tau_eff = [r.f64()?, r.f64()?];
    let read_delay = [r.f64()?, r.f64()?];
    let lines = usize::from(r.u8()?);
    Some(LoopDesign { dispersion, biquad, loss, tau_eff, read_delay, lines, period: r.f64()?, tau_filters: r.f64()? })
}

/// One table as an entry (`None` if some design cannot be written exactly, which never happens to a built one).
pub fn encode(table: &DesignTable) -> Option<Vec<u8>> {
    encode_as(table, &key_text(&table.key))
}

fn encode_as(table: &DesignTable, text: &str) -> Option<Vec<u8>> {
    let mut w = Writer(Vec::with_capacity(64 + text.len() + table.nodes.len() * 280));
    w.0.extend_from_slice(ENTRY_MAGIC);
    w.u32(DESIGN_VERSION);
    w.u32(u32::try_from(text.len()).ok()?);
    w.0.extend_from_slice(text.as_bytes());
    w.u32(table.first as u32);
    w.u32(u32::try_from(table.nodes.len()).ok()?);
    for d in &table.nodes {
        put_design(&mut w, d)?;
    }
    let sum = fnv64(&w.0);
    w.u64(sum);
    Some(w.0)
}

/// The table of `key` from an entry, or `None` when the entry is damaged, from another design version, or of another
/// key.
pub fn decode(bytes: &[u8], key: &TableKey) -> Option<DesignTable> {
    decode_as(bytes, key, &key_text(key))
}

fn decode_as(bytes: &[u8], key: &TableKey, text: &str) -> Option<DesignTable> {
    let (body, sum) = bytes.split_at(bytes.len().checked_sub(8)?);
    if u64::from_le_bytes(sum.try_into().ok()?) != fnv64(body) {
        return None;
    }
    let mut r = Reader { b: body, i: 0 };
    if r.take(4)? != ENTRY_MAGIC || r.u32()? != DESIGN_VERSION {
        return None;
    }
    let len = r.u32()? as usize;
    if r.take(len)? != text.as_bytes() {
        return None;
    }
    let first = r.u32()? as i32;
    let count = r.u32()? as usize;
    // what the key says the table spans
    let (want_first, want_count) = DesignTable::span_of(key);
    if first != want_first || count != want_count {
        return None;
    }
    let mut nodes = Vec::with_capacity(count);
    for _ in 0..count {
        nodes.push(get_design(&mut r)?);
    }
    (r.i == body.len()).then_some(DesignTable { fs: key.fs, key: *key, first, nodes })
}

/// A bundle of tables: what the tool makes and the program ships.
pub fn bundle(tables: &[DesignTable]) -> Vec<u8> {
    let entries: Vec<(u64, Vec<u8>)> =
        tables.iter().filter_map(|t| encode(t).map(|e| (key_hash(&key_text(&t.key)), e))).collect();
    let mut w = Writer(Vec::new());
    w.0.extend_from_slice(BUNDLE_MAGIC);
    w.u32(DESIGN_VERSION);
    w.u32(entries.len() as u32);
    let mut offset = 16 + 24 * entries.len() as u64;
    for (h, e) in &entries {
        w.u64(*h);
        w.u64(offset);
        w.u64(e.len() as u64);
        offset += e.len() as u64;
    }
    // (the header's own bytes: magic, version, count, then 4 reserved for alignment)
    let mut out = w.0;
    out.splice(12..12, [0u8; 4]);
    for (_, e) in entries {
        out.extend_from_slice(&e);
    }
    out
}

/// The entries of a bundle by hash; empty when the bundle is damaged or of another design version.
fn index_bundle(bytes: &'static [u8]) -> HashMap<u64, &'static [u8]> {
    let mut map = HashMap::new();
    let mut r = Reader { b: bytes, i: 0 };
    let ok = (|| {
        if r.take(4)? != BUNDLE_MAGIC || r.u32()? != DESIGN_VERSION {
            return None;
        }
        let count = r.u32()? as usize;
        r.take(4)?;
        for _ in 0..count {
            let (h, off, len) = (r.u64()?, r.u64()? as usize, r.u64()? as usize);
            map.insert(h, bytes.get(off..off.checked_add(len)?)?);
        }
        Some(())
    })();
    if ok.is_none() {
        map.clear();
    }
    map
}

#[derive(Default)]
struct State {
    /// The folder of files: `None` before anything chose, `Some(None)` for none
    dir: Option<Option<PathBuf>>,
    shipped: Vec<HashMap<u64, &'static [u8]>>,
}

static STATE: Mutex<State> = Mutex::new(State { dir: None, shipped: Vec::new() });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the tables are kept between runs (`None`: nowhere). Without a call, `$LM_DESIGN_CACHE` (`off` for nowhere),
/// else the platform's cache folder.
pub fn set_cache_dir(dir: Option<PathBuf>) {
    state().dir = Some(dir);
}

/// Registers a bundle embedded in the program: its tables are found before the folder is looked at.
pub fn register_shipped(bytes: &'static [u8]) {
    let map = index_bundle(bytes);
    state().shipped.push(map);
}

/// Forgets the registered bundles (for tests of a design that takes seconds).
pub fn clear_shipped() {
    state().shipped.clear();
}

fn default_dir() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("LM_DESIGN_CACHE") {
        return (v != "off" && !v.is_empty()).then(|| PathBuf::from(v));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Caches/LinuxMusicBeta/design-tables")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
            .join("linuxmusic/design-tables")
    })
}

fn dir() -> Option<PathBuf> {
    let mut s = state();
    s.dir.get_or_insert_with(default_dir).clone()
}

fn file_of(dir: &Path, hash: u64) -> PathBuf {
    dir.join(format!("{hash:016x}.lmdt"))
}

/// The file the folder keeps `key`'s table in (`None` if there is no folder).
pub fn path_of(key: &TableKey) -> Option<PathBuf> {
    Some(file_of(&dir()?, key_hash(&folder_text(key))))
}

/// The table of `key` from the shipped bundles only.
pub fn load_shipped(key: &TableKey) -> Option<DesignTable> {
    let hash = key_hash(&key_text(key));
    let shipped: Option<&'static [u8]> = state().shipped.iter().find_map(|m| m.get(&hash).copied());
    shipped.and_then(|b| decode(b, key))
}

/// The stored table of `key`: from the shipped bundles, else from the folder; `None` if there is none that holds.
pub fn load(key: &TableKey) -> Option<DesignTable> {
    if let Some(t) = load_shipped(key) {
        return Some(t);
    }
    let hash = key_hash(&folder_text(key));
    let bytes = std::fs::read(file_of(&dir()?, hash)).ok()?;
    decode_as(&bytes, key, &folder_text(key))
}

/// Writes the table to the folder (atomically: a file under another name, then a rename), best effort.
pub fn save(table: &DesignTable) {
    let Some(dir) = dir() else { return };
    let Some(bytes) = encode_as(table, &folder_text(&table.key)) else { return };
    let hash = key_hash(&folder_text(&table.key));
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = dir.join(format!(
        "{hash:016x}.tmp-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let done = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&tmp, &bytes))
        .and_then(|()| std::fs::rename(&tmp, file_of(&dir, hash)));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    prune(&dir);
}

/// Keeps the folder under [`FOLDER_MAX_BYTES`]: the oldest files go first.
fn prune(dir: &Path) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = read
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "lmdt"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= FOLDER_MAX_BYTES {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if total <= FOLDER_MAX_BYTES {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
pub fn fnv64_for_tests(bytes: &[u8]) -> u64 {
    fnv64(bytes)
}

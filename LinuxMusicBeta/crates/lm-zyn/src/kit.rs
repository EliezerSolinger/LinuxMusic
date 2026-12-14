//! The whole instrument: [`Built`] (everything immutable a note needs, made off the audio thread: the parameters, the
//! ADD wave tables, the PAD banks) and [`Note`] (one sounding note, pre-sized for a `Built`, started and rendered
//! without allocating).
//!
//! # Build and swap
//!
//! `Built::build` is the expensive step (hundreds of IFFTs for ADD tables, up to dozens of big ones for PAD) and runs
//! on a build thread with a progress callback. The result is shared (`Arc<Built>`); a note is given `&Built` on
//! every call, never an `Arc`, so no note drops the last reference on the audio thread. To change a patch the
//! caller builds a new `Built` and a new set of [`Note`]s; the old notes keep rendering against the old `Built`
//! until they end (the instrument framework's adopt crossfade), so a half-built instrument is never heard.
//!
//! # Tables decided at build, not at note start
//!
//! `OscilGen::get` is one 1024-point IFFT plus the spectral work. The benchmark in the tests
//! (`measure_oscil_get`, ignored by default; run with `-- --ignored --nocapture`) shows its cost; with the
//! eight voices and their modulators a chord would need up to dozens of them in one block, so the tables are made for
//! every key at build (a few ms per voice) and a note only picks one. Memory: 128 keys x 4 KiB per table (x4 random
//! variants where phase or amplitude randomness is on), a few MB per instrument.

use std::sync::Arc;

use crate::add::{AddNote, AddTables, build_tables};
use crate::note::{Controls, TICK};
use crate::pad::PadBank;
use crate::pad_note::PadNote;
use crate::params::{Instrument, KitItem};
use crate::rng::Rng;
use crate::sub::SubNote;
use crate::xiz::Customs;

/// An item's engines, built
#[derive(Clone, Debug)]
pub struct BuiltItem {
    pub item: KitItem,
    pub add_tables: Option<Arc<AddTables>>,
    pub pad_bank: Option<Arc<PadBank>>,
}

/// The immutable instrument a [`Note`] plays
#[derive(Clone, Debug)]
pub struct Built {
    pub sample_rate: f32,
    pub instrument: Instrument,
    pub items: Vec<BuiltItem>,
}

impl Built {
    /// Builds the instrument. `key_hz` gives each key's frequency (the project's tuning); `progress(done, total)`
    /// counts the engines built; `seed` makes the random variants and the PAD phases
    pub fn build(
        ins: &Instrument,
        customs: &Customs,
        sample_rate: f32,
        seed: u32,
        key_hz: &[f32; 128],
        progress: &mut dyn FnMut(usize, usize),
    ) -> Built {
        let total: usize = ins.items.iter().map(|i| i.add.is_some() as usize + i.pad.is_some() as usize).sum();
        let mut done = 0;
        let mut rng = Rng::new(seed);
        let mut items = Vec::with_capacity(ins.items.len());
        for item in &ins.items {
            let add_tables = item.add.as_ref().map(|a| {
                let t = Arc::new(build_tables(a, &customs.add, sample_rate, rng.next_u32(), key_hz));
                done += 1;
                progress(done, total);
                t
            });
            let pad_bank = item.pad.as_ref().map(|p| {
                let b = PadBank::build(p, sample_rate, rng.next_u32(), customs.pad.as_deref(), &mut |_, _| {});
                done += 1;
                progress(done, total);
                Arc::new(b)
            });
            items.push(BuiltItem { item: item.clone(), add_tables, pad_bank });
        }
        Built { sample_rate, instrument: ins.clone(), items }
    }

    /// Equal temperament, A4 = 440 Hz, for the tests and for callers without a tuning
    pub fn equal_temperament() -> [f32; 128] {
        core::array::from_fn(|k| 440.0 * libm::powf(2.0, (k as f32 - 69.0) / 12.0))
    }
}

#[derive(Debug)]
struct ItemNote {
    add: Option<AddNote>,
    sub: Option<SubNote>,
    pad: Option<PadNote>,
    on: bool,
}

/// One sounding note of the whole instrument
#[derive(Debug)]
pub struct Note {
    items: Vec<ItemNote>,
    phase: usize,
    active: bool,
    start_freq: f32,
    time_s: f32,
}

impl Note {
    /// Pre-sizes a note for `built`: everything it will ever need
    pub fn new(built: &Built) -> Self {
        let sr = built.sample_rate;
        let items = built
            .items
            .iter()
            .map(|b| ItemNote {
                add: b.item.add.as_ref().map(|p| AddNote::new(p, sr)),
                sub: b.item.sub.as_ref().map(|p| SubNote::new(p, sr)),
                pad: b.item.pad.as_ref().map(|p| PadNote::new(p, sr)),
                on: false,
            })
            .collect();
        Self { items, phase: 0, active: false, start_freq: 440.0, time_s: 0.0 }
    }

    /// Starts the note (no allocation). `velocity` is 0..1 (already through the part's sensing if wanted)
    pub fn start(&mut self, built: &Built, key: u8, freq: f32, velocity: f32, seed: u32, time_s: f32) {
        self.phase = 0;
        self.active = false;
        self.start_freq = freq;
        self.time_s = time_s;
        let mut rng = Rng::new(seed);
        let matching: [bool; 16] = {
            let mut m = [false; 16];
            for i in built.instrument.matching(key) {
                if i < 16 {
                    m[i] = true;
                }
            }
            m
        };
        for (i, (it, b)) in self.items.iter_mut().zip(&built.items).enumerate() {
            it.on = matching.get(i).copied().unwrap_or(false);
            if !it.on {
                continue;
            }
            if let (Some(n), Some(p), Some(t)) = (it.add.as_mut(), b.item.add.as_ref(), b.add_tables.as_ref()) {
                n.start(p, t, key, freq, velocity, rng.next_u32(), time_s);
                self.active |= n.active();
            }
            if let (Some(n), Some(p)) = (it.sub.as_mut(), b.item.sub.as_ref()) {
                n.start(p, key, freq, velocity, rng.next_u32(), time_s);
                self.active |= n.active();
            }
            if let (Some(n), Some(p), Some(bank)) = (it.pad.as_mut(), b.item.pad.as_ref(), b.pad_bank.as_ref()) {
                n.start(p, bank, key, freq, velocity, rng.next_u32(), time_s);
                self.active |= n.active();
            }
        }
    }

    pub fn release(&mut self) {
        for it in &mut self.items {
            if let Some(n) = it.add.as_mut() {
                n.release();
            }
            if let Some(n) = it.sub.as_mut() {
                n.release();
            }
            if let Some(n) = it.pad.as_mut() {
                n.release();
            }
        }
    }

    /// Whether every engine of the note has ended
    pub fn finished(&self) -> bool {
        !self.active
    }

    /// Renders `left.len()` samples (`right` the same) at `freq_now` Hz (bend, glide), **overwriting** the buffers.
    /// Any length: the note cuts its own work on the [`TICK`] grid, so the result does not depend on how the caller
    /// splits the audio
    pub fn render(&mut self, built: &Built, freq_now: f32, ctl: &Controls, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        let total = left.len();
        let mut done = 0;
        while done < total && self.active {
            let ph = self.phase;
            if ph == 0 {
                for (it, b) in self.items.iter_mut().zip(&built.items) {
                    if !it.on {
                        continue;
                    }
                    if let (Some(n), Some(p)) = (it.add.as_mut(), b.item.add.as_ref()) {
                        n.begin_tick(p, ctl, freq_now);
                    }
                    if let (Some(n), Some(p)) = (it.sub.as_mut(), b.item.sub.as_ref()) {
                        n.begin_tick(p, ctl, freq_now);
                    }
                    if let (Some(n), Some(p)) = (it.pad.as_mut(), b.item.pad.as_ref()) {
                        n.begin_tick(p, ctl, freq_now);
                    }
                }
            }
            let n = (TICK - ph).min(total - done);
            let (l, r) = (&mut left[done..done + n], &mut right[done..done + n]);
            for (it, b) in self.items.iter_mut().zip(&built.items) {
                if !it.on {
                    continue;
                }
                if let (Some(a), Some(p), Some(t)) = (it.add.as_mut(), b.item.add.as_ref(), b.add_tables.as_ref()) {
                    if a.active() {
                        a.chunk(p, t, ph, l, r);
                    }
                }
                if let Some(a) = it.sub.as_mut() {
                    if a.active() {
                        a.chunk(ph, l, r);
                    }
                }
                if let (Some(a), Some(bank)) = (it.pad.as_mut(), b.pad_bank.as_ref()) {
                    if a.active() {
                        a.chunk(bank, freq_now, ph, l, r);
                    }
                }
            }
            self.phase += n;
            done += n;
            if self.phase == TICK {
                self.phase = 0;
                let mut any = false;
                for it in self.items.iter_mut() {
                    if !it.on {
                        continue;
                    }
                    if let Some(a) = it.add.as_mut() {
                        a.end_tick();
                        any |= a.active();
                    }
                    if let Some(a) = it.sub.as_mut() {
                        a.end_tick();
                        any |= a.active();
                    }
                    if let Some(a) = it.pad.as_mut() {
                        a.end_tick();
                        any |= a.active();
                    }
                }
                self.active = any;
            }
        }
        let _ = self.start_freq;
        let _ = self.time_s;
    }
}

clone_fields!(ItemNote { add, sub, pad, on });

clone_fields!(Note { items, phase, active, start_freq, time_s });

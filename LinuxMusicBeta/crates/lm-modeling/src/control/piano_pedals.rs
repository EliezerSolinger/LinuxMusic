//! The piano's pedals and dampers, per key (docs 2.4, 4.17).
//!
//! [`PianoPedals`] wraps the plain [`Pedals`] (sustain with its half pedal, sostenuto, una corda; the held and
//! sostenuto-captured keys) and answers, per key, how far the damper is on: `1` fully damped, `0` lifted (a
//! held key's damper is up; a captured key's stays up until the sostenuto comes up; the keys with no damper
//! ([`has_damper`] false) are always up). The half pedal is the fraction in between.
//!
//! [`DamperRack`] holds one [`Damper`] per damped key of a bank of strings and moves them: each control block it
//! sets the pedal targets, advances the felts and applies their contacts to the strings. A string whose felt did
//! not move is not touched, so a lifted string stays asleep in the sympathetic bank and wakes only when the
//! bridge drives it above the wake threshold (pedal down: the open strings ring sympathetically).
//!
//! Hooks for a piano model (the bank is a [`SympatheticBank`] of waveguide strings, `group` strings per key, element
//! `(key - lowest) * group + g`):
//! 1. per control block: `rack.update(&pedals, &mut bank, group, samples)`, then `rack.set_key_pitch` on a
//!    retune;
//! 2. per sample: build the element forces (hammer force times [`crate::couple::una_weights`] for the struck key,
//!    plus `rack.thump_into(&mut forces, group)`), then `bank.tick(&forces)` (its return is the force on the body);
//! 3. the sympathetic ringing needs nothing more: with the sustain down the dampers are up, the strings sleep until
//!    the bridge drives them. The waveguide's termination for the felt sits at the nut/fret end; a model whose damper
//!    touches the hammer side must give the strings that termination there (documented in [`super::damper`]).

use super::damper::{Damper, DamperParams, has_damper};
use super::pedal::Pedals;
use crate::couple::SympatheticBank;
use crate::control::key_hz;
use crate::rate::SampleRate;
use crate::stage::Resonator;

/// The pedals of a piano, with the per-key damper bookkeeping.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PianoPedals {
    pedals: Pedals,
}

impl PianoPedals {
    /// All pedals up, no keys held.
    pub fn new() -> Self {
        Self::default()
    }

    /// A control change; returns whether it was a pedal (CC 64, 66, 67).
    pub fn control_change(&mut self, cc: u8, value: u8) -> bool {
        self.pedals.control_change(cc, value)
    }

    /// A note on the key started (its damper is up while the key is held).
    pub fn note_on(&mut self, key: u8) {
        self.pedals.note_on(key);
    }

    /// A note on the key ended.
    pub fn note_off(&mut self, key: u8) {
        self.pedals.note_off(key);
    }

    /// The plain pedal state.
    pub fn pedals(&self) -> &Pedals {
        &self.pedals
    }

    /// How far the key's damper is on the string: `1` fully damped, `0` up, between for a half pedal. Keys with no
    /// damper are always `0`.
    pub fn damper_amount(&self, key: u8) -> f32 {
        if has_damper(key) { self.pedals.damper_amount(key) } else { 0.0 }
    }

    /// Whether the key's damper is fully up (its strings are free to ring).
    pub fn is_lifted(&self, key: u8) -> bool {
        self.damper_amount(key) <= 0.0
    }

    /// Bit set of the keys whose dampers are fully up (bit `k` = key `k`).
    pub fn lifted_keys(&self) -> u128 {
        (0..128u8).fold(0u128, |bits, k| if self.is_lifted(k) { bits | (1u128 << k) } else { bits })
    }

    /// The una corda position, `0..=1` (the hammers' strike shifts; see [`crate::couple::una_weights`]).
    pub fn una_corda(&self) -> f32 {
        self.pedals.una_corda()
    }

    /// Sustain pedal position, `0..=1`.
    pub fn sustain(&self) -> f32 {
        self.pedals.sustain()
    }

    /// Sostenuto pedal position, `0..=1`.
    pub fn sostenuto(&self) -> f32 {
        self.pedals.sostenuto()
    }

    /// Everything up, no keys held.
    pub fn reset(&mut self) {
        self.pedals.reset();
    }
}

/// The dampers of a run of keys, moved by the pedals and applied to the strings of a [`SympatheticBank`].
#[derive(Debug)]
pub struct DamperRack {
    lowest: u8,
    dampers: Vec<Option<Damper>>,
    primed: bool,
}

impl DamperRack {
    /// Dampers for `keys` consecutive keys from `lowest` (allocates). Keys with no damper get `None`; the others
    /// start on the string at the equal-tempered pitch of their key ([`key_hz`]).
    pub fn new(p: &DamperParams, rate: SampleRate, lowest: u8, keys: usize) -> Self {
        let dampers = (0..keys)
            .map(|i| {
                let key = lowest.saturating_add(i as u8);
                has_damper(key).then(|| Damper::new(key, p, rate, key_hz(key)))
            })
            .collect();
        Self { lowest, dampers, primed: false }
    }

    /// The lowest key of the rack.
    pub fn lowest_key(&self) -> u8 {
        self.lowest
    }

    /// The damper of a key, if it has one.
    pub fn damper(&self, key: u8) -> Option<&Damper> {
        let i = usize::from(key.checked_sub(self.lowest)?);
        self.dampers.get(i).and_then(|d| d.as_ref())
    }

    /// The fundamental of a key changed (control rate): the felts follow it.
    pub fn set_key_pitch(&mut self, key: u8, hz: f32) {
        if let Some(i) = key.checked_sub(self.lowest).map(usize::from)
            && let Some(Some(d)) = self.dampers.get_mut(i)
        {
            d.set_pitch(hz);
            self.primed = false;
        }
    }

    /// One control block of `samples` samples: the pedals set the felts' targets, the felts move, and each string
    /// whose contact changed gets its new termination. Strings of undamped keys and strings whose felt stays up are
    /// not touched, so they can sleep. Allocation-free.
    pub fn update<R: Resonator>(
        &mut self,
        pedals: &PianoPedals,
        bank: &mut SympatheticBank<R>,
        group: usize,
        samples: u32,
    ) {
        let group = group.max(1);
        for (i, slot) in self.dampers.iter_mut().enumerate() {
            let Some(d) = slot.as_mut() else { continue };
            let key = self.lowest.saturating_add(i as u8);
            d.set_target(pedals.damper_amount(key));
            let before = d.pressure();
            let contact = d.advance(samples);
            let moved = (d.pressure() - before).abs() > 1e-7;
            if moved || !self.primed {
                for g in 0..group {
                    if let Some(s) = bank.element_mut(i * group + g) {
                        s.set_fret_contact(&contact);
                    }
                }
            }
        }
        self.primed = true;
    }

    /// Add the landing thumps of the felts that are sounding to the element forces (`forces[(key-lowest)*group+g]`).
    /// Call once per sample before the bank's tick. Allocation-free.
    pub fn thump_into(&mut self, forces: &mut [f32], group: usize) {
        let group = group.max(1);
        for (i, slot) in self.dampers.iter_mut().enumerate() {
            let Some(d) = slot.as_mut() else { continue };
            if !d.thump_active() {
                continue;
            }
            let t = d.thump_sample();
            for g in 0..group {
                if let Some(f) = forces.get_mut(i * group + g) {
                    *f += t;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_keys_have_no_damper_and_are_always_up() {
        let mut p = PianoPedals::new();
        p.note_on(95);
        p.note_off(95);
        assert!(p.is_lifted(95));
        assert!(!p.is_lifted(60));
    }
}

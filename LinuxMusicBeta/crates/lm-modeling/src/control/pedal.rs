//! Pedals (section 2.3): sustain (CC64) with continuous half-pedal, sostenuto (CC66) and una corda (CC67). State
//! only: the model's dampers read [`Pedals::damper_amount`] and the exciter's hammers read [`Pedals::una_corda`].
//!
//! Keys are `0..=127`, so the held and the sostenuto-captured sets are `u128` bit sets and nothing allocates.

/// The three pedals and the keys they care about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pedals {
    sustain: f32,
    sostenuto: f32,
    una_corda: f32,
    /// How many notes hold each key down. Two notes on one key (two channels) count twice: the key is up only when
    /// both are.
    held: [u8; 128],
    /// Keys held when the sostenuto went down: they keep ringing until it comes up.
    captured: u128,
}

impl Default for Pedals {
    fn default() -> Self {
        Self { sustain: 0.0, sostenuto: 0.0, una_corda: 0.0, held: [0; 128], captured: 0 }
    }
}

fn unit(v: u8) -> f32 {
    f32::from(v.min(127)) / 127.0
}

impl Pedals {
    /// All pedals up.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the control change is one of the pedals.
    pub fn is_pedal(cc: u8) -> bool {
        matches!(cc, 64 | 66 | 67)
    }

    /// A control change; returns whether it was a pedal. Sostenuto going down captures the keys held now.
    pub fn control_change(&mut self, cc: u8, value: u8) -> bool {
        match cc {
            64 => self.sustain = unit(value),
            66 => {
                let was_down = self.sostenuto >= 0.5;
                self.sostenuto = unit(value);
                let down = self.sostenuto >= 0.5;
                if down && !was_down {
                    self.captured = self.held_keys();
                } else if !down {
                    self.captured = 0;
                }
            }
            67 => self.una_corda = unit(value),
            _ => return false,
        }
        true
    }

    /// A note on the key started.
    pub fn note_on(&mut self, key: u8) {
        let n = &mut self.held[usize::from(key & 127)];
        *n = n.saturating_add(1);
    }

    /// A note on the key ended.
    pub fn note_off(&mut self, key: u8) {
        let n = &mut self.held[usize::from(key & 127)];
        *n = n.saturating_sub(1);
    }

    /// Whether the key is held down (by at least one note).
    pub fn is_held(&self, key: u8) -> bool {
        self.held[usize::from(key & 127)] > 0
    }

    /// The keys held down, as a bit set.
    fn held_keys(&self) -> u128 {
        self.held.iter().enumerate().fold(0, |bits, (k, n)| if *n > 0 { bits | (1u128 << k) } else { bits })
    }

    /// Sustain pedal position, `0..=1`.
    pub fn sustain(&self) -> f32 {
        self.sustain
    }

    /// Sostenuto pedal position, `0..=1`.
    pub fn sostenuto(&self) -> f32 {
        self.sostenuto
    }

    /// Una corda pedal position, `0..=1`: the model softens the hammers' contact.
    pub fn una_corda(&self) -> f32 {
        self.una_corda
    }

    /// How much the damper of a released key presses on its string: 1 = fully damped (no pedal), 0 = lifted (full
    /// sustain, or the key was captured by the sostenuto). A half pedal is in between, continuously. A held key's
    /// damper is up (0).
    pub fn damper_amount(&self, key: u8) -> f32 {
        if self.is_held(key) {
            return 0.0;
        }
        let captured = self.captured & (1u128 << (key & 127)) != 0;
        let lift = if captured { 1.0 } else { self.sustain };
        1.0 - lift
    }

    /// Everything up, no keys held.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_released_key_is_damped_unless_the_sustain_lifts_the_damper() {
        let mut p = Pedals::new();
        p.note_on(60);
        assert_eq!(p.damper_amount(60), 0.0, "a held key's damper is up");
        p.note_off(60);
        assert_eq!(p.damper_amount(60), 1.0);
        assert!(p.control_change(64, 127));
        assert_eq!(p.damper_amount(60), 0.0);
        assert!(p.control_change(64, 0));
        assert_eq!(p.damper_amount(60), 1.0);
    }

    #[test]
    fn the_half_pedal_is_continuous() {
        let mut p = Pedals::new();
        p.control_change(64, 64);
        let a = p.damper_amount(50);
        assert!((a - (1.0 - 64.0 / 127.0)).abs() < 1e-6, "{a}");
        p.control_change(64, 32);
        assert!(p.damper_amount(50) > a, "less pedal, more damping");
    }

    #[test]
    fn the_sostenuto_keeps_only_the_keys_held_when_it_went_down() {
        let mut p = Pedals::new();
        p.note_on(60);
        p.control_change(66, 127);
        p.note_on(64);
        p.note_off(60);
        p.note_off(64);
        assert_eq!(p.damper_amount(60), 0.0, "captured by the sostenuto");
        assert_eq!(p.damper_amount(64), 1.0, "played after it: damped");
        p.control_change(66, 0);
        assert_eq!(p.damper_amount(60), 1.0);
    }

    #[test]
    fn two_notes_on_one_key_hold_it_until_both_are_up() {
        let mut p = Pedals::new();
        p.note_on(60);
        p.note_on(60);
        p.note_off(60);
        assert!(p.is_held(60), "one of the two notes still holds the key");
        assert_eq!(p.damper_amount(60), 0.0);
        p.note_off(60);
        assert!(!p.is_held(60));
        assert_eq!(p.damper_amount(60), 1.0);
        p.note_off(60);
        assert_eq!(p.damper_amount(60), 1.0, "an extra off never goes negative");
    }

    #[test]
    fn una_corda_and_other_ccs() {
        let mut p = Pedals::new();
        assert!(p.control_change(67, 127));
        assert_eq!(p.una_corda(), 1.0);
        assert!(!p.control_change(1, 99));
        assert!(Pedals::is_pedal(66) && !Pedals::is_pedal(65));
        p.reset();
        assert_eq!(p, Pedals::new());
    }
}

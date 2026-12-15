//! Musician profiles (section 4.8, section 9 Q1, section 10): four system profiles, each a set of consts, chosen by the
//! player; no user presets. Every number is a `[guess]` starting point to be tuned by ear and against the published
//! performance literature (Repp, Palmer 1997, Friberg-Bresin-Sundberg 2006): there are no recordings to calibrate on.
//!
//! The amount ([`Amount`]) is a named select, not a knob (front rule); it scales every random and stylistic component
//! of a profile linearly ([`Profile::scaled`]). Exato is the exact playing: no dice are drawn at all. The ornaments
//! ([`Ornaments`]) are a separate select, off by default (section 10).

/// The four system profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProfileId {
    /// A beginner: loose timing, uneven accents, little legato, muting that is sometimes late or forgotten.
    Iniciante,
    /// Studio takes: tight, clean muting, a little legato when the gap is short.
    Estudio,
    /// Live playing: more movement, more legato and muting that sometimes rings.
    AoVivo,
    /// Exact: the written notes, no dice, no stylistic additions.
    Exato,
}

/// The humaniser amount: `0..=1` in thousandths (so it is `Eq` and `Hash`), with the four named steps of the front rule
/// (nenhum, leve, medio, forte) as associated constants. A plugin whose amount is a real number makes one with
/// [`Amount::from_unit`]; the performer takes any value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Amount(u16);

#[allow(non_upper_case_globals)]
impl Amount {
    /// Off: the profile's dice are not scaled at all (zero).
    pub const Nenhum: Amount = Amount(0);
    /// Light.
    pub const Leve: Amount = Amount(350);
    /// Medium.
    pub const Medio: Amount = Amount(700);
    /// Full: the profile as written.
    pub const Forte: Amount = Amount(1000);

    /// The scale of the profile's random and stylistic components, `0..=1`. `[guess]` for the named steps.
    pub const fn value(self) -> f32 {
        self.0 as f32 / 1000.0
    }

    /// The amount nearest to `x` (clamped to `0..=1`; a number that is not finite is none), to the thousandth.
    pub fn from_unit(x: f32) -> Amount {
        if x.is_finite() { Amount((x.clamp(0.0, 1.0) * 1000.0).round() as u16) } else { Amount::Nenhum }
    }
}

/// What a profile does to the performance. Times in milliseconds, dimensionless amounts `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    /// Which profile this is.
    pub id: ProfileId,
    /// Standard deviation of the note's timing jitter (before the tempo-aware cap), ms.
    pub timing_sigma_ms: f32,
    /// Amplitude of the slow timing drift, ms.
    pub drift_ms: f32,
    /// The drift's knot spacing, beats.
    pub drift_beats: f32,
    /// Standard deviation of the velocity jitter, relative to the written velocity.
    pub velocity_sigma: f32,
    /// How strongly the metric position shapes the velocity (accents on the beat), relative.
    pub accent_depth: f32,
    /// A gap between two notes on one string under this many ms may be taken as legato (written overlap always is).
    pub legato_gap_ms: f32,
    /// Probability that a short-gap legato is taken, `0..=1`.
    pub p_legato: f32,
    /// The lag of the previous string's mute after the new pluck, ms: the range the note draws from (low, high).
    pub mute_lag_ms: (f32, f32),
    /// Probability that a string that should be muted is forgotten, `0..=1`.
    pub p_forget_mute: f32,
    /// Probability that a hand shift arrives late (a mistake), `0..=1`.
    pub p_late_shift: f32,
    /// Standard deviation of the fretting firmness (the pressure of each press, relative), `0..=1`: a weak press now and then.
    pub pressure_sigma: f32,
    /// Two plucks on one string are never closer than this, ms (property: no two notes sound on one string at once).
    pub min_spacing_ms: f32,
}

/// The exact playing: no dice, no lag, no forgetting (the written timing and velocity, bit for bit).
pub const EXATO: Profile = Profile {
    id: ProfileId::Exato,
    timing_sigma_ms: 0.0,
    drift_ms: 0.0,
    drift_beats: 1.0,
    velocity_sigma: 0.0,
    accent_depth: 0.0,
    legato_gap_ms: 0.0,
    p_legato: 0.0,
    mute_lag_ms: (0.0, 0.0),
    p_forget_mute: 0.0,
    p_late_shift: 0.0,
    pressure_sigma: 0.0,
    min_spacing_ms: 4.0,
};

/// A studio take: tight timing (the sigma is below the general figure of the literature because studio takes are
/// tight), a small slow drift, clean muting.
pub const ESTUDIO: Profile = Profile {
    id: ProfileId::Estudio,
    timing_sigma_ms: 4.5,
    drift_ms: 4.0,
    drift_beats: 2.0,
    velocity_sigma: 0.03,
    accent_depth: 0.1,
    legato_gap_ms: 40.0,
    p_legato: 0.2,
    mute_lag_ms: (0.0, 10.0),
    p_forget_mute: 0.0,
    p_late_shift: 0.0,
    pressure_sigma: 0.03,
    min_spacing_ms: 4.0,
};

/// Live playing: more movement, medium drift, more legato, a string sometimes rings briefly.
pub const AO_VIVO: Profile = Profile {
    id: ProfileId::AoVivo,
    timing_sigma_ms: 11.0,
    drift_ms: 10.0,
    drift_beats: 2.0,
    velocity_sigma: 0.06,
    accent_depth: 0.25,
    legato_gap_ms: 80.0,
    p_legato: 0.5,
    mute_lag_ms: (0.0, 15.0),
    p_forget_mute: 0.05,
    p_late_shift: 0.01,
    pressure_sigma: 0.06,
    min_spacing_ms: 4.0,
};

/// A beginner: loose and jittery timing, large uneven accents, little legato (no gap trick), late or forgotten mutes
/// and occasional late shifts.
pub const INICIANTE: Profile = Profile {
    id: ProfileId::Iniciante,
    timing_sigma_ms: 22.0,
    drift_ms: 15.0,
    drift_beats: 1.0,
    velocity_sigma: 0.12,
    accent_depth: 0.4,
    legato_gap_ms: 0.0,
    p_legato: 0.1,
    mute_lag_ms: (20.0, 60.0),
    p_forget_mute: 0.25,
    p_late_shift: 0.08,
    pressure_sigma: 0.12,
    min_spacing_ms: 4.0,
};

impl Profile {
    /// The system profile of an id.
    pub const fn system(id: ProfileId) -> &'static Profile {
        match id {
            ProfileId::Iniciante => &INICIANTE,
            ProfileId::Estudio => &ESTUDIO,
            ProfileId::AoVivo => &AO_VIVO,
            ProfileId::Exato => &EXATO,
        }
    }

    /// The profile with its humanisation scaled by `amount` (`0..=1`, clamped). What scales and what does not, field by
    /// field:
    ///
    /// * scaled (random or stylistic, so `Nenhum` turns them off): `timing_sigma_ms`, `drift_ms`, `velocity_sigma`,
    ///   `accent_depth`, `p_legato`, `p_forget_mute`, `p_late_shift`, `pressure_sigma`;
    /// * scaled (a range the dice or the gap test use, so zero means none): `legato_gap_ms` (the gap that may be taken
    ///   as legato), `mute_lag_ms` (both ends of the lag range);
    /// * NOT scaled: `min_spacing_ms` (a physical guard: two plucks on one string never closer than this, whatever the
    ///   amount), `drift_beats` (the knot spacing of the drift, a geometry), `id`.
    ///
    /// So at `Nenhum` the profile asks for no humanisation at all: the timing is the written one up to the physical
    /// spacing guard, the velocities are the written ones, no mute lag, no forgotten mutes, no mistakes, no legato that
    /// was not written. Ornaments are NOT part of a profile (see [`Ornaments`]).
    pub fn scaled(&self, amount: f32) -> Profile {
        let a = amount.clamp(0.0, 1.0);
        Profile {
            timing_sigma_ms: self.timing_sigma_ms * a,
            drift_ms: self.drift_ms * a,
            velocity_sigma: self.velocity_sigma * a,
            accent_depth: self.accent_depth * a,
            legato_gap_ms: self.legato_gap_ms * a,
            p_legato: self.p_legato * a,
            mute_lag_ms: (self.mute_lag_ms.0 * a, self.mute_lag_ms.1 * a),
            p_forget_mute: self.p_forget_mute * a,
            p_late_shift: self.p_late_shift * a,
            pressure_sigma: self.pressure_sigma * a,
            ..*self
        }
    }

    /// The probability, per eligible note, that an ornament (a ghost fill, an ornamental slide) is added to this profile
    /// under the user's ornaments choice. The choice is independent of the profile, except that the exact profile
    /// never adds ornaments, whatever the choice.
    pub fn ornament_density(&self, ornaments: Ornaments) -> f32 {
        if self.id == ProfileId::Exato { 0.0 } else { ornaments.density() }
    }
}

/// The vibrato choice (section 4.4): off, or on the long notes (a note of at least a beat and a half). Its own select, off by
/// default; the exact profile never adds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Vibrato {
    /// None (the default).
    #[default]
    Nenhum,
    /// On the notes a beat and a half or longer.
    Longas,
}

/// The ornaments choice (section 10): ghost fills and ornamental slides ADD notes that are not in the score. Its own
/// select, OFF by default, independent of the profile; `Exato` never adds them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ornaments {
    /// None (the default).
    #[default]
    Nenhum,
    /// A few.
    Poucos,
    /// Many.
    Muitos,
}

impl Ornaments {
    /// Probability per eligible note, `0..=1`. `[guess]`.
    pub const fn density(self) -> f32 {
        match self {
            Ornaments::Nenhum => 0.0,
            Ornaments::Poucos => 0.1,
            Ornaments::Muitos => 0.3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exato_has_no_dice_and_no_stylistic_additions() {
        let e = Profile::system(ProfileId::Exato);
        assert_eq!(e.timing_sigma_ms, 0.0);
        assert_eq!(e.drift_ms, 0.0);
        assert_eq!(e.velocity_sigma, 0.0);
        assert_eq!(e.accent_depth, 0.0);
        assert_eq!(e.p_legato, 0.0);
        assert_eq!(e.p_forget_mute, 0.0);
        assert_eq!(e.p_late_shift, 0.0);
        assert_eq!(e.mute_lag_ms, (0.0, 0.0));
    }

    #[test]
    fn the_profiles_get_rougher_in_the_order_of_the_design() {
        let (e, s, a, i) = (&EXATO, &ESTUDIO, &AO_VIVO, &INICIANTE);
        assert!(e.timing_sigma_ms < s.timing_sigma_ms);
        assert!(s.timing_sigma_ms < a.timing_sigma_ms);
        assert!(a.timing_sigma_ms < i.timing_sigma_ms);
        assert!(s.velocity_sigma < a.velocity_sigma && a.velocity_sigma < i.velocity_sigma);
        assert!(s.p_forget_mute < a.p_forget_mute && a.p_forget_mute < i.p_forget_mute);
        assert!(s.mute_lag_ms.1 < a.mute_lag_ms.1 && a.mute_lag_ms.1 < i.mute_lag_ms.1);
        // Estudio never forgets or makes mistakes; Iniciante does
        assert_eq!((s.p_forget_mute, s.p_late_shift), (0.0, 0.0));
        assert!(i.p_forget_mute > 0.0 && i.p_late_shift > 0.0);
    }

    #[test]
    fn every_constant_is_sane() {
        for id in [ProfileId::Iniciante, ProfileId::Estudio, ProfileId::AoVivo, ProfileId::Exato] {
            let p = Profile::system(id);
            assert_eq!(p.id, id);
            for v in timing_all(p) {
                assert!(v.is_finite() && v >= 0.0, "{id:?}: {v}");
            }
            for prob in [p.p_legato, p.p_forget_mute, p.p_late_shift] {
                assert!((0.0..=1.0).contains(&prob), "{id:?}: probability {prob}");
            }
            assert!(p.mute_lag_ms.0 >= 0.0 && p.mute_lag_ms.0 <= p.mute_lag_ms.1, "{id:?}");
            assert!(p.drift_beats > 0.0, "{id:?}: the drift needs a knot spacing");
            assert!(p.min_spacing_ms > 0.0, "{id:?}: plucks on one string need a spacing");
        }
    }

    fn timing_all(p: &Profile) -> [f32; 7] {
        [
            p.timing_sigma_ms,
            p.drift_ms,
            p.drift_beats,
            p.velocity_sigma,
            p.accent_depth,
            p.legato_gap_ms,
            p.min_spacing_ms,
        ]
    }

    #[test]
    fn the_amount_steps_are_ordered_and_zero_turns_the_dice_off() {
        let steps = [Amount::Nenhum, Amount::Leve, Amount::Medio, Amount::Forte].map(Amount::value);
        assert_eq!(steps[0], 0.0);
        assert_eq!(steps[3], 1.0);
        assert!(steps.windows(2).all(|w| w[0] < w[1]));
        let off = Profile::system(ProfileId::Iniciante).scaled(0.0);
        assert_eq!((off.timing_sigma_ms, off.velocity_sigma, off.p_forget_mute), (0.0, 0.0, 0.0));
        assert_eq!(off.min_spacing_ms, INICIANTE.min_spacing_ms, "the spacing is physical");
        assert_eq!(Profile::system(ProfileId::Estudio).scaled(1.0), ESTUDIO);
        assert_eq!(Profile::system(ProfileId::Estudio).scaled(7.0), ESTUDIO, "clamped to 1");
    }

    #[test]
    fn nenhum_means_no_humanisation_in_any_field_but_the_physical_spacing() {
        for id in [ProfileId::Iniciante, ProfileId::Estudio, ProfileId::AoVivo, ProfileId::Exato] {
            let off = Profile::system(id).scaled(Amount::Nenhum.value());
            assert_eq!(off.mute_lag_ms, (0.0, 0.0), "{id:?}: no mute lag");
            assert_eq!(off.legato_gap_ms, 0.0, "{id:?}: no gap trick");
            assert_eq!((off.timing_sigma_ms, off.drift_ms), (0.0, 0.0), "{id:?}");
            assert_eq!((off.velocity_sigma, off.accent_depth), (0.0, 0.0), "{id:?}");
            assert_eq!((off.p_legato, off.p_forget_mute, off.p_late_shift), (0.0, 0.0, 0.0), "{id:?}");
            assert_eq!(off.min_spacing_ms, Profile::system(id).min_spacing_ms, "{id:?}: physical, not scaled");
        }
        // Iniciante at Nenhum adds no mute lag (it did before: 20 to 60 ms at full strength)
        let i = Profile::system(ProfileId::Iniciante).scaled(0.0);
        assert_eq!(i.mute_lag_ms, (0.0, 0.0));
        // and at half strength the lag range is half the written one
        let half = Profile::system(ProfileId::Iniciante).scaled(0.5);
        assert_eq!(half.mute_lag_ms, (10.0, 30.0));
    }

    #[test]
    fn ornaments_are_their_own_select_off_by_default_and_never_in_exato() {
        assert_eq!(Ornaments::default(), Ornaments::Nenhum);
        for id in [ProfileId::Iniciante, ProfileId::Estudio, ProfileId::AoVivo] {
            let p = Profile::system(id);
            assert_eq!(p.ornament_density(Ornaments::Nenhum), 0.0, "{id:?}: off by default");
            assert!(p.ornament_density(Ornaments::Poucos) > 0.0);
            assert!(p.ornament_density(Ornaments::Poucos) < p.ornament_density(Ornaments::Muitos));
            // independent of the profile: the same choice gives the same density in every profile
            assert_eq!(p.ornament_density(Ornaments::Muitos), Ornaments::Muitos.density());
        }
        let exato = Profile::system(ProfileId::Exato);
        for o in [Ornaments::Nenhum, Ornaments::Poucos, Ornaments::Muitos] {
            assert_eq!(exato.ornament_density(o), 0.0, "Exato never adds ornaments");
        }
        // the amount does not touch the ornaments
        assert_eq!(
            Profile::system(ProfileId::AoVivo).scaled(0.0).ornament_density(Ornaments::Muitos),
            Ornaments::Muitos.density()
        );
    }
}

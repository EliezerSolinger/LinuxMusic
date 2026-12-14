//! Which instruments carry the "Envelope and filter" section (the per-note volume, cutoff and resonance envelopes
//! with their LFOs, and the filter: `lm-plugin`'s `instrument::shaping`).
//!
//! The section is for the instruments that have **no envelopes of their own**; the ones that have (a synth's ADSR,
//! a chip's gate, a physical model's decay, a SoundFont's own) do not get it, so a note never goes through two
//! envelopes. The table and the reason of each line are in `docs/instrument-envelopes.md`. The engine's side is
//! `Synth::OWN_ENVELOPES` of each synth (lm-plugin); a test in lm-session keeps the two in step.
//!
//! A project that has the shaping set on an instrument that now has its own envelopes keeps the sound: the engine
//! applies the shaping while it is in use, and the window shows the section with a note ([`ShapingView`]).

/// The instruments (by plugin id) whose own envelopes make the generic section redundant
pub const OWN_ENVELOPES: [&str; 14] = [
    "monstro", "sid", "freeboy", "nes", "kicker", "vibed", "mallets", "sfxr", "xpressive", "lb302", "opulenz", "chaososc",
    "baixo-lm", "zyn",
];

/// The sampler's formats whose file brings its own envelopes (SoundFont, SFZ, GIG, PAT)
pub const OWN_ENVELOPE_FORMATS: [&str; 4] = ["sf2", "sfz", "gig", "pat"];

/// Whether the instrument `plugin` (with the sampler's `format`, if it has one) has envelopes of its own
pub fn own_envelopes(plugin: &str, format: Option<&str>) -> bool {
    match plugin {
        "sampler" => format.is_some_and(|f| OWN_ENVELOPE_FORMATS.contains(&f)),
        p => OWN_ENVELOPES.contains(&p),
    }
}

/// What the instrument window does with the section
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapingView {
    /// Not shown (an instrument with its own envelopes, the shaping not in use; or one that has no such parameters)
    Hidden,
    /// Shown: the instrument has no envelopes of its own
    Shown,
    /// Shown with the note "kept from the imported project": the instrument has its own envelopes but the project
    /// set the shaping, which keeps applying
    Kept,
}

/// The section's state for an instrument: `has_params` (it has the shaping's parameters at all) and `in_use` (any
/// amount, LFO amount or the filter is on)
pub fn shaping_view(plugin: &str, format: Option<&str>, has_params: bool, in_use: bool) -> ShapingView {
    if !has_params {
        ShapingView::Hidden
    } else if !own_envelopes(plugin, format) {
        ShapingView::Shown
    } else if in_use {
        ShapingView::Kept
    } else {
        ShapingView::Hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_classes() {
        assert!(!own_envelopes("tripleoscillator", None));
        assert!(!own_envelopes("bitinvader", None));
        assert!(own_envelopes("monstro", None));
        assert!(own_envelopes("sampler", Some("sf2")));
        assert!(!own_envelopes("sampler", Some("audio")));
        assert!(!own_envelopes("sampler", None));
    }

    #[test]
    fn the_view() {
        use ShapingView::*;
        assert_eq!(shaping_view("tripleoscillator", None, true, false), Shown);
        assert_eq!(shaping_view("monstro", None, true, false), Hidden);
        assert_eq!(shaping_view("monstro", None, true, true), Kept);
        assert_eq!(shaping_view("monstro", None, false, true), Hidden);
        assert_eq!(shaping_view("sampler", Some("kit"), true, false), Shown);
    }
}

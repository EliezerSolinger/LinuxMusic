//! Sample rate and the block-size constants of the framework.

pub use lm_microfones::SampleRate;

/// Longest piece, in frames, that the sample-by-sample stages process at once (section 2.1). A host block is
/// split in pieces of at most this size so control (MPE ramps, pedals) is smoothed per piece. **[guess]**
pub const MAX_BLOCK: usize = 64;

/// Radiation zones a body can output at most. **[guess]** (piano: treble, bass, lid, strings; guitar: top, back, hole.)
pub const MAX_ZONES: usize = 8;

/// Virtual mics an acoustic stage can output at most (the mic count control, 1 to 4).
pub const MAX_MICS: usize = 4;

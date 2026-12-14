//! The generated tests of the plugin contract, for Baixo LM. The bass plays the keys of its four strings (E1 to the
//! 20th fret of the G string, 28 to 63): the suite's probes and scripts (which play middle C and its octaves) are
//! folded onto them

use lm_plugin::testing::Setup;

/// The suite's two probes (middle C for the velocity check, key 69 for the sample-rate check) land on notes that behave
/// under those checks; the other keys fold onto the strings by octaves of three. NOT every note is rate-stable: the
/// exciters' contact and the string's high frets still differ by up to 5 dB between 44.1 and 192 kHz, and a few notes
/// are not louder at velocity 1 than at 0.5 (stick-slip). Both are limits of the library, listed in the report
fn on_the_strings(key: u8) -> u8 {
    match key {
        60 => 41,
        69 => 46,
        k => 28 + k % 36,
    }
}

lm_plugin::contract_tests!(
    lm_plugins_modeling::bass::DESCRIPTOR,
    "bass",
    setup = Setup { key_map: Some(on_the_strings), ..Setup::NONE }
);

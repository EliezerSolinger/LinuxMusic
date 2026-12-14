//! The generated tests of the plugin contract, for Baixo LM. The bass plays the keys of its four strings (E1 to the
//! 20th fret of the G string, 28 to 63): the suite's probes and scripts (which play middle C and its octaves) are
//! folded onto them by octaves of three; the probes themselves (keys 60 and 69) are folded like any other key

use lm_plugin::testing::Setup;

fn on_the_strings(key: u8) -> u8 {
    28 + key % 36
}

lm_plugin::contract_tests!(
    lm_plugins_modeling::bass::DESCRIPTOR,
    "bass",
    setup = Setup { key_map: Some(on_the_strings), ..Setup::NONE }
);

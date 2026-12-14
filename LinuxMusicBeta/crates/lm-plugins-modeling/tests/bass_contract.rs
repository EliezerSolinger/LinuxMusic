//! The generated tests of the plugin contract, for Baixo LM. The suite's probes and scripts play keys all over the
//! piano (middle C and its octaves, and others) and the bass plays them as it is: a key outside the neck (E1 to the
//! 20th fret of the G string, 28 to 63) is folded by whole octaves into it, as a bassist would play it. Nothing is
//! mapped by the test

use lm_plugin::testing::Setup;

lm_plugin::contract_tests!(lm_plugins_modeling::bass::DESCRIPTOR, "bass", setup = Setup::NONE);

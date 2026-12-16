//! The engine's `Synth::OWN_ENVELOPES` of each instrument agrees with the window's table
//! (`lm_port::envelopes::own_envelopes`, docs/instrument-envelopes.md): the section "Envelope and filter" is shown
//! exactly for the synths whose engine would shape them.

use lm_plugin::instrument::Synth;
use lm_plugins_freeboy::FreeBoySynth;
use lm_plugins_instruments::{
    bit_invader::BitInvader, chaos_osc::ChaosOsc, kicker::Kicker, monstro::Monstro, nes::Nes, organic::Organic,
    sfxr::Sfxr, slicert::SlicerT, vibed::Vibed, watsyn::Watsyn, xpressive::Xpressive,
};
use lm_plugins_sid::SidSynth;
use lm_plugins_tripleoscillator::TripleOscillator;
use lm_plugins_zyn::synth::ZynSynth;
use lm_port::envelopes::own_envelopes;

fn agree<S: Synth>(id: &str) {
    assert_eq!(S::OWN_ENVELOPES, own_envelopes(id, None), "{id}");
}

#[test]
fn the_engine_and_the_window_agree_on_who_has_envelopes_of_their_own() {
    agree::<TripleOscillator>("tripleoscillator");
    agree::<BitInvader>("bitinvader");
    agree::<Organic>("organic");
    agree::<Watsyn>("watsyn");
    agree::<SlicerT>("slicert");
    agree::<Monstro>("monstro");
    agree::<SidSynth>("sid");
    agree::<FreeBoySynth>("freeboy");
    agree::<Nes>("nes");
    agree::<Kicker>("kicker");
    agree::<ChaosOsc>("chaososc");
    agree::<Vibed>("vibed");
    agree::<Sfxr>("sfxr");
    agree::<Xpressive>("xpressive");
    agree::<ZynSynth>("zyn");
}

//! Which tool of the top bar belongs to which page (09/12): the editors of the arrangement show on Composition,
//! the desk's windows on Mixing, and the file, settings and help ones on both, after a divider. Every screen stays
//! reachable from the menus, the palette and its key whatever the page.

use crate::pages::Page;
use crate::screens::Screen;

/// The tools of one page, in the order they are laid out
pub fn page_tools(page: Page) -> &'static [Screen] {
    match page {
        Page::Composition => {
            &[Screen::PianoRoll, Screen::Automation, Screen::Steps, Screen::Instrument, Screen::Browser]
        }
        Page::Mixing => &[Screen::Routing, Screen::Effect, Screen::Browser],
    }
}

/// The tools of both pages: the project, the machine, MIDI, help
pub const GLOBAL_TOOLS: [Screen; 8] = [
    Screen::NewProject,
    Screen::Project,
    Screen::Export,
    Screen::MidiMaps,
    Screen::Settings,
    Screen::Palette,
    Screen::Notices,
    Screen::About,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_on_the_page_it_belongs_to() {
        assert!(page_tools(Page::Composition).contains(&Screen::PianoRoll));
        assert!(!page_tools(Page::Mixing).contains(&Screen::PianoRoll));
        assert!(page_tools(Page::Mixing).contains(&Screen::Routing));
        assert!(!page_tools(Page::Composition).contains(&Screen::Routing));
    }

    #[test]
    fn the_global_tools_are_not_repeated_on_a_page() {
        for p in [Page::Composition, Page::Mixing] {
            assert!(page_tools(p).iter().all(|s| !GLOBAL_TOOLS.contains(s)));
        }
    }

    #[test]
    fn the_midi_maps_are_a_global_tool() {
        assert!(GLOBAL_TOOLS.contains(&Screen::MidiMaps));
    }
}

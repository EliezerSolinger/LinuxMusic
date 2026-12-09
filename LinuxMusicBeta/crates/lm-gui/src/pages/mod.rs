//! The application's pages: Composition and Mixing (user's decision, 19/11), switched by the tabs on top (Cmd/Ctrl+1,
//! +2, Ctrl+Tab), with the transport bar over them. The MIDI maps are a screen, not a page (09/12).

pub mod composition;
pub mod desk;
pub mod gear;
pub mod marks;
pub mod mixing;
pub mod ssl;
pub mod toolbar;
pub mod transport;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Composition,
    Mixing,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Composition => "Composition",
            Page::Mixing => "Mixing",
        }
    }
}

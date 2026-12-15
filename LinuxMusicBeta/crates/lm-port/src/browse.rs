//! The browser service (addition of 20/11 to I-15): the files, samples, presets, projects and plugins the browser
//! shows are the core's — the server's, when the interface is a client — so listing, searching and preparing a
//! preview go through the port, as data (F-BRW-001..012).

use std::sync::Arc;

use lm_state::{Resource, Value};

/// The browser service's pages. The Biblioteca shows Samples (the program's, or the project's audio folder for
/// "Do projeto"), Presets, Projects and Favourites; Instruments and Effects are read by the explorers
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowsePage {
    Instruments,
    Effects,
    Samples,
    Presets,
    Projects,
    ProjectFiles,
    Favorites,
    /// The file dialog's places (the in-app dialog that browses the core's disk): the folders the core lets a client
    /// reach (the projects folder, the sample folders, the factory content) and everything inside them, of every
    /// kind. Confined by construction: only folders listed from these roots can be browsed
    Files,
}

/// An entry's id, stable while the library does not change
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Folder,
    Audio,
    Midi,
    Preset,
    Project,
    Plugin,
    Other,
}

/// One line of the browser
#[derive(Clone, Debug, PartialEq)]
pub struct BrowseEntry {
    pub id: EntryId,
    pub parent: Option<EntryId>,
    pub name: Arc<str>,
    pub kind: EntryKind,
    /// From the factory folders (shown after the user's, in the same tree)
    pub factory: bool,
    pub hidden: bool,
    pub favorite: bool,
    /// What the detail panel shows, as data: `"path"`, `"seconds"`, `"rate"`, `"bits"`, `"channels"`, `"bpm"`,
    /// a plugin's `"category"`, `"third_party"`, `"blocked"` (it brought the scan down, H15)...
    pub info: Value,
}

/// A plugin the program has (`CorePort::plugins`): the Instruments and Effects pages (read by the explorers) carry the
/// same id in an entry's `info.plugin`, the instrument window's "Swap" and the effect chain's "add" list them
#[derive(Clone, Debug, PartialEq)]
pub struct PluginInfo {
    pub id: Arc<str>,
    /// The translation key of its name (rule 7)
    pub name: Arc<str>,
    pub instrument: bool,
    /// Its category's key (F-FX-036): `"synth"`, `"dynamics"`...
    pub category: Arc<str>,
    /// Hosted outside the program (I-9.6)
    pub third_party: bool,
    /// Its latency in samples at the project's rate, as the PDC counts it
    pub latency: u32,
    /// It has a sidechain input port (with its default state): a send from another channel can feed it, with
    /// `port: "sidechain"` (arquitetura-nova.md item 3)
    pub sidechain: bool,
    /// The keys of its extra output ports, in order (an effect with more outputs than its channel's, such as a
    /// crossover's bands): each can be the source of a send of the channel that holds the insert (`source` and
    /// `sourcePort` of the send). Empty for an instrument and for an effect that has only the channel's output
    pub outputs: Vec<Arc<str>>,
}

/// A prepared preview: its sound is the engine's (I-7.3); its waveform comes by `CorePort::peaks` on `resource`
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub entry: EntryId,
    pub resource: Resource,
    pub length: i64,
    pub sample_rate: u32,
}

//! Asking the user for a file or a folder, from anywhere that has a GPUI `App` (the screens of `lm-gui` and the plugin
//! panels of this crate alike).
//!
//! The program's core is a server (even on the same machine), so most of the files a user picks are the SERVER's: a
//! project to open, a sound to import, a folder of samples, where an export goes. The window installs a
//! [`FileDialogHook`] that opens its own dialog, which browses the server's disk (confined to what the server lets a
//! client reach). Without the hook, or with the core in this process, the system's own dialog is used.
//!
//! The answer says where the file is ([`Picked`]): on the server, or on THIS computer (the dialog's second source,
//! "Deste computador…": a file to upload, or where to put a copy of something the server made). The caller does what
//! each case means (`send_file`, `import_server`, `download`...), so nothing here moves a byte.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, Global, PathPromptOptions, SharedString};

/// What the dialog is for
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// One or more existing files
    Open { multiple: bool },
    /// An existing folder (a folder of samples, a project's folder)
    Folder,
    /// A new file or folder inside an existing folder: the name proposed (the user edits it)
    Save { name: String },
}

/// A kind of file the dialog offers to show: a label (already translated) and the extensions it covers (lower case,
/// without the dot); no extensions means every file
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub label: String,
    pub extensions: Vec<String>,
}

impl Filter {
    pub fn new(label: impl Into<String>, extensions: &[&str]) -> Self {
        Self { label: label.into(), extensions: extensions.iter().map(|e| (*e).to_owned()).collect() }
    }

    /// The file named `name` is one of this filter's kind
    pub fn matches(&self, name: &str) -> bool {
        self.extensions.is_empty()
            || name
                .rsplit_once('.')
                .is_some_and(|(_, ext)| self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }
}

/// The answer
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Paths of the core's machine (the server's disk, or this one's when the core is in this process)
    Server(Vec<PathBuf>),
    /// Paths of THIS computer: files to upload (`Open`), or where to write a copy (`Save`)
    Client(Vec<PathBuf>),
}

/// One request to the user
pub struct FileRequest {
    /// The dialog's title, translated
    pub title: String,
    pub pick: Pick,
    /// The kinds of file the dialog can show, the first one at the start; the dialog always adds "all files"
    pub filters: Vec<Filter>,
    /// A folder of the core's disk to start in (the project's, the last used...); the dialog falls back to the
    /// last place used
    pub start: Option<PathBuf>,
    /// Offer the second source: this computer (to upload from, or to save a copy to)
    pub this_computer: bool,
    /// What happens with the answer. Not called when the user cancels
    pub then: Box<dyn FnOnce(Picked, &mut App)>,
}

impl FileRequest {
    pub fn new(title: impl Into<String>, pick: Pick, then: impl FnOnce(Picked, &mut App) + 'static) -> Self {
        Self {
            title: title.into(),
            pick,
            filters: Vec::new(),
            start: None,
            this_computer: true,
            then: Box::new(then),
        }
    }

    pub fn filter(mut self, filter: Filter) -> Self {
        self.filters.push(filter);
        self
    }

    pub fn start(mut self, folder: impl Into<PathBuf>) -> Self {
        self.start = Some(folder.into());
        self
    }

    pub fn this_computer(mut self, offer: bool) -> Self {
        self.this_computer = offer;
        self
    }
}

/// Opens the program's own dialog for a request about the core's disk (the window installs it)
#[derive(Clone)]
pub struct FileDialogHook(pub Rc<dyn Fn(FileRequest, &mut App)>);
impl Global for FileDialogHook {}

/// Asks for a file. `server`: the core is not in this process, so the files it names are its own and the program's
/// dialog (the hook) browses them; otherwise, or without a hook, the system's dialog answers with this machine's paths
pub fn ask(cx: &mut App, server: bool, request: FileRequest) {
    if server && let Some(hook) = cx.try_global::<FileDialogHook>().cloned() {
        (hook.0)(request, cx);
        return;
    }
    system_dialog(cx, server, request);
}

/// The system's dialog for the request: what every pick was before the program had its own. With the core in this
/// process the paths are the core's (`Picked::Server`); with a remote core and no hook they are this computer's
pub fn system_dialog(cx: &mut App, server: bool, request: FileRequest) {
    let FileRequest { title, pick, then, .. } = request;
    let wrap = move |paths: Vec<PathBuf>| if server { Picked::Client(paths) } else { Picked::Server(paths) };
    match pick {
        Pick::Save { name } => {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            let rx = cx.prompt_for_new_path(&home, Some(&name));
            cx.spawn(async move |cx| {
                if let Ok(Ok(Some(path))) = rx.await {
                    cx.update(|cx| then(wrap(vec![path]), cx));
                }
            })
            .detach();
        }
        Pick::Open { .. } | Pick::Folder => {
            let (folders, multiple) = (pick == Pick::Folder, matches!(pick, Pick::Open { multiple: true }));
            let rx = cx.prompt_for_paths(PathPromptOptions {
                files: !folders,
                directories: folders,
                multiple,
                prompt: Some(SharedString::from(title)),
            });
            cx.spawn(async move |cx| {
                if let Ok(Ok(Some(paths))) = rx.await {
                    cx.update(|cx| then(wrap(paths), cx));
                }
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_matches_by_extension_without_regard_to_case() {
        let audio = Filter::new("Audio", &["wav", "flac"]);
        assert!(audio.matches("kick.WAV"));
        assert!(audio.matches("a.b.flac"));
        assert!(!audio.matches("kick.mid"));
        assert!(!audio.matches("wav"));
        assert!(Filter::new("All", &[]).matches("anything"));
    }
}

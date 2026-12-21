//! Owner: agent D. Files from outside into the project, and the system's file dialogs:
//! - importing (F-ARR-011, F-PRJ-019, F-PRJ-020): a MIDI file goes to the session's `midi.import` at a tick; an
//!   audio file goes through the resource store (`CorePort::import`, an operation) and becomes a new audio track
//!   with its item at the tick; a project folder (or `.zip`) opens; several files at once come in the order given;
//! - the native dialogs (GPUI's `prompt_for_paths` and `prompt_for_new_path`) when the files are this machine's;
//!   with a remote core (`status().connection`, I-15) the files are the server's, and the screens keep their path
//!   fields instead.
//!
//! The legacy turned a short audio file into an instrument track with the sampler; until the AudioFileProcessor is
//! ported every audio file becomes an audio track (decisoes-autonomas.md).

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, Entity, PathPromptOptions, SharedString};
use lm_gui_plugins::PortHost;
use lm_gui_plugins::filepick::{self, FileRequest, Filter, Pick, Picked};
use lm_port::{EditOp, Label, NodeId, Pending, ROOT, Ref, Resource, Value};

use crate::core::Core;
use crate::model;

/// The core is in this process: the files it names are this machine's. With a remote core (a server, even on this
/// same machine) the files it names are the server's: the screens name them by what the port lists, never by a path
/// of this machine, and a file of this machine reaches the core only by `import`/`send_file` (an upload) and leaves it
/// only by `download` (a copy the user asked for)
pub fn local(core: &Entity<Core>, cx: &App) -> bool {
    core.read(cx).port().remote().is_none()
}

/// What a dropped or chosen file is, by its extension
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Midi,
    Audio,
    Project,
    Other,
}

pub fn kind_of(path: &Path) -> Kind {
    if path.is_dir() || path.join("projeto.json").exists() {
        return Kind::Project;
    }
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("mid" | "midi" | "rmi" | "kar") => Kind::Midi,
        Some("wav" | "flac" | "ogg" | "mp3" | "aif" | "aiff" | "rf64" | "w64" | "opus") => Kind::Audio,
        Some("zip") => Kind::Project,
        _ => Kind::Other,
    }
}

/// The folder the last dialog ended in (F-GER-011): the next "save" dialog starts there. The dialog to open has no
/// way to be given a folder (GPUI's `PathPromptOptions` has none) and the system's keeps its own
static LAST_FOLDER: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

fn remember(path: &Path) {
    let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    if let Ok(mut last) = LAST_FOLDER.lock() {
        *last = Some(folder.to_path_buf());
    }
}

/// The system's dialog to choose files (or folders); `then` gets the paths chosen (nothing if cancelled)
pub fn choose(
    cx: &mut App,
    prompt: &'static str,
    folders: bool,
    multiple: bool,
    then: impl FnOnce(Vec<PathBuf>, &mut App) + 'static,
) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: !folders,
        directories: folders,
        multiple,
        prompt: Some(SharedString::from(crate::ui::tr(prompt))),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = rx.await {
            if let Some(first) = paths.first() {
                remember(first);
            }
            cx.update(|cx| then(paths, cx));
        }
    })
    .detach();
}

/// The system's dialog to choose where to save; `then` gets the path
pub fn choose_new(cx: &mut App, folder: &Path, name: &str, then: impl FnOnce(PathBuf, &mut App) + 'static) {
    // where the last dialog ended wins over the caller's guess, while that folder is still there
    let last = LAST_FOLDER.lock().ok().and_then(|l| l.clone()).filter(|f| f.is_dir());
    let rx = cx.prompt_for_new_path(last.as_deref().unwrap_or(folder), Some(name));
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(path))) = rx.await {
            remember(&path);
            cx.update(|cx| then(path, cx));
        }
    })
    .detach();
}

/// The folder this machine's dialogs start in when nothing was chosen before: the user's home
fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// "Save a copy" of a file the core made (an export's result, in the server's projects folder): this machine's own
/// dialog for where, then the download (chunked, resumable, checked, its progress in the activity). The only thing
/// written to this machine's disk for a project, and only because the user asked for it
pub fn save_copy(core: &Entity<Core>, server_file: String, cx: &mut App) {
    let name = Path::new(&server_file).file_name().map_or_else(String::new, |n| n.to_string_lossy().to_string());
    let core = core.clone();
    choose_new(cx, &home(), &name, move |to, cx| {
        core.update(cx, |c, cx| {
            c.report(|pt| pt.download(&server_file, to));
            cx.notify();
        });
    });
}

/// Where a remote core writes what an export-like action makes for the user to copy: the project's `exports` folder
/// when the project lives in the projects folder, else the projects folder's `Exports` (an untitled project is
/// kept elsewhere). Always inside the tree the server lets a client write to and read from
pub fn server_staging(core: &Entity<Core>, name: &str, cx: &App) -> String {
    let port = core.read(cx).port();
    let projects = port.preferences().get("projectsFolder").and_then(Value::as_text).unwrap_or("").to_string();
    let folder = port.status().get("project").and_then(|p| p.get("folder")).and_then(Value::as_text).unwrap_or("");
    let base = if !projects.is_empty() && Path::new(folder).starts_with(&projects) && folder != projects {
        format!("{folder}/exports")
    } else {
        format!("{projects}/Exports")
    };
    format!("{base}/{name}")
}

/// An export-like action that writes one file (`midi.export`, `clip.export_sample`, `tuning.save`) and lets the user keep
/// it. In-process the system's dialog names the file and the action writes it. With a remote core the program's own
/// dialog browses the server: the action writes where it says (inside the server's projects tree), or, from "Salvar uma
/// cópia neste computador", into the server's tree and the file is copied to the place the system's dialog named once
/// the core's operations have ended
pub fn export_one(
    core: &Entity<Core>,
    action: &'static str,
    params: Value,
    name: String,
    start_in: &Path,
    cx: &mut App,
) {
    let core = core.clone();
    if local(&core, cx) {
        let file = name.clone();
        choose_new(cx, start_in, &file, move |to, cx| export_to(&core, action, params, &name, to, cx));
        return;
    }
    // the dialog starts where the server keeps the exports of the project
    let staged = server_staging(&core, &name, cx);
    let start = Path::new(&staged).parent().map(Path::to_path_buf).unwrap_or_default();
    let title = crate::ui::tr("Export").to_string();
    let file = name.clone();
    let request = FileRequest::new(title, Pick::Save { name: file }, move |picked, cx| match picked {
        Picked::Server(paths) => {
            if let Some(to) = paths.into_iter().next() {
                run(&core, action, params.with("path", Value::text(to.display().to_string())), cx);
            }
        }
        Picked::Client(paths) => {
            if let Some(to) = paths.into_iter().next() {
                export_to(&core, action, params, &name, to, cx);
            }
        }
    })
    .start(start);
    filepick::ask(cx, true, request);
}

/// `export_one` with the destination already chosen (a path typed in a screen): `to` is on THIS machine. In-process the
/// action writes it; with a remote core the action writes into the server's tree and the copy comes down to `to`
pub fn export_to(core: &Entity<Core>, action: &'static str, params: Value, name: &str, to: PathBuf, cx: &mut App) {
    if local(core, cx) {
        core.update(cx, |c, cx| {
            c.report(|pt| pt.run_action(action.into(), params.with("path", Value::text(to.display().to_string()))));
            cx.notify();
        });
        return;
    }
    let staged = server_staging(core, name, cx);
    core.update(cx, |c, cx| {
        c.report(|pt| pt.run_action(action.into(), params.with("path", Value::text(staged.as_str()))));
        // the server holds the copy back until the operation that writes it has ended
        c.report(|pt| pt.download(&staged, to));
        cx.notify();
    });
}

fn run(core: &Entity<Core>, action: &str, params: Value, cx: &mut App) {
    core.update(cx, |c, cx| {
        c.report(|pt| pt.run_action(action.into(), params));
        cx.notify();
    });
}

/// What a file named by its extension alone is (a file of the core's machine: this machine cannot look at it)
pub fn kind_of_name(path: &Path) -> Kind {
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("mid" | "midi" | "rmi" | "kar") => Kind::Midi,
        Some("wav" | "flac" | "ogg" | "mp3" | "aif" | "aiff" | "rf64" | "w64" | "opus") => Kind::Audio,
        Some("zip") => Kind::Project,
        _ => Kind::Other,
    }
}

/// Imports files of THIS machine at `tick` (a drop on the arrangement, or the Import command at the cursor). With a
/// remote core they are uploaded (chunked, resumable, with a progress); a project folder is not a file to upload, so
/// it is refused there with a notice (the server's projects are opened by name)
pub fn import_paths(core: &Entity<Core>, paths: &[PathBuf], tick: i64, cx: &mut App) {
    lm_base::trace::line("IMP-020", &format!("import batch n={} from=client", paths.len()));
    let mut noticed = 0;
    for path in paths {
        if let Some(key) = refused(path) {
            reject(core, path, key, cx);
            noticed += 1;
            continue;
        }
        match kind_of(path) {
            Kind::Midi => core.update(cx, |c, cx| {
                lm_base::trace::line("IMP-022", &format!("import midi file={}", lm_base::trace::base(path)));
                c.report(|pt| pt.send_file(path.clone(), lm_port::FileUse::Midi { at: tick }));
                cx.notify();
            }),
            Kind::Audio => import_audio_in(core, path.clone(), tick, false, cx),
            Kind::Project if !local(core, cx) => core.update(cx, |c, cx| {
                c.fail(lm_port::Error::new("remote.project.drop_local"));
                cx.notify();
            }),
            Kind::Project => core.update(cx, |c, cx| {
                c.run_guarded("project.open", Value::object([("folder", Value::text(path.display().to_string()))]));
                cx.notify();
            }),
            Kind::Other => {
                reject(core, path, "io.import.unsupported", cx);
                noticed += 1;
            }
        }
    }
    lm_base::trace::line("IMP-023", &format!("import batch end n={} noticed={noticed}", paths.len()));
}

/// Why a path of this machine cannot be imported at all (checked before anything is asked of the core): it is not
/// there, or it is a folder that is not a project (a folder is not opened by Enter in the system's dialog, it is
/// the path that came back)
fn refused(path: &Path) -> Option<&'static str> {
    if !path.exists() {
        Some("io.import.missing")
    } else if path.is_dir() && !path.join("projeto.json").exists() {
        Some("io.import.is_folder")
    } else {
        None
    }
}

/// A file of the batch that is not imported is never dropped in silence: a notice with a coded key and a log line
fn reject(core: &Entity<Core>, path: &Path, key: &'static str, cx: &mut App) {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().to_string());
    lm_base::trace::line("IMP-024", &format!("import refused file={} key={key}", lm_base::trace::base(path)));
    core.update(cx, |c, cx| {
        c.fail(lm_port::Error::new(key).arg("name", name));
        cx.notify();
    });
}

/// Imports files the CORE has (a Biblioteca entry's `path`) at `tick`: nothing is uploaded, the core reads its own
/// file (in-process this is the same as `import_paths`)
pub fn import_server_paths(core: &Entity<Core>, paths: &[PathBuf], tick: i64, cx: &mut App) {
    lm_base::trace::line("IMP-021", &format!("import batch n={} from=server", paths.len()));
    for path in paths {
        match kind_of_name(path) {
            Kind::Midi => run(
                core,
                "midi.import",
                Value::object([("path", Value::text(path.display().to_string())), ("at", Value::int(tick))]),
                cx,
            ),
            Kind::Audio => import_audio_in(core, path.clone(), tick, true, cx),
            _ => reject(core, path, "io.import.unsupported", cx),
        }
    }
}

/// An audio file of this machine into the store, then a new audio track with the item at `tick` (F-ARR-011, F-PRJ-020)
pub fn import_audio(core: &Entity<Core>, path: PathBuf, tick: i64, cx: &mut App) {
    import_audio_in(core, path, tick, false, cx);
}

/// `server`: the file is the core's own (a library entry) and is imported where it is
pub fn import_audio_from(core: &Entity<Core>, path: PathBuf, tick: i64, server: bool, cx: &mut App) {
    import_audio_in(core, path, tick, server, cx);
}

/// The track and its item come at once, in a loading state (`add_loading_track`); the file is imported, and the item
/// is filled in when its length is known, or marked with the error's code. The track stays in every case. The files
/// of one drop are added in the order they are given, since each track is made here, before its file is read
fn import_audio_in(core: &Entity<Core>, path: PathBuf, tick: i64, server: bool, cx: &mut App) {
    let name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().to_string());
    lm_base::trace::line("IMP-010", &format!("import start file={} kind=audio server={server}", lm_base::trace::base(&path)));
    let Some(made) = add_loading_track(core, &name, tick, cx) else { return };
    let answer = core.update(cx, |c, _| if server { c.import_server(path) } else { c.import(path) });
    match made {
        Made::Item(item) => finish_import(core.clone(), item, answer, name, tick, cx),
        // a remote core answers the edit later: the import is already asked (the requests keep their order); the
        // item is known when the edit's answer comes
        Made::Waiting(id) => {
            let core = core.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let got = cx.update(|cx| core.update(cx, |c, _| c.take_applied(id)));
                    if let Some(r) = &got {
                        cx.update(|cx| core.update(cx, |c, _| c.track_settled(r.is_ok())));
                    }
                    match got {
                        Some(Ok(a)) => {
                            let item = a.created.iter().find(|(t, _)| *t == 2).map(|(_, id)| *id);
                            if let Some(item) = item {
                                cx.update(|cx| finish_import(core.clone(), item, answer, name, tick, cx));
                            }
                            return;
                        }
                        // the error was shown; no track, so nothing to mark
                        Some(Err(_)) => return,
                        None => {}
                    }
                }
            })
            .detach();
        }
    }
}

/// The import's answer goes to the loading item: its length is waited for, or it is marked with the error
fn finish_import(core: Entity<Core>, item: NodeId, answer: Pending<Resource>, name: String, tick: i64, cx: &mut App) {
    match answer {
        Pending::Ready(Ok(res)) => wait_length(core, res, name, tick, item, cx),
        Pending::Ready(Err(e)) => {
            // `Core::import` already reported it
            lm_base::trace::line("IMP-013", &format!("import refused file={name}"));
            mark_failed(&core, item, e.key(), cx);
        }
        Pending::Waiting(id) => {
            cx.spawn(async move |cx| {
                // the import is an operation: its answer comes in a later pump. An upload over a slow network takes
                // as long as it takes (its progress is the activity's, shown as a loading); the answer always comes,
                // a lost connection included (the request fails)
                loop {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let done = cx.update(|cx| core.update(cx, |c, _| c.take_imported(id)));
                    if let Some(r) = done {
                        match r {
                            Ok(res) => cx.update(|cx| wait_length(core.clone(), res, name.clone(), tick, item, cx)),
                            Err(e) => cx.update(|cx| {
                                lm_base::trace::line("IMP-016", &format!("import failed file={name}"));
                                let code = e.key();
                                core.update(cx, |c, _| c.fail(e));
                                mark_failed(&core, item, code, cx);
                            }),
                        }
                        return;
                    }
                }
            })
            .detach();
        }
    }
}

/// One look at a resource's length (it comes with its peaks): `Some(Ok(n))` known, `Some(Err(e))` failed (the error
/// is shown), `None` not there yet
pub(super) fn length_now(c: &mut Core, res: &Resource) -> Option<Result<u64, lm_port::Error>> {
    // the call goes through the Core: an error is shown by `settle`, a request that waits is polled again
    let asked = c.port_mut().peaks(res, 12, 0, 1);
    match c.settle(asked) {
        Pending::Ready(Ok(b)) => Some(Ok(b.length)),
        Pending::Ready(Err(e)) => Some(Err(e)),
        Pending::Waiting(_) => None,
    }
}

/// The resource's length comes with its peaks; then the item is filled in (or marked failed)
fn wait_length(core: Entity<Core>, res: Resource, name: String, tick: i64, item: NodeId, cx: &mut App) {
    cx.spawn(async move |cx| {
        for _ in 0..1200 {
            match cx.update(|cx| core.update(cx, |c, _| length_now(c, &res))) {
                Some(Ok(samples)) => {
                    lm_base::trace::line("IMP-012", &format!("import length ok file={name} samples={samples}"));
                    cx.update(|cx| fill_item(&core, item, &res, &name, tick, samples as i64, cx));
                    return;
                }
                // failed: the error is shown on the clip, nothing more to wait for
                Some(Err(e)) => {
                    lm_base::trace::line("IMP-015", &format!("import length failed file={name}"));
                    let code = e.key();
                    cx.update(|cx| mark_failed(&core, item, code, cx));
                    return;
                }
                None => {}
            }
            cx.background_executor().timer(Duration::from_millis(50)).await;
        }
        // given up after the wait: say so (the clip shows it), the files after it do not wait for it
        lm_base::trace::line("IMP-014", &format!("import length timeout file={name}"));
        cx.update(|cx| {
            if !item_exists(&core, item, cx) {
                dropped(&name, "io.import.length_timeout");
                return;
            }
            core.update(cx, |c, _| c.fail(lm_port::Error::new("io.import.length_timeout").arg("name", name.clone())));
            mark_failed(&core, item, "io.import.length_timeout", cx);
        });
    })
    .detach();
}

/// A new audio track with one item at `tick` that has no source yet and is loading: it shows at once, one bar long
/// until `fill_item` gives it its length. Its item's id, or the request whose answer has it (a remote core); none when the port refused the edit (it has said why)
fn add_loading_track(core: &Entity<Core>, name: &str, tick: i64, cx: &mut App) -> Option<Made> {
    let root = core.read(cx).port().root().clone();
    let map = model::tempo_map(&root);
    let bar = map.bar_beat_tick(tick).bar;
    let length = (map.bar_start(bar + 1).unwrap_or(tick + i64::from(model::ppq(&root)) * 4) - tick).max(1);
    let shown = model::list(&root, "tracks").count();
    let index = core.update(cx, |c, _| c.end_track_index(shown));
    let item = Value::object([
        ("kind", Value::text("audio")),
        ("name", Value::text(name)),
        ("start", Value::int(tick)),
        ("length", Value::int(length)),
        ("timebase", Value::text("audio")),
        ("loading", Value::bool(true)),
    ]);
    let track = Value::object([("name", Value::text(name))]);
    lm_base::trace::line("TRK-001", &format!("track added name={name} index={index} loading=true"));
    let made = core.update(cx, |c, cx| {
        let made = c.apply_kept(
            Label::new("Import audio"),
            vec![
                EditOp::Insert { temp: 1, parent: Ref::Id(ROOT), list: "tracks".into(), index, node: track },
                EditOp::Insert { temp: 2, parent: Ref::Temp(1), list: "items".into(), index: 0, node: item },
            ],
        );
        match &made {
            Pending::Waiting(_) => c.track_in_flight(),
            Pending::Ready(Err(_)) => c.track_settled(false),
            Pending::Ready(Ok(_)) => {}
        }
        cx.notify();
        made
    });
    match made {
        Pending::Ready(Ok(a)) => a.created.iter().find(|(t, _)| *t == 2).map(|(_, id)| Made::Item(*id)),
        Pending::Ready(Err(_)) => None,
        Pending::Waiting(id) => Some(Made::Waiting(id)),
    }
}

/// What `add_loading_track` has of the new item
enum Made {
    Item(NodeId),
    Waiting(lm_port::RequestId),
}

/// Whether the loading item is still in the project: an undo of the track's insert (before the import finished)
/// takes it away, and then the late result is dropped (no error, no new track)
fn item_exists(core: &Entity<Core>, item: NodeId, cx: &App) -> bool {
    model::tracks(core.read(cx).port().root()).iter().any(|t| t.items.iter().any(|i| i.id == item))
}

/// Logs that a late import result found its item gone (IMP-030)
fn dropped(name: &str, what: &str) {
    lm_base::trace::line("IMP-030", &format!("import result dropped: item gone file={name} result={what}"));
}

/// The loading item gets its source (a lane with the file), its length from the samples, and stops loading
fn fill_item(core: &Entity<Core>, item: NodeId, res: &Resource, name: &str, tick: i64, samples: i64, cx: &mut App) {
    if !item_exists(core, item, cx) {
        dropped(name, "filled");
        return;
    }
    let root = core.read(cx).port().root().clone();
    let map = model::tempo_map(&root);
    let length = (map.tick_at(map.sample_at(tick) + samples) - tick).max(1);
    let lane = Value::object([("source", Value::resource(res.clone())), ("name", Value::text(name))]);
    core.update(cx, |c, cx| {
        c.report(|pt| {
            pt.apply(
                Label::new("Import audio"),
                vec![
                    EditOp::Insert { temp: 1, parent: Ref::Id(item), list: "lanes".into(), index: 0, node: lane },
                    EditOp::set(item, &["length"], Value::int(length)),
                    EditOp::set(item, &["loading"], Value::bool(false)),
                ],
            )
        });
        cx.notify();
    });
}

/// The item of a file that failed stops loading and shows the error's code (its track stays)
fn mark_failed(core: &Entity<Core>, item: NodeId, code: &str, cx: &mut App) {
    if !item_exists(core, item, cx) {
        dropped("", code);
        return;
    }
    core.update(cx, |c, cx| {
        c.report(|pt| {
            pt.apply(
                Label::new("Import audio"),
                vec![EditOp::set(item, &["error"], Value::text(code)), EditOp::set(item, &["loading"], Value::bool(false))],
            )
        });
        cx.notify();
    });
}

/// The extensions of the audio files the program reads
pub const AUDIO: &[&str] = &["wav", "flac", "ogg", "mp3", "aif", "aiff", "rf64", "w64", "opus"];
/// The extensions of the MIDI files the program reads
pub const MIDI: &[&str] = &["mid", "midi", "rmi", "kar"];

/// The filters of the dialogs that take sounds and MIDI: both, then each alone
pub fn sound_filters() -> Vec<Filter> {
    let both: Vec<&str> = AUDIO.iter().chain(MIDI).copied().collect();
    vec![
        Filter::new(crate::ui::tr("Audio and MIDI"), &both),
        Filter::new(crate::ui::tr("Audio"), AUDIO),
        Filter::new(crate::ui::tr("MIDI"), MIDI),
    ]
}

/// Asks the user for files the core is to use. In-process the system's dialog answers with the core's own paths; with
/// a remote core the program's dialog browses the server's disk (`Picked::Server`) and offers "Deste computador…"
/// (`Picked::Client`: files to upload)
pub fn pick(core: &Entity<Core>, request: FileRequest, cx: &mut App) {
    if !local(core, cx) {
        return filepick::ask(cx, true, request);
    }
    // this machine is the core's: the system's dialogs, remembering where the last one ended
    let FileRequest { title, pick, then, .. } = request;
    match pick {
        Pick::Save { name } => {
            let folder = home();
            choose_new(cx, &folder, &name, move |path, cx| then(Picked::Server(vec![path]), cx));
        }
        Pick::Open { multiple } => {
            let prompt: &'static str = lm_port::intern(&title);
            choose(cx, prompt, false, multiple, move |paths, cx| then(Picked::Server(paths), cx));
        }
        Pick::Folder => {
            let prompt: &'static str = lm_port::intern(&title);
            choose(cx, prompt, true, false, move |paths, cx| then(Picked::Server(paths), cx));
        }
    }
}

/// Gives the core the file the user picked for `use_`: a file of the core's disk is named to the action; a file of
/// this computer is uploaded (`send_file`)
pub fn send_picked(core: &Entity<Core>, picked: Picked, use_: lm_port::FileUse, cx: &mut App) {
    match picked {
        Picked::Server(paths) => {
            let (action, params) = use_.action();
            if let Some(path) = paths.into_iter().next() {
                run(core, action, params.with("path", Value::text(path.display().to_string())), cx);
            }
        }
        Picked::Client(paths) => {
            if let Some(path) = paths.into_iter().next() {
                core.update(cx, |c, cx| {
                    c.report(|pt| pt.send_file(path, use_));
                    cx.notify();
                });
            }
        }
    }
}

/// The Import command: sounds and MIDI files, at `tick`
pub fn import_dialog(core: &Entity<Core>, cx: &mut App) {
    let at = core.clone();
    let mut request = FileRequest::new(
        crate::ui::tr("Import (MIDI, audio)"),
        Pick::Open { multiple: true },
        move |picked, cx| {
            let tick = {
                let p = at.read(cx).port();
                p.tempo_map().tick_at(p.telemetry().position.samples)
            };
            match picked {
                Picked::Server(paths) => import_server_paths(&at, &paths, tick, cx),
                Picked::Client(paths) => import_paths(&at, &paths, tick, cx),
            }
        },
    );
    request.filters = sound_filters();
    pick(core, request, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind_of(Path::new("/x/a.MID")), Kind::Midi);
        assert_eq!(kind_of(Path::new("/x/voz.wav")), Kind::Audio);
        assert_eq!(kind_of(Path::new("/x/song.zip")), Kind::Project);
        assert_eq!(kind_of(Path::new("/x/readme.txt")), Kind::Other);
    }
}

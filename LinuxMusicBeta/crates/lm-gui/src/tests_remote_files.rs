//! The program's own file dialog over the network: the real `Workspace` on a `RemotePort`, against an in-process server
//! whose core is a real session. The dialog browses the SERVER's disk through the port (confined to its places), picks
//! the way the user would (by names, filters, sorting and keys), and answers with paths of the server, or of this
//! computer for the second source. The system's dialogs are the test platform's: they only record that they were asked.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use lm_gui_plugins::filepick::{self, FileRequest, Filter, Pick, Picked};
use lm_port::Value;

use super::remote_flows::{Hosted, open_client, temp, tone, wait_for};
use crate::model;
use crate::screens::filedialog::{FileDialog, SortKey};
use crate::screens::files;

/// What the dialog answered
type Answer = Arc<Mutex<Option<Picked>>>;

fn answer() -> Answer {
    Arc::new(Mutex::new(None))
}

fn request(title: &str, pick: Pick, then: &Answer) -> FileRequest {
    let then = then.clone();
    FileRequest::new(title, pick, move |picked, _| *then.lock().unwrap() = Some(picked))
}

/// The dialog on the window (the overlay), once it is there and has read its first folder
fn dialog(cx: &mut VisualTestContext) -> Entity<FileDialog> {
    wait_for(cx, "the dialog", |cx| cx.update(|_, cx| crate::overlay::any(cx)).is_some());
    let d = cx
        .update(|_, cx| crate::overlay::any(cx))
        .expect("a dialog is open")
        .downcast::<FileDialog>()
        .expect("it is the file dialog");
    ready(cx, &d);
    d
}

fn ready(cx: &mut VisualTestContext, d: &Entity<FileDialog>) {
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !d.read_with(cx, |d, _| d.t_ready()) {
        assert!(std::time::Instant::now() < end, "the folder never came: {}", d.read_with(cx, |d, _| d.t_debug()));
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

fn open(cx: &mut VisualTestContext, request: FileRequest) -> Entity<FileDialog> {
    cx.update(|_, cx| filepick::ask(cx, true, request));
    dialog(cx)
}

fn rows(cx: &mut VisualTestContext, d: &Entity<FileDialog>) -> Vec<String> {
    d.read_with(cx, |d, _| d.t_rows())
}

/// Runs a move of the dialog and waits for the folder it asks for
fn go(
    cx: &mut VisualTestContext,
    d: &Entity<FileDialog>,
    f: impl FnOnce(&mut FileDialog, &mut gpui::Context<FileDialog>),
) {
    d.update(cx, f);
    ready(cx, d);
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// The server's disk: the projects folder with a samples folder in it, a folder of drums, a link that leaves, and a file
/// outside everything the server shows
fn server_disk(root: &Path) -> PathBuf {
    let projects = root.join("projects");
    let outside = root.join("outside");
    let samples = projects.join("Samples");
    let mut big = tone();
    big.extend(vec![0u8; 40_000]);
    write(&samples.join("drums/kick 2.wav"), &tone());
    write(&samples.join("drums/kick 10.wav"), &tone());
    write(&samples.join("drums/snare.wav"), &big);
    write(&samples.join("drums/notes.txt"), b"hello");
    write(&samples.join("drums/.hidden.wav"), &tone());
    write(&samples.join("loop.mid"), b"MThd");
    write(&outside.join("secret.wav"), &tone());
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, samples.join("escape")).unwrap();
    projects
}

#[gpui::test]
fn the_dialog_browses_the_servers_disk_inside_its_places_and_answers_with_its_paths(cx: &mut TestAppContext) {
    let root = temp("fd-root");
    let projects = server_disk(&root);
    let host = Hosted::start(&root, &projects);
    let (_ws, _core, cx) = open_client(cx, &host);

    // an open dialog starting in a folder of the server: the breadcrumbs are the way from its place
    let got = answer();
    let start = projects.join("Samples/drums");
    let req = request("Open", Pick::Open { multiple: true }, &got).start(&start).filter(Filter::new("Audio", &["wav"]));
    let d = open(cx, req);
    assert!(d.read_with(cx, |d, _| d.t_places()).contains(&"Projects".to_string()), "the projects folder is a place");
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    // the audio filter hides the notes; the hidden file is not shown; "kick 2" comes before "kick 10"
    assert_eq!(rows(cx, &d), ["kick 2.wav", "kick 10.wav", "snare.wav"]);

    // the filter box is every word; "all files" shows the text file again; hidden files on request
    let window = cx.update(|window, _| window.window_handle());
    let _ = window;
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_query("KICK", window, cx)));
    assert_eq!(rows(cx, &d), ["kick 2.wav", "kick 10.wav"]);
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_query("", window, cx)));
    go(cx, &d, |d, cx| d.t_filter(1, cx));
    assert_eq!(rows(cx, &d), ["kick 2.wav", "kick 10.wav", "notes.txt", "snare.wav"]);
    go(cx, &d, |d, cx| d.t_hidden(cx));
    assert!(rows(cx, &d).contains(&".hidden.wav".to_string()));
    go(cx, &d, |d, cx| d.t_hidden(cx));
    // sorted by size, the biggest first
    d.update(cx, |d, cx| {
        d.t_sort(SortKey::Size, cx);
        d.t_sort(SortKey::Size, cx);
    });
    assert_eq!(rows(cx, &d)[0], "snare.wav");

    // up, back and forward; the folder with the link out shows no link
    go(cx, &d, |d, cx| d.t_up(cx));
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples"]);
    let names = rows(cx, &d);
    assert!(names.contains(&"drums".to_string()) && names.contains(&"loop.mid".to_string()), "{names:?}");
    assert!(!names.contains(&"escape".to_string()), "a link that leaves the places is not shown: {names:?}");
    go(cx, &d, |d, cx| d.t_back(cx));
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    go(cx, &d, |d, cx| d.t_up(cx));
    go(cx, &d, |d, cx| d.t_enter("drums", cx));
    go(cx, &d, |d, cx| d.t_crumb(0, cx));
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects"]);

    // two files picked and confirmed: the answer is the server's paths, in the order of the listing
    go(cx, &d, |d, cx| d.t_go_place("Projects", cx));
    go(cx, &d, |d, cx| d.t_enter("Samples", cx));
    go(cx, &d, |d, cx| d.t_enter("drums", cx));
    go(cx, &d, |d, cx| d.t_filter(0, cx));
    // back to the name order (the size order of before still holds in this folder)
    d.update(cx, |d, cx| d.t_sort(SortKey::Name, cx));
    d.update(cx, |d, cx| {
        d.t_select("kick 2.wav", cx);
        d.t_step(1, cx);
    });
    assert_eq!(d.read_with(cx, |d, _| d.t_selected()), ["kick 10.wav"]);
    d.update(cx, |d, cx| d.t_confirm(cx));
    cx.run_until_parked();
    assert_eq!(
        *got.lock().unwrap(),
        Some(Picked::Server(vec![start.join("kick 10.wav")])),
        "the dialog closed with the server's path"
    );
    assert!(cx.update(|_, cx| crate::overlay::any(cx)).is_none(), "the dialog is gone");

    // the folder last used is remembered on the server, and the next dialog starts there
    let recent_now = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            _core
                .read(cx)
                .port()
                .ui()
                .get("filedialog")
                .and_then(|f| f.get("recent"))
                .map(|l| l.items().filter_map(Value::as_text).map(str::to_owned).collect::<Vec<_>>())
        })
    };
    wait_for(cx, "the server to keep the folder", |cx| recent_now(cx).is_some());
    assert_eq!(recent_now(cx), Some(vec![start.display().to_string()]));
    let again = answer();
    let d = open(cx, request("Open", Pick::Open { multiple: false }, &again));
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    d.update(cx, |d, cx| d.t_cancel(cx));
    cx.run_until_parked();
    assert!(again.lock().unwrap().is_none(), "a cancel answers nothing");
    assert!(cx.update(|_, cx| crate::overlay::any(cx)).is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_dialog_cannot_be_walked_out_of_the_places(cx: &mut TestAppContext) {
    let root = temp("fd-confine");
    let projects = server_disk(&root);
    let host = Hosted::start(&root, &projects);
    let (_ws, core, cx) = open_client(cx, &host);

    // an entry the server never listed is not a folder it will list
    let asked =
        core.update(cx, |c, _| c.browse(lm_port::BrowsePage::Files, Some(lm_port::EntryId(0xdead_beef)), false));
    let lm_port::Pending::Waiting(req) = asked else { panic!("a remote listing answers later") };
    wait_for(cx, "the refusal", |cx| match core.update(cx, |c, _| c.take_entries(req)) {
        Some(answer) => {
            assert!(answer.is_err(), "an entry the server never listed is not a folder it lists");
            true
        }
        None => false,
    });
    // a start folder outside every place: the dialog starts in a place, never there
    let got = answer();
    let outside = root.join("outside");
    let d = open(cx, request("Open", Pick::Open { multiple: false }, &got).start(&outside));
    let crumbs = d.read_with(cx, |d, _| d.t_crumbs());
    assert!(!crumbs.iter().any(|c| c == "outside"), "{crumbs:?}");
    // the places are what the server lists, and none of them is the outside folder
    for row in rows(cx, &d) {
        assert_ne!(row, "secret.wav");
    }
    // the file outside cannot be imported by naming it either (the server's policy, unchanged)
    let secret = outside.join("secret.wav");
    d.update(cx, |d, cx| d.t_cancel(cx));
    cx.update(|_, cx| files::import_server_paths(&core, std::slice::from_ref(&secret), 0, cx));
    // an import makes its track at once, in a loading state, and keeps it marked with the error when the file is
    // refused (IMP-013/016: "the track stays in every case"): the refusal is the item's `error`, never audio
    let items = |cx: &mut VisualTestContext| {
        core.read_with(cx, |c, _| {
            model::list(c.port().root(), "tracks")
                .flat_map(|t| model::list(t, "items"))
                .map(|i| (i.get("error").and_then(Value::as_text).map(str::to_owned), model::flag(i, "loading")))
                .collect::<Vec<_>>()
        })
    };
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while items(cx).iter().all(|(e, _)| e.is_none()) {
        assert!(std::time::Instant::now() < end, "the server never answered the import: {:?}", items(cx));
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
    let items = items(cx);
    assert_eq!(items.len(), 1, "one loading track, made before the answer: {items:?}");
    assert!(items[0].0.is_some() && !items[0].1, "the server refused a path outside its places: {items:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn saving_is_only_in_places_the_client_may_write_and_a_name_that_exists_says_replace(cx: &mut TestAppContext) {
    let root = temp("fd-save");
    let projects = server_disk(&root);
    let host = Hosted::start(&root, &projects);
    let (_ws, _core, cx) = open_client(cx, &host);

    let got = answer();
    let start = projects.join("Samples/drums");
    let d = open(cx, request("Save", Pick::Save { name: "take.wav".into() }, &got).start(&start));
    // only the projects folder is writable: the library's other places are not offered
    assert_eq!(d.read_with(cx, |d, _| d.t_places()), ["Projects"]);
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    assert!(!cx.update(|_, cx| d.read(cx).t_overwrites(cx)));
    assert_eq!(cx.update(|_, cx| d.read(cx).t_answer(cx)), Some(vec![start.join("take.wav")]));
    // the name of a file that is there: the button says "replace" (the dialog says so before it answers)
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_name("snare.wav", window, cx)));
    assert!(cx.update(|_, cx| d.read(cx).t_overwrites(cx)));
    // a name with a slash, or nothing, is no answer
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_name("../evil.wav", window, cx)));
    assert_eq!(cx.update(|_, cx| d.read(cx).t_answer(cx)), None);
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_name("", window, cx)));
    assert_eq!(cx.update(|_, cx| d.read(cx).t_answer(cx)), None);
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_name("mine.wav", window, cx)));
    d.update(cx, |d, cx| d.t_confirm(cx));
    cx.run_until_parked();
    assert_eq!(*got.lock().unwrap(), Some(Picked::Server(vec![start.join("mine.wav")])));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_folder_is_chosen_by_selecting_it_or_by_being_in_it(cx: &mut TestAppContext) {
    let root = temp("fd-folder");
    let projects = server_disk(&root);
    let host = Hosted::start(&root, &projects);
    let (_ws, _core, cx) = open_client(cx, &host);

    let got = answer();
    let d = open(cx, request("Choose a folder", Pick::Folder, &got).start(projects.join("Samples")));
    // only folders are shown
    assert_eq!(rows(cx, &d), ["drums"]);
    d.update(cx, |d, cx| d.t_select("drums", cx));
    d.update(cx, |d, cx| d.t_confirm(cx));
    cx.run_until_parked();
    assert_eq!(*got.lock().unwrap(), Some(Picked::Server(vec![projects.join("Samples/drums")])));

    let got = answer();
    let d = open(cx, request("Choose a folder", Pick::Folder, &got).start(projects.join("Samples")));
    d.update(cx, |d, cx| d.t_confirm(cx));
    cx.run_until_parked();
    assert_eq!(*got.lock().unwrap(), Some(Picked::Server(vec![projects.join("Samples")])), "no selection: this folder");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_keyboard_moves_in_the_dialog_and_enter_goes_into_folders_then_answers(cx: &mut TestAppContext) {
    let root = temp("fd-keys");
    let projects = server_disk(&root);
    let host = Hosted::start(&root, &projects);
    let (_ws, _core, cx) = open_client(cx, &host);

    let got = answer();
    let d = open(cx, request("Open", Pick::Open { multiple: false }, &got).start(projects.join("Samples")));
    assert_eq!(rows(cx, &d), ["drums", "loop.mid"]);
    let key =
        |cx: &mut VisualTestContext, k: &str| cx.update(|window, cx| d.update(cx, |d, cx| d.t_key(k, window, cx)));
    key(cx, "down");
    assert_eq!(d.read_with(cx, |d, _| d.t_selected()), ["drums"]);
    key(cx, "enter");
    ready(cx, &d);
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    // Backspace goes up, Alt+Left goes back, Alt+Right forward
    key(cx, "alt-up");
    ready(cx, &d);
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples"]);
    key(cx, "alt-left");
    ready(cx, &d);
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    key(cx, "alt-right");
    ready(cx, &d);
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples"], "forward goes to where up came from");
    key(cx, "alt-left");
    ready(cx, &d);
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs()), ["Projects", "Samples", "drums"]);
    key(cx, "down");
    key(cx, "down");
    assert_eq!(d.read_with(cx, |d, _| d.t_selected()).len(), 1);
    key(cx, "enter");
    cx.run_until_parked();
    let picked = got.lock().unwrap().clone();
    let Some(Picked::Server(paths)) = picked else { panic!("Enter on a file answers: {picked:?}") };
    assert_eq!(paths.len(), 1);
    assert!(paths[0].starts_with(projects.join("Samples/drums")));
    // Escape cancels
    let got = answer();
    let d = open(cx, request("Open", Pick::Open { multiple: false }, &got));
    cx.update(|window, cx| d.update(cx, |d, cx| d.t_key("escape", window, cx)));
    cx.run_until_parked();
    assert!(got.lock().unwrap().is_none());
    assert!(cx.update(|_, cx| crate::overlay::any(cx)).is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_audio_file_is_heard_by_the_server_from_the_dialog(cx: &mut TestAppContext) {
    let root = temp("fd-hear");
    let projects = server_disk(&root);
    let host = Hosted::start(&root, &projects);
    let (_ws, _core, cx) = open_client(cx, &host);

    let got = answer();
    let d = open(cx, request("Open", Pick::Open { multiple: false }, &got).start(projects.join("Samples/drums")));
    d.update(cx, |d, cx| d.t_select("snare.wav", cx));
    // the core prepares it (a waveform of its resource) and then plays it: the dialog says it is playing
    d.update(cx, |d, cx| d.t_hear(cx));
    wait_for(cx, "the preview", |cx| d.read_with(cx, |d, _| d.t_hearing()) == Some(true));
    // moving to another file, or closing, stops it
    d.update(cx, |d, cx| d.t_select("kick 2.wav", cx));
    assert_eq!(d.read_with(cx, |d, _| d.t_hearing()), None);
    d.update(cx, |d, cx| d.t_hear(cx));
    wait_for(cx, "the preview", |cx| d.read_with(cx, |d, _| d.t_hearing()) == Some(true));
    d.update(cx, |d, cx| d.t_cancel(cx));
    cx.run_until_parked();
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn this_computer_is_the_second_source_for_opening_and_for_saving_a_copy(cx: &mut TestAppContext) {
    let root = temp("fd-client");
    let projects = server_disk(&root);
    let client_disk = temp("fd-client-disk");
    let host = Hosted::start(&root, &projects);
    let (_ws, core, cx) = open_client(cx, &host);

    // Open: "Deste computador…" asks the system, and what it answers is this computer's, to upload
    let got = answer();
    let d = open(cx, request("Open", Pick::Open { multiple: true }, &got));
    assert!(!cx.did_prompt_for_paths());
    d.update(cx, |d, cx| d.t_this_computer(cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| crate::overlay::any(cx)).is_none(), "the program's dialog gave way to the system's");
    assert!(cx.did_prompt_for_paths(), "the system's dialog was asked");
    let mine = client_disk.join("mine.wav");
    std::fs::write(&mine, tone()).unwrap();
    cx.simulate_path_prompt_response({
        let mine = mine.clone();
        move |_| Some(vec![mine.clone()])
    });
    cx.run_until_parked();
    assert_eq!(*got.lock().unwrap(), Some(Picked::Client(vec![mine.clone()])));

    // and the Import command does the right thing with each: a server file is imported where it is (nothing goes up),
    // a file of this computer is uploaded
    let before = core.read_with(cx, |c, _| model::tracks(c.port().root()).len());
    let theirs = projects.join("Samples/drums/kick 2.wav");
    cx.update(|_, cx| files::import_server_paths(&core, std::slice::from_ref(&theirs), 0, cx));
    wait_for(cx, "the track of the server's file", |cx| {
        core.read_with(cx, |c, _| model::tracks(c.port().root()).len() > before)
    });
    // the import really ran on the server (regression: on a remote core the loading track stayed loading for ever,
    // since the edit's answer, which has the item, comes later and the import was never asked)
    wait_for(cx, "the server's file to be imported into its track", |cx| {
        core.read_with(cx, |c, _| {
            model::list(c.port().root(), "tracks").flat_map(|t| model::list(t, "items")).all(|i| !model::flag(i, "loading"))
        })
    });
    assert!(
        !root.join("uploads").exists() || std::fs::read_dir(root.join("uploads")).unwrap().next().is_none(),
        "nothing was uploaded for a file the server has"
    );
    let before = core.read_with(cx, |c, _| model::tracks(c.port().root()).len());
    cx.update(|_, cx| files::import_paths(&core, std::slice::from_ref(&mine), 0, cx));
    wait_for(cx, "the track of the uploaded file", |cx| {
        core.read_with(cx, |c, _| model::tracks(c.port().root()).len() > before)
    });

    // Save: an export asked of the dialog; "Salvar uma cópia neste computador…" is the system's new-path dialog, and
    // its answer is where the copy is to come down
    let exported = answer();
    let d = open(cx, request("Export", Pick::Save { name: "riff.mid".into() }, &exported));
    d.update(cx, |d, cx| d.t_this_computer(cx));
    cx.run_until_parked();
    let copy = client_disk.join("riff-copy.mid");
    cx.simulate_new_path_selection({
        let copy = copy.clone();
        move |_| Some(copy.clone())
    });
    cx.run_until_parked();
    assert_eq!(*exported.lock().unwrap(), Some(Picked::Client(vec![copy.clone()])));

    // the same through `export_one`: the server writes inside its tree and the copy comes down
    let first = core.read_with(cx, |c, _| model::tracks(c.port().root()).last().map(|t| t.id)).unwrap();
    cx.update(|_, cx| {
        files::export_one(
            &core,
            "midi.export",
            Value::object([("track", Value::text(first.to_string()))]),
            "riff.mid".into(),
            Path::new("/"),
            cx,
        )
    });
    let d = dialog(cx);
    // it starts where the server keeps the project's exports (the project's folder when that is not there yet)
    assert_eq!(d.read_with(cx, |d, _| d.t_crumbs())[0], "Projects");
    d.update(cx, |d, cx| d.t_this_computer(cx));
    cx.run_until_parked();
    let to = client_disk.join("exported.mid");
    cx.simulate_new_path_selection({
        let to = to.clone();
        move |_| Some(to.clone())
    });
    wait_for(cx, "the copy on this computer", |_| to.exists());
    assert_eq!(&std::fs::read(&to).unwrap()[..4], b"MThd");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&client_disk);
}

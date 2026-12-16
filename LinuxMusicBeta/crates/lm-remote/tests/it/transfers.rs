//! I-20.3 and I-20.6: what a client over the network may name and move. Paths of actions are confined to the folders
//! the client may reach; files for actions are uploaded and the action takes the upload's path; the server's files
//! (an export's result) come down chunked, resumable and checked; the client's disk is written only where the user
//! asked for a copy.

use crate::common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::TestCore;
use lm_port::{ActionId, CorePort, FileUse, Finished, NodeId, PathStep, Pending, RequestId, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Role, Server, ServerConfig};

fn temp(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!("lmr-tr-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

fn noise(bytes: usize, seed: u64) -> Vec<u8> {
    let mut x = seed;
    (0..bytes)
        .map(|_| {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (x >> 56) as u8
        })
        .collect()
}

struct Setup {
    core: TestCore,
    server: Server,
    client: RemotePort,
    uploads: PathBuf,
    projects: PathBuf,
    done: Vec<(RequestId, Finished)>,
}

impl Setup {
    /// `tcp`: a client over TCP with an admin token (not the machine's own socket)
    fn new(tcp: bool) -> Setup {
        let socket = temp("sock");
        let uploads = temp("uploads");
        let projects = temp("projects");
        std::fs::create_dir_all(&projects).unwrap();
        let mut cfg = ServerConfig::new("transfers");
        cfg.uploads = uploads.clone();
        if tcp {
            cfg.tcp = Some("127.0.0.1:0".parse().unwrap());
            cfg.tokens = vec![("T".into(), Role::Admin)];
        } else {
            cfg.socket = Some(socket.clone());
        }
        let mut server = Server::start(cfg).unwrap();
        let mut core = TestCore::new(2);
        let p = core.set_preference(vec![PathStep::key("projectsFolder")], Value::text(projects.display().to_string()));
        assert!(matches!(p, Pending::Ready(Ok(()))));
        let endpoint = if tcp { Endpoint::Tcp(server.tcp_addr().unwrap().to_string()) } else { Endpoint::Unix(socket) };
        let mut c = ClientConfig::new(endpoint, Arc::new(lm_port_fake::demo::registry().unwrap()));
        c.telemetry_hz = 0.0;
        c.token = tcp.then(|| "T".to_owned());
        let mut connecting = RemotePort::start(c);
        let client = loop {
            core.pump();
            server.pump(&mut core);
            if let Some(r) = connecting.poll() {
                break r.unwrap();
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        Setup { core, server, client, uploads, projects, done: Vec::new() }
    }

    fn step(&mut self) {
        self.core.pump();
        self.server.pump(&mut self.core);
        self.client.pump();
        self.done.extend(self.client.finished());
    }

    fn wait(&mut self, id: RequestId) -> Finished {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(i) = self.done.iter().position(|(r, _)| *r == id) {
                return self.done.remove(i).1;
            }
            assert!(Instant::now() < end, "no answer to {id}");
            self.step();
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn unit(&mut self, p: Pending<()>) -> lm_base::Result<()> {
        match p {
            Pending::Waiting(id) => match self.wait(id) {
                Finished::Done(r) => r,
                other => panic!("{other:?}"),
            },
            Pending::Ready(r) => r,
        }
    }

    fn action(&mut self, name: &str, params: Value) -> lm_base::Result<()> {
        let p = self.client.run_action(ActionId::from(name), params);
        self.unit(p)
    }
}

fn path(p: &Path) -> Value {
    Value::text(p.display().to_string())
}

#[test]
fn a_client_over_the_network_reaches_only_the_folders_it_may() {
    let mut s = Setup::new(true);
    let song = s.projects.join("song");
    let obj = |kv: Vec<(&str, Value)>| Value::object(kv);
    // an export's folder and a MIDI file inside the projects tree: the render goes where the project is
    s.action("project.export", obj(vec![("folder", path(&song.join("exports")))])).expect("export folder");
    s.action("midi.export", obj(vec![("path", path(&song.join("exports/a.mid")))])).expect("midi file");
    // every other place, and every other way to name one, is refused before the session sees it
    for (action, key, bad) in [
        ("project.export", "folder", Path::new("/etc")),
        ("midi.export", "path", Path::new("/etc/cron.d/x")),
        ("clip.export_sample", "path", Path::new("/tmp/x.flac")),
        ("tuning.save", "path", Path::new("/root/.ssh/authorized_keys")),
        ("project.open", "folder", Path::new("/etc")),
    ] {
        let e = s.action(action, obj(vec![(key, path(bad))])).unwrap_err();
        assert_eq!(e.key(), "remote.project.outside", "{action} {bad:?}");
    }
    let escape = s.projects.join("song/../../outside.mid");
    assert_eq!(
        s.action("midi.export", obj(vec![("path", path(&escape))])).unwrap_err().key(),
        "remote.project.outside"
    );
    // an action that takes no path from a client cannot be given one, not even by an admin token
    let e = s.action("browser.reveal", obj(vec![("path", path(&song))])).unwrap_err();
    assert_eq!(e.key(), "remote.path.denied");
    let e = s.action("resource.locate_folder", obj(vec![("folder", path(&song))])).unwrap_err();
    assert_eq!(e.key(), "remote.path.denied");
    // what the session got is exactly the two good ones
    let seen: Vec<&str> = s.core.log.actions.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(seen, ["project.export", "midi.export"]);
    let _ = std::fs::remove_dir_all(&s.projects);
}

#[test]
fn the_machines_own_socket_may_name_a_path_of_an_unlisted_action() {
    let mut s = Setup::new(false);
    s.action("browser.reveal", Value::object([("path", path(&s.projects))])).expect("the user's own socket");
    let _ = std::fs::remove_dir_all(&s.projects);
}

#[test]
fn a_file_for_an_action_is_uploaded_and_the_action_takes_the_servers_copy() {
    let mut s = Setup::new(true);
    let dir = temp("src");
    std::fs::create_dir_all(&dir).unwrap();
    let midi = dir.join("riff.mid");
    std::fs::write(&midi, noise(3000, 7)).unwrap();
    let p = s.client.send_file(midi.clone(), FileUse::Midi { at: 960 });
    s.unit(p).unwrap();
    let node = NodeId::parse("t:3").unwrap();
    let wave = dir.join("lfo.wav");
    std::fs::write(&wave, noise(40_000, 8)).unwrap();
    let p = s.client.send_file(wave.clone(), FileUse::Field { node, field: "userWave".into() });
    s.unit(p).unwrap();
    let scale = dir.join("just.scl");
    std::fs::write(&scale, "! just\n12\n").unwrap();
    let p = s.client.send_file(scale, FileUse::Tuning { track: node, keymap: false });
    s.unit(p).unwrap();
    let log = &s.core.log.actions;
    assert_eq!(log.len(), 3);
    for (_, params) in log {
        // never the client's path: the file the server holds, in its uploads folder
        let at = PathBuf::from(params.get("path").and_then(Value::as_text).unwrap());
        assert!(at.starts_with(&s.uploads), "{at:?}");
        assert!(at.exists());
        assert!(!at.starts_with(&dir));
    }
    assert_eq!(log[0].0, "midi.import");
    assert_eq!(log[0].1.get("at").and_then(Value::as_int), Some(960));
    assert_eq!(std::fs::read(log[0].1.get("path").and_then(Value::as_text).unwrap()).unwrap(), noise(3000, 7));
    assert_eq!(log[1].0, "plugin.load_into_field");
    assert_eq!(log[1].1.get("field").and_then(Value::as_text), Some("userWave"));
    assert_eq!(log[2].0, "tuning.set_scale");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&s.projects);
}

#[test]
fn the_server_imports_only_its_own_library_by_path() {
    let mut s = Setup::new(true);
    let lib = temp("library");
    std::fs::create_dir_all(&lib).unwrap();
    let kick = lib.join("kick.wav");
    std::fs::write(&kick, noise(2000, 9)).unwrap();
    s.core.library = vec![lib.clone()];
    let Pending::Waiting(id) = s.client.import_server(kick.clone()) else { panic!() };
    let Finished::Imported(r) = s.wait(id) else { panic!() };
    r.expect("a library file");
    assert_eq!(s.core.log.imports.last(), Some(&kick));
    // nothing outside the library and the projects tree, and nothing is uploaded for it
    let Pending::Waiting(id) = s.client.import_server(PathBuf::from("/etc/hosts")) else { panic!() };
    let Finished::Imported(r) = s.wait(id) else { panic!() };
    assert_eq!(r.unwrap_err().key(), "remote.project.outside");
    assert_eq!(s.core.log.imports.len(), 1);
    assert!(!s.uploads.exists() || std::fs::read_dir(&s.uploads).unwrap().next().is_none());
    let _ = std::fs::remove_dir_all(&lib);
    let _ = std::fs::remove_dir_all(&s.projects);
}

fn make_render(s: &Setup, bytes: &[u8]) -> PathBuf {
    let dir = s.projects.join("song/exports");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("mix.wav");
    std::fs::write(&file, bytes).unwrap();
    file
}

fn download(s: &mut Setup, file: &Path, to: &Path) -> lm_base::Result<()> {
    let p = s.client.download(&file.display().to_string(), to.to_path_buf());
    s.unit(p)
}

#[test]
fn a_render_comes_down_checked_and_leaves_only_the_copy() {
    let mut s = Setup::new(true);
    let bytes = noise(6 << 20, 11);
    let file = make_render(&s, &bytes);
    let out = temp("saved");
    std::fs::create_dir_all(&out).unwrap();
    let to = out.join("mix copy.wav");
    // the transfer is an operation of the activity list, with a progress
    let Pending::Waiting(id) = s.client.download(&file.display().to_string(), to.clone()) else { panic!() };
    let mut saw = false;
    let end = Instant::now() + Duration::from_secs(30);
    let r = loop {
        if let Some(i) = s.done.iter().position(|(r, _)| *r == id) {
            break s.done.remove(i).1;
        }
        s.step();
        saw |= s.client.activity().iter().any(|o| o.label.key == "remote.download");
        assert!(Instant::now() < end);
    };
    let Finished::Done(r) = r else { panic!() };
    r.expect("downloaded");
    assert!(saw, "the download shows in the activity");
    assert_eq!(std::fs::read(&to).unwrap(), bytes);
    // the only thing on the client's disk is the copy the user asked for
    let names: Vec<String> =
        std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["mix copy.wav"]);
    assert!(s.client.traffic().downloads >= bytes.len() as u64);
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&s.projects);
}

#[test]
fn a_download_resumes_from_its_part_and_distrusts_a_part_that_is_not_the_file() {
    let mut s = Setup::new(true);
    let bytes = noise(3 << 20, 12);
    let file = make_render(&s, &bytes);
    let out = temp("resume");
    std::fs::create_dir_all(&out).unwrap();
    // an interrupted copy: the first megabyte is there
    let to = out.join("a.wav");
    std::fs::write(out.join("a.wav.lmpart"), &bytes[..1 << 20]).unwrap();
    download(&mut s, &file, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), bytes);
    assert!(s.client.traffic().downloads < (bytes.len() as u64) - (1 << 19), "only the rest came");
    // a part from another file: the check fails, and the copy starts over once, ending right
    let to = out.join("b.wav");
    std::fs::write(out.join("b.wav.lmpart"), noise(1 << 20, 99)).unwrap();
    download(&mut s, &file, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&s.projects);
}

#[test]
fn a_download_goes_on_after_a_dropped_connection() {
    let mut s = Setup::new(true);
    let bytes = noise(40 << 20, 13);
    let file = make_render(&s, &bytes);
    let out = temp("drop");
    std::fs::create_dir_all(&out).unwrap();
    let to = out.join("c.wav");
    let Pending::Waiting(id) = s.client.download(&file.display().to_string(), to.clone()) else { panic!() };
    let end = Instant::now() + Duration::from_secs(60);
    let mut cut = false;
    let r = loop {
        if let Some(i) = s.done.iter().position(|(r, _)| *r == id) {
            break s.done.remove(i).1;
        }
        s.step();
        if !cut && s.client.traffic().downloads > 4 << 20 {
            s.client.disconnect();
            cut = true;
        }
        assert!(Instant::now() < end, "the download did not finish");
        std::thread::sleep(Duration::from_micros(200));
    };
    assert!(cut);
    let Finished::Done(r) = r else { panic!() };
    r.expect("resumed");
    assert_eq!(std::fs::read(&to).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&s.projects);
}

#[test]
fn only_files_of_the_projects_tree_come_down() {
    let mut s = Setup::new(true);
    let out = temp("deny");
    std::fs::create_dir_all(&out).unwrap();
    for bad in ["/etc/hosts", "/etc/../etc/hosts"] {
        let e = download(&mut s, Path::new(bad), &out.join("x")).unwrap_err();
        assert_eq!(e.key(), "remote.project.outside", "{bad}");
    }
    // a folder, and a file that is not there: clear errors from the server
    let dir = s.projects.join("song/exports");
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(download(&mut s, &dir, &out.join("y")).unwrap_err().key(), "remote.download.not_a_file");
    assert_eq!(download(&mut s, &dir.join("none.wav"), &out.join("z")).unwrap_err().key(), "remote.download.io");
    assert!(std::fs::read_dir(&out).unwrap().all(|e| e.unwrap().file_name().to_string_lossy().ends_with(".lmpart")));
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&s.projects);
}

/// An idle project sends telemetry frames that say nothing new: they are not a change, so the interface is not redrawn
/// for them
#[test]
fn identical_telemetry_frames_do_not_ask_for_a_redraw() {
    let socket = temp("sock-idle");
    let mut cfg = ServerConfig::new("idle");
    cfg.socket = Some(socket.clone());
    let mut server = Server::start(cfg).unwrap();
    let mut core = TestCore::new(2);
    let mut c = ClientConfig::new(Endpoint::Unix(socket), Arc::new(lm_port_fake::demo::registry().unwrap()));
    c.telemetry_hz = 60.0;
    let mut connecting = RemotePort::start(c);
    let mut client = loop {
        core.pump();
        server.pump(&mut core);
        if let Some(r) = connecting.poll() {
            break r.unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    // a quiet card: the fake's inputs move all the time, like a live one's
    let mut quiet = core.telemetry().clone();
    quiet.inputs = vec![0.0; 8];
    core.frozen = Some(quiet);
    let (mut redraws, mut frames) = (0, 0);
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_millis(2500) {
        core.pump();
        server.pump(&mut core);
        let before = client.traffic().telemetry;
        let changed = client.pump();
        if begin.elapsed() > Duration::from_millis(300) {
            frames += u64::from(client.traffic().telemetry > before);
            redraws += u64::from(changed);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    // the server sends a frame a second to a client that has nothing new, and none more: the link stays proven
    assert!(frames >= 1, "the heartbeat came: {frames}");
    assert_eq!(redraws, 0, "an idle project asked for {redraws} redraws over {frames} telemetry frames");
}

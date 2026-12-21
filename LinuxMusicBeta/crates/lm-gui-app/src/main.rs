//! LinuxMusicBeta, the program: the interface (lm-gui) on a real core.
//!
//! ```text
//! linuxmusicbeta [<project folder>]
//! linuxmusicbeta --connect <host:port | unix socket path> [--token <token>]
//! ```
//!
//! - Local (the default): lm-session's `LocalPort`, with the real engine, the device of the preferences (ALSA on
//!   Linux; the Dummy device where the session has no backend for the system yet, or when the card cannot be opened,
//!   with a notice), real projects on disk and the program's own plugins with their panels. A project folder given
//!   opens at once (an operation: the 200 ms loading rule from the first window); without one, the recent projects
//!   are shown. The session's notices (safe mode, interrupted takes, a newer project read-only...) show as any other.
//! - Client (`--connect`): lm-remote's `RemotePort` to a server (`lm-headless serve`), over a Unix socket (a path)
//!   or TCP (`host:port`, through an SSH tunnel, with a token).
//!
//! The interface pumps the port every 10 ms on its own clock (H2), so the session needs no clock thread here.

#![forbid(unsafe_code)]
#![allow(clippy::print_stderr)]

use std::path::PathBuf;
use std::sync::Arc;

use lm_base::{Error, Result};
use lm_port::CorePort;
use lm_session::{LocalPort, Session, SessionConfig, internal_plugins};

mod book;
mod clientmidi;
mod server;

const USAGE: &str = "usage:\n  linuxmusicbeta [<project folder>] [--server <name>]\n  linuxmusicbeta --connect <host:port | socket path> [--token <token>]\n  linuxmusicbeta --add-server <name> <host:port | socket path> [--token <token>]\n  linuxmusicbeta --servers\n  linuxmusicbeta --stop-server [<name>]\n  linuxmusicbeta --in-process [<project folder>]";

/// What the command line asked for. The program is a client of a server, even on one machine: by default it finds (or
/// starts) this computer's server and connects to it; `--server` names another of the user's servers; `--in-process`
/// keeps the core in the window's own process (tests and benchmarks)
#[derive(Debug, PartialEq)]
enum Mode {
    Launch { project: Option<PathBuf>, server: Option<String> },
    InProcess { project: Option<PathBuf> },
    Remote { endpoint: String, token: Option<String> },
    AddServer { name: String, endpoint: String, token: Option<String> },
    ListServers,
    StopServer { server: Option<String> },
}

fn parse(args: &[String]) -> std::result::Result<Mode, String> {
    let mut project = None;
    let mut connect = None;
    let mut token = None;
    let mut server = None;
    let mut in_process = false;
    let mut add: Option<(String, String)> = None;
    let (mut list, mut stop) = (false, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--connect" => {
                connect = Some(args.get(i + 1).ok_or("--connect needs an address")?.clone());
                i += 2;
            }
            "--token" => {
                token = Some(args.get(i + 1).ok_or("--token needs a value")?.clone());
                i += 2;
            }
            "--server" => {
                server = Some(args.get(i + 1).ok_or("--server needs a name")?.clone());
                i += 2;
            }
            "--add-server" => {
                let name = args.get(i + 1).ok_or("--add-server needs a name and an address")?.clone();
                let address = args.get(i + 2).ok_or("--add-server needs a name and an address")?.clone();
                add = Some((name, address));
                i += 3;
            }
            "--servers" => {
                list = true;
                i += 1;
            }
            "--stop-server" => {
                stop = true;
                i += 1;
            }
            "--in-process" => {
                in_process = true;
                i += 1;
            }
            "-h" | "--help" => return Err(String::new()),
            a if a.starts_with("--") => return Err(format!("unknown option {a}")),
            a => {
                if stop && server.is_none() && project.is_none() {
                    server = Some(a.to_owned());
                } else if project.is_some() {
                    return Err("one project at a time".into());
                } else {
                    project = Some(PathBuf::from(a));
                }
                i += 1;
            }
        }
    }
    if let Some((name, endpoint)) = add {
        return Ok(Mode::AddServer { name, endpoint, token });
    }
    if list {
        return Ok(Mode::ListServers);
    }
    if stop {
        return Ok(Mode::StopServer { server });
    }
    match connect {
        Some(endpoint) if project.is_none() && !in_process => Ok(Mode::Remote { endpoint, token }),
        Some(_) => Err("a client opens the server's project, not one of its own".into()),
        None if token.is_some() => Err("--token goes with --connect or --add-server".into()),
        None if in_process && server.is_some() => Err("--in-process has no server".into()),
        None if in_process => Ok(Mode::InProcess { project }),
        None => Ok(Mode::Launch { project, server }),
    }
}

/// The machine's data folder: where an untitled project lives until it is saved (`LINUXMUSIC_DATA`, portable mode)
fn data_dir() -> PathBuf {
    lm_session::prefs::data_dir()
}

/// The in-process core (tests, benchmarks): a session with the machine's preferences and device, the program's
/// plugins, and the project. The program itself never uses it: its core is a server
fn in_process(project: Option<PathBuf>) -> Result<Box<dyn CorePort>> {
    let mut config = SessionConfig::headless(data_dir().join("untitled"))?;
    let location = lm_session::prefs::location();
    let (prefs, error) = lm_session::prefs::Preferences::load(location);
    if let Some(e) = error {
        eprintln!("preferences: {e}");
    }
    if let Some(d) = lm_session::prefs::device_setup(&prefs) {
        config.device = d;
    }
    if let Some(block) = prefs.int(&["audio", "block"]) {
        config.block = u32::try_from(block).unwrap_or(256).clamp(16, 4096);
    }
    config.workers = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(2).clamp(1, 8));
    config.preferences = prefs;
    let mut session = Session::new(config)?;
    if let Some(folder) = project {
        // an operation: the interface shows it past 200 ms, with its stage and Cancel
        // its failure is a notice of the session, shown like any other
        let _operation = session.open(folder);
    }
    Ok(Box::new(LocalPort::new(session)))
}

fn endpoint_of(text: &str) -> Result<lm_remote::Endpoint> {
    if text.contains('/') {
        #[cfg(unix)]
        {
            Ok(lm_remote::Endpoint::Unix(PathBuf::from(text)))
        }
        #[cfg(not(unix))]
        {
            Err(Error::new("app.unix_socket_unavailable"))
        }
    } else {
        Ok(lm_remote::Endpoint::Tcp(text.to_owned()))
    }
}

fn client_config(endpoint: lm_remote::Endpoint, token: Option<String>) -> Result<lm_remote::ClientConfig> {
    // the schemas are the program's own (the same program on both ends)
    let schemas = Arc::new(internal_plugins()?.project_schemas()?);
    let mut config = lm_remote::ClientConfig::new(endpoint, schemas);
    config.token = token;
    config.name = "LinuxMusicBeta".into();
    // the rate the interface draws at (`pace::HZ`): a frame more than it can show is wire and wakeups for nothing; the
    // meters are smoothed by the interface between frames
    config.telemetry_hz = lm_gui_plugins::pace::HZ;
    // No peaks cache on this machine's disk: a thin client keeps nothing of the project (the waveforms are the
    // server's, asked for again and held in memory)
    config.peaks_cache = None;
    Ok(config)
}

/// The endpoint and token of one of the user's servers
fn listed(servers: &server::Servers, name: &str) -> Result<(lm_remote::Endpoint, Option<String>)> {
    let e = servers.find(name).ok_or_else(|| Error::new("app.server.unknown").arg("name", name))?;
    Ok((endpoint_of(&e.endpoint)?, e.token.clone()))
}

/// The commands that manage servers and end (no window)
fn manage(mode: &Mode) -> Option<i32> {
    let file = server::servers_file();
    let mut servers = server::Servers::load(&file);
    match mode {
        Mode::AddServer { name, endpoint, token } => {
            servers.add(server::Entry { name: name.clone(), endpoint: endpoint.clone(), token: token.clone() });
            if let Err(e) = servers.save(&file) {
                eprintln!("LinuxMusicBeta: {e}");
                return Some(1);
            }
            Some(0)
        }
        Mode::ListServers => {
            println!("this computer{}", if servers.last.is_none() { " (last used)" } else { "" });
            for e in &servers.list {
                let last = if servers.last.as_deref() == Some(e.name.as_str()) { " (last used)" } else { "" };
                println!("{}  {}{last}", e.name, e.endpoint);
            }
            Some(0)
        }
        Mode::StopServer { server: name } => {
            let socket_alive = name.is_some() || server::alive(&lm_session::prefs::server_socket());
            if !socket_alive {
                eprintln!("no server is running on this computer");
                return Some(0);
            }
            let target = match name.as_deref() {
                None => Ok((lm_remote::Endpoint::Unix(lm_session::prefs::server_socket()), None)),
                Some(n) => listed(&servers, n),
            };
            // as a tool (the stable handshake): it stops a server of any build
            let r = target.and_then(|(endpoint, token)| lm_remote::shutdown_server(&endpoint, token.as_deref()));
            match r {
                Ok(()) => Some(0),
                Err(e) => {
                    eprintln!("LinuxMusicBeta: {e}");
                    Some(1)
                }
            }
        }
        _ => None,
    }
}

fn main() {
    lm_session::crashreport::install(lm_session::prefs::data_dir().join("logs"));
    lm_base::trace::set_file(lm_session::prefs::data_dir().join("logs").join("flow.log"));
    lm_base::trace::line("UI-001", "app start");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = match parse(&args) {
        Ok(m) => m,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}");
            }
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Some(code) = manage(&mode) {
        std::process::exit(code);
    }
    // What the machine's preferences ask of a start without a project: the first run (no preferences file yet) makes
    // the default folders and opens Settings
    let mut first_run = false;
    if matches!(mode, Mode::Launch { .. } | Mode::InProcess { .. }) {
        let location = lm_session::prefs::location();
        first_run = !location.exists();
        let (prefs, _) = lm_session::prefs::Preferences::load(location);
        if first_run && let Err(e) = lm_session::prefs::create_default_folders(&prefs) {
            eprintln!("LinuxMusicBeta: the default folders: {e}");
        }
    }
    let recents = matches!(mode, Mode::Launch { project: None, .. } | Mode::InProcess { project: None });
    let options = lm_gui::Options { title: Some("LinuxMusicBeta".into()), recents, first_run };
    if let Mode::InProcess { project } = mode {
        // tests and benchmarks: the core is in the window's own process
        lm_gui::run_with(
            move || match in_process(project) {
                Ok(port) => port,
                Err(e) => {
                    eprintln!("LinuxMusicBeta: {e}");
                    std::process::exit(1);
                }
            },
            options,
        );
        return;
    }
    // Everything else has a server to find, start or reach: the window opens at once and shows how the start goes
    lm_gui::run_launching_with(Starting::begin(mode), Some(std::rc::Rc::new(book::Book)), options);
}

/// How the window's core is made, step by step, polled by the window (nothing here blocks it): this computer's server found or
/// started on a thread of its own, then the connection made (in the background too, by `RemotePort::start`), and when the
/// server turns out to be of another build, stopped and started again once
enum Starting {
    /// A thread is finding or starting a server (and stopping a stale one first when `replace`)
    Server {
        done: std::sync::mpsc::Receiver<Result<()>>,
        replace: bool,
        /// What to connect to once it is there
        target: (lm_remote::Endpoint, Option<String>),
        project: Option<PathBuf>,
    },
    Connecting {
        connecting: lm_remote::Connecting,
        local: bool,
        replaced: bool,
        target: (lm_remote::Endpoint, Option<String>),
        project: Option<PathBuf>,
    },
    /// It did not start: the error stays on the window
    Failed(Error),
}

fn spawn_server(replace: bool, project: Option<PathBuf>) -> std::sync::mpsc::Receiver<Result<()>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("lm-start".into()).spawn(move || {
        #[cfg(unix)]
        let r = (|| -> Result<()> {
            let socket = lm_session::prefs::server_socket();
            let log = data_dir().join("logs").join("server.log");
            if replace {
                eprintln!("LinuxMusicBeta: the server running here is of another build; starting the matching one");
                server::stop(&lm_remote::Endpoint::Unix(socket.clone()), &socket)?;
            }
            let began = std::time::Instant::now();
            lm_base::trace::line("SRV-040", &format!("server ensure replace={replace}"));
            let found = server::ensure(&server::server_program(), &socket, project.as_deref(), &log)?;
            eprintln!("LinuxMusicBeta: this computer's server: {found:?} ({} ms)", began.elapsed().as_millis());
            lm_base::trace::line("SRV-041", &format!("server ready in {} ms", began.elapsed().as_millis()));
            Ok(())
        })();
        #[cfg(not(unix))]
        let r = {
            let _ = (replace, &project);
            Err(Error::new("app.unix_socket_unavailable"))
        };
        let _ = tx.send(r);
    });
    if let Err(e) = spawned {
        eprintln!("LinuxMusicBeta: {e}");
    }
    rx
}

impl Starting {
    fn begin(mode: Mode) -> Starting {
        match mode {
            Mode::Remote { endpoint, token } => match endpoint_of(&endpoint).and_then(|e| connect(e, token)) {
                Ok(connecting) => {
                    Starting::Connecting { connecting, local: false, replaced: false, target: (lm_remote::Endpoint::Tcp(endpoint), None), project: None }
                }
                Err(e) => Starting::Failed(e),
            },
            Mode::Launch { project, server } => {
                let file = server::servers_file();
                let mut servers = server::Servers::load(&file);
                // the choice is remembered: the last server, or this computer's
                let name = server.or_else(|| servers.last.clone()).filter(|n| servers.find(n).is_some());
                if servers.last != name {
                    servers.last = name.clone();
                    let _ = servers.save(&file);
                }
                match name.as_deref() {
                    None => {
                        let socket = lm_session::prefs::server_socket();
                        let target = (lm_remote::Endpoint::Unix(socket), None);
                        Starting::Server { done: spawn_server(false, project.clone()), replace: false, target, project }
                    }
                    Some(n) => match listed(&servers, n).and_then(|t| connect(t.0.clone(), t.1.clone()).map(|c| (t, c))) {
                        Ok((target, connecting)) => {
                            Starting::Connecting { connecting, local: false, replaced: false, target, project: None }
                        }
                        Err(e) => Starting::Failed(e),
                    },
                }
            }
            _ => Starting::Failed(Error::new("app.server.unknown").arg("name", "")),
        }
    }
}

fn connect(endpoint: lm_remote::Endpoint, token: Option<String>) -> Result<lm_remote::Connecting> {
    Ok(lm_remote::RemotePort::start(client_config(endpoint, token)?))
}

impl lm_gui::launcher::Launch for Starting {
    fn poll(&mut self) -> lm_gui::launcher::Launched {
        use lm_gui::launcher::Launched;
        let state = std::mem::replace(self, Starting::Failed(Error::new("app.server.exited")));
        match state {
            Starting::Failed(e) => {
                eprintln!("LinuxMusicBeta: {e}");
                Launched::Failed(e)
            }
            Starting::Server { done, replace, target, project } => match done.try_recv() {
                Ok(Ok(())) => match connect(target.0.clone(), target.1.clone()) {
                    Ok(connecting) => {
                        *self = Starting::Connecting { connecting, local: true, replaced: replace, target, project };
                        Launched::Waiting("app.server.connecting")
                    }
                    Err(e) => Launched::Failed(e),
                },
                Ok(Err(e)) => {
                    eprintln!("LinuxMusicBeta: {e}");
                    Launched::Failed(e)
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    *self = Starting::Server { done, replace, target, project };
                    Launched::Waiting("app.server.starting")
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Launched::Failed(Error::new("app.server.exited")),
            },
            Starting::Connecting { mut connecting, local, replaced, target, project } => match connecting.poll() {
                None => {
                    *self = Starting::Connecting { connecting, local, replaced, target, project };
                    Launched::Waiting("app.server.connecting")
                }
                Some(Ok(port)) => {
                    // this computer's MIDI keyboards play on the server the window is connected to
                    if let Some(source) = clientmidi::machine_source() {
                        clientmidi::start(source, port.midi_forward());
                    }
                    Launched::Ready(Box::new(port))
                }
                // a server of another build is running here: it is stopped and the one beside this program started, once
                Some(Err(e)) if local && !replaced && e.key() == "remote.version_mismatch" => {
                    *self = Starting::Server { done: spawn_server(true, project.clone()), replace: true, target, project };
                    Launched::Waiting("app.server.starting")
                }
                Some(Err(e)) => {
                    let e = if local && e.key() == "remote.version_mismatch" {
                        Error::new("app.server.stale")
                            .arg("program", server::server_program().display().to_string())
                            .arg("error", e.to_string())
                    } else {
                        e
                    };
                    eprintln!("LinuxMusicBeta: {e}");
                    Launched::Failed(e)
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_command_line() {
        assert_eq!(parse(&args(&[])), Ok(Mode::Launch { project: None, server: None }));
        assert_eq!(
            parse(&args(&["/x/song"])),
            Ok(Mode::Launch { project: Some(PathBuf::from("/x/song")), server: None })
        );
        assert_eq!(parse(&args(&["--server", "i7"])), Ok(Mode::Launch { project: None, server: Some("i7".into()) }));
        assert_eq!(parse(&args(&["--in-process", "/x"])), Ok(Mode::InProcess { project: Some(PathBuf::from("/x")) }));
        assert_eq!(
            parse(&args(&["--connect", "127.0.0.1:7890", "--token", "T"])),
            Ok(Mode::Remote { endpoint: "127.0.0.1:7890".into(), token: Some("T".into()) })
        );
        assert_eq!(
            parse(&args(&["--add-server", "i7", "127.0.0.1:7400", "--token", "T"])),
            Ok(Mode::AddServer { name: "i7".into(), endpoint: "127.0.0.1:7400".into(), token: Some("T".into()) })
        );
        assert_eq!(parse(&args(&["--servers"])), Ok(Mode::ListServers));
        assert_eq!(parse(&args(&["--stop-server"])), Ok(Mode::StopServer { server: None }));
        assert_eq!(parse(&args(&["--stop-server", "i7"])), Ok(Mode::StopServer { server: Some("i7".into()) }));
        assert!(parse(&args(&["--connect"])).is_err());
        assert!(parse(&args(&["--token", "T"])).is_err());
        assert!(parse(&args(&["/x", "--connect", "a:1"])).is_err());
        assert!(parse(&args(&["--in-process", "--server", "x"])).is_err());
        assert!(parse(&args(&["--bogus"])).is_err());
    }
}

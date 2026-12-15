//! The program is always a client and a server (the user's decision, I-15/I-20): the window talks to a server process
//! even on one machine. This module starts the machine's server (`lm-headless serve --daemon`) or finds the one
//! already running, and keeps the list of servers the user can choose (this computer, or another reached through an
//! SSH tunnel with a token) and the last choice.
//!
//! The server outlives the window: it is detached from it (its own process group, no standard input to watch), so a
//! window that closes or crashes leaves the audio playing and recording; the next start connects to it again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lm_base::{Error, Result};
use lm_state::{Value, from_json, to_json};

/// What `ensure` did
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// A server was already listening on the socket
    Reused,
    /// One was started, and was ready after this long
    Started(Duration),
}

/// Whether something accepts connections on the socket
#[cfg(unix)]
pub fn alive(socket: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(socket).is_ok()
}

#[cfg(not(unix))]
pub fn alive(_socket: &Path) -> bool {
    false
}

/// The server's program: `LINUXMUSIC_SERVER`, else the `lm-headless` beside this program, else the one on the path
pub fn server_program() -> PathBuf {
    if let Some(p) = std::env::var_os("LINUXMUSIC_SERVER") {
        return PathBuf::from(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let beside = dir.join("lm-headless");
        if beside.exists() {
            return beside;
        }
    }
    PathBuf::from("lm-headless")
}

/// Makes sure the machine's server listens on `socket`: finds it, or starts it (opening `project`) and waits until it
/// accepts connections. The wait is as long as the server needs (it loads the plugins and the project); the caller
/// shows it as a loading when it passes 200 ms
#[cfg(unix)]
pub fn ensure(program: &Path, socket: &Path, project: Option<&Path>, log: &Path) -> Result<Found> {
    ensure_with_env(program, socket, project, log, &[])
}

/// `ensure`, with environment variables for the server it starts (the machine's folders, in tests)
#[cfg(unix)]
pub fn ensure_with_env(
    program: &Path,
    socket: &Path,
    project: Option<&Path>,
    log: &Path,
    env: &[(&str, PathBuf)],
) -> Result<Found> {
    use std::os::unix::process::CommandExt;
    if alive(socket) {
        return Ok(Found::Reused);
    }
    let began = Instant::now();
    let io = |e: std::io::Error| Error::new("app.server.spawn").arg("error", e.to_string());
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let log_file = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(io)?;
    let mut cmd = std::process::Command::new(program);
    cmd.args(["serve", "--daemon", "--socket"]).arg(socket);
    cmd.envs(env.iter().map(|(k, v)| (*k, v)));
    if let Some(p) = project {
        cmd.arg(p);
    }
    // its own process group: a Ctrl-C in the window's terminal, or the window's death, does not reach it
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log_file)
        .process_group(0)
        .spawn()
        .map_err(|e| Error::new("app.server.spawn").arg("error", format!("{}: {e}", program.display())))?;
    let limit = Duration::from_secs(60);
    loop {
        if alive(socket) {
            // A socket that answers is not yet a server that stays: an older `lm-headless` that does not know
            // `--daemon` binds it, finds its standard input closed and ends at once. Wait a moment and look again
            std::thread::sleep(Duration::from_millis(150));
            if let Some(status) = child.try_wait().map_err(io)? {
                return Err(Error::new("app.server.exited")
                    .arg("status", status.to_string())
                    .arg("log", log.display().to_string()));
            }
            return Ok(Found::Started(began.elapsed()));
        }
        if let Some(status) = child.try_wait().map_err(io)? {
            return Err(Error::new("app.server.exited")
                .arg("status", status.to_string())
                .arg("log", log.display().to_string()));
        }
        if began.elapsed() > limit {
            return Err(Error::new("app.server.timeout").arg("log", log.display().to_string()));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(not(unix))]
pub fn ensure(_: &Path, _: &Path, _: Option<&Path>, _: &Path) -> Result<Found> {
    Err(Error::new("app.unix_socket_unavailable"))
}

/// Stops the server on `socket` and waits until it is gone: the first half of replacing a server of another build (the window
/// then `ensure`s the one beside it; see `Starting` in main.rs)
#[cfg(unix)]
pub fn stop(endpoint: &lm_remote::Endpoint, socket: &Path) -> Result<()> {
    // a server too old to know `app.shutdown` answers an error: it is left to the wait below to say it did not stop
    let _ = lm_remote::shutdown_server(endpoint, None);
    let end = Instant::now() + Duration::from_secs(20);
    while alive(socket) {
        if Instant::now() > end {
            return Err(Error::new("app.server.cannot_stop").arg("socket", socket.display().to_string()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// One server the user can choose
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// `host:port` (a tunnel's end) or a socket path
    pub endpoint: String,
    pub token: Option<String>,
}

/// The servers the user keeps, and the last one chosen (`None`: this computer's own)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Servers {
    pub list: Vec<Entry>,
    pub last: Option<String>,
    /// What the window does with the server when it closes, once the user said "remember": `stop` or `leave`
    /// (nothing: ask each time)
    pub on_close: Option<String>,
}

impl Servers {
    pub fn load(file: &Path) -> Servers {
        let Ok(text) = lm_base::bounded::read_text_io(file, lm_base::bounded::cap::TEXT) else { return Servers::default() };
        let Ok(v) = from_json(&text) else { return Servers::default() };
        let list = v
            .get("servers")
            .map(|l| {
                l.items()
                    .filter_map(|e| {
                        Some(Entry {
                            name: e.get("name")?.as_text()?.to_owned(),
                            endpoint: e.get("endpoint")?.as_text()?.to_owned(),
                            token: e.get("token").and_then(Value::as_text).map(str::to_owned),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Servers {
            list,
            last: v.get("last").and_then(Value::as_text).map(str::to_owned),
            on_close: v.get("onClose").and_then(Value::as_text).map(str::to_owned),
        }
    }

    /// Written with the owner alone able to read it (it holds tokens)
    pub fn save(&self, file: &Path) -> Result<()> {
        let io = |e: std::io::Error| Error::new("app.servers.write").arg("error", e.to_string());
        let v = Value::object([
            (
                "servers",
                Value::list(self.list.iter().map(|e| {
                    let o = Value::object([
                        ("name", Value::text(e.name.as_str())),
                        ("endpoint", Value::text(e.endpoint.as_str())),
                    ]);
                    match &e.token {
                        Some(t) => o.with("token", Value::text(t.as_str())),
                        None => o,
                    }
                })),
            ),
            ("last", self.last.as_deref().map_or(Value::NULL, Value::text)),
            ("onClose", self.on_close.as_deref().map_or(Value::NULL, Value::text)),
        ]);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let tmp = file.with_extension("tmp");
        std::fs::write(&tmp, to_json(&v)?).map_err(io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).map_err(io)?;
        }
        std::fs::rename(&tmp, file).map_err(io)
    }

    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.list.iter().find(|e| e.name == name)
    }

    /// Adds a server, or replaces the one of that name
    pub fn add(&mut self, e: Entry) {
        self.list.retain(|x| x.name != e.name);
        self.list.push(e);
    }
}

/// Where the list lives: beside the preferences of this machine
pub fn servers_file() -> PathBuf {
    lm_session::prefs::location().with_file_name("servers.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_list_round_trips_and_is_private() {
        let dir = std::env::temp_dir().join(format!("lm-app-servers-{}", std::process::id()));
        let file = dir.join("servers.json");
        let mut s = Servers::default();
        s.add(Entry { name: "i7".into(), endpoint: "127.0.0.1:7400".into(), token: Some("T".into()) });
        s.add(Entry { name: "i7".into(), endpoint: "127.0.0.1:7401".into(), token: Some("U".into()) });
        s.add(Entry { name: "studio".into(), endpoint: "/run/lm.sock".into(), token: None });
        s.last = Some("i7".into());
        s.on_close = Some("leave".into());
        s.save(&file).unwrap();
        let back = Servers::load(&file);
        assert_eq!(back, s);
        assert_eq!(back.list.len(), 2);
        assert_eq!(back.find("i7").unwrap().endpoint, "127.0.0.1:7401");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(Servers::load(&dir.join("none.json")), Servers::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

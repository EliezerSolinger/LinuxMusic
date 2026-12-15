//! The window's view of the user's servers: the list in `servers.json`, how to reach a server, look at it and stop it.
//! The interface (lm-gui's `servers`) shows and edits it; this is where it lives.

use lm_gui::servers::{OnClose, Probed, ServerBook, ServerEntry, ServerList};

use crate::server::{self, Entry, Servers};
use crate::{Mode, Starting, listed};

pub struct Book;

fn to_list(s: Servers) -> ServerList {
    ServerList {
        entries: s
            .list
            .into_iter()
            .map(|e| ServerEntry { name: e.name, endpoint: e.endpoint, token: e.token })
            .collect(),
        last: s.last,
        on_close: s.on_close.as_deref().map_or(OnClose::Ask, OnClose::from_key),
    }
}

impl ServerBook for Book {
    fn load(&self) -> ServerList {
        to_list(Servers::load(&server::servers_file()))
    }

    fn save(&self, list: &ServerList) -> lm_port::Result<()> {
        let s = Servers {
            list: list
                .entries
                .iter()
                .map(|e| Entry { name: e.name.clone(), endpoint: e.endpoint.clone(), token: e.token.clone() })
                .collect(),
            last: list.last.clone(),
            on_close: (list.on_close != OnClose::Ask).then(|| list.on_close.key().to_owned()),
        };
        s.save(&server::servers_file())
    }

    fn launch(&self, server: Option<&str>) -> Box<dyn lm_gui::launcher::Launch> {
        // (`last` was written by the picker: `None` is this computer's server, which `begin` reads from it)
        Box::new(Starting::begin(Mode::Launch { project: None, server: server.map(str::to_owned) }))
    }

    fn probe(&self, server: Option<&str>) -> Box<dyn FnOnce() -> Probed + Send> {
        let target = match server {
            None => Ok((lm_remote::Endpoint::Unix(lm_session::prefs::server_socket()), None)),
            Some(n) => listed(&Servers::load(&server::servers_file()), n),
        };
        let local = server.is_none();
        Box::new(move || {
            let unreachable = |error: Option<lm_port::Error>| Probed {
                reachable: false,
                latency_ms: 0.0,
                name: String::new(),
                error,
            };
            let (endpoint, token) = match target {
                Ok(t) => t,
                Err(e) => return unreachable(Some(e)),
            };
            // this computer's server may simply not be running: that is not an error, it starts when asked for
            if local && !server::alive(&lm_session::prefs::server_socket()) {
                return unreachable(None);
            }
            match lm_remote::probe_server(&endpoint, token.as_deref()) {
                Ok(p) => Probed {
                    reachable: true,
                    latency_ms: p.round_trip.as_secs_f64() * 1000.0,
                    name: p.server,
                    error: None,
                },
                Err(e) => unreachable(Some(e)),
            }
        })
    }

    fn stop(&self, server: Option<&str>) -> Box<dyn FnOnce() -> lm_port::Result<()> + Send> {
        let local = server.is_none();
        let target = match server {
            None => Ok((lm_remote::Endpoint::Unix(lm_session::prefs::server_socket()), None)),
            Some(n) => listed(&Servers::load(&server::servers_file()), n),
        };
        Box::new(move || {
            let (endpoint, token) = target?;
            lm_remote::shutdown_server(&endpoint, token.as_deref())?;
            // the machine's own server: wait until its socket is gone, so a start right after finds none
            #[cfg(unix)]
            if local {
                server::stop(&endpoint, &lm_session::prefs::server_socket())?;
            }
            Ok(())
        })
    }
}

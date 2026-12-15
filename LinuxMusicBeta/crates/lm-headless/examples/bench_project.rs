//! Makes the project the thin client's measurements run on (docs/cliente-leve.md): N synth tracks, each with a long
//! looping chord, so every meter moves while the transport plays.
//!
//! ```text
//! cargo run --release -p lm-headless --example bench_project -- <new project folder> [tracks (default 16)]
//! ```

#![forbid(unsafe_code)]
#![allow(clippy::print_stderr)]

use std::path::PathBuf;
use std::time::Duration;

use lm_base::Label;
use lm_session::{Session, SessionConfig};
use lm_state::{ROOT, Value};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next().map(PathBuf::from) else {
        eprintln!("usage: bench_project <new project folder> [tracks]");
        std::process::exit(2);
    };
    let tracks: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(16);
    let scratch = std::env::temp_dir().join("linuxmusic-bench-project");
    let config = SessionConfig::headless(scratch).expect("config");
    let mut session = Session::new(config).expect("session");
    session.create(folder).expect("create");
    session
        .document_mut()
        .transact(Label::new("bench.tracks"), |e| {
            for t in 0..tracks {
                let instrument = Value::object([
                    ("plugin", Value::text("tripleoscillator")),
                    ("version", Value::int(2)),
                    ("state", Value::empty_object()),
                ]);
                let track =
                    Value::object([("name", Value::text(format!("Track {}", t + 1))), ("instrument", instrument)]);
                let id = e.insert(ROOT, "tracks", t, track)?;
                // a bar of a chord on a minor third apart per track, repeated for a minute (30 bars at 120 bpm)
                let item = Value::object([
                    ("kind", Value::text("midi")),
                    ("start", Value::int(0)),
                    ("length", Value::int(960 * 60)),
                ]);
                let it = e.insert(id, "items", 0, item)?;
                for bar in 0..30i64 {
                    for (k, off) in [(48 + (t as i64 % 12), 0), (55 + (t as i64 % 12), 480)] {
                        let note = Value::object([
                            ("key", Value::int(k)),
                            ("start", Value::int(bar * 1920 + off)),
                            ("length", Value::int(900)),
                            ("velocity", Value::real(0.8)?),
                        ]);
                        e.add_note(it, note)?;
                    }
                }
            }
            Ok(())
        })
        .expect("tracks");
    session.save().expect("save");
    session.settle(Duration::from_secs(20));
    session.close();
}

//! The flow log (`logs/flow.log` of the data folder): one short line per program event, with a code
//! (`[LM:IMP-010] import start file=x.wav kind=audio`). The areas: IMP import, PRJ project, TRK tracks, UI user
//! actions, SRV server and remote, ERR errors, CFG preferences. The table of codes is docs/codigos-log.md.
//!
//! Written at events only (start, finish, fail), never per frame or per audio block. Nothing is kept in memory: a
//! line goes straight to the file, turned over to `flow.log.1` beyond 1 MiB as `errors.log` is. Without `set_file`
//! (the tests, a tool) a line is dropped.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The log is turned over (`flow.log.1`) beyond this size
const LOG_MAX: u64 = 1 << 20;
/// A line is cut to this many characters
const WIDTH: usize = 160;

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// The file the lines go to (the program and the headless server call it once, at start)
pub fn set_file(file: PathBuf) {
    let _ = FILE.set(file);
}

/// The name of a file without its folder (`-` when it has none): a path never goes into a line whole
pub fn base(path: &Path) -> String {
    path.file_name().map_or_else(|| "-".to_owned(), |n| n.to_string_lossy().into_owned())
}

/// One line: seconds with milliseconds, the code, the text, cut to 160 characters
pub fn line(code: &str, text: &str) {
    let Some(file) = FILE.get() else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let text = text.replace(['\n', '\r'], " ");
    let mut out = format!("{}.{:03} [LM:{code}] {text}", now / 1000, now % 1000);
    if out.chars().count() > WIDTH {
        out = out.chars().take(WIDTH).collect();
    }
    out.push('\n');
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(file).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::rename(file, file.with_extension("log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = f.write_all(out.as_bytes());
    }
}

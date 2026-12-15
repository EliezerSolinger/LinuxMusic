//! The native-crash note of the safe mode (U21): the watchdog catches a callback that stops; this catches one that
//! crashes. While a project is open, the handlers of `lm_sys_linux::crash` are armed with its `backup/suspeito.json`
//! and, after each install, one note per plugin node, formatted in advance (`{"node": .., "reason": "crash"}`, what
//! [`crate::watchdog::read_suspect`] reads). The render threads mark themselves through the session's thread hook,
//! so the handler blames the node of the thread that faulted, and nobody when the main thread does.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use lm_compile::{InstalledTable, NodeKey};
use lm_io::{LeadRealtime, RtReport, SystemRealtime, realtime_hook};
use lm_render::{RenderThreads, ThreadKind, Watch};

/// Whether the render threads ask for real-time priority (H1): the program does, the tests do not (a CI container
/// refuses it and the notice would be noise). Set when a session with real preferences starts
static REAL_TIME: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_realtime(on: bool) {
    REAL_TIME.store(on, Ordering::Release);
}

/// What the render threads got, for the session's one notice (H1): `take_failure` says what to configure
pub(crate) fn rt_report() -> &'static Arc<RtReport> {
    static REPORT: OnceLock<Arc<RtReport>> = OnceLock::new();
    REPORT.get_or_init(|| Arc::new(RtReport::default()))
}

#[cfg(unix)]
const LEAD_BASE: usize = lm_sys_linux::crash::LEAD_THREAD_BASE;
#[cfg(not(unix))]
const LEAD_BASE: usize = 4096;

/// Blocks the real-time hooks are made for: what the join of a thread (a Mac's workgroup) asks for
const PERIOD: Duration = Duration::from_millis(5);

#[cfg(target_os = "linux")]
fn system_realtime() -> SystemRealtime {
    // rtkit when the limits do not allow `SCHED_FIFO` directly; without a system bus, the direct way only
    static BUS: OnceLock<Option<Arc<lm_sys_linux::SystemBus>>> = OnceLock::new();
    SystemRealtime::new(BUS.get_or_init(|| lm_sys_linux::SystemBus::start().ok().map(Arc::new)).clone())
}

#[cfg(not(target_os = "linux"))]
fn system_realtime() -> SystemRealtime {
    SystemRealtime::new()
}

/// The render threads of the session: each one marked with its index in [`Watch`] while it runs, and in the real-time
/// group (`SCHED_FIFO` directly or through rtkit on Linux; the Mac's workgroups come later) when the program runs
pub(crate) fn render_threads() -> RenderThreads {
    threads(realtime_hook(Arc::new(system_realtime()), PERIOD, rt_report().clone()), 0)
}

/// The lead engine's thread (anticipative processing): the same mark, real time below the render threads
/// ([`LeadRealtime`]: two priority steps down on Linux, the QoS `UserInitiated` class on the Mac), never above them
pub(crate) fn lead_threads() -> RenderThreads {
    // The lead engine's workers count from the lead base in the crash note's table
    threads(realtime_hook(Arc::new(LeadRealtime::new(system_realtime(), 2)), PERIOD, rt_report().clone()), LEAD_BASE)
}

fn threads(rt: RenderThreads, base: usize) -> RenderThreads {
    RenderThreads::new(Arc::new(move |kind: ThreadKind, body: &mut dyn FnMut()| {
        #[cfg(unix)]
        let _mark = lm_sys_linux::crash::RenderThreadMark::enter(match kind {
            ThreadKind::Audio => base,
            ThreadKind::Worker(i) => base + i + 1,
            // The lead engine's own table, read by the crash note after the live one's
            ThreadKind::Lead => LEAD_BASE,
        });
        if REAL_TIME.load(Ordering::Acquire) {
            rt.run(kind, body);
        } else {
            body();
        }
    }))
}

/// The armed note of the open project (nothing on platforms without the handlers)
#[derive(Debug, Default)]
pub(crate) struct CrashNote {
    folder: Option<PathBuf>,
    #[cfg(unix)]
    file: Option<lm_sys_linux::crash::CrashFile>,
}

impl CrashNote {
    /// Arms the note for the project in `folder`; `true` when it was armed just now (the notes are to be set), `false`
    /// when it already was, or could not be
    pub(crate) fn arm(&mut self, folder: &Path) -> bool {
        if self.folder.as_deref() == Some(folder) {
            return false;
        }
        self.disarm();
        self.folder = Some(folder.to_path_buf());
        #[cfg(unix)]
        {
            let backup = folder.join(crate::folder::BACKUP_DIR);
            if std::fs::create_dir_all(&backup).is_err() {
                return false;
            }
            self.file = lm_sys_linux::crash::arm(&backup, crate::watchdog::SUSPECT_FILE).ok();
            self.file.is_some()
        }
        #[cfg(not(unix))]
        true
    }

    pub(crate) fn disarm(&mut self) {
        self.folder = None;
        #[cfg(unix)]
        {
            self.file = None;
        }
    }

    /// The notes of a new program: one per plugin node, chosen by what each render thread is processing
    pub(crate) fn update(&self, table: &InstalledTable, engines: &crate::anticipation::Engines) {
        let watch = engines.watch();
        let lead = engines.lead_watch();
        #[cfg(unix)]
        if let Some(file) = &self.file {
            let notes = table
                .nodes
                .iter()
                .filter_map(|(k, i)| match k {
                    NodeKey::Instrument(id) | NodeKey::Insert(id) | NodeKey::NoteEffect(id) => {
                        let v = lm_state::Value::object([
                            ("node", lm_state::Value::text(id.to_string())),
                            ("reason", lm_state::Value::text("crash")),
                        ]);
                        lm_state::to_json(&v).ok().map(|text| (i.index, text.into_bytes()))
                    }
                    _ => None,
                })
                .collect();
            // The handler reads the table's atomics directly
            let mut crash_notes = lm_sys_linux::crash::CrashNotes::new(watch.table(), notes);
            if let Some(lead) = lead {
                crash_notes = crash_notes.with_lead(lead.table());
            }
            file.set_notes(crash_notes);
        }
        #[cfg(not(unix))]
        let _ = (table, watch, lead);
    }
}

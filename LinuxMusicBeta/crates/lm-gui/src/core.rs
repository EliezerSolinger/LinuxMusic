//! The core as a GPUI entity: it owns the port (I-15) — the LocalPort of the session, or the RemotePort of a client,
//! or, in the tests, the fake — and nothing else reaches it. Every view holds an `Entity<Core>`, reads through
//! `core.read(cx).port()` in `render` and changes through `core.update(cx, |core, _| core.port_mut()...)` in its
//! handlers. Views keep no references into the core: only ids, feeds, gesture ids, operation ids and pendings.
//!
//! The pump: a task on GPUI's foreground executor, on a 10 ms timer of GPUI's clock that does not depend on frames
//! (H2). It notifies the entity only when something shown changed; the workspace observes the entity and redraws.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{Context, Task};
use lm_gui_plugins::{Gesture, Gestures, Outcome, PortHost};
use lm_port::{CorePort, EditOp, Error, Label, NodeId, Pending, RequestId};

use crate::bench::Bench;
use crate::view;

/// How many errors wait for the workspace at once (a failing loop does not pile them up)
const ERRORS_MAX: usize = 16;

pub struct Core {
    port: Box<dyn CorePort>,
    pub bench: Bench,
    /// The meters as drawn: the latest telemetry with the fall smoothed per frame (H16), by node
    pub shown: HashMap<NodeId, f32>,
    /// The meters' mean squares smoothed three ways (`view::RMS_TAUS`), per side, by node
    integrated: HashMap<NodeId, [[f32; 2]; 3]>,
    /// How many times the pump ran (the tests check H2 with it)
    pub pumps: u64,
    /// The interface's actions mapped MIDI controls reached (I-21.2), for the workspace to run
    pub midi_ui: Vec<lm_port::MidiUiAction>,
    /// The MIDI activity's counter and the learn, last seen: a change redraws
    midi_seen: (u64, Option<lm_port::LearnId>),
    /// The gestures open in the core: every drag opens its own here, and none stays open after a release (see
    /// `lm_gui_plugins::host`)
    gestures: Gestures,
    /// The requests somebody waits for, with the pump they were made at: an answer is kept only for these, and each
    /// leaves when its answer is taken (or when it is forgotten, or after `REQUEST_LIFE`)
    waiting: HashMap<RequestId, u64>,
    /// The answers of imports that waited (the RemotePort's), until a plugin panel takes them by request
    imported: HashMap<RequestId, lm_port::Result<lm_port::Resource>>,
    /// The answers of edits that waited (the RemotePort's), for the callers that need the ids the edit created
    applied: HashMap<RequestId, lm_port::Result<lm_port::Applied>>,
    /// Loading tracks whose insert a remote core has not answered yet, and the index the next one takes: the local
    /// project does not show them yet, so the count of its tracks is stale while they are in flight
    tracks_in_flight: usize,
    next_track: usize,
    /// The answers of the browser's listings, searches and previews that waited, until the browser takes them
    entries: HashMap<RequestId, lm_port::Result<Vec<lm_port::BrowseEntry>>>,
    devices: HashMap<RequestId, lm_port::Result<Vec<lm_port::DeviceInfo>>>,
    previews: HashMap<RequestId, lm_port::Result<lm_port::Preview>>,
    /// The errors of the calls to the port, for the workspace to show as notices (`take_errors`)
    errors: Vec<Error>,
    /// An action that loses the project's changes, waiting for the user's answer (the workspace asks)
    pub ask_first: Option<(String, lm_port::Value)>,
    /// The peaks that were asked and have arrived (the tiles ask again), or failed
    peaks_arrived: Vec<RequestId>,
    peaks_failed: Vec<(RequestId, Error)>,
    last_meters: Instant,
    /// When the interface was last told to redraw for telemetry (the pace's period is the least between two)
    last_notified: Option<Instant>,
    /// The project, the preferences, the status and the interface's state as they were when the interface was last
    /// told: a pump that finds them as they were has only the telemetry's news, which waits for the pace's beat
    seen: [lm_port::Value; 4],
    /// The gesture of `LM_BENCH=drag`
    bench_gesture: Option<lm_port::GestureId>,
    /// A redraw for telemetry waits for the pace's beat
    notify_waits: bool,
    /// How many times the pump told the interface to redraw, and how many of those waited for the pace's beat
    pub notified: u64,
    pub coalesced: u64,
    /// Of `notified`: told at once for what the user waits for (errors, MIDI, peaks), and for a changed state
    pub told_urgent: u64,
    pub told_state: u64,
    /// Which of the four (project, preferences, status, UI state) was another node, how many times
    pub state_hits: [u64; 4],
    _pump: Task<()>,
    /// `LM_BENCH_DRAG`: the knob the bench drag moves (read once)
    bench_drag_key: String,
}

impl Core {
    pub fn new(port: Box<dyn CorePort>, cx: &mut Context<Self>) -> Core {
        let bench = Bench::from_env("lm-gui");
        let pump = cx.spawn(async move |this, cx| {
            let period = Duration::from_millis(10);
            // GPUI's clock, not Instant: the same code runs under the test scheduler's fake clock
            let clock = cx.background_executor().clone();
            let mut next = clock.now() + period;
            loop {
                let wait = next.saturating_duration_since(clock.now());
                clock.timer(wait).await;
                next += period;
                if next < clock.now() {
                    next = clock.now() + period;
                }
                if this.update(cx, |core, cx| core.on_pump(cx)).is_err() {
                    break;
                }
            }
        });
        let mut core = Core {
            port,
            bench,
            shown: HashMap::new(),
            integrated: HashMap::new(),
            pumps: 0,
            midi_ui: Vec::new(),
            midi_seen: (0, None),
            gestures: Gestures::default(),
            waiting: HashMap::new(),
            imported: HashMap::new(),
            applied: HashMap::new(),
            tracks_in_flight: 0,
            next_track: 0,
            entries: HashMap::new(),
            devices: HashMap::new(),
            previews: HashMap::new(),
            errors: Vec::new(),
            ask_first: None,
            peaks_arrived: Vec::new(),
            peaks_failed: Vec::new(),
            last_meters: Instant::now(),
            last_notified: None,
            seen: Default::default(),
            bench_gesture: None,
            notify_waits: false,
            notified: 0,
            coalesced: 0,
            told_urgent: 0,
            told_state: 0,
            state_hits: [0; 4],
            _pump: pump,
            // G2: read once here, not on every pump (the bench drag is the only user; `bench_drag` returns before it otherwise)
            bench_drag_key: std::env::var("LM_BENCH_DRAG").unwrap_or_else(|_| "threshold".into()),
        };
        if core.bench.wants_play() {
            core.report(|port| port.run_action("transport.play".into(), lm_port::Value::NULL));
        }
        core
    }

    /// Tests: drops the session (or the connection) now, leaving an empty demo project in its place (see
    /// `tests_app::close_with_the_test`)
    #[cfg(test)]
    pub(crate) fn close_port(&mut self) {
        if let Ok(empty) = lm_port_fake::FakePort::new(lm_port_fake::Config { tracks: 0, slow_delay: None, slow_track: usize::MAX }) {
            drop(std::mem::replace(&mut self.port, Box::new(empty)));
        }
    }

    /// The core as the interface may use it: data in, data out, no closures (I-15)
    pub fn port(&self) -> &dyn CorePort {
        &*self.port
    }

    pub fn port_mut(&mut self) -> &mut dyn CorePort {
        &mut *self.port
    }

    fn on_pump(&mut self, cx: &mut Context<Self>) {
        self.pumps += 1;
        let changed = self.port.pump();
        if self.bench.tick() {
            cx.quit();
            return;
        }
        self.bench_drag();
        self.port.drain_midi_ui(&mut self.midi_ui);
        let mut redraw = false;
        for (id, answer) in self.port.finished() {
            let wanted = self.waiting.contains_key(&id);
            match answer {
                lm_port::Finished::Imported(r) if wanted => {
                    self.imported.insert(id, r);
                    // whoever waits for it looks at it in its next frame
                    redraw = true;
                }
                lm_port::Finished::Applied(r) if wanted => {
                    self.applied.insert(id, r);
                    redraw = true;
                }
                lm_port::Finished::Entries(r) if wanted => {
                    self.entries.insert(id, r);
                    // whoever waits for it looks at it in its next frame
                    redraw = true;
                }
                lm_port::Finished::Devices(r) if wanted => {
                    self.devices.insert(id, r);
                    redraw = true;
                }
                lm_port::Finished::Preview(r) if wanted => {
                    self.previews.insert(id, r);
                    // whoever waits for it looks at it in its next frame
                    redraw = true;
                }
                // nobody waits for it any more (its screen closed): an error is still the user's to know
                lm_port::Finished::Imported(Err(e)) => self.fail(e),
                lm_port::Finished::Imported(Ok(_)) | lm_port::Finished::Entries(_) | lm_port::Finished::Preview(_) => {}
                lm_port::Finished::Applied(Err(e))
                | lm_port::Finished::Done(Err(e))
                | lm_port::Finished::Learned(Err(e))
                | lm_port::Finished::Devices(Err(e)) => self.fail(e),
                lm_port::Finished::Applied(Ok(_))
                | lm_port::Finished::Done(Ok(()))
                | lm_port::Finished::Learned(Ok(_))
                | lm_port::Finished::Devices(Ok(_)) => {}
                // a block of peaks arrived: the tiles that asked for it ask again (the port keeps it now)
                lm_port::Finished::Peaks(Ok(_)) => {
                    self.peaks_arrived.push(id);
                    redraw = true;
                }
                lm_port::Finished::Peaks(Err(e)) => {
                    self.peaks_failed.push((id, e));
                    redraw = true;
                }
            }
        }
        self.expire();
        let midi = (self.port.midi_activity(u64::MAX).0, self.port.learning());
        let midi_changed = midi != self.midi_seen || !self.midi_ui.is_empty();
        self.midi_seen = midi;
        // an error of a call made since the last pump: the workspace redraws to show it as a notice
        if redraw || midi_changed || !self.errors.is_empty() {
            // what the user is waiting for: at once
            self.told_urgent += 1;
            self.tell(cx);
        } else if changed && self.state_changed() {
            // the document, the preferences or the status changed, which the user waits for (no beat to wait for)
            self.told_state += 1;
            self.tell(cx);
        } else if changed || std::mem::take(&mut self.notify_waits) || self.shown.values().any(|m| *m > 0.0) {
            // the port's changes (the telemetry's 30 Hz above all) and the meters' fall: on the pace's beat, however
            // often the port has something (the pump runs every 10 ms; a frame is drawn at most once per period, and
            // each one reads the latest of everything)
            let clock = cx.background_executor().now();
            let due = self
                .last_notified
                .is_none_or(|t| clock.saturating_duration_since(t) >= lm_gui_plugins::pace::period(cx));
            if due {
                self.tell(cx);
            } else {
                self.notify_waits = true;
                self.coalesced += 1;
            }
        }
    }

    /// `LM_BENCH=drag`: one mouse move of a knob drag per pump, as the panels do it (`param_write` and a gesture's
    /// edit); the knob of the master's first effect named by `LM_BENCH_DRAG`
    fn bench_drag(&mut self) {
        if self.bench.mode != crate::bench::Mode::Drag {
            return;
        }
        let key = self.bench_drag_key.clone();
        let Some(node) = self
            .port
            .find(NodeId { kind: b'm', number: 0 })
            .and_then(|m| m.get("inserts").and_then(|l| l.items().next().cloned()))
            .and_then(|i| crate::model::id_of(&i))
        else {
            return;
        };
        let gesture = match self.bench_gesture.take() {
            Some(g) => g,
            None => self.port.begin_gesture(Label::new("bench drag")),
        };
        // a triangle wave over the knob's range, every 2 s
        let t = (self.pumps % 200) as f32 / 200.0;
        let v = 1.0 - (2.0 * t - 1.0).abs();
        let range = self.port.param_range(node, &key);
        let value = range.map_or(v, |r| r.min + v * (r.max - r.min));
        self.port.param_write(node, &key, value);
        if let Ok(real) = lm_port::Value::real(value as f64) {
            let op = EditOp::Set {
                id: lm_port::Ref::Id(node),
                path: vec![
                    lm_port::PathStep::key("state"),
                    lm_port::PathStep::key("params"),
                    lm_port::PathStep::key(&key),
                ],
                value: real,
            };
            self.port.gesture_apply(&gesture, vec![op]);
        }
        self.bench_gesture = Some(gesture);
    }

    /// Whether the project, the preferences, the status or the interface's own state is another one than when the
    /// interface was last told (an identity check, then equality for the small trees a port rebuilds)
    fn state_changed(&mut self) -> bool {
        let now = [self.port.root(), self.port.preferences(), self.port.status(), self.port.ui()];
        let mut any = false;
        for (i, (a, b)) in now.iter().zip(&self.seen).enumerate() {
            // (identity first: an edit makes a new node; the session also rebuilds its status tree every pump, equal)
            if !a.same_node(b) && **a != *b {
                self.state_hits[i] += 1;
                any = true;
            }
        }
        any
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        self.seen = [
            self.port.root().clone(),
            self.port.preferences().clone(),
            self.port.status().clone(),
            self.port.ui().clone(),
        ];
        self.last_notified = Some(cx.background_executor().now());
        self.notify_waits = false;
        self.notified += 1;
        cx.notify();
    }

    /// The requests nobody takes the answer of stop being kept after this many pumps (10 ms each: two minutes)
    const REQUEST_LIFE: u64 = 12_000;

    fn expire(&mut self) {
        if self.pumps % 100 != 0 {
            return;
        }
        let now = self.pumps;
        self.waiting.retain(|_, at| now.saturating_sub(*at) < Self::REQUEST_LIFE);
        let waiting = &self.waiting;
        self.imported.retain(|id, _| waiting.contains_key(id));
        self.applied.retain(|id, _| waiting.contains_key(id));
        self.entries.retain(|id, _| waiting.contains_key(id));
        self.devices.retain(|id, _| waiting.contains_key(id));
        self.previews.retain(|id, _| waiting.contains_key(id));
    }

    /// How many requests are waited for (the tests check that none stays)
    #[cfg(test)]
    pub fn waiting_requests(&self) -> usize {
        self.waiting.len() + self.imported.len() + self.entries.len() + self.previews.len() + self.devices.len()
    }

    /// Somebody waits for the answer of this request (`Finished`): it is kept until taken or forgotten
    pub fn expect(&mut self, id: RequestId) {
        self.waiting.insert(id, self.pumps);
    }

    /// The call as asked of the port, its `Waiting` request kept for its answer: for the calls whose answer a screen
    /// takes (`take_entries`, `take_preview`, `take_imported`)
    fn expecting<T>(&mut self, pending: Pending<T>) -> Pending<T> {
        if let Pending::Waiting(id) = &pending {
            self.expect(*id);
        }
        self.settle(pending)
    }

    /// An edit through the port whose created ids the caller needs: a `Waiting` answer (a remote core) is kept for
    /// `take_applied`, and an error is shown when it is taken
    pub fn apply_kept(&mut self, label: Label, ops: Vec<EditOp>) -> Pending<lm_port::Applied> {
        let p = self.port.apply(label, ops);
        self.expecting(p)
    }

    /// The index of the next track an import adds at the end: the tracks the project shows, or one past the last still
    /// in flight (a batch to a remote core keeps its order)
    pub fn end_track_index(&mut self, shown: usize) -> usize {
        let index = if self.tracks_in_flight > 0 { shown.max(self.next_track) } else { shown };
        self.next_track = index + 1;
        index
    }

    /// The insert of the track just given an index will be answered later
    pub fn track_in_flight(&mut self) {
        self.tracks_in_flight += 1;
    }

    /// A loading track's insert was answered (made or refused)
    pub fn track_settled(&mut self, made: bool) {
        self.tracks_in_flight = self.tracks_in_flight.saturating_sub(1);
        if !made {
            self.next_track = self.next_track.saturating_sub(1);
        }
    }

    /// The answer of an `apply_kept` that waited (once)
    pub fn take_applied(&mut self, id: RequestId) -> Option<lm_port::Result<lm_port::Applied>> {
        let a = self.applied.remove(&id)?;
        self.waiting.remove(&id);
        if let Err(e) = &a {
            self.fail(e.clone());
        }
        Some(a)
    }

    /// An import through the port; its `Waiting` answer is kept for `take_imported`
    pub fn import(&mut self, path: std::path::PathBuf) -> Pending<lm_port::Resource> {
        PortHost::import(self, path)
    }

    /// An import of a file the core already has (a Biblioteca entry's path); the answer is kept like `import`'s
    pub fn import_server(&mut self, path: std::path::PathBuf) -> Pending<lm_port::Resource> {
        let p = self.port.import_server(path);
        self.expecting(p)
    }

    pub fn browse(
        &mut self,
        page: lm_port::BrowsePage,
        parent: Option<lm_port::EntryId>,
        hidden: bool,
    ) -> Pending<Vec<lm_port::BrowseEntry>> {
        let p = self.port.browse(page, parent, hidden);
        self.expecting(p)
    }

    /// The audio devices; a `Waiting` answer is kept for `take_devices`
    pub fn devices(&mut self) -> Pending<Vec<lm_port::DeviceInfo>> {
        let p = self.port.devices();
        self.expecting(p)
    }

    /// The answer of the devices list that waited (once)
    pub fn take_devices(&mut self, id: RequestId) -> Option<lm_port::Result<Vec<lm_port::DeviceInfo>>> {
        let a = self.devices.remove(&id);
        if a.is_some() {
            self.waiting.remove(&id);
        }
        a
    }

    pub fn search(&mut self, query: &str) -> Pending<Vec<lm_port::BrowseEntry>> {
        let p = self.port.search(query);
        self.expecting(p)
    }

    pub fn prepare_preview(&mut self, entry: lm_port::EntryId) -> Pending<lm_port::Preview> {
        let p = self.port.prepare_preview(entry);
        self.expecting(p)
    }

    /// The answer of a browser listing or search that waited (once)
    pub fn take_entries(&mut self, id: RequestId) -> Option<lm_port::Result<Vec<lm_port::BrowseEntry>>> {
        let a = self.entries.remove(&id);
        if a.is_some() {
            self.waiting.remove(&id);
        }
        a
    }

    /// The answer of a preview that waited (once)
    pub fn take_preview(&mut self, id: RequestId) -> Option<lm_port::Result<lm_port::Preview>> {
        let a = self.previews.remove(&id);
        if a.is_some() {
            self.waiting.remove(&id);
        }
        a
    }

    /// Nobody waits for the request any more (the screen closed, or asked something else): its answer is dropped
    pub fn forget_request(&mut self, id: RequestId) {
        self.waiting.remove(&id);
        self.imported.remove(&id);
        self.applied.remove(&id);
        self.entries.remove(&id);
        self.devices.remove(&id);
        self.previews.remove(&id);
    }

    /// The peaks that arrived since the last call, and the ones that failed
    pub fn take_peak_answers(&mut self) -> (Vec<RequestId>, Vec<(RequestId, Error)>) {
        (std::mem::take(&mut self.peaks_arrived), std::mem::take(&mut self.peaks_failed))
    }

    // --- the one place the results of the calls to the port come to

    /// An error to show the user (a cancelled operation is not one)
    pub fn fail(&mut self, e: Error) {
        if !e.is_cancelled() {
            lm_base::trace::line("ERR-001", &format!("error key={}", e.key()));
        }
        if !e.is_cancelled() && self.errors.len() < ERRORS_MAX {
            self.errors.push(e);
        }
    }

    /// The errors since the last call, for the workspace's notices
    pub fn take_errors(&mut self) -> Vec<Error> {
        std::mem::take(&mut self.errors)
    }

    /// A call to the port, its result settled here: an error is shown, a request that waits is followed (its error
    /// is shown when it comes). Gives the value when the answer was ready and good
    pub fn report<T>(&mut self, call: impl FnOnce(&mut dyn CorePort) -> Pending<T>) -> Option<T> {
        PortHost::report(self, call)
    }

    /// An action that replaces the project (open, new): runs at once when nothing would be lost, else the workspace
    /// asks first (Save, Don't save, Cancel) and runs it after the answer
    pub fn run_guarded(&mut self, id: &str, params: lm_port::Value) {
        let ask = self.port.preferences().get("askBeforeClosing").and_then(lm_port::Value::as_bool).unwrap_or(true);
        if ask && self.port.modified() {
            lm_base::trace::line("UI-020", &format!("action held for ask id={id}"));
            self.ask_first = Some((id.to_owned(), params));
        } else {
            self.report(|pt| pt.run_action(id.into(), params));
        }
    }

    /// The result of a call already made, settled here (see `report`), and given back for the caller to read
    pub fn settle<T>(&mut self, pending: Pending<T>) -> Pending<T> {
        PortHost::settle(self, Outcome::of(&pending));
        pending
    }

    // --- gestures

    pub fn begin_gesture(&mut self, label: Label) -> Gesture {
        lm_base::trace::line("TRK-010", &format!("gesture begin label={}", label.key));
        PortHost::gesture_begin(self, label)
    }

    /// `false`: the gesture was closed (the drag's release was lost): the caller drops its drag
    pub fn gesture_apply(&mut self, g: Gesture, ops: Vec<EditOp>) -> bool {
        PortHost::gesture_apply(self, g, ops)
    }

    pub fn gesture_commit(&mut self, g: Gesture) -> bool {
        lm_base::trace::line("TRK-011", "gesture commit");
        PortHost::gesture_commit(self, g)
    }

    pub fn gesture_cancel(&mut self, g: Gesture) -> bool {
        lm_base::trace::line("TRK-012", "gesture cancel");
        PortHost::gesture_cancel(self, g)
    }

    /// Once per frame, from the workspace's render
    pub fn advance_meters(&mut self, now: Instant) {
        let dt = now.duration_since(self.last_meters).as_secs_f32().min(0.1);
        self.last_meters = now;
        let t = self.port.telemetry();
        let mut next = HashMap::with_capacity(t.meters.len());
        for id in t.meters.keys().chain(self.shown.keys()) {
            let target = view::meter_fill(t.peak(*id));
            let was = self.shown.get(id).copied().unwrap_or(0.0);
            let v = view::meter_ballistics(was, target, dt);
            if v > 0.0 {
                next.insert(*id, v);
            }
        }
        self.shown = next;
        let mut squares = HashMap::with_capacity(t.meters.len());
        for (id, m) in &t.meters {
            let last = (m.channels as usize).max(1) - 1;
            let mut state = self.integrated.get(id).copied().unwrap_or_default();
            for (w, tau) in view::RMS_TAUS.iter().enumerate() {
                let keep = (-dt / tau).exp();
                for (side, s) in state[w].iter_mut().enumerate() {
                    let ms = m.rms[side.min(last)].powi(2);
                    *s = ms + (*s - ms) * keep;
                }
            }
            squares.insert(*id, state);
        }
        self.integrated = squares;
    }

    /// A node's RMS (linear) per side, smoothed as `window` says (`MeterMode::window`)
    pub fn rms_sides(&self, id: NodeId, window: usize) -> [f32; 2] {
        self.integrated.get(&id).map_or([0.0; 2], |s| [s[window.min(2)][0].sqrt(), s[window.min(2)][1].sqrt()])
    }

    /// A node's meter as drawn (0..1 of the bar)
    pub fn meter(&self, id: NodeId) -> f32 {
        self.shown.get(&id).copied().unwrap_or(0.0)
    }
}

/// The plugin panels (lm-gui-plugins, I-22) work on the core through this entity: the port, and the imports' answers
impl PortHost for Core {
    fn port(&self) -> &dyn CorePort {
        &*self.port
    }

    fn port_mut(&mut self) -> &mut dyn CorePort {
        &mut *self.port
    }

    fn gestures_and_port(&mut self) -> (&mut dyn CorePort, &mut Gestures) {
        (&mut *self.port, &mut self.gestures)
    }

    fn settle(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Fine => {}
            Outcome::Failed(e) => self.fail(e),
            // the answer's error is shown when it arrives (`on_pump`)
            Outcome::Waiting(_) => {}
        }
    }

    fn import(&mut self, path: std::path::PathBuf) -> Pending<lm_port::Resource> {
        let p = self.port.import(path);
        self.expecting(p)
    }

    fn import_server(&mut self, path: std::path::PathBuf) -> Pending<lm_port::Resource> {
        Core::import_server(self, path)
    }

    fn take_imported(&mut self, id: RequestId) -> Option<lm_port::Result<lm_port::Resource>> {
        let a = self.imported.remove(&id);
        if a.is_some() {
            self.waiting.remove(&id);
        }
        a
    }

    fn forget_request(&mut self, id: RequestId) {
        Core::forget_request(self, id);
    }
}

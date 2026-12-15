//! Frame pacing for the thin client (docs/cliente-leve.md): nothing animates faster than the pace, and nothing
//! animates unless something changes.
//!
//! GPUI draws a frame per display refresh for as long as a view asks for the next one
//! (`Window::request_animation_frame`): 60 frames a second on a 60 Hz panel, whatever the data changes at. The meters,
//! the cursor and the plugin faces' live displays change at the telemetry's rate (30 Hz), so on a 2012 laptop the
//! other half of the frames is cost with nothing new to show. [`again`] is the one way a view asks for its next
//! animation frame: it comes no sooner than the pace's period after the previous one (a timer on GPUI's clock
//! wakes the view), so a frame is the same single-view redraw as before, only on the pace's beat.
//!
//! The pace is the program's, in a global: *normal* (30 frames a second) or *light mode* (15: the E1-class
//! machine's), chosen by the preference `display.light` (`"auto"`, `"on"`, `"off"`) or `LM_LIGHT`. `auto` turns it
//! on where the machine says it is small: two cores or fewer, a software renderer, or the OpenGL path of a Linux
//! driver; and where the frames measure slow (the cost of a frame, [`note_frame`]).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, EntityId, Global, Window};

/// Animation frames a second in normal mode
pub const NORMAL_HZ: f64 = 30.0;
/// ... and in light mode
pub const LIGHT_HZ: f64 = 15.0;
/// The cost of a drawn frame (its median, over `MEASURED_FRAMES`) above which `auto` asks for light mode
pub const SLOW_FRAME: Duration = Duration::from_millis(10);
const MEASURED_FRAMES: usize = 90;

/// What the preference says
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Setting {
    #[default]
    Auto,
    On,
    Off,
}

impl Setting {
    /// The preference's text (`display.light`); anything unknown is `auto`
    pub fn parse(text: Option<&str>) -> Setting {
        match text.map(str::trim) {
            Some("on" | "1" | "true") => Setting::On,
            Some("off" | "0" | "false") => Setting::Off,
            _ => Setting::Auto,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Setting::Auto => "auto",
            Setting::On => "on",
            Setting::Off => "off",
        }
    }
}

/// What the machine says about itself, for `auto`
#[derive(Clone, Debug, Default)]
pub struct Machine {
    pub cores: usize,
    /// The renderer is the CPU (`llvmpipe`...)
    pub software: bool,
    /// A Linux driver on the OpenGL path (a GPU without Vulkan: the old ones)
    pub gl: bool,
}

impl Machine {
    /// The machine this process runs on; the renderer part is filled by [`Machine::with_gpu`]
    pub fn here() -> Machine {
        Machine { cores: std::thread::available_parallelism().map_or(1, |n| n.get()), ..Machine::default() }
    }

    /// With what the window's renderer says (`Window::gpu_specs`). Vulkan drivers always name themselves; the OpenGL
    /// adapters of Mesa leave the driver's name empty, which is how the GL path is told here
    pub fn with_gpu(mut self, specs: Option<&gpui::GpuSpecs>) -> Machine {
        if let Some(s) = specs {
            self.software = s.is_software_emulated || s.device_name.to_ascii_lowercase().contains("llvmpipe");
            self.gl = cfg!(target_os = "linux") && s.driver_name.is_empty() && !self.software;
        }
        self
    }

    /// Whether `auto` should be light on this machine
    pub fn small(&self) -> bool {
        self.cores <= 2 || self.software || self.gl
    }
}

/// Light mode as drawing code without an `App` at hand reads it (the buttons' gradients are flat in light mode)
static LIGHT_NOW: AtomicBool = AtomicBool::new(false);

/// Whether light mode is on, for the code that draws without a context (`is_light` is the one to use otherwise)
pub fn light_now() -> bool {
    LIGHT_NOW.load(Ordering::Relaxed)
}

#[derive(Debug)]
struct State {
    setting: Cell<Setting>,
    machine: Cell<Option<(usize, bool, bool)>>,
    measured_slow: Cell<bool>,
    light: Cell<bool>,
    /// When the last animation frame was due
    last: Cell<Option<Instant>>,
    /// A timer waits to wake the view
    armed: Cell<bool>,
    costs: std::cell::RefCell<Vec<Duration>>,
    /// Frames asked through `again`, and the ones that waited for the timer (the tests read them)
    asked: Cell<u64>,
    waited: Cell<u64>,
}

/// The program's pace, a global
#[derive(Clone, Debug)]
pub struct Pace(Rc<State>);

impl Global for Pace {}

impl Pace {
    fn recompute(&self) {
        let s = &self.0;
        let light = match s.setting.get() {
            Setting::On => true,
            Setting::Off => false,
            Setting::Auto => s.measured_slow.get() || s.machine.get().is_some_and(|(c, sw, gl)| c <= 2 || sw || gl),
        };
        s.light.set(light);
        LIGHT_NOW.store(light, Ordering::Relaxed);
    }
}

/// Installs the pace: the preference's setting (`LM_LIGHT=on|off|auto` overrides it), and the machine's description
pub fn install(cx: &mut App, preference: Option<&str>, machine: Option<&Machine>) {
    let env = std::env::var("LM_LIGHT").ok();
    let setting = Setting::parse(env.as_deref().or(preference));
    let state = State {
        setting: Cell::new(setting),
        machine: Cell::new(machine.map(|m| (m.cores, m.software, m.gl))),
        measured_slow: Cell::new(false),
        light: Cell::new(false),
        last: Cell::new(None),
        armed: Cell::new(false),
        costs: std::cell::RefCell::new(Vec::with_capacity(MEASURED_FRAMES)),
        asked: Cell::new(0),
        waited: Cell::new(0),
    };
    let pace = Pace(Rc::new(state));
    pace.recompute();
    cx.set_global(pace);
}

fn get(cx: &App) -> Option<Pace> {
    cx.try_global::<Pace>().cloned()
}

/// The setting changed (the Settings screen, a menu)
pub fn set_setting(cx: &mut App, setting: Setting) {
    if let Some(p) = get(cx) {
        p.0.setting.set(setting);
        p.recompute();
    }
}

pub fn setting(cx: &App) -> Setting {
    get(cx).map_or(Setting::Auto, |p| p.0.setting.get())
}

/// The renderer is known once a window exists: `auto` looks at it then
pub fn set_machine(cx: &mut App, machine: &Machine) {
    if let Some(p) = get(cx) {
        p.0.machine.set(Some((machine.cores, machine.software, machine.gl)));
        p.recompute();
    }
}

/// Whether the program is in light mode now (no pace installed: not)
pub fn is_light(cx: &App) -> bool {
    get(cx).is_some_and(|p| p.0.light.get())
}

/// The animation's frame rate now
pub fn hz(cx: &App) -> f64 {
    if is_light(cx) { LIGHT_HZ } else { NORMAL_HZ }
}

/// The time between two animation frames now
pub fn period(cx: &App) -> Duration {
    Duration::from_secs_f64(1.0 / hz(cx))
}

/// The rate the telemetry should be asked at (it has no use for more than the frames it feeds)
pub fn telemetry_hz(light: bool) -> f64 {
    if light { LIGHT_HZ } else { NORMAL_HZ }
}

/// What a frame cost (the time the workspace took to build and lay out the frame, on the CPU). When the median of the
/// last frames is above `SLOW_FRAME`, `auto` goes light: the machine cannot keep the pace it has anyway
pub fn note_frame(cx: &App, cost: Duration) {
    let Some(p) = get(cx) else { return };
    let s = &p.0;
    if s.measured_slow.get() || s.setting.get() != Setting::Auto {
        return;
    }
    let mut costs = s.costs.borrow_mut();
    costs.push(cost);
    if costs.len() >= MEASURED_FRAMES {
        costs.sort();
        let median = costs[costs.len() / 2];
        costs.clear();
        if median > SLOW_FRAME {
            drop(costs);
            s.measured_slow.set(true);
            p.recompute();
        }
    }
}

/// The next animation frame of the view being drawn, no sooner than the pace says: what `request_animation_frame` was,
/// on a beat. Called from `render` while something is moving; a view that has nothing moving does not call it, and
/// then no frame comes
pub fn again(window: &mut Window, cx: &mut App) {
    let Some(pace) = get(cx) else { return window.request_animation_frame() };
    let s = &pace.0;
    s.asked.set(s.asked.get() + 1);
    if s.armed.get() {
        return;
    }
    let clock = cx.background_executor().clone();
    let now = clock.now();
    let period = period(cx);
    let due = s.last.get().map_or(now, |l| l + period);
    if due <= now {
        // nothing animated for a period: the frame comes at once (the display's next refresh)
        s.last.set(Some(now));
        return window.request_animation_frame();
    }
    s.waited.set(s.waited.get() + 1);
    s.armed.set(true);
    let entity: EntityId = window.current_view();
    let state = Rc::clone(&pace.0);
    window
        .spawn(cx, async move |cx| {
            clock.timer(due.saturating_duration_since(clock.now())).await;
            // the beat does not drift: the next frame is due a period after this one was due (unless it is late)
            let now = clock.now();
            state.last.set(Some(if now > due + period { now } else { due }));
            state.armed.set(false);
            let _ = cx.update(|_, cx| cx.notify(entity));
        })
        .detach();
}

/// (frames asked through `again`, frames that waited on the timer): what the tests read
pub fn counts(cx: &App) -> (u64, u64) {
    get(cx).map_or((0, 0), |p| (p.0.asked.get(), p.0.waited.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_reads_the_preference() {
        assert_eq!(Setting::parse(None), Setting::Auto);
        assert_eq!(Setting::parse(Some("on")), Setting::On);
        assert_eq!(Setting::parse(Some("off")), Setting::Off);
        assert_eq!(Setting::parse(Some("whatever")), Setting::Auto);
        assert_eq!(Setting::parse(Some(Setting::On.text())), Setting::On);
    }

    #[test]
    fn auto_is_light_on_small_machines_only() {
        let big = Machine { cores: 8, software: false, gl: false };
        assert!(!big.small());
        assert!(Machine { cores: 2, ..big.clone() }.small(), "an E1: two cores");
        assert!(Machine { software: true, ..big.clone() }.small());
        assert!(Machine { gl: true, ..big }.small());
    }

    #[test]
    fn the_gpu_names_the_path() {
        let spec = |name: &str, driver: &str, soft: bool| gpui::GpuSpecs {
            is_software_emulated: soft,
            device_name: name.into(),
            driver_name: driver.into(),
            driver_info: String::new(),
        };
        let m = Machine { cores: 8, ..Machine::default() };
        let vulkan = m.clone().with_gpu(Some(&spec("AMD Radeon RX", "radv", false)));
        assert!(!vulkan.software && !vulkan.gl);
        let soft = m.clone().with_gpu(Some(&spec("llvmpipe (LLVM 17)", "", false)));
        assert!(soft.software && !soft.gl);
        let gl = m.with_gpu(Some(&spec("AMD Radeon HD 7310 Graphics (r600)", "", false)));
        assert_eq!(gl.gl, cfg!(target_os = "linux"));
    }
}

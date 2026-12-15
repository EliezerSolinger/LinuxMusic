//! Frame pacing (docs/cliente-leve.md): nothing animates faster than the pace, and nothing animates unless
//! something changes. There is one pace, the program's, and no mode: the program is light by itself.
//!
//! GPUI draws a frame per display refresh for as long as a view asks for the next one
//! (`Window::request_animation_frame`): 60 frames a second on a 60 Hz panel, whatever the data changes at. The meters,
//! the cursor and the plugin faces' live displays change at the telemetry's rate, so the other half of the frames is
//! cost with nothing new to show. [`again`] is the one way a view asks for its next animation frame: it comes no
//! sooner than the pace's period after the previous one (a timer on GPUI's clock wakes the view), so a frame is the
//! same single-view redraw as before, only on the pace's beat.
//!
//! Why 30 a second: the eye reads a meter or a moving spectrum as continuous from about 25; the meters' ballistics
//! (attack in one frame, fall smoothed per frame) look the same at 30 as at 60, and a 2012 two-core machine (AMD
//! E1-1200) can build and paint a frame of this interface inside 33 ms where 16 ms would not leave it a core for the
//! audio's client side. Telemetry is asked at the same rate ([`HZ`]): a frame more than the frames it feeds is waste.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, EntityId, Global, Window, WindowId};

/// Animation frames a second, and the rate the telemetry is asked at
pub const HZ: f64 = 30.0;

#[derive(Debug)]
struct State {
    /// When the last animation frame was due
    last: Cell<Option<Instant>>,
    /// A timer waits to wake the view
    armed: Cell<bool>,
    /// Frames asked through `again`, and the ones that waited for the timer (the tests read them)
    asked: Cell<u64>,
    waited: Cell<u64>,
    /// The views that asked for a frame while their window was not presented (covered, minimized, another
    /// workspace, a sleeping display), by window: they redraw when it is presented again, and not before
    sleeping: RefCell<HashMap<WindowId, HashSet<EntityId>>>,
    /// The windows whose visibility is being observed
    observed: RefCell<HashSet<WindowId>>,
}

/// The program's pace, a global
#[derive(Clone, Debug)]
pub struct Pace(Rc<State>);

impl Global for Pace {}

/// Installs the pace
pub fn install(cx: &mut App) {
    let state = State {
        last: Cell::new(None),
        armed: Cell::new(false),
        asked: Cell::new(0),
        waited: Cell::new(0),
        sleeping: RefCell::default(),
        observed: RefCell::default(),
    };
    cx.set_global(Pace(Rc::new(state)));
}

fn get(cx: &App) -> Option<Pace> {
    cx.try_global::<Pace>().cloned()
}

/// The time between two animation frames
pub fn period(_cx: &App) -> Duration {
    Duration::from_secs_f64(1.0 / HZ)
}

/// The next animation frame of the view being drawn, no sooner than the pace says: what `request_animation_frame` was,
/// on a beat. Called from `render` while something is moving; a view that has nothing moving does not call it, and
/// then no frame comes
pub fn again(window: &mut Window, cx: &mut App) {
    let Some(pace) = get(cx) else { return window.request_animation_frame() };
    let s = &pace.0;
    s.asked.set(s.asked.get() + 1);
    if !window.is_visible() {
        // nothing is shown, so nothing is drawn: no frame is asked for and no timer runs; the view is woken when
        // the window is presented again
        return sleep(&pace, window);
    }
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

/// Parks the view being drawn until its window is presented again
fn sleep(pace: &Pace, window: &mut Window) {
    let id = window.window_handle().window_id();
    let entity = window.current_view();
    pace.0.sleeping.borrow_mut().entry(id).or_default().insert(entity);
    if pace.0.observed.borrow_mut().insert(id) {
        let state = Rc::clone(&pace.0);
        window
            .observe_window_visibility(move |visibility, _, cx| {
                if !visibility.is_visible() {
                    return;
                }
                let woken = state.sleeping.borrow_mut().remove(&id).unwrap_or_default();
                for entity in woken {
                    cx.notify(entity);
                }
            })
            .detach();
    }
}

/// (frames asked through `again`, frames that waited on the timer): what the tests read
pub fn counts(cx: &App) -> (u64, u64) {
    get(cx).map_or((0, 0), |p| (p.0.asked.get(), p.0.waited.get()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, IntoElement, Render, TestAppContext, WindowVisibility, div, prelude::*};

    /// A view that animates forever, as a live display does
    struct Moving {
        drawn: u64,
    }

    impl Render for Moving {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            again(window, cx);
            div()
        }
    }

    fn drawn_in(cx: &mut gpui::VisualTestContext, view: &gpui::Entity<Moving>, seconds: u64) -> u64 {
        let before = view.read_with(cx, |m, _| m.drawn);
        for _ in 0..seconds * 100 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
            // (a test has no frame loop: the platform's frame, when the view asked for one, is delivered here)
            cx.update(|window, cx| {
                if window.simulate_next_frame(cx) > 0 {
                    let needs = window.draw(cx);
                    needs.clear(cx);
                }
            });
        }
        view.read_with(cx, |m, _| m.drawn) - before
    }

    #[gpui::test]
    fn an_animation_draws_at_the_pace_and_stops_while_the_window_is_hidden(cx: &mut TestAppContext) {
        cx.update(install);
        let (view, vcx) = cx.add_window_view(|_, _| Moving { drawn: 0 });
        let n = drawn_in(vcx, &view, 4);
        assert!((n as f64) <= 4.0 * HZ + 2.0, "{n} frames in 4 s, the pace is {HZ} a second");
        assert!((n as f64) >= 4.0 * HZ - 4.0, "{n} frames in 4 s: the animation stalled");
        // covered or minimized: nothing is drawn, no timer runs
        vcx.simulate_visibility_change(WindowVisibility::Hidden);
        vcx.run_until_parked();
        let n = drawn_in(vcx, &view, 4);
        assert!(n <= 2, "{n} frames drawn in 4 s while the window was hidden");
        // shown again: the animation resumes at once
        vcx.simulate_visibility_change(WindowVisibility::Visible);
        vcx.run_until_parked();
        let n = drawn_in(vcx, &view, 2);
        assert!(n as f64 >= 2.0 * HZ - 4.0, "{n} frames in 2 s after the window was shown again");
    }
}

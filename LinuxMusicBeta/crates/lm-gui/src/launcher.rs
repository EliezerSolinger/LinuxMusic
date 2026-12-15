//! The window before its core is there. The program's core is a server (even on the same machine), and finding or starting it
//! and connecting takes time (the server loads its plugins and the project): the window opens at once and shows what is
//! happening (rule 2.1: nothing that may take more than 200 ms blocks the interface, and nothing is shown half-loaded), then
//! the workspace takes its place when the port is ready. A failure stays on the screen, with its message, until the window
//! is closed.

use gpui::{Context, Entity, FontWeight, IntoElement, Render, Window, div, prelude::*, px};
use lm_port::{CorePort, Error};

use crate::ui::{THEME, c, tr};
use crate::workspace::Workspace;

/// How far the start is
pub enum Launched {
    /// Still going: what it is doing now (a translatable key)
    Waiting(&'static str),
    Ready(Box<dyn CorePort>),
    Failed(Error),
}

/// What the application binary gives the window to start its core with: polled on the interface's timer, never blocking
pub trait Launch: 'static {
    fn poll(&mut self) -> Launched;
}

/// What the window shows
pub(crate) struct Launcher {
    launch: Option<Box<dyn Launch>>,
    stage: &'static str,
    failed: Option<Error>,
    began: std::time::Instant,
    ws: Option<Entity<Workspace>>,
    /// Makes the workspace once the port is there (the shell's own start: its settings, its first screen)
    build: Option<Box<dyn FnOnce(Box<dyn CorePort>, &mut Window, &mut Context<Launcher>) -> Entity<Workspace>>>,
}

impl Launcher {
    pub(crate) fn new(
        launch: impl Launch,
        build: impl FnOnce(Box<dyn CorePort>, &mut Window, &mut Context<Launcher>) -> Entity<Workspace> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
                let Ok(done) = this.update_in(cx, |l, window, cx| l.tick(window, cx)) else { return };
                if done {
                    return;
                }
            }
        })
        .detach();
        Launcher {
            launch: Some(Box::new(launch)),
            stage: "Starting",
            failed: None,
            began: std::time::Instant::now(),
            ws: None,
            build: Some(Box::new(build)),
        }
    }

    #[cfg(test)]
    pub(crate) fn workspace(&self) -> Option<&Entity<Workspace>> {
        self.ws.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn failure(&self) -> Option<&Error> {
        self.failed.as_ref()
    }

    /// One look at the start; true when there is nothing more to wait for
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(launch) = self.launch.as_mut() else { return true };
        match launch.poll() {
            Launched::Waiting(stage) => {
                if stage != self.stage {
                    self.stage = stage;
                }
                cx.notify();
                false
            }
            Launched::Failed(e) => {
                self.failed = Some(e);
                self.launch = None;
                cx.notify();
                true
            }
            Launched::Ready(port) => {
                self.launch = None;
                if let Some(build) = self.build.take() {
                    self.ws = Some(build(port, window, cx));
                }
                cx.notify();
                true
            }
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(ws) = &self.ws {
            return div().size_full().child(ws.clone());
        }
        let (title, detail) = match &self.failed {
            Some(e) => (tr("The server could not be reached").to_string(), crate::screens::notices::error_text(e)),
            None => (tr(self.stage).to_string(), format!("{:.0} s", self.began.elapsed().as_secs_f32())),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .bg(c(THEME.bg1))
            .text_color(c(if self.failed.is_some() { THEME.red } else { THEME.text }))
            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(title))
            .child(div().text_size(px(12.)).text_color(c(THEME.text3)).child(detail))
    }
}

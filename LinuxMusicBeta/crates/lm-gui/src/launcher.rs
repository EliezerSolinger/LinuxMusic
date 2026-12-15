//! The window before its core is there. The program's core is a server (even on the same machine), and finding or starting it
//! and connecting takes time (the server loads its plugins and the project): the window opens at once and shows what is
//! happening (rule 2.1: nothing that may take more than 200 ms blocks the interface, and nothing is shown half-loaded), then
//! the workspace takes its place when the port is ready. A failure stays on the screen, with its message, until the window
//! is closed.

use std::rc::Rc;

use gpui::{Context, Entity, FontWeight, IntoElement, Render, Window, div, prelude::*, px};
use lm_port::{CorePort, Error};

use crate::servers::{ServerBook, ServerPicker};
use crate::ui::{THEME, button, c, tr};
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

impl Launch for Box<dyn Launch> {
    fn poll(&mut self) -> Launched {
        (**self).poll()
    }
}

/// What the window shows
pub(crate) struct Launcher {
    launch: Option<Box<dyn Launch>>,
    /// The user's servers, when the application has them: the way to another server while this one starts, fails or
    /// plays (reconnecting is starting again)
    book: Option<Rc<dyn ServerBook>>,
    picker: Option<Entity<ServerPicker>>,
    stage: &'static str,
    failed: Option<Error>,
    began: std::time::Instant,
    ws: Option<Entity<Workspace>>,
    /// Makes the workspace once the port is there (the shell's own start: its settings, its first screen); it is made
    /// again for each server the window is switched to
    build: Box<dyn Fn(Box<dyn CorePort>, &mut Window, &mut Context<Launcher>) -> Entity<Workspace>>,
}

impl Launcher {
    pub(crate) fn new(
        launch: impl Launch,
        book: Option<Rc<dyn ServerBook>>,
        build: impl Fn(Box<dyn CorePort>, &mut Window, &mut Context<Launcher>) -> Entity<Workspace> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::watch(window, cx);
        if let Some(book) = &book {
            crate::servers::install(book.clone(), cx);
            // reconnecting to a server: the workspace goes, the start begins again
            let (me, handle, book) = (cx.weak_entity(), window.window_handle(), book.clone());
            cx.set_global(crate::servers::Switch(Rc::new(move |server, cx| {
                let launch = book.launch(server.as_deref());
                let me = me.clone();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = me.update(cx, |l, cx| l.restart(launch, window, cx));
                    });
                });
            })));
        }
        Launcher {
            launch: Some(Box::new(launch)),
            book,
            picker: None,
            stage: "Starting",
            failed: None,
            began: std::time::Instant::now(),
            ws: None,
            build: Box::new(build),
        }
    }

    /// The loop that looks at the start every 40 ms until it is over
    fn watch(window: &mut Window, cx: &mut Context<Self>) {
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
    }

    /// Starts again, on another server (or the same): the workspace of the old port is dropped, which closes that
    /// connection, and the screen shows the start like the first time
    pub(crate) fn restart(&mut self, launch: Box<dyn Launch>, window: &mut Window, cx: &mut Context<Self>) {
        crate::overlay::dismiss(cx);
        self.ws = None;
        self.picker = None;
        self.failed = None;
        self.stage = "Starting";
        self.began = std::time::Instant::now();
        let first = self.launch.is_none();
        self.launch = Some(launch);
        // (a loop is still running when the last start had not ended)
        if first {
            Self::watch(window, cx);
        }
        cx.notify();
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
                self.picker = None;
                self.ws = Some((self.build)(port, window, cx));
                cx.notify();
                true
            }
        }
    }
}

impl Launcher {
    /// The server picker, in place of the start's status
    pub(crate) fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book.clone() else { return };
        let me = cx.weak_entity();
        let done: Rc<dyn Fn(&mut gpui::App)> = Rc::new(move |cx| {
            let _ = me.update(cx, |l, cx| {
                l.picker = None;
                cx.notify();
            });
        });
        self.picker = Some(cx.new(|cx| ServerPicker::new(book, None, done, window, cx)));
        cx.notify();
    }
}

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(ws) = &self.ws {
            return div().size_full().child(ws.clone());
        }
        if let Some(picker) = &self.picker {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(c(THEME.bg1))
                .child(picker.clone());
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
            .children(self.book.is_some().then(|| {
                button("choose-server", tr("Choose another server…"), false, 0)
                    .h(px(26.))
                    .px(px(12.))
                    .mt(px(8.))
                    .debug_selector(|| "choose-server".into())
                    .on_click(cx.listener(|l, _, window, cx| l.open_picker(window, cx)))
            }))
    }
}

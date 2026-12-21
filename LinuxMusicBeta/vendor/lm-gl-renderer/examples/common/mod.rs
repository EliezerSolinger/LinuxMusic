//! Minimal X11 window for the examples (x11rb), exposing raw-window-handle for the renderer.
use std::num::NonZeroU32;
use std::ptr::NonNull;
#[allow(dead_code)]
pub mod scene;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    WindowHandle, XcbDisplayHandle, XcbWindowHandle,
};
use x11rb::connection::Connection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::xcb_ffi::XCBConnection;

pub struct TestWindow {
    pub conn: XCBConnection,
    pub window: u32,
    pub visual: u32,
    pub screen: usize,
}

impl TestWindow {
    pub fn new(width: u16, height: u16, title: &str) -> Self {
        let (conn, screen) = XCBConnection::connect(None).expect("connect to X11");
        let setup = conn.setup();
        let scr = &setup.roots[screen];
        let window = conn.generate_id().unwrap();
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            scr.root,
            100,
            100,
            width,
            height,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            scr.root_visual,
            &xproto::CreateWindowAux::new()
                .background_pixel(0)
                .event_mask(xproto::EventMask::STRUCTURE_NOTIFY | xproto::EventMask::EXPOSURE),
        )
        .unwrap();
        conn.change_property8(xproto::PropMode::REPLACE, window, xproto::AtomEnum::WM_NAME, xproto::AtomEnum::STRING, title.as_bytes())
            .unwrap();
        conn.map_window(window).unwrap();
        conn.flush().unwrap();
        Self { visual: scr.root_visual, conn, window, screen }
    }
}

impl HasDisplayHandle for TestWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let ptr = self.conn.get_raw_xcb_connection();
        let raw = RawDisplayHandle::Xcb(XcbDisplayHandle::new(NonNull::new(ptr as *mut _), self.screen as i32));
        // SAFETY: the connection outlives the handle (owned by self).
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}

impl HasWindowHandle for TestWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let mut h = XcbWindowHandle::new(NonZeroU32::new(self.window).unwrap());
        h.visual_id = NonZeroU32::new(self.visual);
        // SAFETY: the window is owned by self.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Xcb(h)) })
    }
}

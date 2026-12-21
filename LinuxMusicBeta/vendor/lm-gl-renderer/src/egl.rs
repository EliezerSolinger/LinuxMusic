//! EGL context and window surface on top of the X11 window that gpui owns.
//!
//! The window is created by gpui's platform layer; this module only attaches a
//! GL 3.3 context to it. The EGL display is created from the XCB connection of
//! the window (`EGL_EXT_platform_xcb`); if the driver lacks that extension we
//! open a private Xlib display (`EGL_KHR_platform_x11`) and use the same XID.

use std::ffi::c_void;

use anyhow::{Context as _, Result, anyhow, bail};
use khronos_egl as egl;
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

pub(crate) type EglInstance = egl::DynamicInstance<egl::EGL1_5>;

const EGL_PLATFORM_XCB_EXT: egl::Enum = 0x31DC;
const EGL_PLATFORM_XCB_SCREEN_EXT: egl::Attrib = 0x31DE;
const EGL_PLATFORM_X11_KHR: egl::Enum = 0x31D5;

pub(crate) struct EglContext {
    pub egl: EglInstance,
    pub display: egl::Display,
    pub context: egl::Context,
    pub surface: Option<egl::Surface>,
    pub profile: &'static str,
    pub alpha_size: i32,
    /// Human readable summary of the chosen visual/config, for the startup log line.
    pub config_info: String,
    /// Private Xlib display kept alive when the XCB platform was not available.
    xlib_display: Option<XlibDisplay>,
}

struct XlibDisplay {
    ptr: *mut c_void,
    lib: libloading::Library,
}

impl Drop for XlibDisplay {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from XOpenDisplay of the same library handle.
        unsafe {
            if let Ok(close) = self
                .lib
                .get::<unsafe extern "C" fn(*mut c_void) -> i32>(b"XCloseDisplay\0")
            {
                close(self.ptr);
            }
        }
    }
}

impl EglContext {
    pub fn new(display: RawDisplayHandle, window: RawWindowHandle) -> Result<Self> {
        let (connection, screen, window_id, visual_id) = match (display, window) {
            (RawDisplayHandle::Xcb(d), RawWindowHandle::Xcb(w)) => (
                d.connection.map(|c| c.as_ptr()),
                d.screen,
                w.window.get(),
                w.visual_id.map(|v| v.get()),
            ),
            (RawDisplayHandle::Xlib(_), RawWindowHandle::Xlib(w)) => {
                (None, 0, w.window as u32, Some(w.visual_id as u32).filter(|v| *v != 0))
            }
            other => bail!("unsupported window system handle for the GL renderer: {other:?}"),
        };

        // SAFETY: loading the system libEGL; the library stays loaded for the
        // lifetime of the instance.
        let egl: EglInstance = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required_from_filename("libEGL.so.1") }
            .map_err(|e| anyhow!("cannot load libEGL.so.1: {e:?}"))?;

        let mut xlib_display = None;
        let display = {
            let mut result = None;
            if let Some(conn) = connection {
                let attribs = [EGL_PLATFORM_XCB_SCREEN_EXT, screen as egl::Attrib, egl::ATTRIB_NONE];
                // SAFETY: `conn` is the live xcb_connection_t of the gpui window.
                match unsafe { egl.get_platform_display(EGL_PLATFORM_XCB_EXT, conn, &attribs) } {
                    Ok(d) => result = Some(d),
                    Err(e) => log::warn!("LM-GL: EGL xcb platform unavailable ({e}), trying Xlib"),
                }
            }
            match result {
                Some(d) => d,
                None => {
                    let xd = open_xlib_display()?;
                    let attribs = [egl::ATTRIB_NONE];
                    // SAFETY: `xd.ptr` is a valid Xlib `Display*`.
                    let d = unsafe { egl.get_platform_display(EGL_PLATFORM_X11_KHR, xd.ptr, &attribs) }
                        .map_err(|e| anyhow!("eglGetPlatformDisplay(x11) failed: {e}"))?;
                    xlib_display = Some(xd);
                    d
                }
            }
        };
        let using_xcb = xlib_display.is_none();
        egl.initialize(display).map_err(|e| anyhow!("eglInitialize failed: {e}"))?;
        egl.bind_api(egl::OPENGL_API)
            .map_err(|e| anyhow!("eglBindAPI(OpenGL) failed: {e}"))?;

        let config_attribs = [
            egl::SURFACE_TYPE, egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE, egl::OPENGL_BIT,
            egl::RED_SIZE, 8,
            egl::GREEN_SIZE, 8,
            egl::BLUE_SIZE, 8,
            egl::ALPHA_SIZE, 0,
            egl::DEPTH_SIZE, 0,
            egl::STENCIL_SIZE, 0,
            egl::NONE,
        ];
        let mut configs = Vec::with_capacity(128);
        egl.choose_config(display, &config_attribs, &mut configs)
            .map_err(|e| anyhow!("eglChooseConfig failed: {e}"))?;
        if configs.is_empty() {
            bail!("eglChooseConfig returned no OpenGL window configs");
        }
        // The EGL config must use the visual of the X11 window.
        let config = configs
            .iter()
            .copied()
            .find(|c| match (visual_id, egl.get_config_attrib(display, *c, egl::NATIVE_VISUAL_ID)) {
                (Some(v), Ok(id)) => id as u32 == v,
                (None, _) => true,
                _ => false,
            })
            .or_else(|| {
                log::warn!("LM-GL: no EGL config matches the window visual {visual_id:?}; using the first config");
                configs.first().copied()
            })
            .context("no EGL config")?;

        let attempts: [(&str, [egl::Int; 9]); 2] = [
            (
                "3.3 core",
                [
                    egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 3,
                    egl::CONTEXT_OPENGL_PROFILE_MASK, egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                    egl::NONE, egl::NONE, egl::NONE,
                ],
            ),
            (
                "3.3 compatibility",
                [
                    egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 3,
                    egl::CONTEXT_OPENGL_PROFILE_MASK, egl::CONTEXT_OPENGL_COMPATIBILITY_PROFILE_BIT,
                    egl::NONE, egl::NONE, egl::NONE,
                ],
            ),
        ];
        let mut context = None;
        let mut profile = "";
        let mut last_err = None;
        for (name, attribs) in attempts {
            match egl.create_context(display, config, None, &attribs) {
                Ok(c) => {
                    context = Some(c);
                    profile = name;
                    break;
                }
                Err(e) => {
                    eprintln!("LM-GL: eglCreateContext({name}) failed: {e}");
                    last_err = Some(e);
                }
            }
        }
        let context = context.ok_or_else(|| anyhow!("cannot create an OpenGL 3.3 context: {:?}", last_err))?;

        let window_ptr: *mut c_void = if using_xcb {
            // For EGL_EXT_platform_xcb the native window is a pointer to the xcb_window_t.
            Box::into_raw(Box::new(window_id)) as *mut c_void
        } else {
            Box::into_raw(Box::new(window_id as std::ffi::c_ulong)) as *mut c_void
        };
        // SAFETY: `window_ptr` points to the XID in the format the platform expects.
        let surface = unsafe { egl.create_platform_window_surface(display, config, window_ptr, &[egl::ATTRIB_NONE]) };
        // SAFETY: allocated just above with Box::into_raw of the same type.
        unsafe {
            if using_xcb {
                drop(Box::from_raw(window_ptr as *mut u32));
            } else {
                drop(Box::from_raw(window_ptr as *mut std::ffi::c_ulong));
            }
        }
        let surface = surface.map_err(|e| anyhow!("eglCreatePlatformWindowSurface failed: {e}"))?;

        egl.make_current(display, Some(surface), Some(surface), Some(context))
            .map_err(|e| anyhow!("eglMakeCurrent failed: {e}"))?;
        let alpha_size = egl.get_config_attrib(display, config, egl::ALPHA_SIZE).unwrap_or(0);
        let geti = |a| egl.get_config_attrib(display, config, a).unwrap_or(-1);
        let (sw, sh) = (
            egl.query_surface(display, surface, egl::WIDTH).unwrap_or(-1),
            egl.query_surface(display, surface, egl::HEIGHT).unwrap_or(-1),
        );
        let config_info = format!(
            "window visual={} (EGL native visual 0x{:x}), EGL config rgba={}{}{}{} depth={} stencil={} surface={}x{} platform={}",
            visual_id.map_or("none".to_string(), |v| format!("0x{v:x}")),
            geti(egl::NATIVE_VISUAL_ID),
            geti(egl::RED_SIZE), geti(egl::GREEN_SIZE), geti(egl::BLUE_SIZE), geti(egl::ALPHA_SIZE),
            geti(egl::DEPTH_SIZE), geti(egl::STENCIL_SIZE), sw, sh,
            if using_xcb { "xcb" } else { "xlib" },
        );
        Ok(Self { egl, display, context, surface: Some(surface), profile, alpha_size, config_info, xlib_display })
    }

    pub fn make_current(&self) -> Result<()> {
        self.egl
            .make_current(self.display, self.surface, self.surface, Some(self.context))
            .map_err(|e| anyhow!("eglMakeCurrent failed: {e}"))
    }

    pub fn is_current(&self) -> bool {
        self.egl.get_current_context() == Some(self.context)
    }

    /// The last EGL error on this thread (eglGetError clears it). Used to tell a lost context
    /// (EGL_BAD_CONTEXT) from a transient failure.
    pub fn last_error(&self) -> Option<egl::Error> {
        self.egl.get_error()
    }

    pub fn swap_buffers(&self) -> Result<()> {
        match self.surface {
            Some(surface) => self
                .egl
                .swap_buffers(self.display, surface)
                .map_err(|e| anyhow!("eglSwapBuffers failed: {e}")),
            None => Ok(()),
        }
    }

    pub fn set_swap_interval(&self, interval: i32) {
        if let Err(e) = self.egl.swap_interval(self.display, interval) {
            eprintln!("LM-GL: eglSwapInterval({interval}) failed: {e} (continuing without vsync control)");
        }
    }

    pub fn proc_address(&self, name: &str) -> *const c_void {
        self.egl
            .get_proc_address(name)
            .map_or(std::ptr::null(), |f| f as *const c_void)
    }
}

impl Drop for EglContext {
    fn drop(&mut self) {
        let _ = self.egl.make_current(self.display, None, None, None);
        if let Some(surface) = self.surface {
            let _ = self.egl.destroy_surface(self.display, surface);
        }
        let _ = self.egl.destroy_context(self.display, self.context);
        // eglTerminate is deliberately not called: the EGLDisplay is shared per native display.
        let _ = &self.xlib_display;
    }
}

fn open_xlib_display() -> Result<XlibDisplay> {
    // SAFETY: plain dlopen of libX11 and a call to XOpenDisplay(NULL).
    unsafe {
        let lib = libloading::Library::new("libX11.so.6").context("cannot load libX11.so.6")?;
        let open: libloading::Symbol<unsafe extern "C" fn(*const std::ffi::c_char) -> *mut c_void> =
            lib.get(b"XOpenDisplay\0").context("XOpenDisplay not found")?;
        let ptr = open(std::ptr::null());
        if ptr.is_null() {
            bail!("XOpenDisplay failed");
        }
        Ok(XlibDisplay { ptr, lib })
    }
}

impl EglContext {
    /// A context without a window, for offscreen rendering (tests and screenshots). Uses the Mesa
    /// surfaceless platform; if it is missing, the default (X11) display with a 1x1 pbuffer.
    pub fn new_headless() -> Result<Self> {
        // SAFETY: loading the system libEGL.
        let egl: EglInstance = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required_from_filename("libEGL.so.1") }
            .map_err(|e| anyhow!("cannot load libEGL.so.1: {e:?}"))?;
        const EGL_PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;
        // SAFETY: the surfaceless platform takes no native display.
        let display = unsafe { egl.get_platform_display(EGL_PLATFORM_SURFACELESS_MESA, std::ptr::null_mut(), &[egl::ATTRIB_NONE]) }
            .or_else(|e| {
                eprintln!("LM-GL: surfaceless EGL platform unavailable ({e}); trying the default display");
                // SAFETY: DEFAULT_DISPLAY is a valid argument.
                unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.ok_or_else(|| anyhow!("no EGL display"))
            })?;
        egl.initialize(display).map_err(|e| anyhow!("eglInitialize failed: {e}"))?;
        egl.bind_api(egl::OPENGL_API).map_err(|e| anyhow!("eglBindAPI(OpenGL) failed: {e}"))?;
        let attribs = [
            egl::SURFACE_TYPE, egl::PBUFFER_BIT,
            egl::RENDERABLE_TYPE, egl::OPENGL_BIT,
            egl::RED_SIZE, 8, egl::GREEN_SIZE, 8, egl::BLUE_SIZE, 8, egl::ALPHA_SIZE, 8,
            egl::NONE,
        ];
        let config = egl
            .choose_first_config(display, &attribs)
            .map_err(|e| anyhow!("eglChooseConfig failed: {e}"))?
            .context("no EGL pbuffer config")?;
        let ctx_attribs = [
            egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 3,
            egl::CONTEXT_OPENGL_PROFILE_MASK, egl::CONTEXT_OPENGL_CORE_PROFILE_BIT, egl::NONE,
        ];
        let context = egl
            .create_context(display, config, None, &ctx_attribs)
            .map_err(|e| anyhow!("eglCreateContext(3.3 core) failed: {e}"))?;
        // Surfaceless make-current first; a 1x1 pbuffer if the driver needs a surface.
        let mut surface = None;
        if egl.make_current(display, None, None, Some(context)).is_err() {
            let s = egl
                .create_pbuffer_surface(display, config, &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE])
                .map_err(|e| anyhow!("eglCreatePbufferSurface failed: {e}"))?;
            egl.make_current(display, Some(s), Some(s), Some(context))
                .map_err(|e| anyhow!("eglMakeCurrent failed: {e}"))?;
            surface = Some(s);
        }
        Ok(Self {
            egl, display, context, surface, profile: "3.3 core (offscreen)", alpha_size: 8,
            config_info: "offscreen (surfaceless/pbuffer)".to_string(), xlib_display: None,
        })
    }
}

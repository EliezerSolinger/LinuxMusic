//! EGL 1.5 context without a window: the Mesa surfaceless platform, with a 1x1 pbuffer as fallback.
//! Same steps as `EglContext::new_headless` in `vendor/lm-gl-renderer/src/egl.rs`, without the X11 path.

use anyhow::{Context as _, Result, anyhow};
use khronos_egl as egl;

pub(crate) type EglInstance = egl::DynamicInstance<egl::EGL1_5>;

const EGL_PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;
const EGL_PLATFORM_X11_KHR: egl::Enum = 0x31D5;

pub(crate) struct EglContext {
    pub egl: EglInstance,
    pub display: egl::Display,
    pub context: egl::Context,
    surface: Option<egl::Surface>,
}

impl EglContext {
    /// Creates an OpenGL 3.3 core context and makes it current on this thread.
    pub fn new_offscreen() -> Result<Self> {
        // SAFETY: loading the system libEGL; the instance keeps the library loaded.
        let egl: EglInstance = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required_from_filename("libEGL.so.1") }
            .map_err(|e| anyhow!("cannot load libEGL.so.1: {e:?}"))?;
        // SAFETY: the surfaceless platform takes no native display.
        let display = unsafe { egl.get_platform_display(EGL_PLATFORM_SURFACELESS_MESA, std::ptr::null_mut(), &[egl::ATTRIB_NONE]) }
            .or_else(|e| {
                eprintln!("LM-GL-CORE: surfaceless EGL platform unavailable ({e}); trying the default display");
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
        let mut surface = None;
        if egl.make_current(display, None, None, Some(context)).is_err() {
            let s = egl
                .create_pbuffer_surface(display, config, &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE])
                .map_err(|e| anyhow!("eglCreatePbufferSurface failed: {e}"))?;
            egl.make_current(display, Some(s), Some(s), Some(context))
                .map_err(|e| anyhow!("eglMakeCurrent failed: {e}"))?;
            surface = Some(s);
        }
        Ok(Self { egl, display, context, surface })
    }

    /// Creates an OpenGL 3.3 core context whose draw surface is the X11 window `xid`, on the display that
    /// Mesa opens from `DISPLAY` (EGL_PLATFORM_X11_KHR with the default display). The EGL config is the first
    /// one whose NATIVE_VISUAL_ID is `visual_id`, the visual of the window (the caller queries it from X).
    /// The window must be on that same X server. The context is made current on this thread.
    pub fn new_window(xid: u32, visual_id: u32) -> Result<Self> {
        // SAFETY: loading the system libEGL; the instance keeps the library loaded.
        let egl: EglInstance = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required_from_filename("libEGL.so.1") }
            .map_err(|e| anyhow!("cannot load libEGL.so.1: {e:?}"))?;
        // SAFETY: a null native display asks for the default X display.
        let display = unsafe { egl.get_platform_display(EGL_PLATFORM_X11_KHR, std::ptr::null_mut(), &[egl::ATTRIB_NONE]) }
            .or_else(|e| {
                eprintln!("LM-GL-CORE: EGL X11 platform unavailable ({e}); trying the default display");
                // SAFETY: DEFAULT_DISPLAY is a valid argument.
                unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.ok_or_else(|| anyhow!("no EGL display"))
            })?;
        egl.initialize(display).map_err(|e| anyhow!("eglInitialize failed: {e}"))?;
        egl.bind_api(egl::OPENGL_API).map_err(|e| anyhow!("eglBindAPI(OpenGL) failed: {e}"))?;
        let attribs = [
            egl::SURFACE_TYPE, egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE, egl::OPENGL_BIT,
            egl::RED_SIZE, 8, egl::GREEN_SIZE, 8, egl::BLUE_SIZE, 8,
            egl::NONE,
        ];
        let mut configs = Vec::with_capacity(128);
        egl.choose_config(display, &attribs, &mut configs).map_err(|e| anyhow!("eglChooseConfig failed: {e}"))?;
        let config = configs
            .into_iter()
            .find(|c| egl.get_config_attrib(display, *c, egl::NATIVE_VISUAL_ID).ok() == Some(visual_id as i32))
            .with_context(|| format!("no EGL window config for the X visual 0x{visual_id:x}"))?;
        let ctx_attribs = [
            egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 3,
            egl::CONTEXT_OPENGL_PROFILE_MASK, egl::CONTEXT_OPENGL_CORE_PROFILE_BIT, egl::NONE,
        ];
        let context = egl
            .create_context(display, config, None, &ctx_attribs)
            .map_err(|e| anyhow!("eglCreateContext(3.3 core) failed: {e}"))?;
        // SAFETY: the window id is an X11 window of this display (checked by the caller).
        let surface = match unsafe { egl.create_window_surface(display, config, xid as usize as *mut std::ffi::c_void, None) } {
            Ok(s) => s,
            Err(e) => {
                let _ = egl.destroy_context(display, context);
                return Err(anyhow!("eglCreateWindowSurface failed: {e}"));
            }
        };
        if let Err(e) = egl.make_current(display, Some(surface), Some(surface), Some(context)) {
            let _ = egl.destroy_surface(display, surface);
            let _ = egl.destroy_context(display, context);
            return Err(anyhow!("eglMakeCurrent failed: {e}"));
        }
        Ok(Self { egl, display, context, surface: Some(surface) })
    }

    /// Presents the back buffer of a window context (no-op error for the surfaceless and pbuffer contexts).
    pub fn swap(&self) -> Result<()> {
        let surface = self.surface.ok_or_else(|| anyhow!("swap on a context without a window surface"))?;
        self.egl.swap_buffers(self.display, surface).map_err(|e| anyhow!("eglSwapBuffers failed: {e}"))
    }

    /// Makes this context current on the calling thread (no-op when it already is).
    pub fn make_current(&self) -> Result<()> {
        if self.egl.get_current_context() == Some(self.context) {
            return Ok(());
        }
        self.egl
            .make_current(self.display, self.surface, self.surface, Some(self.context))
            .map_err(|e| anyhow!("eglMakeCurrent failed: {e}"))
    }

    pub fn proc_address(&self, name: &str) -> *const std::ffi::c_void {
        self.egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const std::ffi::c_void)
    }
}

impl Drop for EglContext {
    fn drop(&mut self) {
        let _ = self.egl.make_current(self.display, None, None, None);
        if let Some(s) = self.surface {
            let _ = self.egl.destroy_surface(self.display, s);
        }
        let _ = self.egl.destroy_context(self.display, self.context);
        // eglTerminate is not called: the display is shared per platform (as in lm-gl-renderer).
    }
}

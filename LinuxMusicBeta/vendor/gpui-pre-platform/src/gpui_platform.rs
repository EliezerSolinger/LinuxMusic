//! Re-exports the platform constructors so consumers need no `#[cfg]` gating (LinuxMusic fork: Linux X11, macOS, Windows).

pub use gpui::Platform;

use std::rc::Rc;

pub fn application() -> gpui::Application {
    gpui::Application::with_platform(current_platform(false))
}

pub fn headless() -> gpui::Application {
    gpui::Application::with_platform(current_platform(true))
}

/// Returns the default [`Platform`] for the current OS.
pub fn current_platform(headless: bool) -> Rc<dyn Platform> {
    cfg_select! {
        target_os = "macos" => Rc::new(gpui_macos::MacPlatform::new(headless)),
        target_os = "windows" => Rc::new(
            gpui_windows::WindowsPlatform::new(headless)
                .expect("failed to initialize Windows platform"),
        ),
        any(target_os = "linux", target_os = "freebsd") => gpui_linux::current_platform(headless),
        _ => compile_error!("unsupported platform"),
    }
}

/// Returns a new headless renderer for the current platform, if available. On Linux it is the OpenGL one
/// (`lm_gl_renderer::GlHeadlessRenderer`, EGL surfaceless), or the wgpu one when `LM_RENDERER=wgpu`.
#[cfg(feature = "test-support")]
pub fn current_headless_renderer() -> anyhow::Result<Option<Box<dyn gpui::PlatformHeadlessRenderer>>> {
    #[cfg(target_os = "macos")]
    {
        Ok(Some(Box::new(gpui_macos::metal_renderer::MetalHeadlessRenderer::new()?)))
    }

    #[cfg(target_os = "linux")]
    {
        if std::env::var("LM_RENDERER").is_ok_and(|v| v == "wgpu") {
            gpui_wgpu::WgpuHeadlessRenderer::new()
                .map(|r| Some(Box::new(r) as Box<dyn gpui::PlatformHeadlessRenderer>))
        } else {
            lm_gl_renderer::GlHeadlessRenderer::new()
                .map(|r| Some(Box::new(r) as Box<dyn gpui::PlatformHeadlessRenderer>))
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Ok(None)
    }
}

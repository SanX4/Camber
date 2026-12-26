//! Chooses how Slint draws Camber's window.
//!
//! Slint draws with OpenGL by default. When a PC has no OpenGL driver, as in Windows Sandbox, a
//! Hyper-V VM without a GPU or a PC with only Windows' basic display driver, its OpenGL context
//! fails after the renderer is chosen, so Slint never falls back and Camber quit at start-up
//! without showing anything. Camber now checks for a real OpenGL driver first and otherwise uses
//! Slint's software renderer, which needs nothing from the graphics driver.

use windows::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
use windows::Win32::Graphics::OpenGL::{
    ChoosePixelFormat, GL_RENDERER, GL_VERSION, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_MAIN_PLANE, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA,
    PIXELFORMATDESCRIPTOR, SetPixelFormat, glGetString, wglCreateContext, wglDeleteContext, wglMakeCurrent,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};
use windows::core::w;

/// The renderer Windows provides when no graphics driver supports OpenGL. It offers OpenGL 1.1.
const GENERIC_RENDERER: &str = "GDI Generic";

/// Selects Slint's software renderer when this PC has no usable OpenGL driver. Must run before
/// the first Slint window is created. `SLINT_BACKEND`, when set, still decides.
pub fn choose_renderer() {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return;
    }
    let found = opengl_driver();
    if found.as_ref().is_some_and(|(version, renderer)| usable(version, renderer)) {
        return;
    }
    tracing::info!("no usable OpenGL driver ({found:?}); drawing with the software renderer");
    if let Err(error) = slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select() {
        tracing::warn!("selecting the software renderer failed: {error}");
    }
}

/// Whether Slint's OpenGL renderer can work with this driver: it needs OpenGL 2.0 or later.
fn usable(version: &str, renderer: &str) -> bool {
    let major = version.trim().split(|c: char| !c.is_ascii_digit()).next().and_then(|m| m.parse::<u32>().ok()).unwrap_or(0);
    major >= 2 && renderer.trim() != GENERIC_RENDERER
}

/// The OpenGL version and renderer that Windows offers a window on this PC, from a short-lived
/// hidden window. `None` when no OpenGL context can be made at all.
fn opengl_driver() -> Option<(String, String)> {
    // SAFETY: a hidden window and context owned by this function and released before it returns.
    unsafe {
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None).ok()?;
        let dc = GetDC(Some(window));
        let found = if dc.is_invalid() { None } else { query(dc) };
        if !dc.is_invalid() {
            ReleaseDC(Some(window), dc);
        }
        let _ = DestroyWindow(window);
        found
    }
}

/// # Safety
/// `dc` must be a valid device context of a window that has no pixel format yet.
unsafe fn query(dc: HDC) -> Option<(String, String)> {
    let format = PIXELFORMATDESCRIPTOR {
        nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
        nVersion: 1,
        dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
        iPixelType: PFD_TYPE_RGBA,
        cColorBits: 32,
        cDepthBits: 24,
        iLayerType: PFD_MAIN_PLANE.0 as u8,
        ..Default::default()
    };
    // SAFETY: the caller guarantees `dc`; the context is made current only on this thread and
    // deleted before returning.
    unsafe {
        let index = ChoosePixelFormat(dc, &format);
        if index == 0 || SetPixelFormat(dc, index, &format).is_err() {
            return None;
        }
        let context = wglCreateContext(dc).ok()?;
        let found = if wglMakeCurrent(dc, context).is_ok() {
            let found = Some((text(glGetString(GL_VERSION)), text(glGetString(GL_RENDERER))));
            let _ = wglMakeCurrent(HDC::default(), Default::default());
            found
        } else {
            None
        };
        let _ = wglDeleteContext(context);
        found
    }
}

/// # Safety
/// `value` must be null or a NUL-terminated string from `glGetString`.
unsafe fn text(value: *const u8) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: as the caller guarantees.
    unsafe { std::ffi::CStr::from_ptr(value.cast()) }.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drivers_with_opengl_2_or_later_are_used() {
        assert!(usable("4.6.0 NVIDIA 591.44", "NVIDIA GeForce RTX 4070/PCIe/SSE2"));
        assert!(usable("3.3 (Compatibility Profile) Mesa 24.1.0", "D3D12 (Intel(R) UHD Graphics)"));
        assert!(usable("2.1.0 - Build 8.15.10.2900", "Intel(R) HD Graphics"));
    }

    #[test]
    fn the_windows_fallback_and_old_drivers_are_not() {
        assert!(!usable("1.1.0", "GDI Generic"));
        assert!(!usable("1.5.0", "Some old adapter"));
        assert!(!usable("", ""));
        assert!(!usable("4.5", GENERIC_RENDERER));
    }

    #[test]
    fn probing_this_pc_never_fails() {
        // Whatever this PC has, the probe answers and cleans up after itself.
        let _ = opengl_driver();
        let _ = opengl_driver();
    }
}

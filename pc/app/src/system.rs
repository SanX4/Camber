//! Windows integration: one running copy, a dark title bar, and the privacy boundary that stops
//! sharing when Windows locks, signs out, disconnects or goes to sleep.

use std::sync::OnceLock;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE,
    WM_ENDSESSION, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, w};

const INSTANCE: &str = "Local\\Camber.App.Instance";
const SHOW: &str = "Local\\Camber.App.Show";

/// Holds the single-instance mutex for the life of the process.
pub struct Instance(#[allow(dead_code)] HANDLE);

// SAFETY: the handle is only kept alive, never used concurrently.
unsafe impl Send for Instance {}

/// Claims this session's single Camber. If another copy runs, asks it to show itself and
/// returns `None`.
pub fn claim_instance() -> Option<Instance> {
    // SAFETY: named kernel objects; handles live for the process.
    unsafe {
        let mutex = CreateMutexW(None, true, &HSTRING::from(INSTANCE)).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(SHOW)) {
                let _ = SetEvent(event);
            }
            return None;
        }
        Some(Instance(mutex))
    }
}

/// Calls `show` whenever a second launch asks this copy to come forward.
pub fn on_second_launch(show: impl Fn() + Send + 'static) {
    // SAFETY: an auto-reset event owned by this process for its whole life.
    let Ok(event) = (unsafe { CreateEventW(None, false, false, &HSTRING::from(SHOW)) }) else { return };
    let event = event.0 as usize;
    std::thread::Builder::new()
        .name("camber-instance".into())
        .spawn(move || {
            loop {
                // SAFETY: waiting on the event created above.
                unsafe { WaitForSingleObject(HANDLE(event as *mut _), INFINITE) };
                show();
            }
        })
        .ok();
}

/// Gives the native title bar Camber's dark colour so it blends with the window.
pub fn style_title_bar(hwnd: isize) {
    let hwnd = HWND(hwnd as *mut _);
    let dark: i32 = 1;
    // COLORREF is 0x00BBGGRR; this is the sidebar colour #0e1614.
    let caption: u32 = 0x0014_160e;
    // SAFETY: documented DWM attributes on a live top-level window; failures are harmless.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const i32).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&caption as *const u32).cast(), 4);
    }
}

type Boundary = Box<dyn Fn(&'static str) + Send + Sync>;
static BOUNDARY: OnceLock<Boundary> = OnceLock::new();

const WTS_CONSOLE_DISCONNECT: usize = 0x2;
const WTS_REMOTE_DISCONNECT: usize = 0x4;
const WTS_SESSION_LOGOFF: usize = 0x6;
const WTS_SESSION_LOCK: usize = 0x7;

pub const LOCKED: &str = "Windows locked or suspended. Start again on your phone.";

extern "system" fn monitor_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let reason = match message {
        WM_WTSSESSION_CHANGE if matches!(wparam.0, WTS_SESSION_LOCK | WTS_SESSION_LOGOFF | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => {
            Some(LOCKED)
        }
        WM_POWERBROADCAST if wparam.0 == PBT_APMSUSPEND as usize => Some(LOCKED),
        WM_ENDSESSION if wparam.0 != 0 => Some("Windows is signing out. Camber stopped sharing."),
        _ => None,
    };
    if let (Some(reason), Some(boundary)) = (reason, BOUNDARY.get()) {
        boundary(reason);
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Runs `boundary` on lock, sign-out, remote disconnect, shutdown and sleep.
pub fn watch_privacy_boundary(boundary: impl Fn(&'static str) + Send + Sync + 'static) {
    if BOUNDARY.set(Box::new(boundary)).is_err() {
        return;
    }
    std::thread::Builder::new()
        .name("camber-privacy".into())
        .spawn(|| {
            // SAFETY: a hidden top-level window (so it receives power broadcasts) pumped on this thread.
            unsafe {
                let instance = GetModuleHandleW(None).unwrap_or_default();
                let class = WNDCLASSW {
                    lpfnWndProc: Some(monitor_proc),
                    hInstance: instance.into(),
                    lpszClassName: w!("CamberPrivacyMonitor"),
                    ..Default::default()
                };
                RegisterClassW(&class);
                let Ok(hwnd) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("CamberPrivacyMonitor"),
                    w!("Camber privacy"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(instance.into()),
                    None,
                ) else {
                    return;
                };
                let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        })
        .ok();
}

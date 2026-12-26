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

/// What the session monitor reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Sharing must stop now, with this reason.
    Boundary(&'static str),
    /// The user is back (unlock, reconnect or wake). Windows discards what was drawn while the
    /// session was away, so windows must paint again.
    Returned,
}

type Monitor = Box<dyn Fn(SessionEvent) + Send + Sync>;
static MONITOR: OnceLock<Monitor> = OnceLock::new();

const WTS_CONSOLE_CONNECT: usize = 0x1;
const WTS_CONSOLE_DISCONNECT: usize = 0x2;
const WTS_REMOTE_CONNECT: usize = 0x3;
const WTS_REMOTE_DISCONNECT: usize = 0x4;
const WTS_SESSION_LOGOFF: usize = 0x6;
const WTS_SESSION_LOCK: usize = 0x7;
const WTS_SESSION_UNLOCK: usize = 0x8;
const PBT_APMRESUMESUSPEND: usize = 0x7;
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;

pub const LOCKED: &str = "Windows locked or suspended. Start again on your phone.";

/// Maps a window message to what it means for sharing, if anything.
fn classify(message: u32, wparam: usize) -> Option<SessionEvent> {
    match message {
        WM_WTSSESSION_CHANGE => match wparam {
            WTS_SESSION_LOCK | WTS_SESSION_LOGOFF | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => Some(SessionEvent::Boundary(LOCKED)),
            WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => Some(SessionEvent::Returned),
            _ => None,
        },
        WM_POWERBROADCAST if wparam == PBT_APMSUSPEND as usize => Some(SessionEvent::Boundary(LOCKED)),
        WM_POWERBROADCAST if matches!(wparam, PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC) => Some(SessionEvent::Returned),
        WM_ENDSESSION if wparam != 0 => Some(SessionEvent::Boundary("Windows is signing out. Camber stopped sharing.")),
        _ => None,
    }
}

extern "system" fn monitor_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let (Some(event), Some(monitor)) = (classify(message, wparam.0), MONITOR.get()) {
        monitor(event);
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Reports lock, sign-out, remote disconnect, shutdown and sleep as boundaries, and unlock,
/// reconnect and wake as the user returning.
pub fn watch_session(monitor: impl Fn(SessionEvent) + Send + Sync + 'static) {
    if MONITOR.set(Box::new(monitor)).is_err() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_and_sleep_stop_sharing_and_coming_back_repaints() {
        assert_eq!(classify(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK), Some(SessionEvent::Boundary(LOCKED)));
        assert_eq!(classify(WM_WTSSESSION_CHANGE, WTS_REMOTE_DISCONNECT), Some(SessionEvent::Boundary(LOCKED)));
        assert_eq!(classify(WM_POWERBROADCAST, PBT_APMSUSPEND as usize), Some(SessionEvent::Boundary(LOCKED)));
        assert!(matches!(classify(WM_ENDSESSION, 1), Some(SessionEvent::Boundary(_))));
        assert_eq!(classify(WM_ENDSESSION, 0), None);
        for back in [WTS_SESSION_UNLOCK, WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT] {
            assert_eq!(classify(WM_WTSSESSION_CHANGE, back), Some(SessionEvent::Returned));
        }
        assert_eq!(classify(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC), Some(SessionEvent::Returned));
        assert_eq!(classify(WM_WTSSESSION_CHANGE, 0x5), None, "a logon is neither");
    }
}

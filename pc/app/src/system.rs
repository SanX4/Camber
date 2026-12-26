//! Windows integration: one running copy, a dark title bar, the privacy boundary that stops
//! sharing when Windows locks, signs out, disconnects or goes to sleep, and the checks Setup runs
//! before it replaces or removes Camber.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WAIT_ABANDONED_0,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, ProcessIdToSessionId, WTSRegisterSessionNotification};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcessId, INFINITE, MUTEX_MODIFY_STATE, OpenEventW, OpenMutexW, ReleaseMutex,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE,
    WM_ENDSESSION, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, w};

const INSTANCE: &str = "Local\\Camber.App.Instance";
const SHOW: &str = "Local\\Camber.App.Show";
const QUIT: &str = "Local\\Camber.App.Quit";
const QUIT_DECLINED: &str = "Local\\Camber.App.QuitDeclined";

/// Image names of every Camber process that holds files Setup replaces: this app, and the
/// desktop, tray, host and media processes of the earlier C# build.
const PROCESS_NAMES: [&str; 5] = ["Camber.exe", "Camber.Desktop.exe", "Camber.Host.exe", "Camber.Media.exe", "Camber.Tray.exe"];

/// Exit codes of `--check-running` and `--shutdown`, shared with the earlier upgrade check.
pub const EXIT_CLEAR: i32 = 0;
pub const EXIT_RUNNING: i32 = 20;
pub const EXIT_UNKNOWN: i32 = 21;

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
    listen(SHOW, "camber-instance", show);
}

/// Calls `quit` whenever Setup asks this copy to quit (`Camber.exe --shutdown`).
pub fn on_quit_request(quit: impl Fn() + Send + 'static) {
    listen(QUIT, "camber-quit", quit);
}

/// Tells a waiting `--shutdown` that this copy stays open because a camera session is active.
pub fn decline_quit() {
    // SAFETY: opening, setting and closing an event that `--shutdown` created.
    unsafe {
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(QUIT_DECLINED)) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

fn listen(name: &str, thread: &str, action: impl Fn() + Send + 'static) {
    // SAFETY: an auto-reset event owned by this process for its whole life.
    let Ok(event) = (unsafe { CreateEventW(None, false, false, &HSTRING::from(name)) }) else { return };
    let event = event.0 as usize;
    std::thread::Builder::new()
        .name(thread.into())
        .spawn(move || {
            loop {
                // SAFETY: waiting on the event created above.
                unsafe { WaitForSingleObject(HANDLE(event as *mut _), INFINITE) };
                action();
            }
        })
        .ok();
}

/// What `--shutdown` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shutdown {
    /// No Camber runs in this Windows session.
    NotRunning,
    /// Camber was running and has quit.
    Stopped,
    /// Camber is still running: it is sharing, starting up, or did not answer in time.
    StillRunning,
}

impl Shutdown {
    pub fn exit_code(self) -> i32 {
        match self {
            Self::NotRunning | Self::Stopped => EXIT_CLEAR,
            Self::StillRunning => EXIT_RUNNING,
        }
    }
}

/// Asks the Camber running in this Windows session to quit and waits until it has. A copy with an
/// active camera session declines, so Setup never interrupts a call.
pub fn request_shutdown(timeout: Duration) -> Shutdown {
    let outcome = signal_quit(INSTANCE, QUIT, QUIT_DECLINED, timeout);
    if outcome == Shutdown::Stopped {
        // The instance releases its mutex as its main thread ends; give the process a moment to
        // leave the process list so the following `--check-running` sees it gone.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && running_camber().is_ok_and(|found| found.iter().any(|p| p.session == current_session())) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    outcome
}

fn signal_quit(instance: &str, quit: &str, declined: &str, timeout: Duration) -> Shutdown {
    // SAFETY: named kernel objects opened and closed here; waits use live handles.
    unsafe {
        let mutex = match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE, false, &HSTRING::from(instance)) {
            Ok(mutex) => mutex,
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Shutdown::NotRunning,
            // It exists but this account may not open it: another user's copy in this session.
            Err(_) => return Shutdown::StillRunning,
        };
        let answer = CreateEventW(None, true, false, &HSTRING::from(declined));
        let outcome = match OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(quit)) {
            // A copy that is still starting up has not opened its quit event yet.
            Err(_) => Shutdown::StillRunning,
            Ok(event) => {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
                let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
                let wait = match &answer {
                    Ok(answer) => WaitForMultipleObjects(&[mutex, *answer], false, millis),
                    Err(_) => WaitForSingleObject(mutex, millis),
                };
                if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED_0 {
                    let _ = ReleaseMutex(mutex);
                    Shutdown::Stopped
                } else {
                    Shutdown::StillRunning
                }
            }
        };
        if let Ok(answer) = answer {
            let _ = CloseHandle(answer);
        }
        let _ = CloseHandle(mutex);
        outcome
    }
}

/// A Camber process other than this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CamberProcess {
    pub id: u32,
    pub name: String,
    /// The Windows session, or `u32::MAX` when this account may not ask.
    pub session: u32,
}

/// True for the image names Setup must not replace while they run.
pub fn is_camber_process(name: &str) -> bool {
    PROCESS_NAMES.iter().any(|expected| expected.eq_ignore_ascii_case(name))
}

/// Every Camber process on any Windows account, except this one.
pub fn running_camber() -> windows::core::Result<Vec<CamberProcess>> {
    // SAFETY: a process snapshot read with a correctly sized entry, closed before returning.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let me = GetCurrentProcessId();
        let mut found = Vec::new();
        let mut step = Process32FirstW(snapshot, &mut entry);
        while step.is_ok() {
            let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
            if entry.th32ProcessID != me && is_camber_process(&name) {
                let mut session = u32::MAX;
                if ProcessIdToSessionId(entry.th32ProcessID, &mut session).is_err() {
                    session = u32::MAX;
                }
                found.push(CamberProcess { id: entry.th32ProcessID, name, session });
            }
            step = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
        match step {
            Err(error) if error.code() != ERROR_NO_MORE_FILES.to_hresult() => Err(error),
            _ => Ok(found),
        }
    }
}

/// `--check-running`: 0 when no Camber runs on any account, 20 when one does, 21 when Windows
/// cannot list processes. Setup fails closed on anything but 0.
pub fn check_running() -> i32 {
    match running_camber() {
        Ok(found) if found.is_empty() => EXIT_CLEAR,
        Ok(_) => EXIT_RUNNING,
        Err(_) => EXIT_UNKNOWN,
    }
}

fn current_session() -> u32 {
    let mut session = u32::MAX;
    // SAFETY: querying this process's own session.
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
    }
    session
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

    fn names(test: &str) -> (String, String, String) {
        let base = format!("Local\\CamberTest.{test}.{}", std::process::id());
        (format!("{base}.Instance"), format!("{base}.Quit"), format!("{base}.Declined"))
    }

    /// Plays the running app: holds the instance mutex, then quits or declines when asked.
    fn fake_app(instance: String, quit: String, declined: String, decline: bool) -> std::sync::mpsc::Receiver<()> {
        let (ready, ready_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: test-owned kernel objects, closed by this thread.
            unsafe {
                let mutex = CreateMutexW(None, true, &HSTRING::from(instance)).unwrap();
                let event = CreateEventW(None, false, false, &HSTRING::from(quit)).unwrap();
                ready.send(()).unwrap();
                WaitForSingleObject(event, 10_000);
                if decline {
                    let answer = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(declined)).unwrap();
                    let _ = SetEvent(answer);
                    let _ = CloseHandle(answer);
                    std::thread::sleep(Duration::from_millis(500));
                }
                let _ = ReleaseMutex(mutex);
                let _ = CloseHandle(event);
                let _ = CloseHandle(mutex);
            }
        });
        ready_rx
    }

    #[test]
    fn matches_current_and_earlier_camber_processes_only() {
        assert!(is_camber_process("Camber.exe"));
        assert!(is_camber_process("camber.host.EXE"));
        assert!(is_camber_process("Camber.Desktop.exe"));
        assert!(is_camber_process("Camber.Media.exe"));
        assert!(!is_camber_process("Camber.UpgradeCheck.exe"));
        assert!(!is_camber_process("Camber-Setup-0.10.0.exe"));
        assert!(!is_camber_process("Discord.exe"));
    }

    #[test]
    fn process_list_never_includes_this_process() {
        let found = running_camber().unwrap();
        assert!(found.iter().all(|p| p.id != std::process::id()));
    }

    #[test]
    fn shutdown_reports_nothing_running() {
        let (instance, quit, declined) = names("none");
        assert_eq!(signal_quit(&instance, &quit, &declined, Duration::from_secs(1)), Shutdown::NotRunning);
        assert_eq!(Shutdown::NotRunning.exit_code(), EXIT_CLEAR);
    }

    #[test]
    fn shutdown_waits_for_the_app_to_quit() {
        let (instance, quit, declined) = names("quit");
        fake_app(instance.clone(), quit.clone(), declined.clone(), false).recv().unwrap();
        assert_eq!(signal_quit(&instance, &quit, &declined, Duration::from_secs(5)), Shutdown::Stopped);
        assert_eq!(Shutdown::Stopped.exit_code(), EXIT_CLEAR);
    }

    #[test]
    fn a_sharing_app_declines_and_keeps_running() {
        let (instance, quit, declined) = names("decline");
        fake_app(instance.clone(), quit.clone(), declined.clone(), true).recv().unwrap();
        let started = Instant::now();
        assert_eq!(signal_quit(&instance, &quit, &declined, Duration::from_secs(5)), Shutdown::StillRunning);
        assert!(started.elapsed() < Duration::from_secs(4), "a decline answers before the timeout");
        assert_eq!(Shutdown::StillRunning.exit_code(), EXIT_RUNNING);
    }

    #[test]
    fn an_app_that_is_still_starting_counts_as_running() {
        let (instance, quit, declined) = names("starting");
        // SAFETY: a test-owned mutex with no quit event, as during start-up.
        let mutex = unsafe { CreateMutexW(None, true, &HSTRING::from(instance.as_str())).unwrap() };
        assert_eq!(signal_quit(&instance, &quit, &declined, Duration::from_millis(200)), Shutdown::StillRunning);
        // SAFETY: releasing the mutex created above.
        unsafe {
            let _ = ReleaseMutex(mutex);
            let _ = CloseHandle(mutex);
        }
    }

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

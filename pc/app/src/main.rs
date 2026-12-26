//! Camber for Windows. One process runs the phone link, the video engine, the window and the
//! tray icon. Closing the window keeps Camber ready in the tray; Quit ends sharing.

#![windows_subsystem = "windows"]

slint::include_modules!();

mod art;
mod bridge;
mod graphics;
mod system;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use camber_core::{CameraFacing, PairingPayload, ReactionKind, VisualSettings};
use camber_host::network::{self, LocalAddress};
use camber_host::{Host, HostConfig, HostStatus};
use camber_media::{EngineOptions, MediaEngine, PreviewFeed};
use slint::{ComponentHandle, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const REACTION_SECONDS: f32 = 4.0;

struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    stop: MenuItem,
    quit: MenuItem,
    live: bool,
}

struct Controller {
    host: Arc<Host>,
    runtime: tokio::runtime::Handle,
    preview: Arc<PreviewFeed>,
    changes: tokio::sync::watch::Receiver<u64>,
    server_error: Option<String>,
    status: HostStatus,
    last_refresh: Instant,
    preview_seq: u64,
    addresses: Vec<LocalAddress>,
    address_index: usize,
    pairing: Option<(PairingPayload, i64)>,
    device_count: usize,
    /// What the Devices page shows. Replacing its model rebuilds every row, which would also reset
    /// a row that is asking "Remove pairing?", so it changes only when the list does.
    devices: Vec<DeviceItem>,
    reaction_started: Option<Instant>,
    toast_until: Option<Instant>,
    pending_config: Option<(i32, i32, Instant)>,
    tray: Option<Tray>,
}

impl Controller {
    fn toast(&mut self, ui: &AppWindow, text: &str, error: bool) {
        let state = ui.global::<AppState>();
        state.set_toast(text.into());
        state.set_toast_error(error);
        state.set_toast_visible(true);
        self.toast_until = Some(Instant::now() + Duration::from_millis(if error { 4500 } else { 2800 }));
    }

    fn refresh(&mut self, ui: &AppWindow) {
        self.status = self.host.status();
        self.last_refresh = Instant::now();
        let status = &self.status;
        let state = ui.global::<AppState>();
        let summary = bridge::summarize(status, self.server_error.as_deref());
        state.set_headline(summary.headline.clone().into());
        state.set_detail(summary.detail.into());
        state.set_badge(summary.badge.into());
        state.set_tone(summary.tone);
        state.set_live(summary.live);
        state.set_streaming(summary.streaming);
        state.set_paused(summary.paused);
        state.set_engine_ok(status.media_available && self.server_error.is_none());
        state.set_engine_status(self.server_error.clone().unwrap_or_else(|| status.media_status.clone()).into());
        state.set_phone_connected(status.connected_device.is_some());
        state.set_has_devices(!status.devices.is_empty());
        let phone =
            status.connected_device.as_ref().and_then(|id| status.devices.iter().find(|d| &d.id == id)).map(|d| d.name.clone()).unwrap_or_default();
        state.set_phone_name(phone.into());

        let readout = bridge::readout(status, summary.streaming);
        state.set_resolution(readout.resolution.into());
        state.set_framerate(readout.framerate.into());
        state.set_bitrate(readout.bitrate.into());
        state.set_latency(readout.processing.into());
        state.set_enhancement(bridge::enhancement_index(status.visuals.enhancement));
        state.set_enhancement_note(bridge::enhancement_note(status, summary.live).into());

        let configuration = status.state.configuration;
        let (lens, quality) = (bridge::lens_index(configuration.camera), bridge::quality_index(configuration.capture.height));
        match self.pending_config {
            Some((l, q, at)) if (l != lens || q != quality) && at.elapsed() < Duration::from_secs(6) && summary.live => {
                state.set_lens(l);
                state.set_quality(q);
                state.set_configuring(true);
            }
            _ => {
                self.pending_config = None;
                state.set_lens(lens);
                state.set_quality(quality);
                state.set_configuring(false);
            }
        }

        let visuals = status.visuals;
        state.set_output_mirror(visuals.output_mirror);
        state.set_preview_mirror(visuals.preview_mirror);
        state.set_reactions_enabled(visuals.reactions_enabled);
        state.set_gestures_enabled(visuals.gestures_enabled);
        state.set_reduced_motion(visuals.reduced_motion);
        ui.global::<Theme>().set_reduce_motion(visuals.reduced_motion);
        state.set_gesture_available(status.gesture_available);
        state.set_port(status.port.to_string().into());
        state.set_fingerprint(bridge::short_fingerprint(&status.fingerprint).into());

        let devices: Vec<DeviceItem> = status
            .devices
            .iter()
            .map(|d| DeviceItem {
                id: d.id.clone().into(),
                name: d.name.clone().into(),
                detail: format!(
                    "{} · paired {}",
                    if d.platform == "ios" { "iPhone" } else { "Android" },
                    d.paired_at.with_timezone(&chrono::Local).format("%b %-d, %Y")
                )
                .into(),
                connected: status.connected_device.as_deref() == Some(d.id.as_str()),
            })
            .collect();
        if devices != self.devices {
            state.set_devices(ModelRc::new(VecModel::from(devices.clone())));
            self.devices = devices;
        }

        // A new pairing completes the Connect flow.
        let count = status.devices.len();
        if count > self.device_count && state.get_page() == 1 {
            self.pairing = None;
            state.set_page(0);
            self.toast(ui, "Phone paired. Start sharing on your phone.", false);
        }
        self.device_count = count;

        if let Some(tray) = &mut self.tray {
            let _ = tray.icon.set_tooltip(Some(format!("Camber · {}", summary.headline.trim_end_matches('.'))));
            tray.stop.set_enabled(summary.live);
            if tray.live != summary.streaming {
                tray.live = summary.streaming;
                if let Ok(icon) = tray_icon::Icon::from_rgba(art::icon_rgba(32, tray.live), 32, 32) {
                    let _ = tray.icon.set_icon(Some(icon));
                }
            }
        }
    }

    fn refresh_addresses(&mut self, ui: &AppWindow) {
        let previous = self.addresses.get(self.address_index).map(|a| a.address);
        self.addresses = network::local_addresses();
        self.address_index = previous.and_then(|p| self.addresses.iter().position(|a| a.address == p)).unwrap_or(0);
        let items: Vec<AddressItem> = self
            .addresses
            .iter()
            .map(|a| AddressItem {
                title: bridge::address_title(a).into(),
                detail: bridge::address_detail(a).into(),
                wifi: a.kind == network::AdapterKind::WiFi,
                warning: a.profile == network::NetworkProfile::Public,
            })
            .collect();
        let state = ui.global::<AppState>();
        state.set_addresses(ModelRc::new(VecModel::from(items)));
        state.set_address_index(self.address_index as i32);
    }

    fn new_pairing(&mut self, ui: &AppWindow) {
        let state = ui.global::<AppState>();
        let Some(address) = self.addresses.get(self.address_index).map(|a| a.address) else {
            self.pairing = None;
            state.set_has_qr(false);
            state.set_pairing_error("Connect this PC to Wi-Fi or Ethernet first.".into());
            return;
        };
        match self.host.create_pairing(address) {
            Ok(payload) => {
                let text = serde_json::to_string(&payload).unwrap_or_default();
                match art::qr_image(&text, 6) {
                    Ok(image) => {
                        let total = (payload.expires_at - chrono::Utc::now()).num_seconds().max(1);
                        state.set_qr(image);
                        state.set_has_qr(true);
                        state.set_pairing_error(SharedString::new());
                        self.pairing = Some((payload, total));
                        self.update_expiry(ui);
                    }
                    Err(error) => state.set_pairing_error(format!("Could not draw the code: {error}").into()),
                }
            }
            Err(error) => {
                self.pairing = None;
                state.set_has_qr(false);
                state.set_pairing_error(error.to_string().into());
            }
        }
    }

    fn update_expiry(&mut self, ui: &AppWindow) {
        let state = ui.global::<AppState>();
        let Some((payload, total)) = &self.pairing else {
            state.set_qr_expiry(SharedString::new());
            state.set_qr_progress(0.0);
            return;
        };
        let remaining = (payload.expires_at - chrono::Utc::now()).num_seconds();
        state.set_qr_expiry(bridge::expiry_label(remaining).into());
        state.set_qr_progress((remaining.max(0) as f32) / (*total as f32));
        if remaining <= 0 && state.get_page() == 1 {
            self.new_pairing(ui);
        }
    }

    fn show_preview(&mut self, ui: &AppWindow) {
        let (sequence, image) = self.preview.latest();
        if sequence == self.preview_seq {
            return;
        }
        self.preview_seq = sequence;
        let state = ui.global::<AppState>();
        let Some(image) = image else {
            state.set_has_preview(false);
            return;
        };
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(image.width, image.height);
        let target = buffer.make_mut_bytes();
        let row = image.width as usize * 4;
        if self.status.visuals.preview_mirror {
            for (dst, src) in target.chunks_exact_mut(row).zip(image.rgba.chunks_exact(row)) {
                for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter().rev()) {
                    d.copy_from_slice(s);
                }
            }
        } else {
            target.copy_from_slice(&image.rgba);
        }
        state.set_preview(slint::Image::from_rgba8(buffer));
        state.set_has_preview(true);
    }

    fn tick(&mut self, ui: &AppWindow) {
        if self.changes.has_changed().unwrap_or(false) {
            self.changes.borrow_and_update();
            self.refresh(ui);
        } else if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            self.refresh(ui);
            self.update_expiry(ui);
        }
        self.show_preview(ui);
        ui.global::<AppState>().set_camera_in_use(self.preview.camera_in_use());

        let state = ui.global::<AppState>();
        if let Some(at) = self.reaction_started {
            let left = 1.0 - at.elapsed().as_secs_f32() / REACTION_SECONDS;
            if left <= 0.0 {
                self.reaction_started = None;
                state.set_reaction_cooldown(0.0);
            } else {
                state.set_reaction_cooldown(left);
            }
        }
        if self.toast_until.is_some_and(|t| Instant::now() >= t) {
            self.toast_until = None;
            state.set_toast_visible(false);
        }
    }

    fn set_visuals(&mut self, change: impl FnOnce(&mut VisualSettings)) {
        let mut visuals = self.status.visuals;
        change(&mut visuals);
        self.status.visuals = visuals;
        let host = self.host.clone();
        self.runtime.spawn(async move {
            if let Err(error) = host.set_visuals(visuals).await {
                tracing::warn!("saving preferences failed: {error:#}");
            }
        });
    }
}

fn show_window(ui: &AppWindow) {
    let _ = ui.show();
    let handle = ui.window().window_handle();
    if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(&handle)
        && let raw_window_handle::RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        system::style_title_bar(win32.hwnd.get());
        // SAFETY: bringing our own window forward.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, SetForegroundWindow, ShowWindow};
            let hwnd = windows::Win32::Foundation::HWND(win32.hwnd.get() as *mut _);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn build_tray() -> Option<Tray> {
    let open = MenuItem::new("Open Camber", true, None);
    let stop = MenuItem::new("Stop sharing", false, None);
    let quit = MenuItem::new("Quit Camber", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &PredefinedMenuItem::separator(), &stop, &PredefinedMenuItem::separator(), &quit]).ok()?;
    let icon = tray_icon::Icon::from_rgba(art::icon_rgba(32, false), 32, 32).ok()?;
    let icon = TrayIconBuilder::new().with_icon(icon).with_tooltip("Camber").with_menu(Box::new(menu)).with_menu_on_left_click(false).build().ok()?;
    Some(Tray { icon, open, stop, quit, live: false })
}

/// Runs a command that Setup or the uninstaller passes and returns its exit code, or `None` to
/// start Camber normally. None of these opens a window or touches pairing data.
fn setup_command(argument: Option<&str>) -> Option<i32> {
    match argument? {
        // Ask this session's Camber to quit; one with an active camera session declines.
        "--shutdown" => Some(system::request_shutdown(Duration::from_secs(10)).exit_code()),
        // Whether Camber, or the earlier C# build, runs on any Windows account.
        "--check-running" => Some(system::check_running()),
        // Remove this user's Camber Camera registration, which otherwise outlives Camber.
        "--remove-camera" => Some(if camber_media::camera::remove_registration().is_ok() { 0 } else { 1 }),
        _ => None,
    }
}

fn main() -> anyhow::Result<()> {
    if let Some(code) = setup_command(std::env::args().nth(1).as_deref()) {
        std::process::exit(code);
    }
    let Some(_instance) = system::claim_instance() else { return Ok(()) };
    graphics::choose_renderer();
    let background = std::env::args().any(|a| a == "--background");

    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("camber-host").enable_all().build()?;
    let (events, events_rx) = tokio::sync::mpsc::unbounded_channel();
    let register_camera = std::env::var("CAMBER_VIRTUAL_CAMERA").map(|v| v != "0").unwrap_or(true);
    let engine = MediaEngine::start(EngineOptions { register_camera, ..EngineOptions::default() }, events);
    let host = Host::new(HostConfig::from_environment(), engine.clone())?;
    let server_error = runtime.block_on(camber_host::start(host.clone(), events_rx)).err().map(|e| format!("{e:#}"));

    let boundary_host = host.clone();
    let ui = AppWindow::new()?;
    let session_window = ui.as_weak();
    system::watch_session(move |event| match event {
        system::SessionEvent::Boundary(reason) => {
            if boundary_host.snapshot().approved {
                boundary_host.privacy_boundary(reason);
            }
        }
        // Without this the window keeps showing what it last drew before the lock (a live
        // preview, say) until something else changes.
        system::SessionEvent::Returned => {
            let _ = session_window.upgrade_in_event_loop(|ui| ui.window().request_redraw());
        }
    });
    ui.set_app_icon(art::icon_image(64));
    ui.global::<AppState>().set_version(env!("CARGO_PKG_VERSION").into());

    let controller = Rc::new(RefCell::new(Controller {
        changes: host.subscribe(),
        host: host.clone(),
        runtime: runtime.handle().clone(),
        preview: engine.preview(),
        server_error,
        status: host.status(),
        last_refresh: Instant::now(),
        preview_seq: 0,
        addresses: Vec::new(),
        address_index: 0,
        pairing: None,
        device_count: 0,
        devices: Vec::new(),
        reaction_started: None,
        toast_until: None,
        pending_config: None,
        tray: build_tray(),
    }));
    {
        let mut c = controller.borrow_mut();
        c.device_count = c.status.devices.len();
        c.refresh(&ui);
    }

    let state = ui.global::<AppState>();
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_navigate(move |page| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<AppState>().set_page(page);
        if page == 1 {
            let mut c = c.borrow_mut();
            c.refresh_addresses(&ui);
            let fresh = c.pairing.as_ref().is_some_and(|(p, _)| (p.expires_at - chrono::Utc::now()).num_seconds() > 20);
            if !fresh {
                c.new_pairing(&ui);
            }
        }
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_refresh_pairing(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        c.refresh_addresses(&ui);
        c.new_pairing(&ui);
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_select_address(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        c.address_index = index.max(0) as usize;
        ui.global::<AppState>().set_address_index(index);
        c.new_pairing(&ui);
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_revoke(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        match c.host.revoke(&id) {
            Ok(()) => c.toast(&ui, "Pairing removed. That phone can no longer connect.", false),
            Err(error) => c.toast(&ui, &format!("Could not remove the pairing: {error}"), true),
        }
        c.refresh(&ui);
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_stop_sharing(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        c.host.stop();
        c.toast(&ui, "Sharing stopped.", false);
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_pause(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        c.host.pause();
        c.toast(&ui, "Paused. Nothing is being shared.", false);
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_request_resume(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        c.host.request_resume();
        c.toast(&ui, "Asked your phone to resume.", false);
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_set_lens(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        let facing = if index == 1 { CameraFacing::Front } else { CameraFacing::Back };
        match c.host.request_configuration(Some(facing), None) {
            Ok(()) => {
                let quality = ui.global::<AppState>().get_quality();
                c.pending_config = Some((index, quality, Instant::now()));
                c.refresh(&ui);
            }
            Err(error) => c.toast(&ui, &error.to_string(), true),
        }
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_set_quality(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        match c.host.request_configuration(None, Some(if index == 0 { 1080 } else { 720 })) {
            Ok(()) => {
                let lens = ui.global::<AppState>().get_lens();
                c.pending_config = Some((lens, index, Instant::now()));
                c.refresh(&ui);
            }
            Err(error) => c.toast(&ui, &error.to_string(), true),
        }
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_set_enhancement(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let c = c.borrow();
        ui.global::<AppState>().set_enhancement(index);
        let host = c.host.clone();
        c.runtime.spawn(async move {
            let _ = host.set_enhancement(bridge::enhancement_mode(index)).await;
        });
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_set_preference(move |name, value| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        let state = ui.global::<AppState>();
        match name.as_str() {
            "outputMirror" => {
                state.set_output_mirror(value);
                c.set_visuals(|v| v.output_mirror = value);
            }
            "previewMirror" => {
                state.set_preview_mirror(value);
                c.set_visuals(|v| v.preview_mirror = value);
                c.preview_seq = 0;
            }
            "reactions" => {
                state.set_reactions_enabled(value);
                c.set_visuals(|v| v.reactions_enabled = value);
            }
            "gestures" => {
                state.set_gestures_enabled(value);
                c.set_visuals(|v| v.gestures_enabled = value);
            }
            "reducedMotion" => {
                state.set_reduced_motion(value);
                ui.global::<Theme>().set_reduce_motion(value);
                c.set_visuals(|v| v.reduced_motion = value);
            }
            _ => {}
        }
    });
    let (weak, c) = (ui.as_weak(), controller.clone());
    state.on_react(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        let Some(kind) = ReactionKind::from_name(&id) else { return };
        match c.host.react(kind) {
            Ok(()) => {
                c.reaction_started = Some(Instant::now());
                let state = ui.global::<AppState>();
                state.set_last_reaction(kind.label().into());
                state.set_reaction_cooldown(1.0);
            }
            Err(message) => c.toast(&ui, message, true),
        }
    });

    // Close hides to the tray; the camera stays ready for the phone.
    ui.window().on_close_requested(|| slint::CloseRequestResponse::HideWindow);

    let weak = ui.as_weak();
    system::on_second_launch(move || {
        let _ = weak.upgrade_in_event_loop(|ui| show_window(&ui));
    });

    // Setup asks Camber to quit before it replaces files. An active camera session is never
    // interrupted: Camber stays, tells Setup, and shows why.
    let quit_declined = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (quit_host, declined) = (host.clone(), quit_declined.clone());
    system::on_quit_request(move || {
        let (host, declined) = (quit_host.clone(), declined.clone());
        let _ = slint::invoke_from_event_loop(move || {
            if host.snapshot().approved {
                system::decline_quit();
                declined.store(true, std::sync::atomic::Ordering::Relaxed);
            } else {
                let _ = slint::quit_event_loop();
            }
        });
    });

    let (weak, c) = (ui.as_weak(), controller.clone());
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = c.borrow_mut();
        if quit_declined.swap(false, std::sync::atomic::Ordering::Relaxed) {
            show_window(&ui);
            c.toast(&ui, "Camber is sharing, so it stayed open for Setup. Stop sharing, then quit Camber.", true);
        }
        c.tick(&ui);
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } | TrayIconEvent::DoubleClick { .. } =
                event
            {
                show_window(&ui);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let Some(tray) = &c.tray else { continue };
            if event.id == *tray.open.id() {
                show_window(&ui);
            } else if event.id == *tray.stop.id() {
                c.host.stop();
            } else if event.id == *tray.quit.id() {
                let _ = slint::quit_event_loop();
            }
        }
    });

    if !background {
        show_window(&ui);
    }
    slint::run_event_loop_until_quit()?;

    drop(timer);
    host.shutdown();
    std::thread::sleep(Duration::from_millis(150));
    engine.shutdown();
    controller.borrow_mut().tray = None;
    runtime.shutdown_timeout(Duration::from_secs(2));
    Ok(())
}

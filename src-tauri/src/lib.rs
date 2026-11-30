//! Material HUD — backend entry point.
//!
//! Threads:
//!   * main (Tauri event loop): windows, tray, global shortcuts, IPC commands
//!   * `metrics` collector: samples sensors every `intervalMs`, emits
//!     `metrics` events and refreshes the tray glyph
//!   * ETW consumer (inside `FpsCollector`): receives Present events
//!   * `pointer`: cursor hover fade + auto level by the foreground window

mod config;
mod metrics;
mod pointer;
mod procs;
mod taskbar;
mod taskbar_layout;
mod tray;
mod update;

use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// WebView2 args for every window (all windows share one browser environment, so they must match).
/// Autoplay: the Pomodoro chime plays in the band window, which never gets a user gesture.
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";

pub struct AppState {
    config: RwLock<Value>,
    config_path: PathBuf,
    interval_ms: AtomicU64,
    adaptive: AtomicBool,
    inspector: Mutex<metrics::ProcessInspector>,
    /// htop manager, created lazily on first use (starts the network ETW session).
    procman: Mutex<Option<procs::ProcessManager>>,
    tray: Mutex<Option<tray::TrayHandles>>,
    shortcuts: Mutex<Vec<(Shortcut, String)>>,
    hotkey_errors: Mutex<Vec<String>>,
    /// Current `set_ignore_cursor_events` state of the overlay (owned by `pointer`).
    ignore_cursor: AtomicBool,
}

// ---------------------------------------------------------------- config

fn apply_config(app: &AppHandle) {
    let state = app.state::<AppState>();
    let cfg = state.config.read().clone();
    let core = config::core(&cfg);
    state.interval_ms.store(core.interval_ms, Ordering::Relaxed);
    state.adaptive.store(core.adaptive_interval, Ordering::Relaxed);

    if let Some(w) = app.get_webview_window("overlay") {
        if !core.overlay_on {
            let _ = w.hide();
        } else {
            let _ = w.show();
        }
        // The pointer thread re-applies hover-fade pass-through within 50 ms.
        state.ignore_cursor.store(core.click_through, Ordering::Relaxed);
        let _ = w.set_ignore_cursor_events(core.click_through);
        if core.layer_desktop {
            let _ = w.set_always_on_top(false);
            let _ = w.set_always_on_bottom(true);
        } else {
            let _ = w.set_always_on_bottom(false);
            let _ = w.set_always_on_top(true);
        }
    }

    // Autostart (HKCU\Software\Microsoft\Windows\CurrentVersion\Run)
    let al = app.autolaunch();
    if al.is_enabled().unwrap_or(false) != core.autostart {
        let _ = if core.autostart { al.enable() } else { al.disable() };
    }

    // Global shortcuts
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut registered = vec![];
    let mut errors = vec![];
    for (action, key) in &core.hotkeys {
        match key.parse::<Shortcut>() {
            Ok(sc) => match gs.register(sc) {
                Ok(_) => registered.push((sc, action.clone())),
                Err(e) => errors.push(format!("{key}: {e}")),
            },
            Err(e) => errors.push(format!("{key}: {e}")),
        }
    }
    *state.shortcuts.lock() = registered;
    *state.hotkey_errors.lock() = errors;

    let mut tray = state.tray.lock();
    if let Some(h) = tray.as_mut() {
        tray::sync_checks(h, &core);
        tray::set_language(h, core.en);
    }
    drop(tray);
    // A skipped version may have changed.
    update::sync_tray(app, &update::state(app));

    if let Some(w) = app.get_webview_window("processes") {
        let _ = w.set_title(processes_title(core.en));
    }
    if let Some(w) = app.get_webview_window("htop") {
        let _ = w.set_title(htop_title(core.en));
    }
    if let Some(w) = app.get_webview_window("planner") {
        let _ = w.set_title(planner_title(core.en));
    }
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.set_title(if core.en { "Material HUD — Settings" } else { "Material HUD — Настройки" });
    }
}

fn ui_en(app: &AppHandle) -> bool {
    config::core(&app.state::<AppState>().config.read()).en
}

fn processes_title(en: bool) -> &'static str {
    if en { "Top processes" } else { "Топ процессов" }
}

fn htop_title(en: bool) -> &'static str {
    if en { "Material HUD — System monitor" } else { "Material HUD — Системный монитор" }
}

fn commit_config(app: &AppHandle, cfg: Value) {
    let state = app.state::<AppState>();
    *state.config.write() = cfg.clone();
    if let Err(e) = config::save(&state.config_path, &cfg) {
        log::error!("saving config: {e}");
    }
    apply_config(app);
    let _ = app.emit("config-changed", cfg);
}

pub(crate) fn mutate_config(app: &AppHandle, f: impl FnOnce(&mut Value)) {
    let mut cfg = app.state::<AppState>().config.read().clone();
    f(&mut cfg);
    commit_config(app, cfg);
}

fn toggle_bool(app: &AppHandle, pointer: &'static str) {
    mutate_config(app, |c| {
        let v = c.pointer(pointer).and_then(Value::as_bool).unwrap_or(false);
        config::set(c, pointer, json!(!v));
    });
}

// ---------------------------------------------------------------- windows

pub fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn open_processes(app: &AppHandle, by: &str) {
    let url = format!("index.html?view=processes&by={by}");
    let win = match app.get_webview_window("processes") {
        Some(w) => {
            let _ = w.emit("processes-sort", by);
            w
        }
        None => match WebviewWindowBuilder::new(app, "processes", WebviewUrl::App(url.into()))
            .additional_browser_args(BROWSER_ARGS)
            .title(processes_title(ui_en(app)))
            .inner_size(400.0, 460.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                log::error!("processes window: {e}");
                return;
            }
        },
    };
    // Place next to the mouse cursor, clamped to the monitor.
    if let (Ok(cursor), Ok(Some(mon))) = (app.cursor_position(), win.current_monitor()) {
        let size = win.outer_size().unwrap_or(tauri::PhysicalSize::new(400, 460));
        let mp = mon.position();
        let ms = mon.size();
        let x = (cursor.x as i32 + 12).min(mp.x + ms.width as i32 - size.width as i32 - 8).max(mp.x);
        let y = (cursor.y as i32 + 12).min(mp.y + ms.height as i32 - size.height as i32 - 8).max(mp.y);
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    let _ = win.show();
    let _ = win.set_focus();
}

fn planner_title(en: bool) -> &'static str {
    if en { "Material HUD — Time, calendar, tasks and Pomodoro" } else { "Material HUD — Время, календарь, задачи и Pomodoro" }
}

/// Window "Time, calendar, notes and Pomodoro" (click on the time block of the band).
pub fn open_planner(app: &AppHandle, tab: Option<&str>) {
    if let Some(w) = app.get_webview_window("planner") {
        if let Some(t) = tab {
            let _ = w.emit("planner-tab", t);
        }
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let url = format!("index.html?view=planner&tab={}", tab.unwrap_or("calendar"));
    match WebviewWindowBuilder::new(app, "planner", WebviewUrl::App(url.into()))
            .additional_browser_args(BROWSER_ARGS)
        .title(planner_title(ui_en(app)))
        .inner_size(1120.0, 760.0)
        .min_inner_size(820.0, 560.0)
        .center()
        .build()
    {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => log::error!("planner window: {e}"),
    }
}

/// The band (capsule on the taskbar) and its hover card. Both are transparent,
/// frameless, non-activating; the `taskbar` thread places them and keeps them above the taskbar (no cross-process owner — see taskbar.rs).
fn build_band_windows(app: &AppHandle) {
    for (label, view) in [("band", "band"), ("preview", "preview"), ("notify", "notify")] {
        if app.get_webview_window(label).is_some() {
            continue;
        }
        let r = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html?view={view}").into()))
            .additional_browser_args(BROWSER_ARGS)
            .title(match label {
                "band" => "Material HUD Taskbar",
                "notify" => "Material HUD Reminders",
                _ => "Material HUD Preview",
            })
            .inner_size(if label == "band" { 320.0 } else { 360.0 }, if label == "band" { 48.0 } else { 300.0 })
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(false)
            .visible(false)
            .build();
        if let Err(e) = r {
            log::error!("{label} window: {e}");
        }
    }
}

/// "System monitor" window: sections per resource (cpu, gpu, ram, net, disk, power) and the
/// process manager (`processes`, the default). The label stays `htop` for capabilities and hotkeys.
pub fn open_htop(app: &AppHandle, tab: Option<&str>) {
    const TABS: [&str; 7] = ["cpu", "gpu", "ram", "net", "disk", "power", "processes"];
    let tab = tab.filter(|t| TABS.contains(t)).unwrap_or("processes");
    if let Some(w) = app.get_webview_window("htop") {
        let _ = w.emit("monitor-tab", tab);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    match WebviewWindowBuilder::new(app, "htop", WebviewUrl::App(format!("index.html?view=htop&tab={tab}").into()))
            .additional_browser_args(BROWSER_ARGS)
        .title(htop_title(ui_en(app)))
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 500.0)
        .center()
        .build()
    {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => log::error!("htop window: {e}"),
    }
}

pub fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "settings" => open_settings(app),
"processes" => open_processes(app, "cpu"),
        "htop" => open_htop(app, None),
        "planner" => open_planner(app, None),
        "admin" => {
            if let Err(e) = relaunch_elevated(app) {
                log::warn!("{e}");
            }
        }
        "taskbar" => toggle_bool(app, "/taskbar/enabled"),
        "floating" => mutate_config(app, |c| {
            let v = c.pointer("/taskbar/floating").and_then(Value::as_bool).unwrap_or(false);
            config::set(c, "/taskbar/floating", json!(!v));
            // Detaching with the overlay switched off would show nothing.
            if !v && c.pointer("/profile/level").and_then(Value::as_u64).unwrap_or(2) == 0 {
                config::set(c, "/profile/level", json!(2));
            }
        }),
        "lock" => toggle_bool(app, "/window/locked"),
        "topmost" => mutate_config(app, |c| {
            let top = c.pointer("/window/layer").and_then(Value::as_str).unwrap_or("top") == "top";
            config::set(c, "/window/layer", json!(if top { "desktop" } else { "top" }));
        }),
        "clickthrough" => toggle_bool(app, "/window/clickThrough"),
        "autostart" => toggle_bool(app, "/system/autostart"),
        "update" => update::open_release(app),
        "quit" => app.exit(0),
        other => {
            if let Some(l) = other.strip_prefix("level:").and_then(|l| l.parse::<u64>().ok()) {
                mutate_config(app, |c| config::set(c, "/profile/level", json!(l)));
            }
        }
    }
}

fn on_hotkey(app: &AppHandle, sc: &Shortcut) {
    let action = app
        .state::<AppState>()
        .shortcuts
        .lock()
        .iter()
        .find(|(s, _)| s == sc)
        .map(|(_, a)| a.clone());
    match action.as_deref() {
        Some("cycleLevel") => mutate_config(app, |c| {
            let l = c.pointer("/profile/level").and_then(Value::as_u64).unwrap_or(0);
            config::set(c, "/profile/level", json!((l + 1) % 5));
        }),
        Some("toggleClickThrough") => toggle_bool(app, "/window/clickThrough"),
        Some("openSettings") => open_settings(app),
        Some("openProcesses") => open_htop(app, None),
        _ => {}
    }
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn get_config(state: tauri::State<AppState>) -> Value {
    state.config.read().clone()
}

#[tauri::command]
fn set_config(app: AppHandle, cfg: Value) {
    commit_config(&app, cfg);
}

#[tauri::command]
fn get_runtime_info(app: AppHandle, state: tauri::State<AppState>) -> Value {
    json!({
        "version": app.package_info().version.to_string(),
        "configPath": state.config_path.to_string_lossy(),
        "hotkeyErrors": *state.hotkey_errors.lock(),
        "autostartEnabled": app.autolaunch().is_enabled().unwrap_or(false),
    })
}

#[tauri::command]
async fn get_top_processes(state: tauri::State<'_, AppState>, by: String, limit: Option<usize>) -> Result<Vec<metrics::model::ProcessInfo>, String> {
    Ok(state.inspector.lock().top(&by, limit.unwrap_or(5)))
}

#[tauri::command]
fn kill_process(state: tauri::State<AppState>, pid: u32) -> Result<(), String> {
    state.inspector.lock().kill(pid)
}

/// Must be async: creating a webview window from a *sync* command deadlocks
/// on Windows (the command runs on the main thread that owns the event loop).
#[tauri::command]
async fn open_window(app: AppHandle, name: String, by: Option<String>) {
    match name.as_str() {
        "settings" => open_settings(&app),
        "processes" => open_processes(&app, by.as_deref().unwrap_or("cpu")),
        "htop" => open_htop(&app, by.as_deref()),
        "planner" => open_planner(&app, by.as_deref()),
        _ => {}
    }
}

// ---- planner data (ported World Clock features: notes, Pomodoro, calendar cache)

/// JSON documents next to config.json; the planner service in the band window owns them.
const STORES: [&str; 3] = ["notes", "pomodoro", "calendar-cache"];

fn store_path(state: &AppState, name: &str) -> Result<PathBuf, String> {
    if !STORES.contains(&name) {
        return Err(format!("Unknown store: {name}"));
    }
    Ok(state.config_path.with_file_name(format!("{name}.json")))
}

#[tauri::command]
fn store_read(state: tauri::State<AppState>, name: String) -> Result<Value, String> {
    let p = store_path(&state, &name)?;
    Ok(std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null))
}

/// Atomic write; every window gets `store-changed` with the new document.
#[tauri::command]
fn store_write(app: AppHandle, state: tauri::State<AppState>, name: String, data: Value) -> Result<(), String> {
    let p = store_path(&state, &name)?;
    config::save(&p, &data).map_err(|e| e.to_string())?;
    let _ = app.emit("store-changed", json!({ "name": name, "data": data }));
    Ok(())
}

/// GET for .ics subscriptions and isdayoff.ru (the WebView cannot: no CORS headers there).
#[tauri::command]
async fn http_get(url: String) -> Result<String, String> {
    let url = if let Some(rest) = url.strip_prefix("webcal://") { format!("https://{rest}") } else { url };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only http(s) links are supported".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let resp = ureq::get(&url).timeout(Duration::from_secs(20)).call().map_err(|e| e.to_string())?;
        let mut body = String::new();
        std::io::Read::read_to_string(&mut std::io::Read::take(resp.into_reader(), 20 * 1024 * 1024), &mut body).map_err(|e| e.to_string())?;
        Ok(body)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- new-version check (update.rs)

#[tauri::command]
fn update_status(app: AppHandle) -> update::UpdateState {
    update::state(&app)
}

/// "Check now": runs off the main thread, the result arrives as `update-state`.
#[tauri::command]
async fn update_check(app: AppHandle) {
    let _ = tauri::async_runtime::spawn_blocking(move || update::check(&app)).await;
}

#[tauri::command]
fn update_dismiss(app: AppHandle) {
    update::dismiss(&app);
}

/// Open the release page in the browser and hide the card.
#[tauri::command]
fn update_open(app: AppHandle) {
    update::open_release(&app);
    update::dismiss(&app);
}

/// Seconds since the last keyboard/mouse input (Pomodoro AFK pause).
#[tauri::command]
fn idle_secs() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut li).as_bool() {
            return 0;
        }
        (GetTickCount().wrapping_sub(li.dwTime) / 1000) as u64
    }
}

/// Open an http(s) link (meeting "Join") in the default browser.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only http(s) links are supported".into());
    }
    unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(url.as_str()), None, None, SW_SHOWNORMAL) };
    Ok(())
}

// ---- taskbar band

#[tauri::command]
fn set_band_size(w: f64, h: f64) {
    taskbar::set_content_size(w, h);
}

#[tauri::command]
fn get_taskbar_state() -> taskbar::TaskbarState {
    taskbar::state()
}

#[tauri::command]
fn place_preview(app: AppHandle, anchor_x: f64, anchor_w: f64, w: f64, h: f64, show: bool) -> Result<(), String> {
    taskbar::place_preview(&app, anchor_x, anchor_w, w, h, show)
}

/// Reminder cards: bottom-right corner of the work area (above the taskbar), shown without focus.
#[tauri::command]
fn place_notify(app: AppHandle, w: f64, h: f64, show: bool) -> Result<(), String> {
    taskbar::place_notify(&app, w, h, show)
}

#[tauri::command]
fn hide_notify(app: AppHandle) {
    taskbar::hide_raw(&app, "notify");
}

/// The real cursor is on the band, on the hover card or in the gap between them.
/// The card asks before hiding: WebView2 sends `mouseleave` also when only the foreground
/// window changes (the auto-hide hold activates the taskbar), not just when the cursor leaves.
#[tauri::command]
fn preview_cursor_inside(app: AppHandle) -> bool {
    taskbar::cursor_held(&app)
}

/// Right-click on the capsule: the same menu as the tray icon, at the cursor.
/// Async command + main thread: a popup menu runs its own message loop.
#[tauri::command]
async fn band_menu(app: AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        taskbar::hide_raw(&a, "preview");
        let menu = a.state::<AppState>().tray.lock().as_ref().map(|h| h.menu.clone());
        if let (Some(menu), Some(win)) = (menu, a.get_webview_window("band")) {
            if let Err(e) = win.popup_menu(&menu) {
                log::warn!("band menu: {e}");
            }
        }
    });
}

#[tauri::command]
fn hide_preview(app: AppHandle) {
    taskbar::hide_raw(&app, "preview");
}

// ---- htop process manager

fn with_pm<R>(state: &AppState, f: impl FnOnce(&mut procs::ProcessManager) -> R) -> R {
    let mut g = state.procman.lock();
    f(g.get_or_insert_with(procs::ProcessManager::new))
}

fn errors_to_result(errs: Vec<(u32, String)>) -> Result<(), String> {
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.iter().map(|(p, e)| format!("PID {p}: {e}")).collect::<Vec<_>>().join("
"))
    }
}

#[tauri::command]
async fn proc_list(state: tauri::State<'_, AppState>) -> Result<procs::ProcList, String> {
    Ok(with_pm(&state, |pm| pm.list()))
}

#[tauri::command]
async fn proc_kill(state: tauri::State<'_, AppState>, pids: Vec<u32>, mode: String) -> Result<(), String> {
    errors_to_result(with_pm(&state, |pm| pm.kill(&pids, &mode)))
}

#[tauri::command]
async fn proc_set_priority(state: tauri::State<'_, AppState>, pids: Vec<u32>, class: String) -> Result<(), String> {
    errors_to_result(with_pm(&state, |pm| pm.set_priority(&pids, &class)))
}

#[tauri::command]
async fn proc_get_affinity(state: tauri::State<'_, AppState>, pid: u32) -> Result<procs::win::Affinity, String> {
    with_pm(&state, |pm| pm.affinity(pid))
}

#[tauri::command]
async fn proc_set_affinity(state: tauri::State<'_, AppState>, pids: Vec<u32>, mask: u64) -> Result<(), String> {
    errors_to_result(with_pm(&state, |pm| pm.set_affinity(&pids, mask)))
}

#[tauri::command]
async fn proc_details(state: tauri::State<'_, AppState>, pid: u32) -> Result<procs::ProcDetails, String> {
    let mut d = with_pm(&state, |pm| pm.details(pid))?;
    // Handle enumeration can block on exotic device objects: run it on a
    // watchdog thread and give up after 4 s instead of freezing the UI.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(procs::win::open_files(pid));
    });
    match rx.recv_timeout(Duration::from_secs(4)) {
        Ok(Ok(f)) => d.files = f,
        Ok(Err(e)) => d.files_error = Some(e),
        Err(_) => d.files_error = Some("Timed out while enumerating handles".into()),
    }
    Ok(d)
}

#[tauri::command]
fn export_config(state: tauri::State<AppState>, path: String) -> Result<(), String> {
    let cfg = state.config.read().clone();
    std::fs::write(path, serde_json::to_vec_pretty(&cfg).unwrap()).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_config(app: AppHandle, path: String) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {e}"))?;
    if !v.is_object() {
        return Err("Config must be a JSON object".into());
    }
    commit_config(&app, v.clone());
    Ok(v)
}

/// Native DWM acrylic behind the overlay — CSS backdrop-filter cannot see
/// the desktop pixels behind a transparent WebView, the compositor can.
#[tauri::command]
fn set_overlay_effect(app: AppHandle, enabled: bool, color: Option<[u8; 4]>) {
    use tauri::window::{Color, Effect, EffectsBuilder};
    if let Some(w) = app.get_webview_window("overlay") {
        if enabled {
            let [r, g, b, a] = color.unwrap_or([20, 20, 24, 120]);
            let _ = w.set_effects(EffectsBuilder::new().effect(Effect::Acrylic).color(Color(r, g, b, a)).build());
        } else {
            let _ = w.set_effects(None);
        }
    }
}

/// Move + resize the overlay in one SetWindowPos call (physical pixels), so the
/// window never shows an intermediate frame with the new size at the old spot.
#[tauri::command]
fn set_overlay_bounds(app: AppHandle, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER, SWP_NOOWNERZORDER};
    let win = app.get_webview_window("overlay").ok_or("no overlay")?;
    let raw = win.hwnd().map_err(|e| e.to_string())?.0 as *mut core::ffi::c_void;
    unsafe { SetWindowPos(HWND(raw), None, x, y, w.max(1), h.max(1), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER) }
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_aida(state: tauri::State<AppState>) -> Result<(), String> {
    let core = config::core(&state.config.read());
    metrics::aida::launch(&core.aida_path)
}

#[tauri::command]
fn aida_running() -> bool {
    metrics::aida::running()
}

/// Start AIDA64 a few seconds after launch if enabled and it isn't running yet.
fn autostart_aida(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        let core = config::core(&app.state::<AppState>().config.read());
        if core.aida_autostart && metrics::aida::resolve(&core.aida_path).is_some() && !metrics::aida::running() {
            if let Err(e) = metrics::aida::launch(&core.aida_path) {
                log::warn!("{e}");
            }
        }
    });
}

/// Relaunch elevated (UAC prompt) — needed for ETW FPS, per-process traffic, compressed memory.
/// The new process gets `--elevated` and waits for this one to exit (see `wait_previous_instance`),
/// otherwise the single-instance guard would close it right away.
pub fn relaunch_elevated(app: &AppHandle) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let r = unsafe {
        ShellExecuteW(None, &HSTRING::from("runas"), &HSTRING::from(exe.as_os_str()), &HSTRING::from("--elevated"), None, SW_SHOWNORMAL)
    };
    if r.0 as isize <= 32 {
        return Err("Elevation was cancelled".into());
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn relaunch_as_admin(app: AppHandle) -> Result<(), String> {
    relaunch_elevated(&app)
}

#[tauri::command]
fn is_elevated() -> bool {
    metrics::is_elevated()
}

/// `--elevated` start: wait (up to 6 s) until the previous, non-elevated instance has exited.
fn wait_previous_instance() {
    if !std::env::args().any(|a| a == "--elevated") {
        return;
    }
    let me = std::process::id();
    let Some(name) = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_owned())) else { return };
    for _ in 0..60 {
        let Ok(mut sys) = sysinfo::System::new() else { return };
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        if !sys.processes().values().any(|p| p.pid().as_u32() != me && p.name() == name.as_os_str()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------- collector

fn spawn_collector(app: AppHandle) {
    std::thread::Builder::new()
        .name("metrics".into())
        .spawn(move || {
            let mut c = metrics::Collector::new();
            loop {
                let started = Instant::now();
                let state = app.state::<AppState>();
                let mut interval = state.interval_ms.load(Ordering::Relaxed);
                let m = c.collect(interval);
                // Adaptive mode: 250 ms while a game is presenting frames.
                if state.adaptive.load(Ordering::Relaxed) && m.fps.pid.is_some() {
                    interval = interval.min(250);
                }
                let _ = app.emit("metrics", &m);
                {
                    let cfg = state.config.read();
                    let metric = cfg.pointer("/system/trayMetric").and_then(Value::as_str).unwrap_or("cpuTemp").to_string();
                    let warn = cfg.pointer("/thresholds/tempWarn").and_then(Value::as_f64).unwrap_or(75.0) as f32;
                    let crit = cfg.pointer("/thresholds/tempCrit").and_then(Value::as_f64).unwrap_or(90.0) as f32;
                    drop(cfg);
                    // Tray calls block until the main thread runs them; doing that while holding the
                    // `tray` lock deadlocks with the main thread waiting for the same lock (apply_config).
                    // So the update runs on the main thread itself, posted without waiting.
                    let (a, m) = (app.clone(), m.clone());
                    let _ = app.run_on_main_thread(move || {
                        if let Some(h) = a.state::<AppState>().tray.lock().as_mut() {
                            tray::update(h, &m, &metric, warn, crit);
                        }
                    });
                }
                let spent = started.elapsed();
                std::thread::sleep(Duration::from_millis(interval).saturating_sub(spent));
            }
        })
        .expect("spawn metrics thread");
}

// ---------------------------------------------------------------- entry

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    wait_previous_instance();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_settings(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--autostart"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, sc, ev| {
                    if ev.state() == ShortcutState::Pressed {
                        on_hotkey(app, sc);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let config_path = dir.join("config.json");
            let cfg = config::load(&config_path);
            let core = config::core(&cfg);
            app.manage(AppState {
                config: RwLock::new(cfg),
                config_path,
                interval_ms: AtomicU64::new(core.interval_ms),
                adaptive: AtomicBool::new(core.adaptive_interval),
                inspector: Mutex::new(metrics::ProcessInspector::new()),
                procman: Mutex::new(None),
                tray: Mutex::new(None),
                shortcuts: Mutex::new(vec![]),
                hotkey_errors: Mutex::new(vec![]),
                ignore_cursor: AtomicBool::new(core.click_through),
            });
            let handle = app.handle().clone();
            let t = tray::build(&handle, &core)?;
            *app.state::<AppState>().tray.lock() = Some(t);

            // Settings window: closing hides it, the app lives in the tray.
            if let Some(w) = app.get_webview_window("settings") {
                let w2 = w.clone();
                w.on_window_event(move |e| {
                    if let WindowEvent::CloseRequested { api, .. } = e {
                        api.prevent_close();
                        let _ = w2.hide();
                    }
                });
                let first_run = !app.state::<AppState>().config_path.exists();
                let autostarted = std::env::args().any(|a| a == "--autostart");
                if first_run && !autostarted {
                    let _ = w.show();
                }
            }
            build_band_windows(&handle);
            apply_config(&handle);
            pointer::spawn(handle.clone());
            taskbar::spawn(handle.clone());
            taskbar_layout::spawn();
            autostart_aida(handle.clone());
            update::spawn(handle.clone());
            spawn_collector(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_config,
            get_runtime_info,
            get_top_processes,
            kill_process,
            open_window,
            export_config,
            import_config,
            relaunch_as_admin,
            launch_aida,
            aida_running,
            set_overlay_effect,
            set_overlay_bounds,
            proc_list,
            proc_kill,
            proc_set_priority,
            proc_get_affinity,
            proc_set_affinity,
            proc_details,
            set_band_size,
            get_taskbar_state,
            place_preview,
            hide_preview,
            band_menu,
            preview_cursor_inside,
            place_notify,
            hide_notify,
            store_read,
            store_write,
            http_get,
            idle_secs,
            open_url,
            is_elevated,
            update_status,
            update_check,
            update_dismiss,
            update_open
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // Keep running in the tray when every window is hidden/closed.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                api.prevent_exit();
            }
        });
}

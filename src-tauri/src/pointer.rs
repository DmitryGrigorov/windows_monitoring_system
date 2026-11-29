//! Cursor and foreground-window watcher (thread `pointer`, 50 ms tick).
//!
//! * Hover fade. Tauri's `set_ignore_cursor_events` has no "forward" mode, so a
//!   click-through window stops seeing the mouse. Instead we compare
//!   `GetCursorPos` with the overlay rect ourselves:
//!   - "ghost": under the cursor the overlay fades, clicks still hit it;
//!   - "fade":  under the cursor the overlay fades AND clicks pass through.
//!   Holding Ctrl (or keeping the left button down during a drag) makes the
//!   overlay solid and interactive again. The frontend gets `overlay-hover`.
//! * Auto level. Every 400 ms the foreground window is classified as desktop
//!   or app; after two equal samples the overlay switches to the configured
//!   desktop / app level.

use crate::AppState;
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible};

/// Shell windows that must not trigger a switch (taskbar, Start, Alt+Tab, tray popups, menus).
const SHELL_CLASSES: [&str; 11] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TaskListThumbnailWnd",
    "Xaml_WindowedPopupClass",
    "#32768",
];
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

fn overlay_rect(app: &AppHandle) -> Option<RECT> {
    let w = app.get_webview_window("overlay")?;
    let h = HWND(w.hwnd().ok()?.0 as *mut core::ffi::c_void);
    let mut r = RECT::default();
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        GetWindowRect(h, &mut r).ok()?;
    }
    Some(r)
}

fn overlaps(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Desktop,
    App,
}

/// `None` — ignore this sample (our own window, shell UI, nothing focused).
fn classify(trigger_covered: bool, full: Option<RECT>) -> Option<Place> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let mut buf = [0u16; 128];
        let n = GetClassNameW(fg, &mut buf) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        if SHELL_CLASSES.contains(&class.as_str()) {
            return None;
        }
        if DESKTOP_CLASSES.contains(&class.as_str()) {
            return Some(Place::Desktop);
        }
        if trigger_covered {
            // Test against the overlay's *desktop-level* bounds: the app-level
            // overlay is smaller and would stop overlapping, causing flip-flop.
            let Some(full) = full else { return Some(Place::App) };
            let mut r = RECT::default();
            GetWindowRect(fg, &mut r).ok()?;
            return Some(if overlaps(&r, &full) { Place::App } else { Place::Desktop });
        }
        Some(Place::App)
    }
}

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("pointer".into())
        .spawn(move || {
            let mut faded = false;
            let mut interactive = false;
            let mut tick = 0u64;
            let mut candidate: Option<Place> = None;
            let mut full_rect: Option<RECT> = None;
            loop {
                std::thread::sleep(Duration::from_millis(50));
                tick += 1;
                let state = app.state::<AppState>();
                let core = crate::config::core(&state.config.read());
                let rect = if core.overlay_on { overlay_rect(&app) } else { None };

                // ---- hover fade
                let mut pt = POINT::default();
                let inside = match rect {
                    Some(r) if unsafe { GetCursorPos(&mut pt) }.is_ok() => pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom,
                    _ => false,
                };
                let mode = core.hover_mode.as_str();
                let active = mode == "ghost" || mode == "fade";
                // Ctrl unlocks; an ongoing drag stays interactive until the button is released.
                let now_interactive = active && inside && (down(VK_CONTROL.0) || (interactive && down(VK_LBUTTON.0)));
                let now_faded = active && inside && !now_interactive;
                if now_faded != faded || now_interactive != interactive {
                    faded = now_faded;
                    interactive = now_interactive;
                    let _ = app.emit("overlay-hover", json!({ "faded": faded, "interactive": interactive }));
                }
                let want_ignore = core.click_through || (mode == "fade" && faded);
                if state.ignore_cursor.swap(want_ignore, Ordering::Relaxed) != want_ignore {
                    if let Some(w) = app.get_webview_window("overlay") {
                        let _ = w.set_ignore_cursor_events(want_ignore);
                    }
                }

                // ---- auto level by the foreground window
                if !core.auto_switch || !core.overlay_on {
                    candidate = None;
                    continue;
                }
                if core.level == core.auto_desktop_level {
                    if let Some(r) = rect {
                        full_rect = Some(r);
                    }
                }
                if tick % 8 != 0 {
                    continue;
                }
                let Some(place) = classify(core.auto_trigger == "covered", full_rect) else { continue };
                let target = if place == Place::Desktop { core.auto_desktop_level } else { core.auto_app_level };
                if target == core.level {
                    candidate = None;
                } else if candidate == Some(place) {
                    candidate = None;
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        crate::mutate_config(&a, |c| crate::config::set(c, "/profile/level", json!(target)));
                    });
                } else {
                    candidate = Some(place);
                }
            }
        })
        .expect("spawn pointer thread");
}

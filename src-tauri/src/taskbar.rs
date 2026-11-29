//! Taskbar band: the `band` window sits in the free space of the Windows taskbar
//! (thread `taskbar`, 250 ms tick), the `preview` window is the hover card above it.
//!
//! How it is attached:
//! * The band is a normal top-level, topmost, non-activating tool window of our own
//!   process. It is deliberately NOT owned by (or parented to) `Shell_TrayWnd`: a
//!   cross-process owner/parent attaches the input queues of explorer.exe and this app,
//!   so a `SetWindowPos` on the band could wait for explorer while explorer waited for
//!   us; both hung (WER `AppHangXProcB1`, the taskbar froze, Windows closed the app).
//!   Clicking the (topmost) taskbar may lift it above the band; a fast check (50 ms)
//!   notices that and raises the band again with an asynchronous `SetWindowPos`.
//! * Every window call from this thread is asynchronous (`SWP_ASYNCWINDOWPOS`,
//!   `ShowWindowAsync`), so the thread never waits for the UI thread.
//! * Geometry: the taskbar rect, the notification area (`TrayNotifyWnd`) and the
//!   monitor are re-read every tick. Placement `auto` uses the left edge when the
//!   Windows 11 taskbar is centered (`TaskbarAl`), otherwise the spot left of the tray.
//! * DPI: `GetDpiForWindow(Shell_TrayWnd)`; the band height equals the taskbar
//!   thickness (40/48 px at 100 % and so on).
//! * `explorer.exe` restart: the taskbar HWND changes; the next tick finds the new
//!   one and re-owns the band. While there is no taskbar the band is hidden.
//! * Hidden while the taskbar auto-hides or a full-screen app / presentation runs
//!   (`SHQueryUserNotificationState`).
//! * Auto-hide + open hover card: Explorer slides the taskbar away as soon as the cursor
//!   leaves it (also onto the card above it), and an owner window does not stop that.
//!   Explorer does keep the taskbar shown while it is the foreground window (as after
//!   Win+T), so while a card is open the taskbar is made foreground; when the card closes
//!   the previous foreground window gets the focus back (`TaskbarFocusHold`).
//! * Theme: `SystemUsesLightTheme` (taskbar theme), `ColorPrevalence` + `AccentColor`
//!   (accent colour on the taskbar) — sent to the frontend as `taskbar-state`.

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, SendInput, INPUT, INPUT_MOUSE, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{SHAppBarMessage, SHQueryUserNotificationState, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, GetWindow, IsWindow, SetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, GWLP_HWNDPARENT, GW_HWNDPREV, GWL_EXSTYLE,
    HWND_TOPMOST, SET_WINDOW_POS_FLAGS, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Serialize, PartialEq, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarState {
    /// A taskbar exists (false while explorer.exe restarts).
    pub found: bool,
    /// "bottom" | "top" | "left" | "right"
    pub edge: String,
    /// Monitor scale (DPI / 96).
    pub scale: f64,
    /// Taskbar thickness in CSS px.
    pub thickness: f64,
    /// Taskbar uses the light theme.
    pub light: bool,
    /// "#RRGGBB" when "Show accent colour on Start and taskbar" is on.
    pub accent: Option<String>,
    pub win11: bool,
    pub centered: bool,
    /// The band is shown (taskbar visible, no full-screen app, band enabled).
    pub visible: bool,
    /// Resolved placement: "left" | "tray".
    pub placement: String,
    /// The auto-hidden taskbar slid away, but the band stays because the cursor is on it or on
    /// its hover card; the band then paints its own backdrop.
    pub held: bool,
}

#[derive(Default)]
struct Shared {
    /// Band content size in CSS px, reported by the frontend.
    content: (f64, f64),
    state: TaskbarState,
    /// Band rect in physical px (for the hover card).
    band: RECT,
    taskbar: RECT,
    work: RECT,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g = SHARED.lock();
    f(g.get_or_insert_with(Shared::default))
}

pub fn state() -> TaskbarState {
    with(|s| s.state.clone())
}

pub fn set_content_size(w: f64, h: f64) {
    with(|s| s.content = (w.max(1.0), h.max(1.0)));
}

fn hwnd_of(w: &WebviewWindow) -> Option<HWND> {
    Some(HWND(w.hwnd().ok()?.0 as *mut core::ffi::c_void))
}

// ---------------------------------------------------------------- registry

fn reg_dword(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(root, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut size)) };
    r.is_ok().then_some(v)
}

fn reg_string(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 64];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    if r.is_err() {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

struct Theme {
    light: bool,
    accent: Option<String>,
    win11: bool,
    centered: bool,
}

fn read_theme() -> Theme {
    let personalize = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let light = reg_dword(HKEY_CURRENT_USER, personalize, w!("SystemUsesLightTheme")).unwrap_or(0) == 1;
    let prevalence = reg_dword(HKEY_CURRENT_USER, personalize, w!("ColorPrevalence")).unwrap_or(0) == 1;
    // AccentColor is stored as 0xAABBGGRR.
    let accent = if prevalence {
        reg_dword(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).map(|c| format!("#{:02X}{:02X}{:02X}", c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF))
    } else {
        None
    };
    let build = reg_string(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"))
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let win11 = build >= 22000;
    // TaskbarAl: 0 — left, 1 (or missing on Windows 11) — centered.
    let al = reg_dword(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), w!("TaskbarAl"));
    let centered = win11 && al.unwrap_or(1) == 1;
    Theme { light, accent, win11, centered }
}

// ---------------------------------------------------------------- geometry

fn rect_of(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    Some(r)
}

fn fullscreen_app() -> bool {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) => s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE,
        Err(_) => false,
    }
}

fn autohide() -> bool {
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    let st = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
    st & ABS_AUTOHIDE != 0
}

/// Make the window a non-activating tool window without any owner (see the module note:
/// a cross-process owner deadlocks with explorer.exe). Also drops an owner left by older versions.
fn attach(win: HWND) {
    unsafe {
        if GetWindowLongPtrW(win, GWLP_HWNDPARENT) != 0 {
            SetWindowLongPtrW(win, GWLP_HWNDPARENT, 0);
        }
        let ex = GetWindowLongPtrW(win, GWL_EXSTYLE);
        let want = ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize;
        if ex != want {
            SetWindowLongPtrW(win, GWL_EXSTYLE, want);
        }
    }
}

/// The taskbar is above `win` in z-order (it lifts itself when clicked).
fn covered_by(win: HWND, taskbar: HWND) -> bool {
    let mut h = win;
    for _ in 0..256 {
        match unsafe { GetWindow(h, GW_HWNDPREV) } {
            Ok(p) if !p.0.is_null() => {
                if p == taskbar {
                    return true;
                }
                h = p;
            }
            _ => return false,
        }
    }
    false
}

/// Raise to the top of the topmost band without waiting for the window's thread.
fn raise(win: HWND) {
    unsafe {
        let _ = SetWindowPos(win, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
    }
}

/// The cursor is on the band, on the visible hover card or in the gap between them (the strip
/// under/over the card that leads to the band), each with a margin of 8 CSS px. Not the whole
/// bounding box: the band is wide, and the empty space beside the card must not keep it open.
fn cursor_in_hold_area(app: &AppHandle, band: RECT, scale: f64) -> bool {
    if band.right <= band.left {
        return false;
    }
    let m = (8.0 * scale) as i32;
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    let inside = |r: RECT| pt.x >= r.left - m && pt.x < r.right + m && pt.y >= r.top - m && pt.y < r.bottom + m;
    if inside(band) {
        return true;
    }
    let Some(card) = app.get_webview_window("preview").and_then(|w| hwnd_of(&w)).filter(|p| unsafe { IsWindowVisible(*p) }.as_bool()).and_then(rect_of) else {
        return false;
    };
    // Gap: the strip between the card and the band, as wide (or tall) as the card.
    let gap = if card.bottom <= band.top {
        RECT { left: card.left, top: card.bottom, right: card.right, bottom: band.top } // card above (bottom taskbar)
    } else if card.top >= band.bottom {
        RECT { left: card.left, top: band.bottom, right: card.right, bottom: card.top } // card below (top taskbar)
    } else if card.left >= band.right {
        RECT { left: band.right, top: card.top, right: card.left, bottom: card.bottom } // card right of a left taskbar
    } else {
        RECT { left: card.right, top: card.top, right: band.left, bottom: card.bottom } // card left of a right taskbar
    };
    inside(card) || (gap.right > gap.left && gap.bottom > gap.top && inside(gap))
}

/// Keeps an auto-hidden taskbar shown while the hover card is open by making the taskbar
/// the foreground window, and gives the focus back when the card closes.
#[derive(Default)]
struct TaskbarFocusHold {
    /// Foreground window before the hold (raw HWND); `Some(0)` — nothing to give back.
    prev: Option<isize>,
    /// Last foreground window that was a real one: not the taskbar and not our band / card. A click on
    /// the band can make the band itself foreground (when our own window was active); giving the focus
    /// "back" to it left the taskbar foreground, so it never auto-hid again.
    last_real: isize,
}

/// Our own non-activating tool windows (band, card, reminders).
fn is_own_tool_window(h: HWND) -> bool {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid == std::process::id() && GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize != 0
    }
}

/// `SetForegroundWindow` with the foreground lock lifted: an empty mouse input from this
/// process (as PowerToys does) makes it the last input source, which Windows requires.
fn set_foreground(h: HWND) -> bool {
    unsafe {
        if SetForegroundWindow(h).as_bool() {
            return true;
        }
        let input = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        SetForegroundWindow(h).as_bool()
    }
}

impl TaskbarFocusHold {
    fn update(&mut self, want: bool, taskbar: HWND) {
        unsafe {
            if self.prev.is_none() {
                let fg = GetForegroundWindow();
                if !fg.0.is_null() && fg != taskbar && !is_own_tool_window(fg) {
                    self.last_real = fg.0 as isize;
                }
            }
            match (want, self.prev) {
                (true, None) => {
                    let fg = GetForegroundWindow();
                    let back = if fg == taskbar || is_own_tool_window(fg) { self.last_real } else { fg.0 as isize };
                    if fg == taskbar {
                        self.prev = Some(back);
                    } else if set_foreground(taskbar) {
                        self.prev = Some(back);
                    } else {
                        // Do not retry every 50 ms; the band's own hold still applies.
                        self.prev = Some(0);
                    }
                }
                (false, Some(prev)) => {
                    self.prev = None;
                    let prev = HWND(prev as *mut _);
                    // Only if the user has not moved the focus elsewhere meanwhile.
                    if !prev.0.is_null() && GetForegroundWindow() == taskbar && IsWindow(Some(prev)).as_bool() {
                        set_foreground(prev);
                    }
                }
                _ => {}
            }
        }
    }
}

struct Opts {
    enabled: bool,
    position: String,
    offset: f64,
}

fn opts(cfg: &Value) -> Opts {
    Opts {
        enabled: cfg.pointer("/taskbar/enabled").and_then(Value::as_bool).unwrap_or(true),
        position: cfg.pointer("/taskbar/position").and_then(Value::as_str).unwrap_or("auto").to_string(),
        offset: cfg.pointer("/taskbar/offset").and_then(Value::as_f64).unwrap_or(8.0),
    }
}

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("taskbar".into())
        .spawn(move || {
            let mut tick = 0u64;
            let mut theme = read_theme();
            let mut last_rect = RECT::default();
            let mut was_shown = false;
            // Last known band / taskbar for the fast z-order check (raw handle values).
            let mut watch: Option<(isize, isize)> = None;
            // Auto-hide hold while the hover card is open; checked every 50 ms (the taskbar starts
            // sliding away ~0.5 s after the cursor leaves it).
            let mut focus_hold = TaskbarFocusHold::default();
            let mut hold_ctx: Option<(isize, isize)> = None; // (preview, taskbar) when auto-hide is on
            // Auto-hide: the taskbar rect at the last full tick. When it moves (slides in or out) the
            // next full tick runs at once, so the band follows within 50 ms instead of up to 250 ms
            // (the lag showed as flicker: an empty taskbar, then the band popping in, and the reverse).
            let mut slide_watch: Option<(isize, RECT)> = None;
            loop {
                // 5 x 50 ms: between full ticks only check that the taskbar has not covered the band.
                // With auto-hide the slide is watched every 16 ms (one frame), otherwise every 50 ms.
                let (steps, step_ms) = if slide_watch.is_some() { (15, 16) } else { (5, 50) };
                for _ in 0..steps {
                    std::thread::sleep(Duration::from_millis(step_ms));
                    if let Some((t, r)) = slide_watch {
                        if rect_of(HWND(t as *mut _)).is_some_and(|now| now != r) {
                            break;
                        }
                    }
                    if let Some((b, t)) = watch {
                        let (b, t) = (HWND(b as *mut _), HWND(t as *mut _));
                        if covered_by(b, t) {
                            raise(b);
                        }
                    }
                    if let Some((p, t)) = hold_ctx {
                        let open = unsafe { IsWindowVisible(HWND(p as *mut _)) }.as_bool();
                        focus_hold.update(open, HWND(t as *mut _));
                    } else {
                        focus_hold.update(false, HWND::default());
                    }
                }
                tick += 1;
                if tick % 8 == 0 {
                    theme = read_theme();
                }
                let o = opts(&app.state::<crate::AppState>().config.read());
                let Some(band) = app.get_webview_window("band").and_then(|w| hwnd_of(&w)) else { continue };
                let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok().filter(|h| !h.0.is_null());

                let mut st = TaskbarState {
                    found: taskbar.is_some(),
                    light: theme.light,
                    accent: theme.accent.clone(),
                    win11: theme.win11,
                    centered: theme.centered,
                    scale: 1.0,
                    edge: "bottom".into(),
                    ..Default::default()
                };
                let mut target: Option<RECT> = None;
                let mut held = false;
                hold_ctx = None;
                slide_watch = None;

                if let (true, Some(tb)) = (o.enabled, taskbar) {
                    if let Some(r) = rect_of(tb) {
                        let mon = unsafe { MonitorFromWindow(tb, MONITOR_DEFAULTTOPRIMARY) };
                        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                        let _ = unsafe { GetMonitorInfoW(mon, &mut mi) };
                        let m = mi.rcMonitor;
                        let scale = (unsafe { GetDpiForWindow(tb) } as f64 / 96.0).max(1.0);
                        let horizontal = (r.right - r.left) >= (r.bottom - r.top);
                        st.edge = if horizontal {
                            if r.top <= m.top + 2 && r.bottom < m.bottom - 2 { "top" } else { "bottom" }
                        } else if r.left <= m.left + 2 {
                            "left"
                        } else {
                            "right"
                        }
                        .into();
                        st.scale = scale;
                        let thick = if horizontal { r.bottom - r.top } else { r.right - r.left };
                        st.thickness = thick as f64 / scale;
                        // Visible part of the taskbar inside the monitor (auto-hidden ≈ 2 px).
                        let inside = if horizontal { r.bottom.min(m.bottom) - r.top.max(m.top) } else { r.right.min(m.right) - r.left.max(m.left) };
                        let auto = autohide();
                        // Hide at the first pixel of the slide: the band sits above the taskbar (it is not part of
                        // it), so riding a half-hidden taskbar looked like a widget floating over the desktop.
                        let slid_away = auto && inside < thick - 1;
                        let hard_hidden = !unsafe { IsWindowVisible(tb) }.as_bool() || fullscreen_app();
                        // Auto-hide: Explorer hides the taskbar as soon as the cursor leaves it, also when it
                        // moves up onto the hover card. While the cursor is on the band, on the card or in the
                        // gap between them, keep both where they were (the band draws its own backdrop).
                        // Only with an open card (normally the focus hold keeps the taskbar up then). Without one,
                        // holding the band near the cursor left it hanging over the desktop as the taskbar slid away.
                        let card_open = app.get_webview_window("preview").and_then(|w| hwnd_of(&w)).is_some_and(|p| unsafe { IsWindowVisible(p) }.as_bool());
                        // Explorer treats the cursor on our band as "left the taskbar" and slides it away; while the
                        // cursor is exactly on the band (no margin) the band stays so its values remain readable.
                        let on_band = was_shown && cursor_on(last_rect);
                        held = slid_away && !hard_hidden && was_shown && (on_band || (card_open && cursor_in_hold_area(&app, last_rect, scale)));
                        let hidden = hard_hidden || (slid_away && !held);
                        // Real alignment from the Start button's position when known.
                        let lay = crate::taskbar_layout::current();
                        if let (true, Some(sx)) = (horizontal, lay.start) {
                            st.centered = sx - r.left > (200.0 * scale) as i32;
                        }
                        let centered = st.centered;
                        st.placement = match o.position.as_str() {
                            "left" => "left",
                            "tray" => "tray",
                            _ if centered => "left",
                            _ => "tray",
                        }
                        .into();
                        // Place the band where the taskbar is when fully shown, so it does not ride the
                        // auto-hide slide (the taskbar rect moves off-screen while it hides).
                        let (dx, dy) = if horizontal {
                            (0, if st.edge == "top" { (m.top - r.top).max(0) } else { (m.bottom - r.bottom).min(0) })
                        } else if st.edge == "left" {
                            ((m.left - r.left).max(0), 0)
                        } else {
                            ((m.right - r.right).min(0), 0)
                        };
                        let r = RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
                        let tray = unsafe { FindWindowExW(Some(tb), None, w!("TrayNotifyWnd"), PCWSTR::null()) }.ok().and_then(rect_of);
                        let (cw, ch) = with(|s| s.content);
                        let off = (o.offset * scale).round() as i32;
                        let rect = if horizontal {
                            let w = ((cw.max(40.0)) * scale).ceil() as i32;
                            let fallback = if st.placement == "left" {
                                r.left + off
                            } else {
                                tray.map(|t| t.left).unwrap_or(r.right) - w - off
                            };
                            // Real free space from UI Automation (taskbar_layout): never over Start, Search,
                            // Task View, Widgets, app buttons or the tray, whatever the alignment.
                            let x = crate::taskbar_layout::place(&lay, r.left, r.right, w, off, st.placement == "left").unwrap_or(fallback);
                            RECT { left: x, top: r.top, right: x + w, bottom: r.bottom }
                        } else {
                            let h = ((ch.max(40.0)) * scale).ceil() as i32;
                            let y = if st.placement == "left" { r.top + off } else { tray.map(|t| t.top).unwrap_or(r.bottom) - h - off };
                            RECT { left: r.left, top: y, right: r.right, bottom: y + h }
                        };
                        with(|s| {
                            s.taskbar = r;
                            s.work = mi.rcWork;
                            s.band = rect;
                        });
                        if !hidden {
                            target = Some(rect);
                        }
                        // Keep the hover card and reminder cards above the taskbar as well.
                        for label in ["preview", "notify"] {
                            if let Some(p) = app.get_webview_window(label).and_then(|w| hwnd_of(&w)) {
                                attach(p);
                                if unsafe { IsWindowVisible(p) }.as_bool() && covered_by(p, tb) {
                                    raise(p);
                                }
                            }
                        }
                        attach(band);
                        if auto {
                            slide_watch = rect_of(tb).map(|r| (tb.0 as isize, r));
                        }
                        hold_ctx = if auto && !hard_hidden {
                            app.get_webview_window("preview").and_then(|w| hwnd_of(&w)).map(|p| (p.0 as isize, tb.0 as isize))
                        } else {
                            None
                        };
                    }
                }

                match target {
                    Some(r) => {
                        st.visible = true;
                        st.held = held;
                        unsafe {
                            if r != last_rect || !was_shown {
                                let _ = SetWindowPos(band, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS);
                                last_rect = r;
                            } else if tick % 8 == 0 {
                                // Re-assert z-order now and then (other topmost windows, Start menu).
                                raise(band);
                            }
                            if !was_shown {
                                let _ = ShowWindowAsync(band, SW_SHOWNOACTIVATE);
                            }
                        }
                        was_shown = true;
                        watch = taskbar.map(|t| (band.0 as isize, t.0 as isize));
                    }
                    None => {
                        watch = None;
                        if was_shown {
                            unsafe {
                                let _ = ShowWindowAsync(band, SW_HIDE);
                            }
                            hide_raw(&app, "preview");
                            was_shown = false;
                        }
                    }
                }

                // Hover card watchdog: WebView2 does not always get `mouseleave` when the cursor leaves a
                // non-activating window quickly, and a forgotten card (even transparent parts of it) would
                // swallow clicks on whatever is behind it. Every tick: cursor outside band and card → leave.
                if let Some(pw) = app.get_webview_window("preview").and_then(|w| hwnd_of(&w)) {
                    if unsafe { IsWindowVisible(pw) }.as_bool() {
                        let mut pt = POINT::default();
                        let band_r = rect_of(band).unwrap_or_default();
                        let card_r = rect_of(pw).unwrap_or_default();
                        let ok = unsafe { GetCursorPos(&mut pt) }.is_ok();
                        let inside = |r: &RECT| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom;
                        if ok && !inside(&band_r) && !inside(&card_r) {
                            // A click anywhere else closes the card at once (even a pinned one),
                            // otherwise the cursor simply left: the usual grace period applies.
                            let pressed = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0
                                || unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } as u16 & 0x8000 != 0;
                            let _ = app.emit(if pressed { "preview-hide" } else { "preview-leave" }, "watchdog");
                        }
                    }
                }

                let changed = with(|s| {
                    let c = s.state != st;
                    s.state = st.clone();
                    c
                });
                if changed {
                    let _ = app.emit("taskbar-state", &st);
                }
            }
        })
        .expect("spawn taskbar thread");
}

/// Place the hover card next to the band. `anchor_x`/`anchor_w` — the hovered zone
/// in band CSS px; `w`/`h` — the card size in CSS px.
pub fn place_preview(app: &AppHandle, anchor_x: f64, anchor_w: f64, w: f64, h: f64, show: bool) -> Result<(), String> {
    let win = app.get_webview_window("preview").ok_or("no preview window")?;
    let p = hwnd_of(&win).ok_or("no hwnd")?;
    let (st, band, work) = with(|s| (s.state.clone(), s.band, s.work));
    if !st.visible {
        return Ok(());
    }
    let sc = st.scale;
    let (pw, ph) = ((w * sc).ceil() as i32, (h * sc).ceil() as i32);
    let gap = (8.0 * sc) as i32;
    let (mut x, mut y) = match st.edge.as_str() {
        "top" => (band.left + ((anchor_x + anchor_w / 2.0) * sc) as i32 - pw / 2, band.bottom + gap),
        "left" => (band.right + gap, band.top + ((anchor_x + anchor_w / 2.0) * sc) as i32 - ph / 2),
        "right" => (band.left - pw - gap, band.top + ((anchor_x + anchor_w / 2.0) * sc) as i32 - ph / 2),
        _ => (band.left + ((anchor_x + anchor_w / 2.0) * sc) as i32 - pw / 2, band.top - ph - gap),
    };
    x = x.clamp(work.left + gap, (work.right - pw - gap).max(work.left + gap));
    y = y.clamp(work.top + gap, (work.bottom - ph - gap).max(work.top + gap));
    unsafe {
        let _ = SetWindowPos(p, Some(HWND_TOPMOST), x, y, pw, ph, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | if show { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS::default() });
    }
    Ok(())
}

/// Reminder cards in the bottom-right corner of the work area (`w`/`h` in CSS px).
pub fn place_notify(app: &AppHandle, w: f64, h: f64, show: bool) -> Result<(), String> {
    let win = app.get_webview_window("notify").ok_or("no notify window")?;
    let p = hwnd_of(&win).ok_or("no hwnd")?;
    let (mut work, scale) = with(|s| (s.work, s.state.scale.max(1.0)));
    if work.right <= work.left {
        // Before the first taskbar tick: fall back to the monitor of the window.
        let mon = unsafe { MonitorFromWindow(p, MONITOR_DEFAULTTOPRIMARY) };
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetMonitorInfoW(mon, &mut mi) };
        work = mi.rcWork;
    }
    let (pw, ph) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
    let gap = (8.0 * scale) as i32;
    let (x, y) = (work.right - pw - gap, work.bottom - ph - gap);
    unsafe {
        let _ = SetWindowPos(p, Some(HWND_TOPMOST), x, y, pw, ph, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | if show { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS::default() });
    }
    Ok(())
}

/// Hide a window shown with raw `SetWindowPos(SWP_SHOWWINDOW)`. Tauri's `hide()` is not enough here:
/// tao keeps its own "visible" flag, which never became true, so it skips `ShowWindow(SW_HIDE)` and the
/// empty transparent window stays on screen catching clicks.
/// The cursor is inside `r` (no margin).
fn cursor_on(r: RECT) -> bool {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.is_ok() && r.right > r.left && pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// The cursor is on the band, the visible hover card or the gap between them.
pub fn cursor_held(app: &AppHandle) -> bool {
    let (band, scale) = with(|s| (s.band, s.state.scale));
    cursor_in_hold_area(app, band, scale.max(1.0))
}

pub fn hide_raw(app: &AppHandle, label: &str) {
    if let Some(h) = app.get_webview_window(label).and_then(|w| hwnd_of(&w)) {
        unsafe {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

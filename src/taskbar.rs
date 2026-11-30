//! Капсула в панели задач Windows: поток `taskbar` (полный такт 250 мс) держит корневое окно
//! eframe поверх свободного места панели задач. Логика перенесена из версии на Tauri.
//!
//! Как окно прикреплено:
//! * Капсула — обычное окно верхнего уровня нашего процесса: topmost, tool window,
//!   `WS_EX_NOACTIVATE`. У него НЕТ владельца и родителя из explorer.exe: межпроцессный
//!   owner / parent связывает очереди ввода explorer.exe и приложения, `SetWindowPos` ждал
//!   Проводник, Проводник ждал нас — зависали оба (WER `AppHangXProcB1`).
//! * Щелчок по панели задач поднимает её над капсулой; быстрая проверка (50 мс) замечает это
//!   и поднимает капсулу асинхронным `SetWindowPos`.
//! * Все оконные вызовы из потока асинхронные (`SWP_ASYNCWINDOWPOS`, `ShowWindowAsync`):
//!   поток никогда не ждёт поток интерфейса.
//! * Геометрия перечитывается каждый такт; свободное место — из `taskbar_layout` (UI Automation),
//!   запасной вариант — левый край (панель по центру) или место слева от `TrayNotifyWnd`.
//! * DPI: `GetDpiForWindow(Shell_TrayWnd)`; высота капсулы = толщине панели задач.
//! * Перезапуск explorer.exe: HWND панели меняется, следующий такт находит новый.
//! * Капсула скрыта, когда панель задач автоскрыта (с первого пикселя сдвига) и при
//!   полноэкранном приложении / презентации (`SHQueryUserNotificationState`).
//! * Тема: `SystemUsesLightTheme`, `ColorPrevalence` + `AccentColor`.

use crate::taskbar_layout;
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{SHAppBarMessage, SHQueryUserNotificationState, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetCursorPos, GetWindow, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, GWLP_HWNDPARENT, GWL_EXSTYLE, GW_HWNDPREV, HWND_TOPMOST,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TaskbarState {
    /// Панель задач есть (false, пока explorer.exe перезапускается).
    pub found: bool,
    pub edge: Edge,
    /// Масштаб монитора (DPI / 96).
    pub scale: f32,
    /// Толщина панели задач в логических пикселях.
    pub thickness: f32,
    /// Панель задач в светлой теме.
    pub light: bool,
    /// Цвет акцента, если включено «Показывать цвет элементов в меню «Пуск» и на панели задач».
    pub accent: Option<[u8; 3]>,
    pub centered: bool,
    /// Капсула показана (панель видна, нет полноэкранного приложения, капсула включена).
    pub visible: bool,
    /// Автоскрытая панель уехала, а капсула осталась, потому что курсор на ней:
    /// тогда капсула рисует собственную подложку.
    pub held: bool,
}

impl Default for TaskbarState {
    fn default() -> Self {
        Self { found: false, edge: Edge::Bottom, scale: 1.0, thickness: 48.0, light: false, accent: None, centered: true, visible: false, held: false }
    }
}

/// Настройки размещения из конфига.
#[derive(Clone, PartialEq, Debug)]
pub struct Opts {
    pub enabled: bool,
    /// "auto" | "left" | "tray"
    pub position: String,
    /// Отступ от края / трея, логические пиксели.
    pub offset: f32,
}

struct Shared {
    /// Размер содержимого капсулы в логических пикселях — сообщает интерфейс.
    content: (f32, f32),
    state: TaskbarState,
    opts: Opts,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g = SHARED.lock().unwrap();
    f(g.get_or_insert_with(|| Shared { content: (0.0, 0.0), state: TaskbarState::default(), opts: Opts { enabled: true, position: "auto".into(), offset: 8.0 } }))
}

pub fn state() -> TaskbarState {
    with(|s| s.state.clone())
}

pub fn set_content_size(w: f32, h: f32) {
    with(|s| s.content = (w.max(1.0), h.max(1.0)));
}

pub fn set_opts(o: Opts) {
    with(|s| s.opts = o);
}

// ---------------------------------------------------------------- реестр

struct Theme {
    light: bool,
    accent: Option<[u8; 3]>,
    centered: bool,
}

fn read_theme() -> Theme {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let dword = |key: &str, name: &str| hkcu.open_subkey(key).and_then(|k| k.get_value::<u32, _>(name)).ok();
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let light = dword(personalize, "SystemUsesLightTheme").unwrap_or(0) == 1;
    let prevalence = dword(personalize, "ColorPrevalence").unwrap_or(0) == 1;
    // AccentColor хранится как 0xAABBGGRR.
    let accent = if prevalence { dword(r"Software\Microsoft\Windows\DWM", "AccentColor").map(|c| [c as u8, (c >> 8) as u8, (c >> 16) as u8]) } else { None };
    let build = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let win11 = build >= 22000;
    // TaskbarAl: 0 — слева, 1 (или нет значения в Windows 11) — по центру.
    let al = dword(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarAl");
    Theme { light, accent, centered: win11 && al.unwrap_or(1) == 1 }
}

// ---------------------------------------------------------------- геометрия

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

/// Делает окно неактивируемым tool window без владельца (см. заметку модуля:
/// межпроцессный владелец приводит к взаимной блокировке с explorer.exe).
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

/// Панель задач выше `win` по z-порядку (она поднимает себя при щелчке).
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

/// Поднять на самый верх topmost-слоя, не дожидаясь потока окна.
fn raise(win: HWND) {
    unsafe {
        let _ = SetWindowPos(win, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
    }
}

/// Курсор внутри `r` (без полей).
fn cursor_on(r: RECT) -> bool {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.is_ok() && r.right > r.left && pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// `band` — HWND корневого окна eframe; `ctx` — чтобы перерисовать капсулу при смене состояния.
pub fn spawn(band: isize, ctx: egui::Context) {
    if band == 0 {
        return;
    }
    std::thread::Builder::new()
        .name("taskbar".into())
        .spawn(move || {
            let band = HWND(band as *mut _);
            let mut tick = 0u64;
            let mut theme = read_theme();
            let mut last_rect = RECT::default();
            let mut was_shown = false;
            // Окно создаётся видимым за пределами экрана (иначе eframe не вызовет `ui()` и размер
            // содержимого останется неизвестным); после первого размера его можно прятать.
            let mut parked = true;
            // Последние известные капсула / панель для быстрой проверки z-порядка.
            let mut watch: Option<(isize, isize)> = None;
            // Автоскрытие: прямоугольник панели на прошлом полном такте. Сдвинулся — полный такт
            // сразу, чтобы капсула следовала за панелью за один кадр, а не за 250 мс.
            let mut slide_watch: Option<(isize, RECT)> = None;
            loop {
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
                }
                tick += 1;
                if tick % 8 == 0 {
                    theme = read_theme();
                }
                let (o, (cw, _ch)) = with(|s| (s.opts.clone(), s.content));
                let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok().filter(|h| !h.0.is_null());

                let mut st = TaskbarState { found: taskbar.is_some(), light: theme.light, accent: theme.accent, centered: theme.centered, ..Default::default() };
                let mut target: Option<RECT> = None;
                let mut held = false;
                slide_watch = None;

                // Пока интерфейс не сообщил размер содержимого, размещать нечего.
                if let (true, true, Some(tb)) = (o.enabled, cw > 1.0, taskbar) {
                    if let Some(r) = rect_of(tb) {
                        let mon = unsafe { MonitorFromWindow(tb, MONITOR_DEFAULTTOPRIMARY) };
                        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                        let _ = unsafe { GetMonitorInfoW(mon, &mut mi) };
                        let m = mi.rcMonitor;
                        let scale = (unsafe { GetDpiForWindow(tb) } as f32 / 96.0).max(1.0);
                        let horizontal = (r.right - r.left) >= (r.bottom - r.top);
                        st.edge = if horizontal {
                            if r.top <= m.top + 2 && r.bottom < m.bottom - 2 {
                                Edge::Top
                            } else {
                                Edge::Bottom
                            }
                        } else if r.left <= m.left + 2 {
                            Edge::Left
                        } else {
                            Edge::Right
                        };
                        st.scale = scale;
                        let thick = if horizontal { r.bottom - r.top } else { r.right - r.left };
                        st.thickness = thick as f32 / scale;
                        // Видимая часть панели внутри монитора (автоскрытая ≈ 2 px).
                        let inside = if horizontal { r.bottom.min(m.bottom) - r.top.max(m.top) } else { r.right.min(m.right) - r.left.max(m.left) };
                        let auto = autohide();
                        // Прячем с первого пикселя сдвига: капсула лежит над панелью, а не в ней, и
                        // «езда» на полускрытой панели выглядела как виджет, висящий над рабочим столом.
                        let slid_away = auto && inside < thick - 1;
                        let hard_hidden = !unsafe { IsWindowVisible(tb) }.as_bool() || fullscreen_app();
                        // Проводник считает курсор на капсуле «ушедшим с панели» и убирает её; пока курсор
                        // ровно на капсуле, она остаётся, чтобы значения можно было дочитать.
                        held = slid_away && !hard_hidden && was_shown && cursor_on(last_rect);
                        // Вертикальная панель задач (Windows 10) пока не перенесена — капсула скрыта.
                        let hidden = hard_hidden || (slid_away && !held) || !horizontal;
                        // Настоящее выравнивание — по положению кнопки «Пуск», когда оно известно.
                        let lay = taskbar_layout::current();
                        if let (true, Some(sx)) = (horizontal, lay.start) {
                            st.centered = sx - r.left > (200.0 * scale) as i32;
                        }
                        let left = match o.position.as_str() {
                            "left" => true,
                            "tray" => false,
                            _ => st.centered,
                        };
                        // Место — там, где панель стоит, когда показана полностью (при автоскрытии её
                        // прямоугольник уезжает за экран).
                        let dy = if st.edge == Edge::Top { (m.top - r.top).max(0) } else { (m.bottom - r.bottom).min(0) };
                        let r = RECT { left: r.left, top: r.top + dy, right: r.right, bottom: r.bottom + dy };
                        let tray = unsafe { FindWindowExW(Some(tb), None, w!("TrayNotifyWnd"), PCWSTR::null()) }.ok().and_then(rect_of);
                        let off = (o.offset * scale).round() as i32;
                        let w = (cw.max(40.0) * scale).ceil() as i32;
                        let fallback = if left { r.left + off } else { tray.map(|t| t.left).unwrap_or(r.right) - w - off };
                        // Настоящее свободное место из UI Automation: никогда поверх «Пуска», поиска,
                        // представления задач, виджетов, кнопок приложений и трея.
                        let x = taskbar_layout::place(&lay, r.left, r.right, w, off, left).unwrap_or(fallback);
                        let rect = RECT { left: x, top: r.top, right: x + w, bottom: r.bottom };
                        if !hidden {
                            target = Some(rect);
                        }
                        attach(band);
                        if auto {
                            slide_watch = rect_of(tb).map(|r| (tb.0 as isize, r));
                        }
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
                                // Время от времени подтверждаем z-порядок (другие topmost-окна, меню «Пуск»).
                                raise(band);
                            }
                            if !was_shown {
                                let _ = ShowWindowAsync(band, SW_SHOWNOACTIVATE);
                            }
                        }
                        was_shown = true;
                        parked = false;
                        watch = taskbar.map(|t| (band.0 as isize, t.0 as isize));
                    }
                    None => {
                        watch = None;
                        if was_shown || (parked && cw > 1.0) {
                            unsafe {
                                let _ = ShowWindowAsync(band, SW_HIDE);
                            }
                            was_shown = false;
                            parked = false;
                        }
                    }
                }

                let changed = with(|s| {
                    let c = s.state != st;
                    s.state = st;
                    c
                });
                if changed {
                    ctx.request_repaint();
                }
            }
        })
        .expect("spawn taskbar thread");
}

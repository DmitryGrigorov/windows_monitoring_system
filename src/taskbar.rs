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
//! * Автоскрытие + открытая карточка: Проводник убирает панель, как только курсор уходит с неё
//!   (в том числе на карточку над ней), и окно-владелец этому не мешает. Но панель остаётся на
//!   месте, пока она — окно переднего плана (как после Win+T): пока карточка открыта, панель
//!   делается окном переднего плана, а когда карточка закрывается, фокус возвращается прежнему
//!   окну (`TaskbarFocusHold`).
//! * Тема: `SystemUsesLightTheme`, `ColorPrevalence` + `AccentColor`.

use crate::taskbar_layout;
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, SendInput, INPUT, INPUT_MOUSE, VK_CONTROL, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{SHAppBarMessage, SHQueryUserNotificationState, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetCursorPos, GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, GWLP_HWNDPARENT, GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOZORDER, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    IsIconic, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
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
    /// Идёт полноэкранное приложение или презентация (плавающая капсула тогда тоже прячется).
    pub fullscreen: bool,
    /// Самый широкий свободный участок панели задач (в точках, за вычетом отступов): шире капсула
    /// не бывает — иначе она легла бы на значки. `None` — раскладка панели неизвестна.
    pub room: Option<f32>,
}

impl Default for TaskbarState {
    fn default() -> Self {
        Self { found: false, edge: Edge::Bottom, scale: 1.0, thickness: 48.0, light: false, accent: None, centered: true, visible: false, held: false, fullscreen: false, room: None }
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
    /// HWND открытой карточки (0 — карточки нет); сообщает интерфейс.
    card: isize,
    /// Прямоугольники капсулы и рабочей области монитора в физических пикселях — для карточки.
    band: RECT,
    work: RECT,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// Тесты подменяют то, что даёт система: состояние панели, геометрию, курсор и кнопки мыши.
/// Тесты, которые этим пользуются, идут по одному (`LOCK`).
#[cfg(test)]
pub mod test_hooks {
    use std::sync::Mutex;
    pub static LOCK: Mutex<()> = Mutex::new(());
    pub static HELD: Mutex<Option<bool>> = Mutex::new(None);
    pub static PRESSED: Mutex<Option<bool>> = Mutex::new(None);
    /// Остановить поток `taskbar`, запущенный тестом.
    pub static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub fn set_state(s: super::TaskbarState) {
        super::with(|x| x.state = s);
    }

    pub fn set_geometry(band: [i32; 4], work: [i32; 4]) {
        let r = |a: [i32; 4]| super::RECT { left: a[0], top: a[1], right: a[2], bottom: a[3] };
        super::with(|x| {
            x.band = r(band);
            x.work = r(work);
        });
    }

    /// (курсор над плавающей капсулой, Ctrl, курсор на значке).
    pub fn set_ghost(over: bool, ctrl: bool, badge: bool) {
        super::GHOST.store(over as u8 | (ctrl as u8) << 1 | (badge as u8) << 2, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn content() -> (f32, f32) {
        super::with(|x| x.content)
    }

    pub fn card() -> isize {
        super::with(|x| x.card)
    }
}

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g = SHARED.lock().unwrap();
    f(g.get_or_insert_with(|| Shared { content: (0.0, 0.0), state: TaskbarState::default(), opts: Opts { enabled: true, position: "auto".into(), offset: 8.0 }, card: 0, band: RECT::default(), work: RECT::default() }))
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

/// Окно карточки открыто (HWND) или закрыто (0). Карточка сразу получает те же стили, что и
/// капсула: без активации и без владельца.
pub fn set_card(hwnd: isize) {
    if hwnd != 0 {
        attach(HWND(hwnd as *mut _));
    }
    with(|s| s.card = hwnd);
}

/// Окну-спутнику (напоминания) — те же стили, что у капсулы: без активации, без владельца, без кнопок заголовка.
pub fn make_tool_window(hwnd: isize) {
    if hwnd != 0 {
        attach(HWND(hwnd as *mut _));
    }
}

/// (капсула, рабочая область монитора) в физических пикселях: `[left, top, right, bottom]`.
pub fn geometry() -> ([i32; 4], [i32; 4]) {
    let a = |r: RECT| [r.left, r.top, r.right, r.bottom];
    with(|s| (a(s.band), a(s.work)))
}

/// Курсор на окне `anchor` (плавающая капсула), на карточке `card` или в полосе между ними.
pub fn cursor_held_over(anchor: isize, card: isize) -> bool {
    #[cfg(test)]
    if let Some(v) = *test_hooks::HELD.lock().unwrap() {
        return v;
    }
    let scale = with(|s| s.state.scale);
    match rect_of(HWND(anchor as *mut _)) {
        Some(r) if anchor != 0 => cursor_in_hold_area(r, card, scale.max(1.0)),
        _ => false,
    }
}

/// Курсор на капсуле, на карточке или в полосе между ними (с полем 8 логических пикселей).
pub fn cursor_held() -> bool {
    #[cfg(test)]
    if let Some(v) = *test_hooks::HELD.lock().unwrap() {
        return v;
    }
    let (band, card, scale) = with(|s| (s.band, s.card, s.state.scale));
    cursor_in_hold_area(band, card, scale.max(1.0))
}

/// Открыто меню по правому щелчку на капсуле: на это время капсуле положено быть окном переднего плана.
pub fn set_menu_open(open: bool) {
    MENU_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
}

static MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// HWND плавающей капсулы (0 — её нет): после её меню по правому щелчку фокус тоже возвращается.
pub fn set_floating(hwnd: isize) {
    FLOATING.store(hwnd, std::sync::atomic::Ordering::Relaxed);
}

static FLOATING: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Плавающая капсула остаётся поверх полноэкранных игр: пока такое приложение на экране, поток `taskbar`
/// каждый полный такт (250 мс) снова поднимает её наверх — игры сами встают в topmost-слой поверх неё.
pub fn set_over_games(on: bool) {
    OVER_GAMES.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn over_games() -> bool {
    OVER_GAMES.load(std::sync::atomic::Ordering::Relaxed)
}

static OVER_GAMES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Режим призрака плавающей капсулы включён: поток `taskbar` каждые 50 мс смотрит, над ней ли курсор и
/// зажат ли Ctrl, и будит кадр только при изменении. Своё окно этого не знает: в режиме `fade` оно
/// пропускает мышь насквозь, а клавиатурный фокус у него не бывает.
pub fn set_ghost_watch(on: bool) {
    GHOST_WATCH.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// (курсор над плавающей капсулой, зажат Ctrl, курсор на значке «щелчки сквозь капсулу») — по последнему
/// опросу потока `taskbar`.
pub fn ghost_input() -> (bool, bool, bool) {
    let g = GHOST.load(std::sync::atomic::Ordering::Relaxed);
    (g & 1 != 0, g & 2 != 0, g & 4 != 0)
}

/// Значок в правом нижнем углу плавающей капсулы, в физических пикселях: сдвиг его центра от правого
/// нижнего угла окна (внутрь) и радиус попадания. Над ним окно не пропускает мышь — по значку можно щёлкнуть.
pub fn set_ghost_badge(offset: egui::Vec2, radius: f32) {
    let c = |v: f32| (v.round().max(0.0) as u32).min(0x3ff);
    let v = c(offset.x) << 20 | c(offset.y) << 10 | c(radius);
    GHOST_BADGE.store(v, std::sync::atomic::Ordering::Relaxed);
}

static GHOST_BADGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

static GHOST_WATCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static GHOST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn poll_ghost(ctx: &egui::Context) {
    use std::sync::atomic::Ordering::Relaxed;
    let floating = FLOATING.load(Relaxed);
    let now = if GHOST_WATCH.load(Relaxed) && floating != 0 {
        let rect = rect_of(HWND(floating as *mut _));
        let over = rect.is_some_and(cursor_on);
        let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } as u16 & 0x8000 != 0;
        let b = GHOST_BADGE.load(Relaxed);
        let (dx, dy, rad) = ((b >> 20 & 0x3ff) as i32, (b >> 10 & 0x3ff) as i32, (b & 0x3ff) as i32);
        let mut pt = POINT::default();
        let badge = over
            && rad > 0
            && unsafe { GetCursorPos(&mut pt) }.is_ok()
            && rect.is_some_and(|r| {
                let (x, y) = (pt.x - (r.right - dx), pt.y - (r.bottom - dy));
                x * x + y * y <= rad * rad
            });
        over as u8 | (ctrl as u8) << 1 | (badge as u8) << 2
    } else {
        0
    };
    if GHOST.swap(now, Relaxed) != now {
        ctx.request_repaint();
    }
}

/// Нажата левая или правая кнопка мыши (для закрытия карточки щелчком в стороне).
pub fn mouse_pressed() -> bool {
    #[cfg(test)]
    if let Some(v) = *test_hooks::PRESSED.lock().unwrap() {
        return v;
    }
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000 != 0 }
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

/// Полноэкранное приложение (по мнению Windows): капсулы прячутся. Смена состояния пишется в журнал —
/// с кодом Windows и программой переднего плана: иначе «капсула пропала» потом не объяснить.
fn fullscreen_app() -> bool {
    let code = unsafe { SHQueryUserNotificationState() }.map(|s| s.0).unwrap_or(0);
    // «Занято» (QUNS_BUSY) Windows отвечает всё время, пока полноэкранное окно существует, — и когда
    // пользователь уже переключился с игры на панель задач или другое окно, а панель видна. Поэтому для
    // этого состояния проверяем сами, что окно переднего плана закрывает весь свой монитор (найдено
    // 2026-12-10: игра в фоне, щелчок по панели задач — капсула пропадала).
    let on = (code == QUNS_BUSY.0 && foreground_is_fullscreen()) || code == QUNS_RUNNING_D3D_FULL_SCREEN.0 || code == QUNS_PRESENTATION_MODE.0;
    static LAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if LAST.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
        let floating = if over_games() { "floating capsule stays on top" } else { "capsules hidden" };
        crate::journal::write(&if on { format!("full-screen app: {floating} (state {code}, foreground {})", foreground_exe()) } else { "full-screen app gone: capsules shown".to_string() });
    }
    on
}

/// Окно переднего плана занимает весь свой монитор и это не оболочка Windows (рабочий стол, панель задач)
/// и не развёрнутое окно (у него при автоскрытой панели задач тот же размер).
fn foreground_is_fullscreen() -> bool {
    use windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, IsZoomed};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || IsZoomed(fg).as_bool() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, &mut class).max(0) as usize;
        if is_shell_class(&String::from_utf16_lossy(&class[..n])) {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        rect_of(fg).is_some_and(|r| covers(r, mi.rcMonitor))
    }
}

/// Окна оболочки: рабочий стол и панели задач — «полноэкранными приложениями» не считаются.
fn is_shell_class(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// `win` закрывает `mon` целиком.
fn covers(win: RECT, mon: RECT) -> bool {
    win.left <= mon.left && win.top <= mon.top && win.right >= mon.right && win.bottom >= mon.bottom
}

/// Имя exe окна переднего плана (для журнала).
fn foreground_exe() -> String {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    crate::procman::win::toolhelp_snapshot().remove(&pid).map(|t| t.exe).unwrap_or_else(|| format!("pid {pid}"))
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
        // winit оставляет окну без рамки стиль с заголовком и системным меню (рамку он прячет через
        // WM_NCCALCSIZE). У tool window это маленькая кнопка «x», и в прозрачном окне она
        // просвечивает в правом верхнем углу. Без системного меню кнопок заголовка нет.
        let style = GetWindowLongPtrW(win, GWL_STYLE);
        // WS_CAPTION тоже снимаем: под прозрачной клиентской областью Windows рисует тёмный фон рамки
        // заголовка, и капсула получала заметную подложку темнее самой панели задач.
        let plain = (style & !((WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) as isize)) | WS_POPUP.0 as isize;
        if style != plain {
            SetWindowLongPtrW(win, GWL_STYLE, plain);
            let _ = SetWindowPos(win, None, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS);
            // Windows 11 рисует окну со стилем заголовка скруглённые углы и рамку в 1 px — у прозрачной
            // капсулы это выглядело «стеклянной подложкой» с обводкой. Отключаем и то и другое один раз,
            // вместе со сменой стиля (на Windows 10 атрибутов нет — вызовы просто вернут ошибку).
            use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
            let corner = DWMWCP_DONOTROUND.0;
            let _ = DwmSetWindowAttribute(win, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const _, 4);
            let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
            let _ = DwmSetWindowAttribute(win, DWMWA_BORDER_COLOR, &none as *const _ as *const _, 4);
            // без анимаций появления и скрытия: карточка должна возникать на месте, а не «выезжать»
            let on: i32 = 1;
            let r = DwmSetWindowAttribute(win, windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as *const _, 4);
            debug_log(&format!("window {:?}: caption removed, transitions disabled: {r:?}, visible now: {}", win.0, IsWindowVisible(win).as_bool()));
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

/// Только для видимой панели. Windows может свернуть капсулу, оставив WS_VISIBLE
/// и прежнее место в нашем кэше. Подъём по z-порядку сам по себе её не разворачивает.
fn show_band(band: HWND, r: RECT, previous: Option<RECT>, refresh_z: bool) {
    unsafe {
        let restore = IsIconic(band).as_bool();
        if restore {
            let _ = ShowWindowAsync(band, SW_SHOWNOACTIVATE);
        }
        if restore || previous != Some(r) {
            let _ = SetWindowPos(band, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS);
        } else if refresh_z {
            raise(band);
        }
        if previous.is_none() && !restore {
            let _ = ShowWindowAsync(band, SW_SHOWNOACTIVATE);
        }
    }
}

/// Курсор внутри `r` (без полей).
fn cursor_on(r: RECT) -> bool {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.is_ok() && r.right > r.left && pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// Курсор на капсуле, на видимой карточке или в промежутке между ними — каждый с полем 8
/// логических пикселей. Не весь охватывающий прямоугольник: капсула широкая, и пустое место
/// рядом с карточкой не должно держать её открытой.
fn cursor_in_hold_area(band: RECT, card: isize, scale: f32) -> bool {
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
    let card = HWND(card as *mut _);
    if card.0.is_null() || !unsafe { IsWindowVisible(card) }.as_bool() {
        return false;
    }
    let Some(card) = rect_of(card) else { return false };
    // Промежуток: полоса между карточкой и капсулой шириной с карточку.
    let gap = if card.bottom <= band.top {
        RECT { left: card.left, top: card.bottom, right: card.right, bottom: band.top } // карточка над капсулой
    } else {
        RECT { left: card.left, top: band.bottom, right: card.right, bottom: card.top } // карточка под капсулой
    };
    inside(card) || (gap.right > gap.left && gap.bottom > gap.top && inside(gap))
}

/// Сколько ждать после появления карточки, прежде чем делать панель задач окном переднего плана
/// (чуть больше обычного интервала двойного щелчка).
const HOLD_DELAY: Duration = Duration::from_millis(450);

/// Держит автоскрытую панель задач показанной, пока открыта карточка: делает панель окном
/// переднего плана, а при закрытии карточки возвращает фокус.
#[derive(Default)]
struct TaskbarFocusHold {
    /// Окно переднего плана до удержания; `Some(0)` — возвращать нечего.
    prev: Option<isize>,
    /// Последнее «настоящее» окно переднего плана: не панель и не наши капсула / карточка.
    /// Щелчок по капсуле может сделать передним планом её саму; вернуть фокус «ей» значило
    /// оставить передним планом панель — и она больше не скрывалась.
    last_real: isize,
}

/// MHUD_DEBUG_CARD=1 — печатать в stderr удержание и возврат фокуса панели задач.
fn debug_log(msg: &str) {
    if std::env::var_os("MHUD_DEBUG_CARD").is_some() {
        eprintln!("taskbar: {msg}");
    }
}

/// Наши собственные неактивируемые окна (капсула, карточка).
fn is_own_tool_window(h: HWND) -> bool {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid == std::process::id() && GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize != 0
    }
}

/// `SetForegroundWindow` со снятой блокировкой переднего плана: пустой ввод мыши от нашего
/// процесса (как делает PowerToys) делает его последним источником ввода — этого требует Windows.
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
    /// true — панель только что стала окном переднего плана.
    fn update(&mut self, want: bool, taskbar: HWND) -> bool {
        let mut acquired = false;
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
                    let ok = fg == taskbar || set_foreground(taskbar);
                    debug_log(&format!("focus hold: foreground {:?} -> taskbar, ok={ok}, give back to {back:#x}", fg.0));
                    if ok {
                        self.prev = Some(back);
                        acquired = fg != taskbar;
                    } else {
                        // Не повторяем каждые 50 мс; остаётся собственное удержание капсулы.
                        self.prev = Some(0);
                    }
                }
                (false, Some(prev)) => {
                    self.prev = None;
                    let prev = HWND(prev as *mut _);
                    // Только если пользователь за это время не перевёл фокус сам.
                    let fg = GetForegroundWindow();
                    let back = !prev.0.is_null() && fg == taskbar && IsWindow(Some(prev)).as_bool();
                    let ok = back && set_foreground(prev);
                    debug_log(&format!("focus release: foreground {:?} (taskbar: {}), give back to {:?}: tried={back} ok={ok}", fg.0, fg == taskbar, prev.0));
                }
                _ => {}
            }
        }
        acquired
    }
}

/// HWND панели задач из пары (капсула, панель) быстрой проверки.
fn taskbar_of(watch: Option<(isize, isize)>) -> isize {
    watch.map(|w| w.1).unwrap_or(0)
}

/// `band` — HWND корневого окна eframe; `ctx` — чтобы перерисовать капсулу при смене состояния.
/// Поток живёт, пока жив процесс; дескриптор нужен тесту, чтобы дождаться остановки (`test_hooks::STOP`).
pub fn spawn(band: isize, ctx: egui::Context) -> Option<std::thread::JoinHandle<()>> {
    if band == 0 {
        return None;
    }
    let handle = std::thread::Builder::new()
        .name("taskbar".into())
        .spawn(move || {
            let band = HWND(band as *mut _);
            let mut tick = 0u64;
            let mut theme = read_theme();
            let mut last_rect: Option<RECT> = None;
            // Окно создаётся видимым за пределами экрана (иначе eframe не вызовет `ui()` и размер
            // содержимого останется неизвестным); после первого размера его можно прятать.
            let mut parked = true;
            // Последние известные капсула / панель для быстрой проверки z-порядка.
            let mut watch: Option<(isize, isize)> = None;
            // Автоскрытие: прямоугольник панели на прошлом полном такте. Сдвинулся — полный такт
            // сразу, чтобы капсула следовала за панелью за один кадр, а не за 250 мс.
            let mut slide_watch: Option<(isize, RECT)> = None;
            // Удержание автоскрытой панели, пока открыта карточка; проверяется каждые 50 мс
            // (панель начинает уезжать примерно через 0,5 с после ухода курсора).
            let mut focus_hold = TaskbarFocusHold::default();
            let mut hold_taskbar: Option<isize> = None; // панель задач, когда включено автоскрытие
            let mut card_since: Option<std::time::Instant> = None;
            // Последнее чужое окно переднего плана — ему возвращается фокус, если им стала капсула.
            let mut last_other: isize = 0;
            // Для журнала: почему капсула скрыта (пишется при смене причины) и с какого момента панель
            // задач остаётся выше капсулы, хотя мы её поднимаем.
            let mut hide_reason: Option<&'static str> = None;
            let mut covered_since: Option<std::time::Instant> = None;
            let mut covered_logged: Option<std::time::Instant> = None;
            loop {
                #[cfg(test)]
                if test_hooks::STOP.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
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
                            // подъём не помогает дольше секунды — капсулы не видно, это надо знать
                            let since = *covered_since.get_or_insert_with(std::time::Instant::now);
                            if since.elapsed() >= Duration::from_secs(1) && covered_logged.is_none_or(|l| l.elapsed() >= Duration::from_secs(60)) {
                                covered_logged = Some(std::time::Instant::now());
                                crate::journal::write(&format!("capsule: the taskbar stays above it for {:.1} s (foreground {})", since.elapsed().as_secs_f32(), foreground_exe()));
                            }
                        } else {
                            covered_since = None;
                        }
                    }
                    // Капсула не должна оставаться окном переднего плана: пока это так, Windows не убирает
                    // автоскрываемую панель задач. А становится она им при запуске приложения (первое окно
                    // нового процесса Windows активирует сама, стиль «без активации» ставится позже) и после
                    // меню по правому щелчку (меню требует переднего плана). Фокус возвращается прежнему окну.
                    unsafe {
                        let fg = GetForegroundWindow();
                        let floating = FLOATING.load(std::sync::atomic::Ordering::Relaxed);
                        if fg == band || (floating != 0 && fg.0 as isize == floating) {
                            if !MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed) {
                                let back = HWND(last_other as *mut _);
                                let target = if !back.0.is_null() && IsWindow(Some(back)).as_bool() { back } else { GetShellWindow() };
                                let ok = set_foreground(target);
                                debug_log(&format!("capsule was the foreground window: gave it back to {:?}, ok={ok}", target.0));
                            }
                        } else if !fg.0.is_null() && !is_own_tool_window(fg) && taskbar_of(watch) != fg.0 as isize {
                            last_other = fg.0 as isize;
                        }
                    }
                    poll_ghost(&ctx);
                    let card = with(|s| s.card);
                    let card_open =card != 0 && unsafe { IsWindowVisible(HWND(card as *mut _)) }.as_bool();
                    if !card_open {
                        card_since = None;
                    }
                    // Панель становится окном переднего плана не сразу, а через HOLD_DELAY после появления
                    // карточки: в этот момент Проводник на мгновение поднимает панель над капсулой, и второе
                    // нажатие двойного щелчка (открыть Системный монитор) уходило в панель задач.
                    let want = card_open && card_since.get_or_insert_with(std::time::Instant::now).elapsed() >= HOLD_DELAY;
                    match hold_taskbar {
                        Some(t) => {
                            let t = HWND(t as *mut _);
                            if focus_hold.update(want, t) {
                                // панель только что поднялась — сразу возвращаем капсулу и карточку наверх
                                if let Some((b, _)) = watch {
                                    raise(HWND(b as *mut _));
                                }
                                raise(HWND(card as *mut _));
                            }
                        }
                        None => {
                            focus_hold.update(false, HWND::default());
                        }
                    }
                }
                tick += 1;
                if tick % 8 == 0 {
                    theme = read_theme();
                }
                let (o, (cw, _ch), card) = with(|s| (s.opts.clone(), s.content, s.card));
                let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok().filter(|h| !h.0.is_null());

                let mut st = TaskbarState { found: taskbar.is_some(), light: theme.light, accent: theme.accent, centered: theme.centered, fullscreen: fullscreen_app(), ..Default::default() };
                let floating = FLOATING.load(std::sync::atomic::Ordering::Relaxed);
                if st.fullscreen && floating != 0 && over_games() {
                    raise(HWND(floating as *mut _));
                }
                let mut target: Option<RECT> = None;
                let mut held = false;
                // причина, если капсула в этом такте не показывается
                let mut why: &'static str = if !o.enabled { "turned off" } else if cw <= 1.0 { "no content size yet" } else if taskbar.is_none() { "taskbar window not found" } else { "taskbar rectangle unknown" };
                slide_watch = None;
                hold_taskbar = None;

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
                        // С открытой карточкой — ещё и пока курсор на ней или в полосе между ней и капсулой
                        // (обычно панель и так держит `TaskbarFocusHold`; это запасной путь, когда Windows
                        // отказала в смене окна переднего плана).
                        held = slid_away && !hard_hidden && last_rect.is_some_and(|r| cursor_on(r) || (card != 0 && cursor_in_hold_area(r, card, scale)));
                        // Вертикальная панель задач (Windows 10) пока не перенесена — капсула скрыта.
                        let hidden = hard_hidden || (slid_away && !held) || !horizontal;
                        why = if !unsafe { IsWindowVisible(tb) }.as_bool() {
                            "taskbar window is hidden"
                        } else if hard_hidden {
                            "full-screen app"
                        } else if !horizontal {
                            "vertical taskbar"
                        } else {
                            "auto-hidden taskbar slid away"
                        };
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
                        // Сколько места свободно: не помещается — капсула убирает блоки с конца
                        // (`view::build`), а не ложится на значки приложений.
                        st.room = (horizontal && lay.ok).then(|| taskbar_layout::widest(&lay, r.left, r.right)).flatten().map(|g| ((g - 2 * off) as f32 / scale).max(0.0));
                        let rect = RECT { left: x, top: r.top, right: x + w, bottom: r.bottom };
                        with(|s| {
                            s.work = mi.rcWork;
                            s.band = rect;
                        });
                        if !hidden {
                            target = Some(rect);
                        }
                        // Карточка тоже должна оставаться над панелью задач.
                        if card != 0 {
                            let c = HWND(card as *mut _);
                            attach(c);
                            if unsafe { IsWindowVisible(c) }.as_bool() && covered_by(c, tb) {
                                raise(c);
                            }
                        }
                        attach(band);
                        if auto && !hard_hidden {
                            hold_taskbar = Some(tb.0 as isize);
                        }
                        if auto {
                            slide_watch = rect_of(tb).map(|r| (tb.0 as isize, r));
                        }
                    }
                }

                // Смена причины скрытия — в журнал. Автоскрытие панели задач не пишем: это обычная работа,
                // и записей было бы по одной на каждое движение мыши к краю экрана.
                let reason = if target.is_some() { None } else { Some(why) };
                if reason != hide_reason {
                    let quiet = |r: Option<&str>| r.is_none_or(|r| r == "auto-hidden taskbar slid away" || r == "no content size yet" || r == "full-screen app");
                    if !(quiet(reason) && quiet(hide_reason)) {
                        crate::journal::write(&match reason {
                            Some(r) => format!("capsule hidden: {r} (foreground {})", foreground_exe()),
                            None => "capsule shown".to_string(),
                        });
                    }
                    hide_reason = reason;
                }
                match target {
                    Some(r) => {
                        st.visible = true;
                        st.held = held;
                        show_band(band, r, last_rect, tick % 8 == 0);
                        last_rect = Some(r);
                        parked = false;
                        watch = taskbar.map(|t| (band.0 as isize, t.0 as isize));
                    }
                    None => {
                        watch = None;
                        if last_rect.take().is_some() || (parked && cw > 1.0) {
                            unsafe {
                                let _ = ShowWindowAsync(band, SW_HIDE);
                            }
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
    Some(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::os_tests::Hidden;

    #[test]
    fn minimized_band_returns_even_when_target_is_unchanged() {
        use crate::platform::os_tests::pump;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE;
        let win = Hidden::new("taskbar-minimized-test");
        attach(win.0);
        let r = RECT { left: -8000, top: -8000, right: -7616, bottom: -7952 };
        show_band(win.0, r, None, false);
        pump(50);
        unsafe { let _ = ShowWindowAsync(win.0, SW_SHOWMINNOACTIVE); }
        pump(50);
        assert!(unsafe { IsIconic(win.0) }.as_bool());
        show_band(win.0, r, Some(r), false);
        pump(50);
        assert!(!unsafe { IsIconic(win.0) }.as_bool());
        assert!(unsafe { IsWindowVisible(win.0) }.as_bool());
        assert_eq!(rect_of(win.0), Some(r));
        assert_ne!(unsafe { GetForegroundWindow() }, win.0);
    }

    #[test]
    fn styles_zorder_and_queries_on_own_window() {
        let win = Hidden::new("taskbar-test window");
        attach(win.0);
        let ex = unsafe { GetWindowLongPtrW(win.0, GWL_EXSTYLE) };
        assert!(ex & WS_EX_NOACTIVATE.0 as isize != 0 && ex & WS_EX_TOOLWINDOW.0 as isize != 0);
        let style = unsafe { GetWindowLongPtrW(win.0, GWL_STYLE) };
        assert_eq!(style & WS_CAPTION.0 as isize, 0, "заголовок снят");
        // второй раз ничего не меняется
        attach(win.0);
        make_tool_window(0);
        make_tool_window(win.raw());
        assert!(is_own_tool_window(win.0));
        // z-порядок: скрытое окно поднимаем на верх своего слоя — оно никого не перекрывает
        raise(win.0);
        let tray = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.unwrap_or_default();
        let _ = covered_by(win.0, tray);
        assert!(rect_of(win.0).is_some());
        assert!(rect_of(HWND(std::ptr::null_mut())).is_none());
        // курсор не внутри пустого прямоугольника и не на скрытой карточке
        assert!(!cursor_on(RECT::default()));
        assert!(!cursor_in_hold_area(RECT::default(), 0, 1.0));
        let far = RECT { left: -40000, top: -40000, right: -39990, bottom: -39990 };
        assert!(!cursor_in_hold_area(far, win.raw(), 1.0));
        assert!(!cursor_in_hold_area(far, 0, 1.0));
        let everywhere = RECT { left: -100000, top: -100000, right: 100000, bottom: 100000 };
        assert!(cursor_in_hold_area(everywhere, 0, 1.5));
        // опрос системы: только чтение
        let _ = read_theme();
        let _ = fullscreen_app();
        let _ = foreground_is_fullscreen();
        let mon = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
        // игра без рамки — ровно монитор; окно с тенью шире; окно над панелью задач — нет
        assert!(covers(mon, mon));
        assert!(covers(RECT { left: -8, top: -8, right: 3848, bottom: 2168 }, mon));
        assert!(!covers(RECT { left: 0, top: 0, right: 3840, bottom: 2040 }, mon));
        assert!(!covers(RECT { left: 100, top: 0, right: 3840, bottom: 2160 }, mon));
        assert!(is_shell_class("Shell_TrayWnd") && is_shell_class("Progman") && !is_shell_class("UnrealWindow"));
        let _ = autohide();
        std::env::set_var("MHUD_DEBUG_CARD", "1");
        debug_log("test");
        std::env::remove_var("MHUD_DEBUG_CARD");
        assert_eq!(taskbar_of(Some((1, 2))), 2);
        assert_eq!(taskbar_of(None), 0);
    }

    #[test]
    fn shared_state_and_ghost_bits() {
        let _g = test_hooks::LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_opts(Opts { enabled: true, position: "left".into(), offset: 4.0 });
        set_content_size(0.0, -5.0);
        assert_eq!(test_hooks::content(), (1.0, 1.0), "размер не меньше пикселя");
        set_card(0);
        assert_eq!(test_hooks::card(), 0);
        set_menu_open(true);
        set_menu_open(false);
        set_ghost_badge(egui::vec2(12.0, 5000.0), 11.0);
        let b = GHOST_BADGE.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!((b >> 20, b >> 10 & 0x3ff, b & 0x3ff), (12, 0x3ff, 11), "значения зажаты в 10 бит");
        test_hooks::set_ghost(true, false, true);
        assert_eq!(ghost_input(), (true, false, true));
        // опрос призрака: без плавающей капсулы — всё сброшено; со скрытым окном — курсор не над ним
        let ctx = egui::Context::default();
        set_ghost_watch(true);
        poll_ghost(&ctx);
        assert_eq!(ghost_input(), (false, false, false));
        let win = crate::platform::os_tests::Hidden::new("ghost-test");
        set_floating(win.raw());
        poll_ghost(&ctx);
        assert!(!ghost_input().0);
        set_floating(0);
        set_ghost_watch(false);
        // настоящие ответы WinAPI (без подмены)
        *test_hooks::HELD.lock().unwrap() = None;
        *test_hooks::PRESSED.lock().unwrap() = None;
        let _ = cursor_held();
        let _ = cursor_held_over(0, 0);
        let _ = cursor_held_over(win.raw(), 0);
        let _ = mouse_pressed();
        // без окна капсулы поток не запускается
        spawn(0, ctx);
    }

    /// Поток размещения на скрытом окне-пустышке этого процесса: ~1,5 с, затем остановка.
    /// Фокус он не трогает (карточки нет), окно-пустышка ложится в панель задач или прячется вместе с ней.
    #[test]
    fn placement_thread_on_a_dummy_window() {
        let _g = test_hooks::LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = state();
        let win = crate::platform::os_tests::Hidden::new("taskbar-thread-test");
        set_card(0);
        set_opts(Opts { enabled: true, position: "tray".into(), offset: 8.0 });
        set_content_size(40.0, 48.0);
        test_hooks::STOP.store(false, std::sync::atomic::Ordering::Relaxed);
        let ctx = egui::Context::default();
        let thread = spawn(win.raw(), ctx.clone()).expect("поток запущен");
        // окно-пустышка принадлежит этому потоку: пока ждём, разбираем его сообщения, как поток интерфейса
        let pump = crate::platform::os_tests::pump;
        pump(1600);
        let st = state();
        set_opts(Opts { enabled: true, position: "left".into(), offset: 8.0 });
        pump(600);
        set_opts(Opts { enabled: false, position: "auto".into(), offset: 8.0 });
        pump(600);
        // Ждём, пока поток действительно выйдет: STOP он проверяет раз в полный такт, а под нагрузкой
        // ещё и ждёт окно-пустышку. Оставшийся поток писал бы в общее состояние настоящую панель автора
        // (автоскрытие — «капсула скрыта»), и тесты `App` после этого закрывали карточки сами.
        test_hooks::STOP.store(true, std::sync::atomic::Ordering::Relaxed);
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !thread.is_finished() && std::time::Instant::now() < until {
            pump(20);
        }
        assert!(thread.is_finished(), "поток taskbar остановился");
        thread.join().unwrap();
        assert!(st.found, "панель задач найдена");
        assert!(st.thickness > 20.0 && st.scale >= 1.0);
        drop(win);
        test_hooks::set_state(saved);
        test_hooks::STOP.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

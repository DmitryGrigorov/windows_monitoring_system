//! Windows-специфика: трей, автозапуск, единственный экземпляр, часовой пояс системы.
use crate::i18n::t;
use std::sync::mpsc::{channel, Receiver};
use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/* ───────────────────────────── трей ───────────────────────────── */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Monitor,
    Planner,
    Update,
    Settings,
    Floating,
    Autostart,
    Quit,
}

/// Пункт меню трея по его id.
fn menu_action(id: &str) -> Option<TrayAction> {
    Some(match id {
        "monitor" => TrayAction::Monitor,
        "planner" => TrayAction::Planner,
        "update" => TrayAction::Update,
        "settings" => TrayAction::Settings,
        "floating" => TrayAction::Floating,
        "autostart" => TrayAction::Autostart,
        "quit" => TrayAction::Quit,
        _ => return None,
    })
}

pub struct Tray {
    icon: TrayIcon,
    menu: Menu,
    monitor: MenuItem,
    planner: MenuItem,
    update: MenuItem,
    /// Версия, о которой сообщает пункт обновления (пусто — «проверить обновления»).
    update_version: String,
    settings: MenuItem,
    floating: CheckMenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
    pub rx: Receiver<TrayAction>,
    lang_en: Option<bool>,
}

pub fn icon_rgba(bytes: &[u8]) -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(bytes).expect("icon").into_rgba8();
    let (w, h) = img.dimensions();
    (img.into_raw(), w, h)
}

impl Tray {
    /// Создаётся после старта цикла событий (на главном потоке).
    pub fn new(ctx: egui::Context) -> Option<Self> {
        let monitor = MenuItem::with_id("monitor", t("Системный монитор"), true, None);
        let planner = MenuItem::with_id("planner", t("Планировщик"), true, None);
        let update = MenuItem::with_id("update", t("Проверить обновления"), true, None);
        let settings = MenuItem::with_id("settings", t("Настройки…"), true, None);
        let floating = CheckMenuItem::with_id("floating", t("Капсула поверх всех окон"), true, false, None);
        let autostart = CheckMenuItem::with_id("autostart", t("Автозапуск с Windows"), true, autostart_enabled(), None);
        let quit = MenuItem::with_id("quit", t("Выход"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&monitor, &planner, &settings, &PredefinedMenuItem::separator(), &floating, &update, &autostart, &PredefinedMenuItem::separator(), &quit]).ok()?;
        let (rgba, w, h) = icon_rgba(include_bytes!("../assets/tray.png"));
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .with_tooltip("Windows Monitoring System")
            .with_icon(tray_icon::Icon::from_rgba(rgba, w, h).ok()?)
            .build()
            .ok()?;

        // События трея приходят в обработчики на главном потоке — пересылаем в канал и будим UI.
        let (tx, rx) = channel();
        let tx_menu = std::sync::Mutex::new(tx.clone());
        let c1 = ctx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let Some(a) = menu_action(e.id().as_ref()) else { return };
            let _ = tx_menu.lock().unwrap().send(a);
            c1.request_repaint();
        })));
        let tx_icon = std::sync::Mutex::new(tx);
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let _ = tx_icon.lock().unwrap().send(TrayAction::Settings);
                ctx.request_repaint();
            }
        }));
        Some(Self { icon, menu, monitor, planner, update, update_version: String::new(), settings, floating, autostart, quit, rx, lang_en: None })
    }

    pub fn set_autostart(&self, v: bool) {
        self.autostart.set_checked(v);
    }

    pub fn set_floating(&self, v: bool) {
        if self.floating.is_checked() != v {
            self.floating.set_checked(v);
        }
    }

    /// Переводит подписи, если язык поменялся.
    pub fn set_lang(&mut self, en: bool) {
        if self.lang_en == Some(en) {
            return;
        }
        self.lang_en = Some(en);
        self.monitor.set_text(t("Системный монитор"));
        self.planner.set_text(t("Планировщик"));
        self.update.set_text(self.update_text());
        self.settings.set_text(t("Настройки…"));
        self.floating.set_text(t("Капсула поверх всех окон"));
        self.autostart.set_text(t("Автозапуск с Windows"));
        self.quit.set_text(t("Выход"));
        let _ = self.icon.set_tooltip(Some("Windows Monitoring System"));
    }

    fn update_text(&self) -> String {
        if self.update_version.is_empty() {
            t("Проверить обновления")
        } else {
            format!("{} {}", t("Доступна версия"), self.update_version)
        }
    }

    /// Пункт обновления: «Доступна версия X» (открывает страницу релиза) или «Проверить обновления».
    pub fn set_update(&mut self, version: &str) {
        if self.update_version != version {
            self.update_version = version.to_string();
            self.update.set_text(self.update_text());
        }
    }

    /// Меню трея у курсора — по правому щелчку на капсуле. Вызывать на главном потоке;
    /// выбранный пункт приходит тем же обработчиком `MenuEvent`.
    pub fn popup(&self, hwnd: isize) {
        if hwnd != 0 {
            // меню делает капсулу окном переднего плана; поток `taskbar` вернёт фокус, когда оно закроется
            crate::taskbar::set_menu_open(true);
            unsafe {
                self.menu.show_context_menu_for_hwnd(hwnd, None);
            }
            crate::taskbar::set_menu_open(false);
        }
    }
}

/* ───────────────────────────── автозапуск ───────────────────────────── */

#[cfg(not(test))]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Тесты пишут в свой безобидный ключ, а не в настоящий автозапуск автора.
#[cfg(test)]
const RUN_KEY: &str = r"Software\MaterialHudNativeTest\Run";
/// Своё имя: запись версии на Tauri («Material HUD») не затрагивается.
const RUN_NAME: &str = "MaterialHudNative";

pub fn autostart_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value::<String, _>(RUN_NAME)).is_ok()
}

/// Запись в HKCU\…\Run: старт тихо, сразу в трей (`--autostart`).
pub fn set_autostart(on: bool) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    #[cfg(test)]
    let _ = winreg::RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY);
    let key = winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE).map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value(RUN_NAME, &format!("\"{}\" --autostart", exe.display())).map_err(|e| e.to_string())
    } else {
        match key.delete_value(RUN_NAME) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Путь exe из записи автозапуска: `"C:\…\app.exe" --autostart` → `C:\…\app.exe`.
fn run_entry_exe(entry: &str) -> &str {
    let entry = entry.trim();
    match entry.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => entry.split(" --").next().unwrap_or(entry).trim(),
    }
}

/// Нужно ли перенаправить автозапуск на этот exe: запись ведёт на другой файл, а сам exe — не сборка из
/// каталога `target` (запуск `cargo run` не должен уводить автозапуск автора на себя).
fn autostart_needs_fix(entry: &str, exe: &std::path::Path) -> bool {
    let built = exe.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target"));
    !built && !run_entry_exe(entry).eq_ignore_ascii_case(&exe.to_string_lossy())
}

/// Автозапуск включён, а exe переложили или скачали новую версию с другим именем — запись ведёт на
/// прежний файл (часто уже удалённый). При старте она перенаправляется на запущенный exe.
/// Возвращает прежний путь, если запись переписана. Тестовые экземпляры (`MHUD_INSTANCE`) её не трогают.
pub fn refresh_autostart() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    if std::env::var_os("MHUD_INSTANCE").is_some() {
        return None;
    }
    let entry: String = winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value(RUN_NAME)).ok()?;
    let exe = std::env::current_exe().ok()?;
    if !autostart_needs_fix(&entry, &exe) {
        return None;
    }
    set_autostart(true).ok()?;
    Some(run_entry_exe(&entry).to_string())
}

/* ───────────────────────────── единственный экземпляр ───────────────────────────── */

#[cfg(not(test))]
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};

/// Имя объекта ядра для единственного экземпляра. `MHUD_INSTANCE=test` даёт отдельное имя: проверочный
/// экземпляр запускается рядом с рабочим и не открывает у него настройки (см. «Как проверять»).
fn instance_name(what: &str) -> Vec<u16> {
    #[cfg(not(test))]
    let suffix = std::env::var("MHUD_INSTANCE").map(|s| format!(".{s}")).unwrap_or_default();
    // тесты не трогают объекты работающего экземпляра автора; у каждого теста-потока могут быть свои
    #[cfg(test)]
    let suffix = TEST_INSTANCE.with(|s| s.borrow().clone()).unwrap_or_else(|| format!(".unittest-{}", std::process::id()));
    format!("Local\\MaterialHudNative{suffix}.{what}").encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
thread_local! {
    pub static TEST_INSTANCE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// true — мы первый экземпляр. Иначе просим первый открыть настройки и выходим.
pub fn claim_single_instance() -> bool {
    unsafe {
        // мьютекс живёт до конца процесса
        let _m = CreateMutexW(None, false, windows::core::PCWSTR(instance_name("SingleInstance").as_ptr()));
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, windows::core::PCWSTR(instance_name("ShowSettings").as_ptr())) {
            let _ = SetEvent(ev);
        }
        false
    }
}

/// Поток ждёт сигнала от повторного запуска и вызывает `on_signal`.
pub fn listen_second_instance(on_signal: impl Fn() + Send + 'static) {
    let Ok(ev) = (unsafe { CreateEventW(None, false, false, windows::core::PCWSTR(instance_name("ShowSettings").as_ptr())) }) else { return };
    let ev = ev.0 as usize;
    std::thread::spawn(move || loop {
        unsafe { WaitForSingleObject(windows::Win32::Foundation::HANDLE(ev as *mut _), INFINITE) };
        on_signal();
    });
}

/* ───────────────────────────── окно и система ───────────────────────────── */

pub fn hwnd_of(h: &impl raw_window_handle::HasWindowHandle) -> isize {
    match h.window_handle().map(|w| w.as_raw()) {
        Ok(raw_window_handle::RawWindowHandle::Win32(w)) => w.hwnd.get(),
        _ => 0,
    }
}

thread_local! {
    /// Окна, с которых ушёл курсор (для `fix_mouse_reenter`).
    static MOUSE_LEFT: std::cell::RefCell<std::collections::HashSet<isize>> = Default::default();
}

const WM_MOUSEMOVE: u32 = 0x0200;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_NCDESTROY: u32 = 0x0082;
const WM_NCCALCSIZE: u32 = 0x0083;

unsafe extern "system" fn reenter_proc(hwnd: windows::Win32::Foundation::HWND, msg: u32, wparam: windows::Win32::Foundation::WPARAM, lparam: windows::Win32::Foundation::LPARAM, id: usize, _data: usize) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    let key = hwnd.0 as isize;
    match msg {
        WM_MOUSELEAVE => MOUSE_LEFT.with(|m| {
            m.borrow_mut().insert(key);
        }),
        WM_MOUSEMOVE if MOUSE_LEFT.with(|m| m.borrow_mut().remove(&key)) => {
            // сначала то же движение со сдвигом на пиксель: позиция гарантированно «новая»
            let x = (lparam.0 & 0xFFFF) as i16;
            let shifted = (lparam.0 & !0xFFFF) | (x.wrapping_add(1) as u16 as isize);
            unsafe { DefSubclassProc(hwnd, msg, wparam, windows::Win32::Foundation::LPARAM(shifted)) };
        }
        // egui-winit включает окнам без рамки «тень» winit, а с ней winit отдаёт верхнюю строку пикселей
        // окна под неклиентскую область — у прозрачного окна это полоска в 1 px над содержимым (белая или
        // цвета рамки). Отвечаем сами: клиентская область — всё окно.
        WM_NCCALCSIZE if wparam.0 != 0 => return windows::Win32::Foundation::LRESULT(0),
        WM_NCDESTROY => {
            MOUSE_LEFT.with(|m| m.borrow_mut().remove(&key));
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(reenter_proc), id) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Подкласс окна без рамки (капсула, карточка, напоминания). Делает две вещи: убирает полоску в 1 px
/// над содержимым (см. `WM_NCCALCSIZE` выше) и чинит щелчок по неподвижному курсору.
///
/// Обход особенности winit + egui: winit помнит последнюю позицию курсора и после ухода с окна,
/// поэтому при возврате ровно в тот же пиксель не сообщает о движении; egui же после ухода считает,
/// что указателя над окном нет, и отбрасывает нажатия — щелчок по неподвижному курсору терялся.
/// После ухода курсора первое движение дублируется со сдвигом на пиксель. Вызывать на потоке окна.
pub fn fix_mouse_reenter(hwnd: isize) {
    if hwnd != 0 {
        let _ = unsafe { windows::Win32::UI::Shell::SetWindowSubclass(windows::Win32::Foundation::HWND(hwnd as *mut _), Some(reenter_proc), 1, 0) };
    }
}

/// HWND окна нашего процесса с таким заголовком (0 — не найдено). Нужен для окон,
/// созданных egui как дополнительные viewport'ы: их дескриптор egui не отдаёт.
/// Окна с тем же заголовком бывают и у других процессов (второй экземпляр `MHUD_INSTANCE=test`,
/// `cargo run` рядом с установленной версией), поэтому перебираются все, а не только первое.
pub fn find_own_window(title: &str) -> isize {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut after: Option<windows::Win32::Foundation::HWND> = None;
    unsafe {
        while let Ok(h) = FindWindowExW(None, after, windows::core::PCWSTR::null(), windows::core::PCWSTR(wide.as_ptr())) {
            if h.0.is_null() {
                break;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == std::process::id() {
                return h.0 as isize;
            }
            after = Some(h);
        }
    }
    0
}

/// Официальная страница загрузки LibreHardwareMonitor (бесплатная программа, MPL-2.0).
/// Официальный сайт драйвера PawnIO (встроенный источник датчиков).
pub const PAWNIO_URL: &str = "https://pawnio.eu/";
/// Установка PawnIO одной командой (пакет winget автора драйвера).
pub const PAWNIO_WINGET: &str = "winget install namazso.PawnIO";
pub const LHM_URL: &str = "https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest";

/// Открыть страницу в браузере по умолчанию. Только https: адрес приходит из сети.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    #[cfg(test)]
    SIDE_EFFECTS.lock().unwrap().push(format!("open {url}"));
    #[cfg(not(test))]
    {
        let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), windows::core::PCWSTR(wide.as_ptr()), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
        }
    }
}

/// Страница «Параметры Windows → Конфиденциальность → Расположение»: без доступа к местоположению
/// Windows 11 24H2 не отдаёт приложениям имя сети Wi-Fi и уровень сигнала.
pub fn open_location_settings() {
    #[cfg(test)]
    SIDE_EFFECTS.lock().unwrap().push("open ms-settings:privacy-location".into());
    #[cfg(not(test))]
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), w!("ms-settings:privacy-location"), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

/// Открыть папку в Проводнике.
pub fn open_folder(path: &std::path::Path) {
    #[cfg(test)]
    SIDE_EFFECTS.lock().unwrap().push(format!("folder {}", path.display()));
    #[cfg(not(test))]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// Тесты не открывают браузер, Проводник и не звенят: действия записываются сюда.
#[cfg(test)]
pub static SIDE_EFFECTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Короткий системный звук: напоминание о задаче.
pub fn chime() {
    #[cfg(test)]
    SIDE_EFFECTS.lock().unwrap().push("chime".into());
    #[cfg(not(test))]
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK);
    }
}

/// Положение курсора на экране в физических пикселях.
pub fn cursor_pos() -> egui::Pos2 {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
    }
    egui::pos2(p.x as f32, p.y as f32)
}

/// Рабочие области всех мониторов (без панели задач) в физических пикселях: `[left, top, right, bottom]`.
#[cfg_attr(test, allow(dead_code))]
pub fn work_areas() -> Vec<[i32; 4]> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    unsafe extern "system" fn each(mon: HMONITOR, _dc: HDC, _r: *mut RECT, data: LPARAM) -> windows::core::BOOL {
        let out = unsafe { &mut *(data.0 as *mut Vec<[i32; 4]>) };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(mon, &mut info) }.as_bool() {
            let w = info.rcWork;
            out.push([w.left, w.top, w.right, w.bottom]);
        }
        true.into()
    }
    let mut out: Vec<[i32; 4]> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// Рабочая область главного монитора (без панели задач) в точках egui — по масштабу этого монитора.
/// Для начального размера окон: на 4K с масштабом 300 % это всего 1280 × 672.
#[cfg_attr(test, allow(dead_code))]
pub fn primary_work_area() -> Option<egui::Rect> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let s = dx.max(96) as f32 / 96.0;
        let r = info.rcWork;
        (r.right > r.left && r.bottom > r.top).then(|| egui::Rect::from_min_max(egui::pos2(r.left as f32 / s, r.top as f32 / s), egui::pos2(r.right as f32 / s, r.bottom as f32 / s)))
    }
}

/// Дождаться завершения процесса (не дольше `ms`). Процесса уже нет — сразу.
pub fn wait_for_exit(pid: u32, ms: u32) {
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, ms);
            let _ = windows::Win32::Foundation::CloseHandle(h);
        }
    }
}

/// Для сбоев вне Rust (например, в графическом драйвере). При обычном выходе
/// и перезагрузке Windows решение пользователя об автозапуске не меняется.
pub fn register_crash_restart() {
    use windows::Win32::System::Recovery::{RegisterApplicationRestart, RESTART_NO_PATCH, RESTART_NO_REBOOT};
    if std::env::var_os("MHUD_INSTANCE").is_none() {
        if let Err(e) = unsafe { RegisterApplicationRestart(windows::core::w!("--autostart"), RESTART_NO_PATCH | RESTART_NO_REBOOT) } {
            crate::journal::write(&format!("Windows restart registration: {e}"));
        }
    }
}

/// Windows завершает работу или сеанс: перезапускаться нельзя.
pub fn session_ending() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

/// Имя часового пояса Windows («Russian Standard Time»).
pub fn time_zone_key() -> String {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation")
        .and_then(|k| k.get_value::<String, _>("TimeZoneKeyName"))
        .unwrap_or_default()
}

/// Проверки на собственном скрытом окне: стили, подкласс, поиск по заголовку. Ничего на экране автора.
#[cfg(test)]
pub mod os_tests {

    #[test]
    fn autostart_follows_the_running_exe() {
        use super::{autostart_needs_fix, run_entry_exe};
        use std::path::Path;
        assert_eq!(run_entry_exe(r#""C:\Apps\WMS-0.3.15.exe" --autostart"#), r"C:\Apps\WMS-0.3.15.exe");
        assert_eq!(run_entry_exe(r"C:\Apps\WMS.exe --autostart"), r"C:\Apps\WMS.exe");
        let now = Path::new(r"C:\Users\me\Desktop\WMS-0.3.19.exe");
        assert!(autostart_needs_fix(r#""C:\Users\me\Desktop\WMS-0.3.15.exe" --autostart"#, now));
        assert!(!autostart_needs_fix(r#""c:\users\me\desktop\wms-0.3.19.exe" --autostart"#, now));
        // сборка из cargo запись не трогает
        assert!(!autostart_needs_fix(r#""C:\Apps\WMS.exe" --autostart"#, Path::new(r"E:\src\app\target\release\app.exe")));
    }
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, SendMessageW, WINDOW_EX_STYLE, WS_CAPTION, WS_SYSMENU};

    /// Скрытое окно этого процесса (класс STATIC); уничтожается вместе с `Hidden`.
    pub struct Hidden(pub HWND);

    impl Hidden {
        pub fn new(title: &str) -> Self {
            let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), PCWSTR(t.as_ptr()), WS_CAPTION | WS_SYSMENU, -32000, -32000, 120, 40, None, None, None, None) }.expect("hidden window");
            Self(h)
        }

        pub fn raw(&self) -> isize {
            self.0 .0 as isize
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    /// Разбирать сообщения окон этого потока `ms` миллисекунд (вместо `sleep`, когда другой поток шлёт им сообщения).
    pub fn pump(ms: u64) {
        use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
        let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while std::time::Instant::now() < until {
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn subclass_and_lookup_on_own_window() {
        let win = Hidden::new("Material HUD unit-test window");
        // скрытое окно — FindWindow его находит, а чужого окна с таким заголовком нет
        assert_eq!(super::find_own_window("Material HUD unit-test window"), win.raw());
        assert_eq!(super::find_own_window("нет такого окна 12345"), 0);
        // окно рабочего стола Проводника — чужое
        assert_eq!(super::find_own_window("Program Manager"), 0);
        super::fix_mouse_reenter(0);
        super::fix_mouse_reenter(win.raw());
        unsafe {
            // клиентская область — всё окно
            assert_eq!(SendMessageW(win.0, super::WM_NCCALCSIZE, Some(WPARAM(1)), Some(LPARAM(0))).0, 0);
            SendMessageW(win.0, super::WM_MOUSELEAVE, None, None);
            SendMessageW(win.0, super::WM_MOUSEMOVE, None, Some(LPARAM(5 | 7 << 16)));
            SendMessageW(win.0, super::WM_MOUSEMOVE, None, Some(LPARAM(5 | 7 << 16)));
        }
        drop(win); // WM_NCDESTROY снимает подкласс
    }

    #[test]
    fn tray_menu_items() {
        use super::TrayAction::*;
        let ids = ["monitor", "planner", "update", "settings", "floating", "autostart", "quit", "separator"];
        let got: Vec<_> = ids.iter().map(|i| super::menu_action(i)).collect();
        assert_eq!(got, [Some(Monitor), Some(Planner), Some(Update), Some(Settings), Some(Floating), Some(Autostart), Some(Quit), None]);
    }

    /// Настоящий значок в трее (как у тестового запуска приложения) — на долю секунды.
    #[test]
    fn tray_icon_texts() {
        let _l = crate::i18n::lock_lang("ru");
        let Some(mut tray) = super::Tray::new(egui::Context::default()) else { return };
        assert_eq!(tray.update_text(), "Проверить обновления");
        tray.set_update("9.9.9");
        assert_eq!(tray.update_text(), "Доступна версия 9.9.9");
        tray.set_update("9.9.9");
        tray.set_autostart(true);
        tray.set_floating(true);
        tray.set_floating(true);
        tray.set_lang(true);
        tray.set_lang(true);
        tray.set_lang(false);
        // меню у капсулы: без окна ничего не показывается
        tray.popup(0);
        assert!(tray.rx.try_recv().is_err());
    }

    #[test]
    fn single_instance_with_test_names() {
        super::TEST_INSTANCE.with(|s| *s.borrow_mut() = Some(format!(".single-{}", std::process::id())));
        // первый «экземпляр» — мы; второй просит первый открыть настройки
        let (tx, rx) = std::sync::mpsc::channel();
        super::listen_second_instance(move || {
            let _ = tx.send(());
        });
        assert!(super::claim_single_instance());
        assert!(!super::claim_single_instance());
        assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok(), "сигнал дошёл");
    }

    #[test]
    fn small_system_helpers() {
        let (rgba, w, h) = super::icon_rgba(include_bytes!("../assets/tray.png"));
        assert_eq!(rgba.len() as u32, w * h * 4);
        let p = super::cursor_pos();
        assert!(p.x.is_finite() && p.y.is_finite());
        assert!(!super::session_ending());
        assert!(!super::time_zone_key().is_empty());
        // процесс уже вышел — ждать нечего; живой — ждём не дольше заданного
        let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        super::wait_for_exit(pid, 5000);
        super::wait_for_exit(u32::MAX - 1, 10);
        // только https
        super::SIDE_EFFECTS.lock().unwrap().retain(|e| !e.contains("example"));
        super::open_url("http://example.com");
        assert!(!super::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.contains("example")));
        let win = Hidden::new("hwnd-of");
        struct H(isize);
        impl raw_window_handle::HasWindowHandle for H {
            fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
                let mut w = raw_window_handle::Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0).unwrap());
                w.hinstance = None;
                Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw_window_handle::RawWindowHandle::Win32(w)) })
            }
        }
        assert_eq!(super::hwnd_of(&H(win.raw())), win.raw());
        struct NoWin;
        impl raw_window_handle::HasWindowHandle for NoWin {
            fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
                Err(raw_window_handle::HandleError::Unavailable)
            }
        }
        assert_eq!(super::hwnd_of(&NoWin), 0);
    }
}

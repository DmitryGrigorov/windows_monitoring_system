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
            .with_tooltip(t("Material HUD — системный монитор"))
            .with_icon(tray_icon::Icon::from_rgba(rgba, w, h).ok()?)
            .build()
            .ok()?;

        // События трея приходят в обработчики на главном потоке — пересылаем в канал и будим UI.
        let (tx, rx) = channel();
        let tx_menu = std::sync::Mutex::new(tx.clone());
        let c1 = ctx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let a = match e.id().as_ref() {
                "monitor" => TrayAction::Monitor,
                "planner" => TrayAction::Planner,
                "update" => TrayAction::Update,
                "settings" => TrayAction::Settings,
                "floating" => TrayAction::Floating,
                "autostart" => TrayAction::Autostart,
                "quit" => TrayAction::Quit,
                _ => return,
            };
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
        let _ = self.icon.set_tooltip(Some(t("Material HUD — системный монитор")));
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

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Своё имя: запись версии на Tauri («Material HUD») не затрагивается.
const RUN_NAME: &str = "MaterialHudNative";

pub fn autostart_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value::<String, _>(RUN_NAME)).is_ok()
}

/// Запись в HKCU\…\Run: старт тихо, сразу в трей (`--autostart`).
pub fn set_autostart(on: bool) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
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

/* ───────────────────────────── единственный экземпляр ───────────────────────────── */

use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};

/// Имя объекта ядра для единственного экземпляра. `MHUD_INSTANCE=test` даёт отдельное имя: проверочный
/// экземпляр запускается рядом с рабочим и не открывает у него настройки (см. «Как проверять»).
fn instance_name(what: &str) -> Vec<u16> {
    let suffix = std::env::var("MHUD_INSTANCE").map(|s| format!(".{s}")).unwrap_or_default();
    format!("Local\\MaterialHudNative{suffix}.{what}").encode_utf16().chain(std::iter::once(0)).collect()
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

/// HWND видимого окна нашего процесса с таким заголовком (0 — не найдено). Нужен для окон,
/// созданных egui как дополнительные viewport'ы: их дескриптор egui не отдаёт.
pub fn find_own_window(title: &str) -> isize {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let Ok(h) = FindWindowW(windows::core::PCWSTR::null(), windows::core::PCWSTR(wide.as_ptr())) else { return 0 };
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            h.0 as isize
        } else {
            0
        }
    }
}

/// Официальная страница загрузки LibreHardwareMonitor (бесплатная программа, MPL-2.0).
pub const LHM_URL: &str = "https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest";

/// Открыть страницу в браузере по умолчанию. Только https: адрес приходит из сети.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), windows::core::PCWSTR(wide.as_ptr()), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

/// Короткий системный звук: конец фазы Pomodoro, напоминание.
pub fn chime() {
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

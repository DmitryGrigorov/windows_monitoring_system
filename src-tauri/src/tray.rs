//! System tray: menu + dynamic icon that renders the chosen metric
//! (CPU/GPU temperature, FPS or CPU load) as digits on a Material tonal chip.

use crate::metrics::model::Metrics;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

pub struct TrayHandles {
    pub tray: TrayIcon,
    pub levels: Vec<CheckMenuItem<Wry>>,
    pub topmost: CheckMenuItem<Wry>,
    pub lock: CheckMenuItem<Wry>,
    pub click_through: CheckMenuItem<Wry>,
    pub autostart: CheckMenuItem<Wry>,
    pub taskbar: CheckMenuItem<Wry>,
    pub floating: CheckMenuItem<Wry>,
    pub level_menu: Submenu<Wry>,
    pub plain: Vec<(MenuItem<Wry>, &'static str)>,
    pub en: bool,
    pub last_label: String,
    pub menu: Menu<Wry>,
    /// "Version … available" + separator at the top of the menu, present only while offered.
    pub update_item: MenuItem<Wry>,
    pub update_sep: PredefinedMenuItem<Wry>,
    pub update_version: Option<String>,
}

fn update_text(v: &str, en: bool) -> String {
    if en { format!("Version {v} available — download") } else { format!("Доступна версия {v} — скачать") }
}

/// Show (`Some(version)`) or remove the update item.
pub fn set_update(h: &mut TrayHandles, version: Option<&str>) {
    if h.update_version.as_deref() == version {
        return;
    }
    match version {
        Some(v) => {
            let _ = h.update_item.set_text(update_text(v, h.en));
            if h.update_version.is_none() {
                let _ = h.menu.insert_items(&[&h.update_item, &h.update_sep], 0);
            }
        }
        None => {
            let _ = h.menu.remove(&h.update_item);
            let _ = h.menu.remove(&h.update_sep);
        }
    }
    h.update_version = version.map(str::to_string);
}

const LEVEL_NAMES: [(&str, &str); 5] = [
    ("Выкл", "Off"),
    ("Уровень 1 — FPS", "Level 1 — FPS"),
    ("Уровень 2 — Лента SteamOS", "Level 2 — SteamOS bar"),
    ("Уровень 3 — Компактный", "Level 3 — Compact"),
    ("Уровень 4 — Дашборд", "Level 4 — Dashboard"),
];

/// (id, Russian, English) for every menu label.
const TEXTS: [(&str, &str, &str); 14] = [
    ("levels", "Уровень оверлея", "Overlay level"),
    ("settings", "Настройки", "Settings"),
    ("processes", "Топ процессов", "Top processes"),
    ("htop", "Системный монитор и процессы", "System monitor and processes"),
    ("planner", "Календарь, задачи и Pomodoro", "Calendar, tasks and Pomodoro"),
    ("admin", "Перезапустить от администратора", "Restart as administrator"),
    ("admin_on", "Запущено от администратора", "Running as administrator"),
    ("taskbar", "Капсула на панели задач", "Capsule on the taskbar"),
    ("floating", "Плавающий виджет (оверлей)", "Floating widget (overlay)"),
    ("topmost", "Поверх всех окон", "Always on top"),
    ("lock", "Заблокировать позицию", "Lock position"),
    ("clickthrough", "Пропускать клики (click-through)", "Click-through"),
    ("autostart", "Автозапуск с Windows", "Start with Windows"),
    ("quit", "Выход", "Quit"),
];

fn text(id: &str, en: bool) -> &'static str {
    let t = TEXTS.iter().find(|t| t.0 == id).expect("menu text");
    if en { t.2 } else { t.1 }
}

pub fn build(app: &AppHandle, core: &crate::config::Core) -> tauri::Result<TrayHandles> {
    let en = core.en;
    let levels: Vec<CheckMenuItem<Wry>> = LEVEL_NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| CheckMenuItem::with_id(app, format!("level:{i}"), if en { name.1 } else { name.0 }, true, core.level == i as u64, None::<&str>))
        .collect::<Result<_, _>>()?;
    let level_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = levels.iter().map(|l| l as _).collect();
    let level_menu = Submenu::with_id_and_items(app, "levels", text("levels", en), true, &level_refs)?;

    let settings = MenuItem::with_id(app, "settings", text("settings", en), true, None::<&str>)?;
    let processes = MenuItem::with_id(app, "processes", text("processes", en), true, None::<&str>)?;
    let htop = MenuItem::with_id(app, "htop", text("htop", en), true, None::<&str>)?;
    let planner = MenuItem::with_id(app, "planner", text("planner", en), true, None::<&str>)?;
    // Elevation is fixed for the life of the process: the item is either an action or a status line.
    let elevated = crate::metrics::is_elevated();
    let admin = MenuItem::with_id(app, "admin", text(if elevated { "admin_on" } else { "admin" }, en), !elevated, None::<&str>)?;
    let taskbar = CheckMenuItem::with_id(app, "taskbar", text("taskbar", en), true, core.taskbar_on, None::<&str>)?;
    let floating = CheckMenuItem::with_id(app, "floating", text("floating", en), true, core.floating, None::<&str>)?;
    let topmost = CheckMenuItem::with_id(app, "topmost", text("topmost", en), true, !core.layer_desktop, None::<&str>)?;
    let lock = CheckMenuItem::with_id(app, "lock", text("lock", en), true, core.locked, None::<&str>)?;
    let click_through =
        CheckMenuItem::with_id(app, "clickthrough", text("clickthrough", en), true, core.click_through, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(app, "autostart", text("autostart", en), true, core.autostart, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", text("quit", en), true, None::<&str>)?;
    let sep = || PredefinedMenuItem::separator(app);

    let menu = Menu::with_items(
        app,
        &[&settings, &planner, &htop, &processes, &sep()?, &taskbar, &floating, &level_menu, &topmost, &lock, &click_through, &sep()?, &autostart, &admin, &sep()?, &quit],
    )?;

    let update_item = MenuItem::with_id(app, "update", "", true, None::<&str>)?;
    let update_sep = PredefinedMenuItem::separator(app)?;

    let tray = TrayIconBuilder::with_id("main")
        .icon(render_icon("--", [0x9E, 0xCA, 0xFF]))
        .tooltip("Material HUD")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| crate::on_menu(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::open_settings(tray.app_handle());
            }
        })
        .build(app)?;

    let mut plain = vec![(settings, "settings"), (processes, "processes"), (htop, "htop"), (planner, "planner"), (quit, "quit")];
    if !elevated {
        plain.push((admin.clone(), "admin"));
    }
    Ok(TrayHandles { tray, levels, topmost, lock, click_through, autostart, taskbar, floating, level_menu, plain, en, last_label: String::new(), menu, update_item, update_sep, update_version: None })
}

pub fn sync_checks(h: &TrayHandles, core: &crate::config::Core) {
    for (i, item) in h.levels.iter().enumerate() {
        let _ = item.set_checked(core.level == i as u64);
    }
    let _ = h.topmost.set_checked(!core.layer_desktop);
    let _ = h.lock.set_checked(core.locked);
    let _ = h.click_through.set_checked(core.click_through);
    let _ = h.autostart.set_checked(core.autostart);
    let _ = h.taskbar.set_checked(core.taskbar_on);
    let _ = h.floating.set_checked(core.floating);
}

/// Relabel the menu after a language switch.
pub fn set_language(h: &mut TrayHandles, en: bool) {
    if h.en == en {
        return;
    }
    h.en = en;
    for (i, item) in h.levels.iter().enumerate() {
        let _ = item.set_text(if en { LEVEL_NAMES[i].1 } else { LEVEL_NAMES[i].0 });
    }
    let _ = h.level_menu.set_text(text("levels", en));
    for (item, id) in &h.plain {
        let _ = item.set_text(text(id, en));
    }
    let _ = h.topmost.set_text(text("topmost", en));
    let _ = h.lock.set_text(text("lock", en));
    let _ = h.click_through.set_text(text("clickthrough", en));
    let _ = h.autostart.set_text(text("autostart", en));
    let _ = h.taskbar.set_text(text("taskbar", en));
    let _ = h.floating.set_text(text("floating", en));
    if let Some(v) = &h.update_version {
        let _ = h.update_item.set_text(update_text(v, en));
    }
}

/// Update icon + tooltip; the icon is only re-rendered when the label changes.
pub fn update(h: &mut TrayHandles, m: &Metrics, metric: &str, warn: f32, crit: f32) {
    let (value, is_temp): (Option<f32>, bool) = match metric {
        "gpuTemp" => (m.gpu.as_ref().and_then(|g| g.temp_c), true),
        "fps" => (m.fps.fps, false),
        "cpu" => (Some(m.cpu.usage), false),
        "gpu" => (m.gpu.as_ref().map(|g| g.usage), false),
        _ => (m.cpu.temp_c, true),
    };
    // No reading for the chosen metric (CPU temperature without AIDA64 / LibreHardwareMonitor, FPS
    // without a game): show the matching load instead of a dead "--".
    let (value, is_temp) = match value {
        Some(_) => (value, is_temp),
        None if metric == "gpuTemp" || metric == "gpu" => (m.gpu.as_ref().map(|g| g.usage).or(Some(m.cpu.usage)), false),
        None => (Some(m.cpu.usage), false),
    };
    let label = value.map(|v| format!("{:.0}", v.min(999.0))).unwrap_or_else(|| "--".into());
    if label != h.last_label {
        let color = match value {
            Some(v) if is_temp && v >= crit => [0xFF, 0xB4, 0xAB],
            Some(v) if is_temp && v >= warn => [0xFF, 0xD8, 0x8A],
            _ => [0x9E, 0xCA, 0xFF],
        };
        let _ = h.tray.set_icon(Some(render_icon(&label, color)));
        h.last_label = label;
    }
    let f = |v: Option<f32>, u: &str| v.map(|v| format!("{v:.0}{u}")).unwrap_or_else(|| "—".into());
    let mut tip = format!(
        "CPU {:.0}%{}  |  RAM {:.1}/{:.0} GB",
        m.cpu.usage,
        m.cpu.temp_c.map(|c| format!(" {c:.0}°C")).unwrap_or_default(),
        m.memory.in_use as f64 / 1073741824.0,
        m.memory.total as f64 / 1073741824.0
    );
    if let Some(g) = &m.gpu {
        tip.push_str(&format!("\nGPU {:.0}% {} {}", g.usage, f(g.temp_c, "°C"), f(g.power_w, " W")));
    }
    if let Some(fps) = m.fps.fps {
        tip.push_str(&format!("\nFPS {fps:.0}"));
    }
    let _ = h.tray.set_tooltip(Some(tip));
}

// 3×5 bitmap digits — enough for a crisp 32×32 tray glyph without a font rasterizer.
const GLYPHS: [(char, [u8; 5]); 11] = [
    ('0', [0b111, 0b101, 0b101, 0b101, 0b111]),
    ('1', [0b010, 0b110, 0b010, 0b010, 0b111]),
    ('2', [0b111, 0b001, 0b111, 0b100, 0b111]),
    ('3', [0b111, 0b001, 0b111, 0b001, 0b111]),
    ('4', [0b101, 0b101, 0b111, 0b001, 0b001]),
    ('5', [0b111, 0b100, 0b111, 0b001, 0b111]),
    ('6', [0b111, 0b100, 0b111, 0b101, 0b111]),
    ('7', [0b111, 0b001, 0b010, 0b010, 0b010]),
    ('8', [0b111, 0b101, 0b111, 0b101, 0b111]),
    ('9', [0b111, 0b101, 0b111, 0b001, 0b111]),
    ('-', [0b000, 0b000, 0b111, 0b000, 0b000]),
];

pub fn render_icon(text: &str, fg: [u8; 3]) -> Image<'static> {
    const S: usize = 32;
    let mut px = vec![0u8; S * S * 4];
    // Rounded dark tonal container.
    for y in 0..S {
        for x in 0..S {
            let r = 7.0f32;
            let cx = (x as f32 + 0.5).clamp(r, S as f32 - r);
            let cy = (y as f32 + 0.5).clamp(r, S as f32 - r);
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let a = (r - d + 0.5).clamp(0.0, 1.0);
            let i = (y * S + x) * 4;
            px[i..i + 4].copy_from_slice(&[0x1B, 0x1F, 0x26, (a * 255.0) as u8]);
        }
    }
    let chars: Vec<[u8; 5]> = text
        .chars()
        .filter_map(|c| GLYPHS.iter().find(|g| g.0 == c).map(|g| g.1))
        .collect();
    let n = chars.len().max(1);
    let scale = if n <= 2 { 4 } else { 3 };
    let w = n * 3 * scale + (n - 1) * scale;
    let h = 5 * scale;
    let ox = (S - w.min(S)) / 2;
    let oy = (S - h) / 2;
    for (ci, g) in chars.iter().enumerate() {
        for (row, bits) in g.iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = ox + ci * 4 * scale + col * scale + dx;
                        let y = oy + row * scale + dy;
                        if x < S && y < S {
                            let i = (y * S + x) * 4;
                            px[i..i + 4].copy_from_slice(&[fg[0], fg[1], fg[2], 255]);
                        }
                    }
                }
            }
        }
    }
    Image::new_owned(px, S as u32, S as u32)
}

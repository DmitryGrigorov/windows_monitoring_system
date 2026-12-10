//! Настройки: `%APPDATA%\com.materialhud.native\config.json` (camelCase, `#[serde(default)]` везде).
//! Папка своя — конфиг версии на Tauri (`com.materialhud.desktop`) не затрагивается.
//! Новое поле: добавь в структуру с дефолтом — старые файлы читаются.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const APP_ID: &str = "com.materialhud.native";

/// Блоки ленты капсулы; порядок и видимость — в `taskbar.sensors`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SensorId {
    Time,
    Pomodoro,
    Cpu,
    Gpu,
    Ram,
    Power,
    Net,
    Disk,
}

pub const SENSOR_IDS: [SensorId; 8] = [SensorId::Time, SensorId::Pomodoro, SensorId::Cpu, SensorId::Gpu, SensorId::Ram, SensorId::Power, SensorId::Disk, SensorId::Net];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorSlot {
    pub id: SensorId,
    /// Показывать в капсуле на панели задач.
    pub visible: bool,
    /// Показывать в плавающей капсуле; `None` (конфиг до 0.3.1) — как в панели задач.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floating: Option<bool>,
}

impl SensorSlot {
    pub fn shown(&self, floating: bool) -> bool {
        if floating {
            self.floating.unwrap_or(self.visible)
        } else {
            self.visible
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct System {
    /// "ru" | "en"
    pub language: String,
    /// Период опроса метрик.
    pub interval_ms: u64,
    pub updates: Updates,
    /// Подсказка «нет датчиков процессора — скачайте LibreHardwareMonitor» уже показана (один раз).
    pub sensors_hint_shown: bool,
    /// Откуда брать температуру и мощность процессора: `auto` (LibreHardwareMonitor, затем AIDA64, затем
    /// встроенный), `lhm`, `aida`, `builtin` (своё чтение через драйвер PawnIO).
    pub sensor_source: String,
}

/// Проверка новой версии.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Updates {
    /// Проверять автоматически (через минуту после старта и каждые 6 часов).
    pub check: bool,
    /// Версия, о которой больше не напоминать.
    pub skipped: String,
}

impl Default for Updates {
    fn default() -> Self {
        Self { check: true, skipped: String::new() }
    }
}

impl Default for System {
    fn default() -> Self {
        // По умолчанию русский, как в версии на Tauri; язык Windows не используется (так просил автор).
        Self { language: "ru".into(), interval_ms: 1000, updates: Updates::default(), sensors_hint_shown: false, sensor_source: "auto".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Thresholds {
    pub temp_warn: f32,
    pub temp_crit: f32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self { temp_warn: 75.0, temp_crit: 90.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Theme {
    /// Seed-цвет Material You.
    pub seed: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self { seed: "#3F51B5".into() }
    }
}

/// Капсула в панели задач Windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Taskbar {
    pub enabled: bool,
    /// auto — левый край, когда панель Windows 11 по центру, иначе слева от трея.
    pub position: String,
    /// Отступ от края / трея, логические пиксели.
    pub offset: f32,
    pub sensors: Vec<SensorSlot>,
    /// Микро-график CPU рядом с числом: "breakdown" | "spark" | "none".
    pub cpu_graph: String,
    pub show_temps: bool,
    pub show_date: bool,
    pub show_seconds: bool,
    pub hour12: bool,
    pub font: String,
    pub font_size: f32,
    /// Тонкие вертикальные линии между блоками капсулы.
    pub dividers: bool,
    /// Линии и по внешним краям капсулы (отделяют её от значков самой панели задач).
    pub edge_dividers: bool,
    /// Вид разделителя: прозрачность в % (10–60) и длина в % толщины панели (30–100).
    pub divider_opacity: f32,
    pub divider_length: f32,
}

impl Default for Taskbar {
    fn default() -> Self {
        Self {
            enabled: true,
            position: "auto".into(),
            offset: 8.0,
            sensors: SENSOR_IDS.iter().map(|id| SensorSlot { id: *id, visible: *id != SensorId::Disk, floating: None }).collect(),
            cpu_graph: "breakdown".into(),
            show_temps: true,
            show_date: true,
            show_seconds: false,
            hour12: false,
            font: "Segoe UI".into(),
            font_size: 13.0,
            dividers: false,
            edge_dividers: true,
            divider_opacity: 22.0,
            divider_length: 50.0,
        }
    }
}

/// Плавающая капсула — отдельная «таблетка» с теми же блоками поверх всех окон (как мини-бейдж World Clock).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Floating {
    pub enabled: bool,
    /// Левый верхний угол в логических пикселях экрана; `None` — правый верхний угол основного монитора.
    pub x: Option<f32>,
    pub y: Option<f32>,
    /// Непрозрачность подложки, %.
    pub opacity: f32,
    /// Режим призрака: `off`; `ghost` — под курсором полупрозрачная, щелчки работают; `fade` — под курсором
    /// почти исчезает и пропускает щелчки в окно под ней (Ctrl возвращает); `away` — тусклая, пока курсор в стороне.
    pub ghost: String,
    /// Непрозрачность капсулы в тусклом состоянии, %.
    pub ghost_opacity: f32,
    /// Блоки друг под другом (столбик), а не в строку.
    pub vertical: bool,
    /// С какой стороны столбика открывается карточка: `auto` (справа, а если там нет места — слева), `left`, `right`.
    pub card_side: String,
    /// Щелчки сквозь капсулу (значок в её правом нижнем углу): мышь уходит в окно под ней, Ctrl возвращает.
    /// Капсула при этом тусклая всегда, кроме зажатого Ctrl.
    pub click_through: bool,
    /// Оставаться поверх полноэкранных игр и приложений (иначе капсула на это время прячется).
    pub over_games: bool,
}

impl Default for Floating {
    fn default() -> Self {
        Self { enabled: false, x: None, y: None, opacity: 92.0, ghost: "off".into(), ghost_opacity: 20.0, vertical: false, card_side: "auto".into(), click_through: false, over_games: false }
    }
}

impl Floating {
    pub const GHOST_MODES: [&str; 4] = ["off", "ghost", "fade", "away"];

    /// Нужен ли призрак: выбран режим или включены щелчки насквозь (тогда капсула тусклая всегда).
    pub fn ghost_on(&self) -> bool {
        self.click_through || self.ghost != "off"
    }

    /// Пропускает ли капсула мышь, пока Ctrl не зажат.
    pub fn passes_clicks(&self) -> bool {
        self.click_through || self.ghost == "fade"
    }
}

/// Часы: зона «local» — пояс Windows, остальные — идентификаторы IANA.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockZone {
    pub id: String,
    pub time_zone: String,
    /// Своё название; пусто — город из идентификатора.
    #[serde(default)]
    pub label: String,
}

impl ClockZone {
    pub fn local() -> Self {
        Self { id: "z-local".into(), time_zone: "local".into(), label: String::new() }
    }
}

/// Мировые часы. Активная зона — главный пояс виджета (время в капсуле).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Clocks {
    pub zones: Vec<ClockZone>,
    pub active_id: String,
}

impl Default for Clocks {
    fn default() -> Self {
        Self { zones: vec![ClockZone::local(), ClockZone { id: "z-moscow".into(), time_zone: "Europe/Moscow".into(), label: String::new() }], active_id: "z-local".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pomodoro {
    /// Встроенный профиль: "classic" | "deep50" | "deep90".
    pub profile_id: String,
    pub auto_start_breaks: bool,
    pub auto_start_work: bool,
    /// Звук в конце фазы.
    pub sound: bool,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Self { profile_id: "classic".into(), auto_start_breaks: true, auto_start_work: false, sound: true }
    }
}

/// Напоминания о задачах со временем.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Notifications {
    pub enabled: bool,
    /// За сколько минут до времени задачи напоминать.
    pub minutes_before: i64,
}

impl Default for Notifications {
    fn default() -> Self {
        Self { enabled: true, minutes_before: 10 }
    }
}

/// Рабочий день планировщика: пояс, рабочие часы, обед и буфер между встречами (минуты от полуночи).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkDay {
    /// Рабочий пояс: IANA или "local" (пояс Windows); пусто — ещё не выбран, планировщик спросит.
    pub zone: String,
    pub start: u32,
    pub end: u32,
    pub lunch_start: u32,
    pub lunch_end: u32,
    /// Наименьший промежуток между встречами.
    pub buffer: u32,
}

impl Default for WorkDay {
    fn default() -> Self {
        Self { zone: String::new(), start: 9 * 60, end: 19 * 60, lunch_start: 13 * 60, lunch_end: 14 * 60, buffer: 10 }
    }
}

/// Окно «Системный монитор».
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Monitor {
    /// Открытый раздел: "cpu" | "gpu" | "ram" | "net" | "disk" | "power" | "processes".
    pub tab: String,
    /// Процессы деревом (как F5 в htop).
    pub tree: bool,
    /// Чьи процессы показывать: "all" | "mine" | "system".
    pub owner: String,
    /// Только процессы, которые сейчас что-то делают (CPU или диск).
    pub active_only: bool,
    /// Только процессы с видеопамятью.
    pub vram_only: bool,
    /// Столбцы, которые пользователь выключил (ключи: pid, user, priority, cpu, mem, vram, private, disk, threads, time).
    pub hidden_columns: Vec<String>,
    /// Колонка сортировки и направление.
    pub sort: String,
    pub sort_desc: bool,
    /// Период обновления списка процессов.
    pub refresh_ms: u64,
}

impl Default for Monitor {
    fn default() -> Self {
        Self { tab: "processes".into(), tree: true, owner: "all".into(), active_only: false, vram_only: false, hidden_columns: vec!["private".into()], sort: "cpu".into(), sort_desc: true, refresh_ms: 1500 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub system: System,
    pub thresholds: Thresholds,
    pub theme: Theme,
    pub taskbar: Taskbar,
    pub floating: Floating,
    pub monitor: Monitor,
    pub clocks: Clocks,
    pub pomodoro: Pomodoro,
    pub notifications: Notifications,
    pub work_day: WorkDay,
    /// Открытая вкладка планировщика: "calendar" | "board" | "pomodoro" | "zones".
    pub planner_tab: String,
    /// Режим календаря планировщика: "year" | "month" | "week" (пусто — месяц).
    pub planner_view: String,
}

impl AppConfig {
    /// Разбор JSON с подстановкой значений по умолчанию.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut cfg: AppConfig = serde_json::from_str(text).map_err(|e| e.to_string())?;
        // блоки, появившиеся в новой версии, дописываются в конец ленты
        for id in SENSOR_IDS {
            if !cfg.taskbar.sensors.iter().any(|s| s.id == id) {
                cfg.taskbar.sensors.push(SensorSlot { id, visible: false, floating: Some(false) });
            }
        }
        if cfg.taskbar.font.trim().is_empty() {
            cfg.taskbar.font = Taskbar::default().font;
        }
        cfg.system.interval_ms = cfg.system.interval_ms.clamp(250, 10_000);
        cfg.monitor.refresh_ms = cfg.monitor.refresh_ms.clamp(500, 10_000);
        let w = &mut cfg.work_day;
        w.end = w.end.clamp(60, 24 * 60);
        w.start = w.start.min(w.end - 30);
        w.lunch_end = w.lunch_end.min(24 * 60);
        w.lunch_start = w.lunch_start.min(w.lunch_end);
        w.buffer = w.buffer.min(60);
        // без зон часы показать нечего; активная зона должна существовать
        if cfg.clocks.zones.is_empty() {
            cfg.clocks.zones.push(ClockZone::local());
        }
        if !cfg.clocks.zones.iter().any(|z| z.id == cfg.clocks.active_id) {
            cfg.clocks.active_id = cfg.clocks.zones[0].id.clone();
        }
        cfg.notifications.minutes_before = cfg.notifications.minutes_before.clamp(0, 120);
        cfg.floating.opacity = cfg.floating.opacity.clamp(30.0, 100.0);
        cfg.floating.ghost_opacity = cfg.floating.ghost_opacity.clamp(5.0, 90.0);
        if !["auto", "left", "right"].contains(&cfg.floating.card_side.as_str()) {
            cfg.floating.card_side = "auto".into();
        }
        if !Floating::GHOST_MODES.contains(&cfg.floating.ghost.as_str()) {
            cfg.floating.ghost = "off".into();
        }
        Ok(cfg)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

pub fn data_dir() -> PathBuf {
    #[cfg(not(test))]
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    // тесты пишут файлы в свою временную папку, а не в настоящий %APPDATA% автора
    #[cfg(test)]
    let base = std::env::temp_dir().join(format!("mhud-test-{}", std::process::id()));
    let dir = base.join(APP_ID);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

/// Загрузка: при первом запуске создаём файл с настройками по умолчанию.
pub fn load() -> AppConfig {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        // BOM ставят Блокнот и PowerShell 5: с ним конфиг не разбирался и молча сбрасывался на умолчания
        Ok(text) => AppConfig::from_json(text.trim_start_matches('\u{feff}')).unwrap_or_default(),
        Err(_) => {
            let cfg = AppConfig::default();
            save(&cfg);
            cfg
        }
    }
}

/// Атомарная запись: во временный файл, затем переименование.
pub fn save(cfg: &AppConfig) {
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, cfg.to_json()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_file_gets_defaults_and_missing_blocks() {
        let cfg = AppConfig::from_json(r#"{"taskbar":{"dividers":true,"sensors":[{"id":"cpu","visible":true}]}}"#).unwrap();
        assert!(cfg.taskbar.dividers);
        assert_eq!(cfg.taskbar.font_size, 13.0);
        assert_eq!(cfg.taskbar.sensors.len(), SENSOR_IDS.len());
        assert_eq!(cfg.taskbar.sensors[0], SensorSlot { id: SensorId::Cpu, visible: true, floating: None });
        assert!(!cfg.taskbar.sensors.iter().find(|s| s.id == SensorId::Time).unwrap().visible);
    }

    #[test]
    fn round_trip() {
        let cfg = AppConfig::default();
        assert_eq!(AppConfig::from_json(&cfg.to_json()).unwrap(), cfg);
    }

    #[test]
    fn floating_blocks_follow_taskbar_until_set() {
        let cfg = AppConfig::from_json(r#"{"taskbar":{"sensors":[{"id":"cpu","visible":true},{"id":"gpu","visible":false,"floating":true}]}}"#).unwrap();
        let cpu = cfg.taskbar.sensors.iter().find(|s| s.id == SensorId::Cpu).unwrap();
        let gpu = cfg.taskbar.sensors.iter().find(|s| s.id == SensorId::Gpu).unwrap();
        assert!(cpu.shown(false) && cpu.shown(true));
        assert!(!gpu.shown(false) && gpu.shown(true));
        // новый блок, дописанный в конец сам, скрыт в обеих капсулах
        let time = cfg.taskbar.sensors.iter().find(|s| s.id == SensorId::Time).unwrap();
        assert!(!time.shown(false) && !time.shown(true));
        // поле `floating` не пишется, пока его не задали
        let json = serde_json::to_string(&cfg.taskbar.sensors[0]).unwrap();
        assert!(!json.contains("floating"), "{json}");
    }

    #[test]
    fn broken_values_are_repaired() {
        let cfg = AppConfig::from_json(
            r#"{"taskbar":{"font":"  "},"system":{"intervalMs":1},"monitor":{"refreshMs":999999},
                "clocks":{"zones":[],"activeId":"nope"},"notifications":{"minutesBefore":-5},
                "floating":{"opacity":0,"ghostOpacity":100,"cardSide":"top","ghost":"boo"}}"#,
        )
        .unwrap();
        assert_eq!(cfg.taskbar.font, "Segoe UI");
        assert_eq!((cfg.system.interval_ms, cfg.monitor.refresh_ms), (250, 10_000));
        assert_eq!(cfg.clocks.zones, vec![ClockZone::local()]);
        assert_eq!(cfg.clocks.active_id, "z-local");
        assert_eq!(cfg.notifications.minutes_before, 0);
        assert_eq!((cfg.floating.opacity, cfg.floating.ghost_opacity), (30.0, 90.0));
        assert_eq!((cfg.floating.card_side.as_str(), cfg.floating.ghost.as_str()), ("auto", "off"));
        // активная зона пропала — главной становится первая
        let cfg = AppConfig::from_json(r#"{"clocks":{"zones":[{"id":"a","timeZone":"Asia/Tokyo"}],"activeId":"b"}}"#).unwrap();
        assert_eq!(cfg.clocks.active_id, "a");
        assert!(AppConfig::from_json("не json").is_err());
    }

    #[test]
    fn ghost_flags() {
        let mut f = Floating::default();
        assert!(!f.ghost_on() && !f.passes_clicks());
        f.ghost = "ghost".into();
        assert!(f.ghost_on() && !f.passes_clicks());
        f.ghost = "fade".into();
        assert!(f.passes_clicks());
        f.ghost = "off".into();
        f.click_through = true;
        assert!(f.ghost_on() && f.passes_clicks());
    }

    #[test]
    fn save_and_load_in_test_folder() {
        let path = config_path();
        assert!(!path.starts_with(std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default()) || std::env::var_os("APPDATA").is_none());
        let _ = std::fs::remove_file(&path);
        // первый запуск — файл создаётся с умолчаниями
        assert_eq!(load(), AppConfig::default());
        assert!(path.exists());
        let mut cfg = AppConfig::default();
        cfg.taskbar.font_size = 17.0;
        save(&cfg);
        assert_eq!(load(), cfg);
        // BOM от Блокнота не сбрасывает настройки
        std::fs::write(&path, format!("\u{feff}{}", cfg.to_json())).unwrap();
        assert_eq!(load(), cfg);
        // испорченный файл — умолчания
        std::fs::write(&path, "{").unwrap();
        assert_eq!(load(), AppConfig::default());
    }
}

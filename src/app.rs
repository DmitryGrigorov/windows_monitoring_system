//! Приложение: окно капсулы (корневое окно eframe; его место и видимость ведёт поток
//! `taskbar`), карточка блока и окно настроек (окна в том же процессе), фоновые потоки
//! метрик и топа процессов, трей.
use crate::card::{self, Cores, HISTORY, TOP_ROWS};
use crate::config::{self, AppConfig, SensorId};
use crate::fonts;
use crate::i18n;
use crate::metrics::model::Metrics;
use crate::metrics::Collector;
use crate::monitor::{self, MonitorUi};
use crate::planner::{self, Notice, NoticeAction, NoticeKind, PlannerUi, PomoCmd};
use crate::pomodoro;
use crate::tasks;
use crate::update;
use crate::zones;
use crate::procman;
use crate::platform::{self, Tray, TrayAction};
use crate::procs::{self, By, Row, Top};
use crate::taskbar;
use crate::theme::{self, alpha, M3};
use crate::view::{self, Input};
use egui::{CornerRadius, Sense, ViewportBuilder, ViewportCommand, ViewportId};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Заголовок окна карточки — по нему находится её HWND.
const CARD_TITLE: &str = "Material HUD card";
/// Заголовок окна плавающей капсулы — по нему находится её HWND.
const FLOAT_TITLE: &str = "Material HUD floating";
/// Поле окна плавающей капсулы под тень.
const FLOAT_MARGIN: f32 = 10.0;
/// Значок «щелчки сквозь капсулу»: радиус области нажатия (и подсветки при наведении).
pub const BADGE_R: f32 = 11.0;

/// Таблетка плавающей капсулы: под значок в правом нижнем углу отведено место (у строки — справа, у
/// столбика — снизу), чтобы он не ложился на блоки. → (размер таблетки, сдвиг центра значка от её
/// правого нижнего угла внутрь). Значок вписан в скругление угла.
pub fn floating_pill(scene: egui::Vec2, vertical: bool) -> (egui::Vec2, egui::Vec2) {
    if vertical {
        (scene + egui::vec2(0.0, 18.0), egui::vec2(13.0, 13.0))
    } else {
        // значок 13 px вплотную к последнему блоку: у блока уже есть свои поля справа
        (scene + egui::vec2(8.0, 0.0), egui::vec2(12.0, 13.0))
    }
}

/// Значок-переключатель щелчков: точка щелчка; щелчки сквозь капсулу — вокруг неё ещё два кольца-волны
/// (внешнее бледнее). Тихий, как подписи блоков; без подложки, при наведении — подсветка, как у блоков.
/// Рисуется без прозрачности призрака: тускнеет только капсула.
pub fn touch_badge(p: &egui::Painter, center: egui::Pos2, through: bool, m3: &M3, fg: egui::Color32, hover: bool) {
    if hover {
        p.circle_filled(center, BADGE_R, alpha(fg, 0.10));
    }
    let color = if through { m3.primary } else { alpha(fg, 0.7) };
    // весь значок — 13 px (внешнее кольцо с толщиной линии)
    p.circle_filled(center, 2.0, color);
    if through {
        p.circle_stroke(center, 4.0, egui::Stroke::new(1.1, alpha(color, 0.8)));
        p.circle_stroke(center, 6.0, egui::Stroke::new(1.1, alpha(color, 0.45)));
    }
}

/// История за последние `HISTORY` тактов (≈ 2 минуты) — графики карточек и спарклайны капсулы.
#[derive(Default, Clone)]
pub struct History {
    pub cpu: Vec<f32>,
    pub gpu: Vec<f32>,
    /// Температуры; 0 — показания не было.
    pub cpu_temp: Vec<f32>,
    pub gpu_temp: Vec<f32>,
    pub pressure: Vec<f32>,
    /// 0 — норма, 1 — растёт, 2 — не хватает.
    pub pressure_level: Vec<u8>,
    pub rx: Vec<f32>,
    pub tx: Vec<f32>,
    pub disk_r: Vec<f32>,
    pub disk_w: Vec<f32>,
    pub power: Vec<f32>,
    /// Графики отдельных устройств: `disk0.active`, `disk0.r`, `disk0.w`, `net:<имя>.rx` / `.tx`,
    /// `gpu:<движок>`. Пропавшее устройство (отключили флешку) уходит из истории.
    pub series: std::collections::BTreeMap<String, Vec<f32>>,
}

fn push<T>(v: &mut Vec<T>, x: T) {
    if v.len() >= HISTORY {
        v.remove(0);
    }
    v.push(x);
}

impl History {
    #[cfg(test)]
    pub fn add_for_test(&mut self, m: &Metrics) {
        self.add(m);
    }

    fn add(&mut self, m: &Metrics) {
        push(&mut self.cpu, m.cpu.usage);
        push(&mut self.gpu, m.gpu.as_ref().map(|g| g.usage).unwrap_or(0.0));
        push(&mut self.cpu_temp, m.cpu.temp_c.unwrap_or(0.0));
        push(&mut self.gpu_temp, m.gpu.as_ref().and_then(|g| g.temp_c).unwrap_or(0.0));
        push(&mut self.pressure, m.memory.pressure);
        push(&mut self.pressure_level, match m.memory.pressure_level {
            "critical" => 2,
            "warn" => 1,
            _ => 0,
        });
        push(&mut self.rx, m.net.rx_bps as f32);
        push(&mut self.tx, m.net.tx_bps as f32);
        push(&mut self.disk_r, m.disk.read_bps as f32);
        push(&mut self.disk_w, m.disk.write_bps as f32);
        push(&mut self.power, m.power.system_w.or(m.power.battery_w).unwrap_or(0.0));
        let mut seen = std::collections::HashSet::new();
        let mut put = |k: String, v: f32| {
            push(self.series.entry(k.clone()).or_default(), v);
            seen.insert(k);
        };
        for d in &m.disk.disks {
            put(format!("disk{}.active", d.index), d.active_pct);
            put(format!("disk{}.r", d.index), d.read_bps as f32);
            put(format!("disk{}.w", d.index), d.write_bps as f32);
        }
        for a in &m.net.adapters {
            put(format!("net:{}.rx", a.name), a.rx_bps as f32);
            put(format!("net:{}.tx", a.name), a.tx_bps as f32);
        }
        if let Some(g) = &m.gpu {
            for (name, v) in &g.engines {
                put(format!("gpu:{name}"), *v);
            }
        }
        self.series.retain(|k, _| seen.contains(k));
    }

    /// График устройства; пустой, если такого нет.
    pub fn series(&self, key: &str) -> &[f32] {
        self.series.get(key).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

/// Последний снимок метрик и история — общие для UI и фонового потока.
#[derive(Default)]
pub struct Shared {
    pub metrics: Option<Metrics>,
    pub hist: History,
}

pub enum Cmd {
    Interval(u64),
    /// Источник датчиков процессора (`system.sensorSource`).
    Source(String),
}

/// Фоновый поток метрик: опрос по таймеру, после каждого опроса — перерисовка.
fn spawn_worker(ctx: egui::Context, shared: Arc<Mutex<Shared>>, mut interval_ms: u64) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    std::thread::Builder::new()
        .name("metrics".into())
        .spawn(move || {
            let mut collector = Collector::new();
            // счётчикам скорости (PDH, загрузка CPU) нужны два замера
            let mut next = Instant::now() + Duration::from_millis(300);
            loop {
                match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Ok(Cmd::Interval(ms)) => {
                        interval_ms = ms;
                        next = next.min(Instant::now() + Duration::from_millis(ms));
                        continue;
                    }
                    Ok(Cmd::Source(s)) => {
                        collector.source = s;
                        // показания нового источника — со следующего замера, без ожидания секунды
                        collector.resample_sensors();
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                #[allow(unused_mut)]
                let mut m = collector.collect(interval_ms);
                // Debug: MHUD_DEMO_NET=1 — вымышленные сети и адреса (снимки для README без личных данных)
                #[cfg(debug_assertions)]
                if std::env::var_os("MHUD_DEMO_NET").is_some() {
                    crate::metrics::net::demo(&mut m.net.adapters);
                }
                // Debug: MHUD_TEST_NO_SENSORS=1 — как на ПК без единого источника датчиков (инструкция, карточка)
                #[cfg(debug_assertions)]
                if std::env::var_os("MHUD_TEST_NO_SENSORS").is_some() {
                    m.sensors = crate::metrics::model::SensorStatus { nvml: m.sensors.nvml, elevated: m.sensors.elevated, pawnio: "missing".into(), ..Default::default() };
                    (m.cpu.temp_c, m.cpu.power_w) = (None, None);
                }
                {
                    let mut s = shared.lock().unwrap();
                    s.hist.add(&m);
                    s.metrics = Some(m);
                }
                ctx.request_repaint();
                next = (next + Duration::from_millis(interval_ms)).max(Instant::now());
            }
        })
        .expect("spawn metrics thread");
    tx
}

fn taskbar_opts(c: &AppConfig) -> taskbar::Opts {
    taskbar::Opts { enabled: c.taskbar.enabled, position: c.taskbar.position.clone(), offset: c.taskbar.offset }
}

/// Открытая карточка блока.
/// Откуда открыта карточка: из капсулы в панели задач или из плавающей капсулы.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Taskbar,
    /// Прямоугольник плавающей капсулы на экране (логические пиксели).
    Floating(egui::Rect),
}

struct CardState {
    kind: SensorId,
    origin: Origin,
    /// Блок капсулы, к которому привязана карточка: левый край и ширина в логических пикселях.
    /// Область блока, по которому открыта карточка (в координатах окна капсулы).
    anchor: egui::Rect,
    /// Закреплённая карточка не закрывается, когда курсор уходит (но закрывается щелчком в стороне).
    pinned: bool,
    /// С какого момента курсор вне капсулы и карточки.
    away_since: Option<Instant>,
    hwnd: isize,
    /// Список «кто нагружает»: показанные строки, их порядок и номер снимка топа.
    rows: Vec<Row>,
    order: Vec<String>,
    top_seq: u64,
    rank_tick: u32,
    cores: Cores,
    cores_ts: u64,
}

/// Раздел монитора для блока капсулы.
fn tab_of(kind: SensorId) -> &'static str {
    match kind {
        SensorId::Cpu => "cpu",
        SensorId::Gpu => "gpu",
        SensorId::Ram => "ram",
        SensorId::Net => "net",
        SensorId::Disk => "disk",
        SensorId::Power => "power",
        SensorId::Time | SensorId::Pomodoro => "processes",
    }
}

fn top_by(kind: SensorId) -> Option<By> {
    match kind {
        SensorId::Cpu => Some(By::Cpu),
        SensorId::Ram => Some(By::Memory),
        _ => None,
    }
}

pub struct App {
    pub cfg: AppConfig,
    saved: AppConfig,
    save_at: Option<Instant>,
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Cmd>,
    top: Arc<Mutex<Top>>,
    procs_tx: Sender<Option<By>>,
    /// Какой топ сейчас заказан потоку `procs` (карточкой или страницей монитора).
    procs_want: Option<By>,
    pm: Arc<Mutex<procman::Shared>>,
    pm_tx: Sender<procman::Cmd>,
    monitor: MonitorUi,
    /// Главное окно (монитор, планировщик, настройки — его разделы) открыто; `section` — на каком разделе.
    window_open: bool,
    pub section: String,
    /// Окно нужно вывести вперёд (его открыли повторно — из трея, двойным щелчком, вторым запуском).
    window_focus: bool,
    /// Pomodoro (состояние и история) и задачи планировщика; пишутся на диск при изменении.
    pomo: pomodoro::Store,
    pomo_saved: pomodoro::State,
    tasks: tasks::Store,
    tasks_saved: tasks::Store,
    planner: PlannerUi,
    /// Карточки напоминаний (новые в конце) и HWND их окна (0 — окна нет).
    notices: Vec<Notice>,
    notify_hwnd: isize,
    pub(crate) m3: M3,
    m3_key: String,
    fonts_family: String,
    tray: Option<Tray>,
    tray_lang: String,
    open_settings: Arc<AtomicBool>,
    /// Открытый раздел настроек.
    pub settings_tab: String,
    /// Проверка новой версии: настройка для потока, канал «проверить сейчас», о какой версии уже сообщили.
    update_enabled: Arc<AtomicBool>,
    update_tx: Sender<()>,
    update_notified: String,
    card: Option<CardState>,
    hwnd: isize,
    last_content: egui::Vec2,
    /// Плавающая капсула: HWND (0 — окна нет) и перетаскивание
    /// (положение курсора и окна в момент нажатия, физические и логические пиксели).
    float_hwnd: isize,
    float_drag: Option<(egui::Pos2, egui::Pos2, bool)>,
    float_tray: Option<bool>,
    started: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Option<Option<String>>, monitor: Option<Option<String>>, filter: String, planner_tab: Option<Option<String>>) -> Self {
        let mut cfg = config::load();
        if let Some(Some(tab)) = &planner_tab {
            cfg.planner_tab = tab.clone();
        }
        if let Some(Some(tab)) = &monitor {
            cfg.monitor.tab = tab.clone();
        }
        i18n::set_lang(&cfg.system.language);
        cc.egui_ctx.set_fonts(fonts::build(&cfg.taskbar.font));
        let shared = Arc::new(Mutex::new(Shared::default()));
        let tx = spawn_worker(cc.egui_ctx.clone(), shared.clone(), cfg.system.interval_ms);
        let _ = tx.send(Cmd::Source(cfg.system.sensor_source.clone()));
        let top = Arc::new(Mutex::new(Top::default()));
        let procs_tx = procs::spawn(cc.egui_ctx.clone(), top.clone());
        let pm = Arc::new(Mutex::new(procman::Shared::default()));
        let pm_tx = procman::spawn(cc.egui_ctx.clone(), pm.clone());
        let open_settings = Arc::new(AtomicBool::new(false));
        {
            let flag = open_settings.clone();
            let ctx = cc.egui_ctx.clone();
            platform::listen_second_instance(move || {
                flag.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            });
        }
        let tray = Tray::new(cc.egui_ctx.clone());
        let pomo = pomodoro::Store::load();
        let update_enabled = Arc::new(AtomicBool::new(cfg.system.updates.check));
        let update_tx = update::spawn(cc.egui_ctx.clone(), update_enabled.clone());
        let tasks = tasks::Store::load();
        let hwnd = platform::hwnd_of(cc);
        platform::fix_mouse_reenter(hwnd);
        taskbar::set_opts(taskbar_opts(&cfg));
        crate::taskbar_layout::spawn();
        taskbar::spawn(hwnd, cc.egui_ctx.clone());
        Self {
            m3: M3::themed(&cfg.theme, theme::dark_mode(&cfg.theme, false)),
            m3_key: String::new(),
            fonts_family: cfg.taskbar.font.clone(),
            saved: cfg.clone(),
            cfg,
            save_at: None,
            shared,
            tx,
            top,
            procs_tx,
            procs_want: None,
            pm,
            pm_tx,
            monitor: MonitorUi::with_filter(filter),
            // аргументы запуска: окно на разделе, который попросили (если несколько — настройки важнее)
            window_open: settings.is_some() || monitor.is_some() || planner_tab.is_some(),
            section: if settings.is_some() { "settings" } else if planner_tab.is_some() { "planner" } else { "monitor" }.into(),
            window_focus: false,
            pomo_saved: pomo.state.clone(),
            pomo,
            tasks_saved: tasks.clone(),
            tasks,
            planner: PlannerUi::default(),
            notices: vec![],
            notify_hwnd: 0,
            tray,
            tray_lang: String::new(),
            open_settings,
            settings_tab: settings.flatten().unwrap_or_else(|| "taskbar".into()),
            update_enabled,
            update_tx,
            update_notified: String::new(),
            card: None,
            hwnd,
            last_content: egui::Vec2::ZERO,
            float_hwnd: 0,
            float_drag: None,
            float_tray: None,
            started: Instant::now(),
        }
    }

    pub fn m3(&self) -> &M3 {
        &self.m3
    }

    /// Копия последнего снимка метрик и истории — для окна монитора.
    pub fn snapshot(&self) -> (Option<Metrics>, History) {
        let s = self.shared.lock().unwrap();
        (s.metrics.clone(), s.hist.clone())
    }

    pub fn top(&self) -> &Arc<Mutex<Top>> {
        &self.top
    }

    pub fn procman(&self) -> &Arc<Mutex<procman::Shared>> {
        &self.pm
    }

    pub fn procman_tx(&self) -> &Sender<procman::Cmd> {
        &self.pm_tx
    }

    pub fn take_monitor(&mut self) -> MonitorUi {
        std::mem::take(&mut self.monitor)
    }

    pub fn put_monitor(&mut self, m: MonitorUi) {
        self.monitor = m;
    }

    /// Открыть Системный монитор (на разделе `tab`, если он задан) и вывести окно вперёд.
    pub fn open_monitor(&mut self, tab: Option<&str>) {
        if let Some(tab) = tab {
            self.cfg.monitor.tab = tab.to_string();
        }
        self.open_section("monitor");
    }

    /// Открыть главное окно на разделе; уже открытое — вывести вперёд.
    pub fn open_section(&mut self, section: &str) {
        self.window_focus = self.window_open;
        self.window_open = true;
        self.section = section.to_string();
    }

    /// Открыть настройки (на разделе `tab`, если он задан).
    pub fn open_settings(&mut self, tab: Option<&str>) {
        if let Some(tab) = tab {
            self.settings_tab = tab.to_string();
        }
        self.open_section("settings");
    }

    /// Окно открыто на этом разделе.
    pub fn shows(&self, section: &str) -> bool {
        self.window_open && self.section == section
    }

    /// Раздел монитора не на экране: поток процессов засыпает, выбор сбрасывается.
    pub fn monitor_hidden(&mut self) {
        self.monitor.closed(&self.pm_tx);
    }

    /// Сцена капсулы с текущими данными — для окна в панели задач и для Live Preview в настройках.
    pub fn capsule_scene(&self, ctx: &egui::Context, tb: &taskbar::TaskbarState, floating: bool) -> view::Scene {
        let s = self.shared.lock().unwrap();
        let utc = chrono::Utc::now();
        let zone = zones::at(&zones::active(&self.cfg.clocks), utc);
        let (st, ms) = (&self.pomo.state, utc.timestamp_millis());
        let pomo = view::Pomo { idle: st.phase == pomodoro::Phase::Idle, running: st.running, is_break: st.phase.is_break(), progress: st.progress(ms), text: pomodoro::clock(pomodoro::display_ms(st, &self.cfg.pomodoro, ms)) };
        view::build(ctx, &Input { cfg: &self.cfg, m3: &self.m3, metrics: s.metrics.as_ref(), cpu_hist: &s.hist.cpu, tb, zone: &zone, pomo: &pomo, floating, vertical: floating && self.cfg.floating.vertical })
    }

    pub fn sync_tray_autostart(&self) {
        if let Some(tr) = &self.tray {
            tr.set_autostart(platform::autostart_enabled());
        }
    }

    pub fn check_update_now(&self) {
        let _ = self.update_tx.send(());
    }

    /// Новая версия: пункт в меню трея и одна карточка на версию (пока её не пропустили).
    fn sync_update(&mut self) {
        let st = update::state();
        let version = st.latest.clone().filter(|v| st.newer && *v != self.cfg.system.updates.skipped).unwrap_or_default();
        if let Some(tr) = &mut self.tray {
            tr.set_update(&version);
        }
        if !version.is_empty() && self.update_notified != version {
            self.update_notified = version.clone();
            let notes = st.notes.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} {}", i18n::t("Сейчас установлена"), st.current));
            self.notices.push(Notice { kind: NoticeKind::Update(version.clone()), title: format!("Windows Monitoring System {version} — {}", i18n::t("новая версия")), text: notes, at: Instant::now() });
        }
    }

    /// Нет ни одного источника датчиков процессора (LibreHardwareMonitor, AIDA64, PawnIO): один раз за всё время
    /// мягко предлагаем инструкцию — раздел «Источники данных». Не раньше чем через 20 с после старта — источник
    /// мог ещё не запуститься.
    fn sync_sensors_hint(&mut self) {
        if self.cfg.system.sensors_hint_shown || self.started.elapsed() < Duration::from_secs(20) {
            return;
        }
        let missing = self.shared.lock().unwrap().metrics.as_ref().map(|m| !m.sensors.lhm);
        match missing {
            Some(true) => {
                self.cfg.system.sensors_hint_shown = true;
                self.notices.push(Notice { kind: NoticeKind::Sensors, title: i18n::t("Подключим датчики процессора?"), text: i18n::t("Покажем, как их включить, — по желанию"), at: Instant::now() });
            }
            // источник есть — подсказка не нужна и в будущем: пользователь уже знает, откуда данные
            Some(false) => self.cfg.system.sensors_hint_shown = true,
            None => {}
        }
    }

    pub fn tasks(&self) -> &tasks::Store {
        &self.tasks
    }

    pub fn tasks_mut(&mut self) -> &mut tasks::Store {
        &mut self.tasks
    }

    pub fn pomo(&self) -> &pomodoro::Store {
        &self.pomo
    }

    pub fn take_planner(&mut self) -> PlannerUi {
        std::mem::take(&mut self.planner)
    }

    pub fn put_planner(&mut self, p: PlannerUi) {
        self.planner = p;
    }

    #[cfg(test)]
    pub fn planner_cal(&self) -> Option<&crate::calendar::Calendar> {
        self.planner.cal()
    }

    /// Открыть планировщик (на вкладке `tab`, если она задана) и вывести окно вперёд.
    pub fn open_planner(&mut self, tab: Option<&str>) {
        if let Some(tab) = tab {
            self.cfg.planner_tab = tab.to_string();
        }
        self.open_section("planner");
    }

    /// «3 сессии · 75 мин фокуса» за сегодня.
    pub fn pomo_today(&self) -> String {
        let midnight = chrono::Local::now().date_naive().and_hms_opt(0, 0, 0).and_then(|d| d.and_local_timezone(chrono::Local).single()).map(|d| d.timestamp_millis()).unwrap_or(0);
        let (n, min) = self.pomo.stats_since(midnight);
        format!("{}: {n} · {min} {}", i18n::t("Сессий фокуса"), i18n::t("мин"))
    }

    /// Команда Pomodoro из капсулы, карточки или планировщика.
    pub fn pomo_cmd(&mut self, cmd: PomoCmd) {
        let now = chrono::Utc::now().timestamp_millis();
        let cfg = self.cfg.pomodoro.clone();
        let event = match cmd {
            PomoCmd::Toggle => {
                self.pomo.state.toggle(&cfg, now);
                None
            }
            PomoCmd::Reset => {
                self.pomo.state.reset();
                None
            }
            PomoCmd::Plus => {
                self.pomo.state.adjust(true, now);
                None
            }
            PomoCmd::Minus => {
                self.pomo.state.adjust(false, now);
                None
            }
            // пропуск фазы: следующая начинается, но незаконченный фокус в историю не идёт
            PomoCmd::Skip => self.pomo.state.advance(&cfg, now, false, &mut self.pomo.history),
        };
        // о пропуске сообщать незачем — пользователь сам нажал кнопку
        let _ = event;
    }

    fn pomo_event(&mut self, ev: pomodoro::Event) {
        let p = pomodoro::profile(&self.cfg.pomodoro.profile_id);
        let (title, text) = match ev {
            pomodoro::Event::WorkDone(next) => (i18n::t("Фокус завершён"), format!("{} · {} {}", i18n::t(next.label()), if next == pomodoro::Phase::Long { p.long } else { p.short }, i18n::t("мин"))),
            pomodoro::Event::BreakDone => (i18n::t("Перерыв закончился"), i18n::t("Пора вернуться к фокусу")),
        };
        self.notices.retain(|n| n.kind != NoticeKind::Pomo);
        self.notices.push(Notice { kind: NoticeKind::Pomo, title, text, at: Instant::now() });
        if self.cfg.pomodoro.sound {
            platform::chime();
        }
    }

    /// Раз в такт: конец фазы Pomodoro, напоминания о задачах, запись изменений на диск.
    fn tick_planner(&mut self, ctx: &egui::Context) {
        let now = chrono::Utc::now().timestamp_millis();
        let cfg = self.cfg.pomodoro.clone();
        if let Some(ev) = self.pomo.state.tick(&cfg, now, &mut self.pomo.history) {
            self.pomo_event(ev);
        }
        if self.pomo.state != self.pomo_saved {
            self.pomo_saved = self.pomo.state.clone();
            self.pomo.save(now);
        }
        if self.cfg.notifications.enabled {
            let local = chrono::Local::now().naive_local();
            let due = self.tasks.due(local, self.cfg.notifications.minutes_before);
            for t in self.tasks.tasks.iter().filter(|t| due.contains(&t.id)) {
                let time = t.time.map(|x| x.format("%H:%M").to_string()).unwrap_or_default();
                self.notices.push(Notice { kind: NoticeKind::Task(t.id), title: t.title.clone(), text: format!("{} {time}", i18n::t("Сегодня в")), at: Instant::now() });
                platform::chime();
            }
        }
        if self.tasks != self.tasks_saved {
            self.tasks.save();
            self.tasks_saved = self.tasks.clone();
        }
        // сообщение Pomodoro закрывается само, напоминание о задаче ждёт ответа
        self.notices.retain(|n| n.kind != NoticeKind::Pomo || n.at.elapsed() < Duration::from_secs(12));
        if self.notices.len() > 4 {
            let extra = self.notices.len() - 4;
            self.notices.drain(..extra);
        }
        if !self.notices.is_empty() {
            // Окна напоминаний ещё нет, а капсула может быть скрыта вместе с панелью задач — тогда
            // `ui()` не вызывается. Один кадр «вслепую» создаёт окно; дальше оно само держит `ui()`.
            if self.notify_hwnd == 0 {
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if self.pomo.state.running {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn notify_ui(&mut self, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        if self.notices.is_empty() {
            self.notify_hwnd = 0;
            return;
        }
        let size = planner::notify_size(self.notices.len());
        // правый нижний угол рабочей области, но не ниже верхнего края панели задач
        let (band, work) = taskbar::geometry();
        let scale = tb.scale.max(1.0);
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1920.0, 1080.0));
        let (right, mut bottom) = if work[2] > work[0] { (work[2] as f32 / scale, work[3] as f32 / scale) } else { (monitor.x, monitor.y - 48.0) };
        if band[3] > band[1] && tb.edge == taskbar::Edge::Bottom {
            bottom = bottom.min(band[1] as f32 / scale);
        }
        let builder = ViewportBuilder::default()
            .with_title(planner::NOTIFY_TITLE)
            .with_transparent(true)
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_always_on_top()
            .with_position([(right - size.x).round(), (bottom - size.y).round()])
            .with_inner_size(size)
            // как и карточка: скрыто, пока с окна не снята рамка
            .with_visible(self.notify_hwnd != 0);
        let m3 = self.m3.clone();
        let mut action = None;
        crate::app::show_child(ctx, ViewportId::from_hash_of("notify"), builder, |ui, _class| {
            action = planner::notify_ui(ui, &m3, &self.notices);
        });
        taskbar::make_tool_window(self.notify_hwnd);
        if self.notify_hwnd == 0 {
            self.notify_hwnd = platform::find_own_window(planner::NOTIFY_TITLE);
            if self.notify_hwnd != 0 {
                platform::fix_mouse_reenter(self.notify_hwnd);
                taskbar::make_tool_window(self.notify_hwnd);
                ctx.request_repaint();
            }
        }
        let task_of = |n: &Notice| if let NoticeKind::Task(id) = n.kind { Some(id) } else { None };
        match action {
            Some(NoticeAction::Dismiss(i)) if i < self.notices.len() => {
                self.notices.remove(i);
            }
            Some(NoticeAction::Done(i)) if i < self.notices.len() => {
                if let Some(t) = task_of(&self.notices[i]).and_then(|id| self.tasks.get_mut(id)) {
                    t.set_done(true);
                }
                self.notices.remove(i);
            }
            Some(NoticeAction::OpenUpdate(i)) if i < self.notices.len() => {
                platform::open_url(update::state().url.as_deref().unwrap_or_default());
                self.notices.remove(i);
            }
            Some(NoticeAction::GetSensors(i)) if i < self.notices.len() => {
                // ничего не скачиваем: только открываем инструкцию
                self.open_settings(Some("sources"));
                self.notices.remove(i);
            }
            Some(NoticeAction::SkipUpdate(i)) if i < self.notices.len() => {
                if let NoticeKind::Update(v) = &self.notices[i].kind {
                    self.cfg.system.updates.skipped = v.clone();
                }
                self.notices.remove(i);
            }
            Some(NoticeAction::Snooze(i)) if i < self.notices.len() => {
                if let Some(t) = task_of(&self.notices[i]).and_then(|id| self.tasks.get_mut(id)) {
                    t.snooze_until = Some(chrono::Local::now().naive_local() + chrono::Duration::minutes(10));
                }
                self.notices.remove(i);
            }
            _ => {}
        }
    }

    /// Топ процессов нужен открытой карточке или странице монитора; карточка важнее.
    fn sync_procs_want(&mut self) {
        let want = self.card.as_ref().and_then(|c| top_by(c.kind)).or_else(|| self.shows("monitor").then(|| monitor::top_by(&self.cfg.monitor.tab)).flatten());
        if want != self.procs_want {
            self.procs_want = want;
            let _ = self.procs_tx.send(want);
        }
    }

    /// Капсула следует теме панели задач; пересчёт только при смене темы или seed-цвета.
    fn update_theme(&mut self, ctx: &egui::Context, taskbar_light: bool) {
        let key = format!("{taskbar_light}|{:?}", self.cfg.theme);
        if key != self.m3_key {
            self.m3 = M3::themed(&self.cfg.theme, theme::dark_mode(&self.cfg.theme, taskbar_light));
            self.m3_key = key;
            theme::apply_settings_style(ctx, &self.m3);
        }
        if self.cfg.taskbar.font != self.fonts_family {
            self.fonts_family = self.cfg.taskbar.font.clone();
            ctx.set_fonts(fonts::build(&self.fonts_family));
        }
        if self.tray_lang != self.cfg.system.language {
            self.tray_lang = self.cfg.system.language.clone();
            if let Some(tr) = &mut self.tray {
                tr.set_lang(self.tray_lang == "en");
            }
        }
    }

    /// Изменения конфига: рассылка потокам и сохранение с задержкой 400 мс.
    fn sync_config(&mut self) {
        if self.cfg != self.saved {
            i18n::set_lang(&self.cfg.system.language);
            if self.cfg.system.interval_ms != self.saved.system.interval_ms {
                let _ = self.tx.send(Cmd::Interval(self.cfg.system.interval_ms));
            }
            if self.cfg.system.sensor_source != self.saved.system.sensor_source {
                let _ = self.tx.send(Cmd::Source(self.cfg.system.sensor_source.clone()));
            }
            taskbar::set_opts(taskbar_opts(&self.cfg));
            self.update_enabled.store(self.cfg.system.updates.check, Ordering::Relaxed);
            self.saved = self.cfg.clone();
            self.save_at = Some(Instant::now() + Duration::from_millis(400));
        }
        if self.save_at.is_some_and(|t| Instant::now() >= t) {
            config::save(&self.cfg);
            self.save_at = None;
        }
    }

    fn handle_tray(&mut self) {
        let actions: Vec<TrayAction> = match &self.tray {
            Some(t) => t.rx.try_iter().collect(),
            None => vec![],
        };
        for a in actions {
            self.tray_action(a);
        }
        if self.open_settings.swap(false, Ordering::Relaxed) {
            self.open_settings(None);
        }
    }

    /// Всё, что держится в памяти, — на диск (выход из трея и `on_exit`).
    fn save_all(&mut self) {
        config::save(&self.cfg);
        self.tasks.save();
        self.pomo.save(chrono::Utc::now().timestamp_millis());
    }

    fn tray_action(&mut self, a: TrayAction) {
        {
            match a {
                TrayAction::Monitor => self.open_monitor(None),
                TrayAction::Planner => self.open_planner(None),
                TrayAction::Update => {
                    let st = update::state();
                    if st.newer {
                        platform::open_url(st.url.as_deref().unwrap_or_default());
                    } else {
                        // результат виден в настройках, раздел «Система и обновления»
                        self.check_update_now();
                        self.open_settings(Some("system"));
                    }
                }
                TrayAction::Settings => self.open_settings(None),
                TrayAction::Floating => self.cfg.floating.enabled = !self.cfg.floating.enabled,
                TrayAction::Autostart => {
                    let _ = platform::set_autostart(!platform::autostart_enabled());
                    if let Some(tr) = &self.tray {
                        tr.set_autostart(platform::autostart_enabled());
                    }
                }
                TrayAction::Quit => {
                    crate::journal::write("exit: tray quit");
                    self.save_all();
                    std::process::exit(0);
                }
            }
        }
    }

    /* ───────────────────────────── карточка ───────────────────────────── */

    /// MHUD_DEBUG_CARD=1 — печатать в stderr, почему открылась или закрылась карточка.
    fn card_log(&self, what: &str) {
        // в тестах — всегда в память: падение теста карточки показывает, почему она открылась / закрылась
        #[cfg(test)]
        tests::CARD_TRACE.lock().unwrap_or_else(|e| e.into_inner()).push(what.to_string());
        if std::env::var_os("MHUD_DEBUG_CARD").is_some() {
            eprintln!("{:>8.3} card: {what}", self.started.elapsed().as_secs_f64());
        }
    }

    fn close_card(&mut self, why: &str) {
        if self.card.take().is_some() {
            self.card_log(&format!("close ({why})"));
            taskbar::set_card(0);
        }
    }

    /// Щелчок по блоку: открыть его карточку, повторный щелчок — закрыть.
    fn toggle_card(&mut self, kind: SensorId, zone: egui::Rect, origin: Origin) {
        if self.card.as_ref().is_some_and(|c| c.kind == kind && c.origin == origin) {
            self.close_card("click on its block");
            return;
        }
        // Переход с карточки на карточку: окно то же самое (тот же viewport), оно уже без рамки —
        // его HWND сохраняется, чтобы окно не пряталось на кадр.
        let hwnd = self.card.as_ref().map(|c| c.hwnd).unwrap_or(0);
        if self.card.is_some() {
            self.card_log("close (another block)");
        }
        self.card_log(&format!("open {kind:?}"));
        // удержание автоскрытой панели задач нужно только карточке капсулы в панели
        taskbar::set_card(if origin == Origin::Taskbar { hwnd } else { 0 });
        self.card = Some(CardState {
            kind,
            origin,
            anchor: zone,
            pinned: false,
            away_since: None,
            hwnd,
            rows: vec![],
            order: vec![],
            top_seq: 0,
            rank_tick: 0,
            cores: Cores::default(),
            cores_ts: 0,
        });
    }

    /// Сторож карточки: закрывает её, когда курсор ушёл с капсулы и карточки (через 250 мс), сразу —
    /// по щелчку в стороне (даже закреплённую) и когда капсула скрылась. Положение курсора берётся
    /// из WinAPI: неактивируемые окна не всегда получают уход мыши.
    fn watch_card(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.card else { return };
        let (shown, held) = match c.origin {
            Origin::Taskbar => (taskbar::state().visible, taskbar::cursor_held()),
            Origin::Floating(_) => (self.float_hwnd != 0, taskbar::cursor_held_over(self.float_hwnd, c.hwnd)),
        };
        let close = if !shown {
            Some("capsule hidden")
        } else if held {
            c.away_since = None;
            None
        } else if taskbar::mouse_pressed() {
            Some("click elsewhere")
        } else if c.pinned {
            None
        } else {
            (c.away_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(250)).then_some("cursor left")
        };
        if let Some(why) = close {
            self.close_card(why);
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Обновляет состояние карточки новыми данными: сглаживание ядер и спокойный порядок процессов.
    fn feed_card(&mut self) {
        let Some(c) = &mut self.card else { return };
        if c.kind == SensorId::Cpu {
            let s = self.shared.lock().unwrap();
            if let Some(m) = s.metrics.as_ref().filter(|m| m.ts != c.cores_ts) {
                c.cores_ts = m.ts;
                let raw: Vec<f32> = if m.cpu.breakdown.is_empty() { m.cpu.per_core.clone() } else { m.cpu.breakdown.iter().map(|b| b.total).collect() };
                c.cores.update(&raw);
            }
        }
        let Some(by) = top_by(c.kind) else { return };
        let top = self.top.lock().unwrap();
        if top.seq == c.top_seq || top.by != Some(by) {
            return;
        }
        c.top_seq = top.seq;
        // между полными пересортировками (каждое 5-е обновление, ~10 с) строки двигаются только при явной разнице
        c.rank_tick += 1;
        if c.rank_tick % 5 == 0 {
            c.order.clear();
        }
        let (gap, shown): (f64, fn(f64) -> i64) = match by {
            By::Cpu => (1.0, |v| (v * 10.0).round() as i64),
            By::Memory => (64.0 * 1024.0 * 1024.0, |v| (v / (1024.0 * 1024.0)).round() as i64),
        };
        c.rows = procs::stable_rank(&c.order, procs::group(&top.list, by), TOP_ROWS, gap, shown);
        c.order = c.rows.iter().map(|r| r.name.clone()).collect();
    }

    fn card_ui(&mut self, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        self.feed_card();
        let Some(c) = &self.card else { return };
        let scene = {
            let s = self.shared.lock().unwrap();
            // время, остальные пояса, задачи на сегодня и Pomodoro — для карточек времени и Pomodoro
            let utc = chrono::Utc::now();
            let active = zones::active(&self.cfg.clocks);
            let zone = zones::at(&active, utc);
            let hour12 = self.cfg.taskbar.hour12;
            let others: Vec<(String, String, String, String)> = self
                .cfg
                .clocks
                .zones
                .iter()
                .filter(|z| z.id != active.id)
                .map(|z| {
                    let zt = zones::at(z, utc);
                    (zt.name.clone(), crate::format::time_text(&zt.wall, hour12, false), zones::diff_text(zt.offset_min - zone.offset_min), zones::day_text(&zt, &zone))
                })
                .collect();
            let today = chrono::Local::now().date_naive();
            let agenda: Vec<(String, String)> = self.tasks.on(today).iter().filter(|t| !t.done).map(|t| (t.time.map(|x| x.format("%H:%M").to_string()).unwrap_or_default(), t.title.clone())).collect();
            let tasks = &self.tasks;
            let busy = |d: chrono::NaiveDate| tasks.has_open(d);
            let ms = utc.timestamp_millis();
            let st = &self.pomo.state;
            let pomo = card::PomoCard {
                idle: st.phase == pomodoro::Phase::Idle,
                running: st.running,
                is_break: st.phase.is_break(),
                progress: st.progress(ms),
                text: pomodoro::clock(pomodoro::display_ms(st, &self.cfg.pomodoro, ms)),
                phase: i18n::t(st.phase.label()),
                today: self.pomo_today(),
                profile: i18n::t(pomodoro::profile(&self.cfg.pomodoro.profile_id).name),
            };
            card::build(ctx, &card::Input { kind: c.kind, cfg: &self.cfg, m3: &self.m3, metrics: s.metrics.as_ref(), hist: &s.hist, cores: &c.cores, procs: &c.rows, zone: &zone, others: &others, agenda: &agenda, busy: &busy, pomo: &pomo, pinned: c.pinned })
        };
        // Место: по центру своего блока, над нижней панелью задач (под верхней), в пределах рабочей
        // области. Позиция и размер идут через ViewportBuilder: egui шлёт команды окну только при изменении.
        let (band, work) = taskbar::geometry();
        let scale = tb.scale.max(1.0);
        let gap = 8.0 - card::MARGIN;
        let (bx, by, bb) = (band[0] as f32 / scale, band[1] as f32 / scale, band[3] as f32 / scale);
        let (wl, wt, wr, wb) = (work[0] as f32 / scale, work[1] as f32 / scale, work[2] as f32 / scale, work[3] as f32 / scale);
        let (wl, wt, wr, wb) = if wr > wl { (wl, wt, wr, wb) } else {
            let m = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1920.0, 1080.0));
            (0.0, 0.0, m.x, m.y)
        };
        let (x, y) = match c.origin {
            Origin::Taskbar => {
                let y = if tb.edge == taskbar::Edge::Top { bb + gap } else { by - scene.size.y - gap };
                (bx + c.anchor.center().x - scene.size.x / 2.0, y)
            }
            // у плавающей капсулы — над ней, а если сверху не хватает места, то под ней
            // у плавающей капсулы — над ней, а если сверху не хватает места, то под ней; у столбика —
            // справа от него напротив блока, а если справа не хватает места, то слева
            Origin::Floating(r) => {
                let z = c.anchor.translate(-egui::vec2(FLOAT_MARGIN, FLOAT_MARGIN));
                if self.cfg.floating.vertical {
                    let (right, left) = (r.max.x + gap, r.min.x - scene.size.x - gap);
                    let x = match self.cfg.floating.card_side.as_str() {
                        "left" => left,
                        "right" => right,
                        _ if right + scene.size.x <= wr => right,
                        _ => left,
                    };
                    (x, r.min.y + z.center().y - scene.size.y / 2.0)
                } else {
                    let above = r.min.y - scene.size.y - gap;
                    (r.min.x + z.center().x - scene.size.x / 2.0, if above >= wt { above } else { r.max.y + gap })
                }
            }
        };
        let x = x.clamp(wl, (wr - scene.size.x).max(wl));
        let y = y.clamp(wt.min(y), (wb - scene.size.y).max(wt));
        let builder = ViewportBuilder::default()
            .with_title(CARD_TITLE)
            .with_transparent(true)
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_always_on_top()
            .with_position([x.round(), y.round()])
            .with_inner_size(scene.size)
            // Окно создаётся скрытым и показывается со следующего кадра, когда с него уже сняты рамка
            // и анимации Windows: иначе первый кадр был с тёмной «стеклянной» рамкой, а её исчезновение
            // система анимировала — карточка будто выезжала сбоку.
            .with_visible(c.hwnd != 0);
        let m3 = self.m3.clone();
        let mut toggle_pin = false;
        let mut open_monitor = false;
        let mut card_action = None;
        let mut close = false;
        let pinned = c.pinned;
        let kind = c.kind;
        crate::app::show_child(ctx, ViewportId::from_hash_of("card"), builder, |ui, _class| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                close = true;
            }
            let painter = ui.painter().clone();
            // сцена — от левого верхнего угла окна; у настоящего окна это (0,0), у встроенного (тесты) — нет
            let origin = ui.max_rect().min;
            let o = origin.to_vec2();
            ui.allocate_rect(egui::Rect::from_min_size(origin, scene.size), Sense::hover());
            painter.extend(scene.shapes.iter().cloned().map(|mut s| {
                if o != egui::Vec2::ZERO {
                    s.translate(o);
                }
                s
            }));
            let (pin_rect, open_rect) = (scene.pin.translate(o), scene.open.translate(o));
            let pin_label = i18n::t(if pinned { "Открепить" } else { "Закрепить" });
            let resp = ui.interact(pin_rect, ui.scope_id().with("pin"), Sense::click()).on_hover_text(&pin_label);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, pinned, &pin_label));
            if resp.hovered() {
                painter.circle_filled(pin_rect.center(), 14.0, alpha(m3.on_surface, 0.08));
            }
            toggle_pin = resp.clicked();
            let planner_card = matches!(kind, SensorId::Time | SensorId::Pomodoro);
            let open_label = i18n::t(if planner_card { "Открыть планировщик" } else { "Подробнее в Системном мониторе" });
            let resp = ui.interact(open_rect, ui.scope_id().with("open"), Sense::click()).on_hover_text(&open_label);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &open_label));
            if resp.hovered() {
                painter.circle_filled(open_rect.center(), 14.0, alpha(m3.on_surface, 0.08));
            }
            open_monitor = resp.clicked();
            for (k, (r, a)) in scene.actions.iter().enumerate() {
                let r = &r.translate(o);
                let resp = ui.interact(*r, ui.scope_id().with(("act", k)), Sense::click());
                // кнопки нарисованы в сцене карточки — диктору их название
                let name = match a {
                    card::Action::PomoToggle => i18n::t("Старт / пауза"),
                    card::Action::PomoSkip => i18n::t("Пропустить"),
                    card::Action::PomoReset => i18n::t("Сброс"),
                };
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                if resp.hovered() {
                    painter.rect_filled(*r, CornerRadius::same(16), alpha(m3.on_surface, 0.08));
                }
                if resp.clicked() {
                    card_action = Some(*a);
                }
            }
        });
        let Some(c) = &mut self.card else { return };
        if toggle_pin {
            c.pinned = !c.pinned;
            let pinned = c.pinned;
            self.card_log(if pinned { "pinned" } else { "unpinned" });
        }
        let Some(c) = &mut self.card else { return };
        // Окну карточки нужны те же стили, что и капсуле (без активации, без владельца): иначе щелчок
        // по карточке забирает фокус у панели задач и автоскрытая панель уезжает.
        // winit при показе окна возвращает ему стиль заголовка — снимаем снова в том же кадре
        // (проверка дешёвая: два чтения стиля), а не через четверть секунды в потоке `taskbar`
        taskbar::make_tool_window(c.hwnd);
        if c.hwnd == 0 {
            c.hwnd = platform::find_own_window(CARD_TITLE);
            if c.hwnd != 0 {
                platform::fix_mouse_reenter(c.hwnd);
                if c.origin == Origin::Taskbar {
                    taskbar::set_card(c.hwnd);
                }
                ctx.request_repaint(); // следующий кадр покажет окно
            }
        }
        match card_action {
            Some(card::Action::PomoToggle) => self.pomo_cmd(PomoCmd::Toggle),
            Some(card::Action::PomoSkip) => self.pomo_cmd(PomoCmd::Skip),
            Some(card::Action::PomoReset) => self.pomo_cmd(PomoCmd::Reset),
            None => {}
        }
        if open_monitor {
            self.close_card("opened a window");
            match kind {
                SensorId::Time => self.open_planner(Some("calendar")),
                SensorId::Pomodoro => self.open_planner(Some("pomodoro")),
                _ => self.open_monitor(Some(tab_of(kind))),
            }
        } else if close {
            self.close_card("window closed");
        }
    }

    fn capsule_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        let scene = self.capsule_scene(ctx, tb, false);
        // Размер окна задаёт поток `taskbar` (одним SetWindowPos вместе с позицией) — ему нужен
        // только размер содержимого. Никаких ViewportCommand::InnerSize отсюда.
        if scene.size != self.last_content {
            taskbar::set_content_size(scene.size.x, scene.size.y);
            self.last_content = scene.size;
        }
        let painter = ui.painter();
        if tb.held {
            painter.rect_filled(ctx.content_rect(), CornerRadius::ZERO, theme::taskbar_backdrop(tb.light, tb.accent));
        }
        // подсветка блока под курсором и блока с открытой карточкой — прямоугольная, как у кнопок панели задач
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let open = self.card.as_ref().map(|c| c.kind);
        for (zone, id) in &scene.zones {
            if hover.is_some_and(|p| zone.contains(p)) || open == Some(*id) {
                painter.rect_filled(*zone, CornerRadius::ZERO, alpha(theme::Capsule::taskbar(&self.cfg.theme, tb.light, tb.accent).fg, 0.08));
            }
        }
        painter.extend(scene.shapes.clone());
        self.capsule_input(ctx, &scene, Origin::Taskbar, self.hwnd, true, ui.layer_id());
    }

    /// Щелчки, колесо и правая кнопка над капсулой — общие для капсулы в панели задач и плавающей.
    /// `click_ok` — можно ли считать отпускание кнопки щелчком (у плавающей это не конец перетаскивания).
    /// `layer` — слой капсулы: ввод над чужим слоем (окно, всплывающее меню поверх неё) — не её.
    fn capsule_input(&mut self, ctx: &egui::Context, scene: &view::Scene, origin: Origin, hwnd: isize, click_ok: bool, layer: egui::LayerId) {
        let ours = |p: egui::Pos2| ctx.layer_id_at(p).is_none_or(|l| l == layer);
        let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| ours(*p));
        // двойной щелчок по блоку датчика — его раздел в Системном мониторе (не общий список процессов)
        let double = ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
        if double {
            if let Some((_, id)) = ctx.input(|i| i.pointer.interact_pos()).filter(|p| ours(*p)).and_then(|p| scene.zones.iter().find(|(r, _)| r.contains(p))) {
                let id = *id;
                self.close_card("double click");
                match id {
                    SensorId::Time => self.open_planner(Some("calendar")),
                    SensorId::Pomodoro => self.open_planner(Some("pomodoro")),
                    _ => self.open_monitor(Some(tab_of(id))),
                }
                return;
            }
        }
        // колесо мыши: на времени — следующий пояс, на Pomodoro — ± минуты
        let wheel: f32 = ctx.input(|i| i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum());
        if wheel != 0.0 {
            match hover.and_then(|p| scene.zones.iter().find(|(r, _)| r.contains(p))).map(|(_, id)| *id) {
                Some(SensorId::Time) => self.cfg.clocks.active_id = zones::next_id(&self.cfg.clocks, if wheel < 0.0 { 1 } else { -1 }),
                Some(SensorId::Pomodoro) => self.pomo_cmd(if wheel > 0.0 { PomoCmd::Plus } else { PomoCmd::Minus }),
                _ => {}
            }
        }
        // щелчок по блоку — его карточка; по кольцу Pomodoro — старт / пауза
        if click_ok && ctx.input(|i| i.pointer.primary_clicked()) {
            let pos = ctx.input(|i| i.pointer.interact_pos()).filter(|p| ours(*p));
            if let Some((zone, id)) = pos.and_then(|p| scene.zones.iter().find(|(r, _)| r.contains(p))) {
                let on_ring = *id == SensorId::Pomodoro && pos.is_some_and(|p| p.x < zone.min.x + 6.0 + view::POMO_RING + 3.0);
                if on_ring {
                    self.pomo_cmd(PomoCmd::Toggle);
                } else {
                    self.toggle_card(*id, *zone, origin);
                }
            }
        }
        // правый щелчок в любом месте капсулы — меню трея прямо здесь
        // `ours` берёт контекст сам — не вызывать его внутри `ctx.input` (вложенная блокировка)
        let (secondary, at) = ctx.input(|i| (i.pointer.secondary_clicked(), i.pointer.interact_pos()));
        if secondary && at.is_none_or(ours) {
            self.close_card("context menu");
            if let Some(tr) = &self.tray {
                tr.popup(hwnd);
            }
        }
    }

    /// Полноэкранное приложение — плавающая капсула прячется.
    /// Debug: MHUD_TEST_FULLSCREEN=<от>-<до> (секунды от запуска) — «полноэкранное приложение» в это время.
    fn fullscreen(&self, tb: &taskbar::TaskbarState) -> bool {
        #[cfg(debug_assertions)]
        if let Some((a, b)) = std::env::var("MHUD_TEST_FULLSCREEN").ok().and_then(|v| {
            let (a, b) = v.split_once('-')?;
            Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?))
        }) {
            let t = self.started.elapsed().as_secs_f32();
            if t >= a && t < b {
                return true;
            }
        }
        tb.fullscreen
    }

    /// Плавающая капсула поверх всех окон: те же блоки, что в панели задач, на своей подложке.
    /// Перетаскивается мышью (порог 4 px, иначе это щелчок по блоку), место запоминается.
    /// Прячется при полноэкранном приложении, если не включено «Поверх игр» (`floating.overGames`).
    fn floating_ui(&mut self, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        taskbar::set_ghost_watch(self.cfg.floating.enabled && self.cfg.floating.ghost_on());
        taskbar::set_over_games(self.cfg.floating.enabled && self.cfg.floating.over_games);
        if !self.cfg.floating.enabled || (self.fullscreen(tb) && !self.cfg.floating.over_games) {
            if self.float_hwnd != 0 {
                if matches!(self.card.as_ref().map(|c| c.origin), Some(Origin::Floating(_))) {
                    self.close_card("floating capsule hidden");
                }
                self.float_hwnd = 0;
                taskbar::set_floating(0);
            }
            return;
        }
        const M: f32 = FLOAT_MARGIN;
        // текст и цвета — по своей подложке (тема M3), а не по панели задач
        let own = taskbar::TaskbarState { light: !self.m3.dark, accent: None, thickness: 44.0, held: false, ..tb.clone() };
        let scene = self.capsule_scene(ctx, &own, true);
        let vertical = self.cfg.floating.vertical;
        let (pill_size, badge_off) = floating_pill(scene.size, vertical);
        let size = pill_size + egui::vec2(M * 2.0, M * 2.0);
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1920.0, 1080.0));
        let f = &self.cfg.floating;
        let mut pos = match (f.x, f.y) {
            (Some(x), Some(y)) => egui::pos2(x, y),
            _ => egui::pos2(monitor.x - size.x - 16.0, 16.0),
        };
        let scale = ctx.pixels_per_point();
        // Окно не должно потеряться за краем после смены мониторов, разрешения или масштаба: место хранится
        // в точках, и на 4K с масштабом 250–300 % сохранённое при 100 % (x = 2300) оказывалось далеко
        // за правым краем экрана шириной 1536 / 1280 точек — капсула «пропадала».
        #[cfg(not(test))]
        let areas: Vec<egui::Rect> = platform::work_areas().iter().map(|r| egui::Rect::from_min_max(egui::pos2(r[0] as f32, r[1] as f32) / scale, egui::pos2(r[2] as f32, r[3] as f32) / scale)).collect();
        #[cfg(test)]
        let areas: Vec<egui::Rect> = vec![egui::Rect::from_min_size(egui::Pos2::ZERO, monitor)];
        if self.float_drag.is_none() {
            pos = keep_on_screen(pos, size, M, &areas);
        }
        // перетаскивание: окно следует за курсором (координаты экрана из WinAPI — окно едет под курсором)
        if let Some((cursor0, win0, moved)) = self.float_drag {
            let now = platform::cursor_pos();
            let d = (now - cursor0) / scale;
            if moved || d.length() > 4.0 {
                pos = win0 + d;
                self.float_drag = Some((cursor0, win0, true));
                if self.card.is_some() {
                    self.close_card("floating capsule dragged");
                }
            }
        }
        // Режим призрака. Где курсор и зажат ли Ctrl, опрашивает поток `taskbar` (в режиме `fade` окно
        // пропускает мышь и само ничего не знает о курсоре), кадр он будит только при изменении.
        let fl = &self.cfg.floating;
        let (over, ctrl, over_badge) = taskbar::ghost_input();
        taskbar::set_ghost_badge((badge_off + egui::vec2(M, M)) * scale, BADGE_R * scale);
        let own_card = self.card.as_ref().is_some_and(|c| matches!(c.origin, Origin::Floating(_)));
        // при щелчках насквозь капсула тусклая всегда (кроме зажатого Ctrl), иначе — по режиму призрака
        let dim = self.float_drag.is_none()
            && match fl.ghost.as_str() {
                _ if fl.click_through => !ctrl,
                "ghost" | "fade" => over && !ctrl,
                "away" => !over && !ctrl && !own_card,
                _ => false,
            };
        // в режиме `fade` и при щелчках насквозь мышь уходит в окно под капсулой; с зажатым Ctrl её можно
        // двигать и нажимать
        let through = fl.click_through;
        // над значком в углу мышь не пропускается: по нему щёлкают, чтобы выключить щелчки насквозь
        let passthrough = fl.passes_clicks() && !ctrl && !over_badge;
        let fade = ctx.animate_value_with_time(egui::Id::unique("floating-ghost"), if dim { fl.ghost_opacity / 100.0 } else { 1.0 }, 0.15);
        let builder = ViewportBuilder::default()
            .with_title(FLOAT_TITLE)
            // egui шлёт окну команду только при изменении — не каждый кадр
            .with_mouse_passthrough(passthrough)
            .with_transparent(true)
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_always_on_top()
            .with_position([pos.x.round(), pos.y.round()])
            .with_inner_size(size)
            .with_visible(self.float_hwnd != 0);
        let m3 = self.m3.clone();
        let open = self.card.as_ref().filter(|c| matches!(c.origin, Origin::Floating(_))).map(|c| c.kind);
        // подложка и текст — по теме; прозрачность не ниже читаемой
        let pal = theme::Capsule::floating(&self.m3, self.cfg.floating.opacity / 100.0);
        let fg = pal.fg;
        let mut pressed = false;
        let mut released = false;
        // отпускание после перетаскивания — не щелчок по блоку
        let dragged = self.float_drag.is_some_and(|d| d.2);
        let rect = egui::Rect::from_min_size(pos + egui::vec2(M, M), pill_size);
        let hwnd = self.float_hwnd;
        let mut toggle = false;
        let mut on_badge = false;
        crate::app::show_child(ctx, ViewportId::from_hash_of("floating"), builder, |ui, _class| {
            let pill = egui::Rect::from_min_size(egui::pos2(M, M), pill_size);
            let r = crate::view::radius(pill_size);
            let mut p = ui.painter().clone();
            p.set_opacity(fade);
            p.add(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: egui::Color32::from_black_alpha(80) }.as_shape(pill, r));
            p.rect_filled(pill, r, alpha(pal.bg, pal.opacity));
            p.rect_stroke(pill, r, egui::Stroke::new(1.0, alpha(pal.border, pal.opacity)), egui::StrokeKind::Inside);
            let shift = egui::vec2(M, M);
            let hover = ui.ctx().input(|i| i.pointer.hover_pos());
            for (zone, id) in &scene.zones {
                let z = zone.translate(shift).shrink2(if vertical { egui::vec2(5.0, 1.0) } else { egui::vec2(0.0, 5.0) });
                if hover.is_some_and(|h| z.contains(h)) || open == Some(*id) {
                    p.rect_filled(z, CornerRadius::same(10), alpha(fg, 0.08));
                }
            }
            p.extend(scene.shapes.iter().cloned().map(|mut s| {
                s.translate(shift);
                s
            }));
            // значок «щелчки сквозь капсулу» в правом нижнем углу; нажатие на него — не перетаскивание
            let badge = pill.max - badge_off;
            // для экранного диктора значок — переключатель с названием (щелчок обрабатывается ниже)
            let badge_resp = ui.interact(egui::Rect::from_center_size(badge, egui::Vec2::splat(BADGE_R * 2.0)), ui.scope_id().with("badge"), Sense::hover());
            badge_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, through, i18n::t("Щелчки сквозь капсулу")));
            on_badge = ui.ctx().input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).is_some_and(|h| h.distance(badge) <= BADGE_R);
            // призрак — у капсулы, значок остаётся непрозрачным
            touch_badge(ui.painter(), badge, through, &m3, fg, on_badge);
            // над значком — курсор-рука, как `cursor: pointer` у кнопки в CSS
            if on_badge {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            pressed = !on_badge && ui.ctx().input(|i| i.pointer.primary_pressed());
            released = ui.ctx().input(|i| i.pointer.primary_released());
            toggle = on_badge && !dragged && ui.ctx().input(|i| i.pointer.primary_clicked());
            // Ввод этого окна читается только здесь, внутри его кадра: снаружи `ctx.input` — уже ввод
            // капсулы в панели задач. Области блоков — в координатах окна.
            let moved = view::Scene { shapes: vec![], size, zones: scene.zones.iter().map(|(z, id)| (z.translate(shift), *id)).collect() };
            self.capsule_input(ui.ctx(), &moved, Origin::Floating(rect), hwnd, !dragged && !on_badge, ui.layer_id());
        });
        if toggle {
            self.cfg.floating.click_through = !self.cfg.floating.click_through;
        }
        if pressed {
            self.float_drag = Some((platform::cursor_pos(), pos, false));
        }
        if released {
            if dragged {
                self.cfg.floating.x = Some(pos.x.round());
                self.cfg.floating.y = Some(pos.y.round());
            }
            self.float_drag = None;
        }
        taskbar::make_tool_window(self.float_hwnd);
        if self.float_hwnd == 0 {
            self.float_hwnd = platform::find_own_window(FLOAT_TITLE);
            if self.float_hwnd != 0 {
                platform::fix_mouse_reenter(self.float_hwnd);
                taskbar::set_floating(self.float_hwnd);
                ctx.request_repaint();
            } else {
                // окна ещё нет, а капсула в панели задач скрыта (тогда `ui()` не зовётся) — один кадр вслепую
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            }
        }
        if self.float_drag.is_some() {
            ctx.request_repaint();
        }
    }
}

/// Окна, чей кадр тест «не создаёт» (как сбой OpenGL).
#[cfg(test)]
pub static SKIP_FOR_TEST: Mutex<Vec<ViewportId>> = Mutex::new(Vec::new());

#[cfg(test)]
impl App {
    /// `App` без трея, потоков и окон: для тестов окон (настройки, монитор, планировщик) и логики.
    /// Каналы потоков ведут в никуда; метрики кладёт сам тест (`set_metrics`).
    pub fn for_test(cfg: AppConfig) -> Self {
        fn sink<T: Send + 'static>() -> Sender<T> {
            let (tx, rx) = channel();
            std::mem::forget(rx);
            tx
        }
        Self {
            m3: M3::themed(&cfg.theme, theme::dark_mode(&cfg.theme, false)),
            m3_key: String::new(),
            fonts_family: cfg.taskbar.font.clone(),
            saved: cfg.clone(),
            cfg,
            save_at: None,
            shared: Arc::new(Mutex::new(Shared::default())),
            tx: sink(),
            top: Arc::new(Mutex::new(Top::default())),
            procs_tx: sink(),
            procs_want: None,
            pm: Arc::new(Mutex::new(procman::Shared::default())),
            pm_tx: sink(),
            monitor: MonitorUi::default(),
            window_open: false,
            section: "monitor".into(),
            window_focus: false,
            pomo_saved: pomodoro::State::default(),
            pomo: pomodoro::Store::default(),
            tasks_saved: tasks::Store::default(),
            tasks: tasks::Store::default(),
            planner: PlannerUi::default(),
            notices: vec![],
            notify_hwnd: 0,
            tray: None,
            tray_lang: String::new(),
            open_settings: Arc::new(AtomicBool::new(false)),
            settings_tab: "taskbar".into(),
            update_enabled: Arc::new(AtomicBool::new(false)),
            update_tx: sink(),
            update_notified: String::new(),
            card: None,
            hwnd: 0,
            last_content: egui::Vec2::ZERO,
            float_hwnd: 0,
            float_drag: None,
            float_tray: None,
            started: Instant::now(),
        }
    }

    pub fn set_metrics(&self, m: Option<Metrics>, hist: History) {
        let mut s = self.shared.lock().unwrap();
        s.metrics = m;
        s.hist = hist;
    }
}

/// Место окна плавающей капсулы (`pos`, `size` — с полями `margin` под тень), при котором сама таблетка целиком
/// на рабочей области монитора: того, где её середина, иначе ближайшего. Мониторов не знаем — место как есть.
pub fn keep_on_screen(pos: egui::Pos2, size: egui::Vec2, margin: f32, areas: &[egui::Rect]) -> egui::Pos2 {
    let pill = egui::Rect::from_min_size(pos + egui::vec2(margin, margin), size - egui::vec2(margin, margin) * 2.0);
    let Some(area) = areas.iter().filter(|a| a.is_positive()).min_by(|a, b| a.distance_sq_to_pos(pill.center()).total_cmp(&b.distance_sq_to_pos(pill.center()))) else { return pos };
    let x = pill.min.x.clamp(area.min.x, (area.max.x - pill.width()).max(area.min.x));
    let y = pill.min.y.clamp(area.min.y, (area.max.y - pill.height()).max(area.min.y));
    egui::pos2(x - margin, y - margin)
}

#[cfg(test)]
thread_local! {
    /// Рабочая область экрана для `fitted_window` в тестах (по умолчанию неизвестна — размер как задан).
    pub static TEST_WORK_AREA: std::cell::Cell<Option<egui::Rect>> = const { std::cell::Cell::new(None) };
}

/// Обычное окно (настройки, монитор, планировщик) с размером не больше экрана: на 4K с масштабом
/// 250–300 % рабочая область — всего 1536 × 816 / 1280 × 672 точек, а желаемый размер окна — до 1280 × 800.
/// Окно встаёт по центру рабочей области главного монитора; рамка и заголовок Windows — ещё ~40 точек.
/// Значения постоянны от кадра к кадру — egui шлёт окну команды только при изменении.
pub fn fitted_window(title: impl Into<String>, want: egui::Vec2, min: egui::Vec2) -> ViewportBuilder {
    let builder = ViewportBuilder::default().with_title(title);
    #[cfg(test)]
    let area: Option<egui::Rect> = TEST_WORK_AREA.with(|a| a.get());
    #[cfg(not(test))]
    let area = platform::primary_work_area();
    let Some(area) = area else { return builder.with_inner_size(want).with_min_inner_size(min) };
    let room = (area.size() - egui::vec2(16.0, 40.0)).max(egui::vec2(320.0, 240.0));
    let size = want.min(room).round();
    let min = min.min(size);
    let pos = area.min + ((area.size() - size - egui::vec2(0.0, 32.0)) / 2.0).max(egui::Vec2::ZERO);
    builder.with_inner_size(size).with_min_inner_size(min).with_position(pos.round())
}

/// Окно-спутник (immediate viewport). Если Windows не дала создать окно или его OpenGL-контекст (во
/// время игры, при сбросе видеодрайвера), eframe пропускает кадр, не вызывая `add`, а egui на это
/// паникует — раньше от этого закрывалось всё приложение. Здесь окно просто пропускает кадр и
/// пробует снова через секунду; причину eframe пишет в журнал (`error eframe…`).
pub fn show_child<T>(ctx: &egui::Context, id: ViewportId, builder: ViewportBuilder, add: impl FnMut(&mut egui::Ui, egui::ViewportClass) -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // Debug: MHUD_TEST_SKIP_VIEWPORT=<n> — первые n кадров каждого окна-спутника «не создаются», как при сбое OpenGL
        #[cfg(debug_assertions)]
        if let Some(n) = std::env::var("MHUD_TEST_SKIP_VIEWPORT").ok().and_then(|v| v.parse::<u32>().ok()) {
            static SKIPS: std::sync::Mutex<Vec<(ViewportId, u32)>> = std::sync::Mutex::new(Vec::new());
            let mut skips = SKIPS.lock().unwrap();
            let i = skips.iter().position(|s| s.0 == id).unwrap_or_else(|| {
                skips.push((id, 0));
                skips.len() - 1
            });
            if skips[i].1 < n {
                skips[i].1 += 1;
                drop(skips);
                std::panic::panic_any(format!("test: {}", crate::journal::SKIPPED_VIEWPORT));
            }
        }
        #[cfg(test)]
        if SKIP_FOR_TEST.lock().unwrap().contains(&id) {
            std::panic::panic_any(format!("test: {}", crate::journal::SKIPPED_VIEWPORT));
        }
        ctx.show_viewport_immediate(id, builder, add)
    })) {
        Ok(v) => Some(v),
        Err(e) if crate::journal::panic_message(&*e).contains(crate::journal::SKIPPED_VIEWPORT) => {
            crate::journal::write_limited(&format!("window {id:?} was not created, frame skipped"));
            ctx.request_repaint_after(Duration::from_secs(1));
            None
        }
        Err(e) => std::panic::resume_unwind(e),
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Закрыть капсулу нельзя — выход только из трея. Проверка здесь, а не в `ui()`: пока капсула скрыта
        // (автоскрытая панель задач, полноэкранное приложение), eframe зовёт только `logic()`, и закрытие
        // без `CancelClose` завершило бы приложение.
        // Debug: MHUD_TEST_EXIT_AFTER=<сек> останавливает eframe так, как это делает сбой видеодрайвера, —
        // для проверки журнала и перезапуска.
        #[cfg(debug_assertions)]
        let test_exit = std::env::var("MHUD_TEST_EXIT_AFTER").ok().and_then(|v| v.parse::<u64>().ok()).is_some_and(|s| self.started.elapsed().as_secs() >= s);
        #[cfg(not(debug_assertions))]
        let test_exit = false;
        // Debug: MHUD_TEST_PANIC_AFTER=<сек> — паника в главном потоке (проверка журнала и перезапуска)
        #[cfg(debug_assertions)]
        if std::env::var("MHUD_TEST_PANIC_AFTER").ok().and_then(|v| v.parse::<u64>().ok()).is_some_and(|s| self.started.elapsed().as_secs() >= s) {
            panic!("test panic (MHUD_TEST_PANIC_AFTER)");
        }
        if test_exit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            crate::journal::write("close request for the capsule window ignored");
        }
        self.handle_tray();
        self.watch_card(ctx);
        self.sync_update();
        self.sync_sensors_hint();
        self.tick_planner(ctx);
        self.sync_config();
        if self.save_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(450));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // MHUD_DEBUG_REPAINT=1 — печатать, что будит перерисовку (поиск лишней нагрузки на CPU)
        if std::env::var_os("MHUD_DEBUG_REPAINT").is_some() {
            eprintln!("{:>8.3} {:?}", self.started.elapsed().as_secs_f64(), ctx.repaint_causes());
        }
        // закрыть капсулу нельзя — выход только из трея
        let tb = taskbar::state();
        self.update_theme(&ctx, tb.light);
        self.capsule_ui(ui, &ctx, &tb);
        self.floating_ui(&ctx, &tb);
        self.card_ui(&ctx, &tb);
        if self.window_open {
            let mut open = true;
            let focus = std::mem::take(&mut self.window_focus);
            crate::window::show(&ctx, self, &mut open, focus);
            self.window_open = open;
        }
        self.notify_ui(&ctx, &tb);
        self.sync_procs_want();
        if self.float_tray != Some(self.cfg.floating.enabled) {
            self.float_tray = Some(self.cfg.floating.enabled);
            if let Some(tr) = &self.tray {
                tr.set_floating(self.cfg.floating.enabled);
            }
        }
        // Перерисовку ведёт поток метрик (раз в такт); отдельный таймер нужен только часам,
        // когда такт длиннее секунды.
        if self.cfg.system.interval_ms > 1000 {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::journal::write("on_exit: saving");
        self.save_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::test_hooks;
    use crate::testkit;
    use egui::Role;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// Журнал карточки (`App::card_log`) текущего теста; очищается в `guard()`.
    pub static CARD_TRACE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    /// Журнал карточки одной строкой — для сообщений проверок.
    fn card_trace() -> String {
        CARD_TRACE.lock().unwrap_or_else(|e| e.into_inner()).join(" → ")
    }

    /// Капсула видна: панель задач внизу экрана 1920×1080, толщина 48.
    fn visible_taskbar() {
        test_hooks::set_state(taskbar::TaskbarState { found: true, visible: true, thickness: 48.0, ..Default::default() });
        test_hooks::set_geometry([600, 1032, 1400, 1080], [0, 0, 1920, 1032]);
        *test_hooks::HELD.lock().unwrap() = Some(true);
        *test_hooks::PRESSED.lock().unwrap() = Some(false);
        test_hooks::set_ghost(false, false, false);
    }

    /// Всё приложение в стенде: `logic` и `ui` вызываются как в eframe.
    fn app_harness(setup: impl FnOnce(&mut App)) -> Harness<'static, App> {
        let mut app = testkit::app();
        let m = testkit::metrics();
        app.set_metrics(Some(m.clone()), testkit::history(&m, 40));
        setup(&mut app);
        let mut h = Harness::builder()
            .with_size([1920.0, 1080.0])
            .with_max_steps(6)
            // короткий шаг: два щелчка подряд в `double_click_at` укладываются в порог двойного щелчка
            .with_step_dt(0.02)
            .allow_missing_glyphs()
            .with_context_setup(|ctx| ctx.set_fonts(crate::fonts::test_definitions()))
            .build_eframe(move |_cc| app);
        h.run_ok();
        h
    }

    /// В стенде окна-спутники встроены в корневое окно и встают в его левый верхний угол — на капсулу.
    /// В настоящем приложении это отдельные окна; здесь их отодвигаем ниже капсулы.
    fn park(h: &mut Harness<'_, App>) {
        let mut moved = false;
        for name in ["card", "main", "notify", "floating"] {
            let id = egui::Id::unique(ViewportId::from_hash_of(name));
            if let Some(mut st) = egui::AreaState::load(&h.ctx, id) {
                if st.left_top_pos().y < 80.0 {
                    st.set_left_top_pos(egui::pos2(st.left_top_pos().x, 120.0));
                    h.ctx.memory_mut(|m| m.areas_mut().set_state(egui::LayerId::new(egui::Order::Middle, id), st));
                    moved = true;
                }
            }
        }
        if moved {
            h.run_ok();
        }
    }

    fn click_at(h: &mut Harness<'_, App>, pos: egui::Pos2, button: egui::PointerButton) {
        park(h);
        h.hover_at(pos);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.run_ok();
        // следующий щелчок — уже не второй щелчок двойного
        h.run_steps(20);
    }

    /// Двойной щелчок: два щелчка в соседних кадрах.
    fn double_click_at(h: &mut Harness<'_, App>, pos: egui::Pos2) {
        park(h);
        h.hover_at(pos);
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            }
            h.step();
        }
        h.run_ok();
    }

    fn zone(h: &Harness<'_, App>, id: SensorId) -> egui::Rect {
        let tb = taskbar::state();
        h.state().capsule_scene(&h.ctx, &tb, false).zones.into_iter().find(|z| z.1 == id).unwrap_or_else(|| panic!("нет блока {id:?}")).0
    }

    const WHEEL: egui::MouseWheelSource = egui::MouseWheelSource::Wheel;

    fn guard() -> std::sync::MutexGuard<'static, ()> {
        let g = test_hooks::LOCK.lock().unwrap_or_else(|e| e.into_inner());
        visible_taskbar();
        CARD_TRACE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        g
    }

    #[test]
    fn capsule_reports_its_size_and_opens_cards() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let mut h = app_harness(|_| {});
        let (w, hgt) = test_hooks::content();
        assert!(w > 100.0 && hgt == 48.0, "размер содержимого ушёл потоку taskbar: {w}×{hgt}");
        // щелчок по блоку — карточка, повторный — закрыть
        let cpu = zone(&h, SensorId::Cpu);
        click_at(&mut h, cpu.center(), egui::PointerButton::Primary);
        assert_eq!(h.state().card.as_ref().map(|c| c.kind), Some(SensorId::Cpu));
        assert!(h.query_by_label("Закрепить").is_some());
        assert_eq!(h.state().procs_want, Some(By::Cpu), "карточке CPU нужен топ процессов");
        // закрепить и снова открепить
        h.get_by_role_and_label(Role::Switch, "Закрепить").click();
        h.run_ok();
        assert!(h.state().card.as_ref().unwrap().pinned);
        h.get_by_role_and_label(Role::Switch, "Открепить").click();
        h.run_ok();
        click_at(&mut h, cpu.center(), egui::PointerButton::Primary);
        assert!(h.state().card.is_none());
        // с карточки на карточку
        { let p = zone(&h, SensorId::Ram).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        { let p = zone(&h, SensorId::Gpu).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        assert_eq!(h.state().card.as_ref().map(|c| c.kind), Some(SensorId::Gpu));
        // «подробнее» — раздел монитора, карточка закрывается
        h.get_by_role_and_label(Role::Button, "Подробнее в Системном мониторе").click();
        h.run_ok();
        assert!(h.state().card.is_none() && h.state().shows("monitor"));
        assert_eq!(h.state().cfg.monitor.tab, "gpu");
        assert!(h.query_by_label("Системный монитор — Windows Monitoring System").is_some());
        // карточка времени ведёт в календарь
        { let p = zone(&h, SensorId::Time).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        h.get_by_role_and_label(Role::Button, "Открыть планировщик").click();
        h.run_ok();
        assert!(h.state().shows("planner"));
        assert_eq!(h.state().cfg.planner_tab, "calendar");
    }

    #[test]
    fn pomodoro_block_and_card() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let mut h = app_harness(|_| {});
        let z = zone(&h, SensorId::Pomodoro);
        // щелчок по кольцу — старт, по времени рядом — карточка
        click_at(&mut h, egui::pos2(z.min.x + 10.0, z.center().y), egui::PointerButton::Primary);
        assert!(h.state().pomo.state.running);
        let d = h.state().pomo.state.duration;
        h.hover_at(z.center());
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, 1.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: WHEEL });
        h.run_ok();
        assert!(h.state().pomo.state.duration > d, "колесо вверх — плюс минуты");
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -1.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: WHEEL });
        h.run_ok();
        assert_eq!(h.state().pomo.state.duration, d);
        click_at(&mut h, egui::pos2(z.max.x - 6.0, z.center().y), egui::PointerButton::Primary);
        assert_eq!(h.state().card.as_ref().map(|c| c.kind), Some(SensorId::Pomodoro));
        for label in ["Старт / пауза", "Пропустить", "Сброс"] {
            h.get_by_role_and_label(Role::Button, label).click();
            h.run_ok();
        }
        assert_eq!(h.state().pomo.state.phase, pomodoro::Phase::Idle);
        h.get_by_role_and_label(Role::Button, "Открыть планировщик").click();
        h.run_ok();
        assert_eq!(h.state().cfg.planner_tab, "pomodoro");
    }

    #[test]
    fn wheel_and_double_click() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let mut h = app_harness(|_| {});
        let time = zone(&h, SensorId::Time);
        h.hover_at(time.center());
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -1.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: WHEEL });
        h.run_ok();
        assert_eq!(h.state().cfg.clocks.active_id, "z-moscow", "колесо на времени — следующий пояс");
        // двойной щелчок по времени — календарь, по блоку датчика — его раздел монитора. Карточка
        // времени уже открыта: первый щелчок её закрывает, а не открывает встроенное окно поверх капсулы.
        click_at(&mut h, time.center(), egui::PointerButton::Primary);
        assert_eq!(h.state().card.as_ref().map(|c| c.kind), Some(SensorId::Time));
        park(&mut h);
        double_click_at(&mut h, time.center());
        assert!(h.state().shows("planner"));
        assert_eq!(h.state().cfg.planner_tab, "calendar");
        h.run_steps(20);
        let net = zone(&h, SensorId::Net);
        double_click_at(&mut h, net.center());
        assert!(h.state().shows("monitor"));
        assert_eq!(h.state().cfg.monitor.tab, "net");
        // правый щелчок закрывает карточку (меню трея в тестах нет)
        { let p = zone(&h, SensorId::Ram).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        { let p = zone(&h, SensorId::Ram).center(); click_at(&mut h, p, egui::PointerButton::Secondary); }
        assert!(h.state().card.is_none());
    }

    #[test]
    fn card_watchdog_closes_it() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let mut h = app_harness(|_| {});
        let ram = zone(&h, SensorId::Ram);
        let open = |h: &mut Harness<'_, App>| {
            *test_hooks::HELD.lock().unwrap() = Some(true);
            click_at(h, ram.center(), egui::PointerButton::Primary);
            assert!(h.state().card.is_some());
        };
        // курсор ушёл — через 250 мс
        open(&mut h);
        *test_hooks::HELD.lock().unwrap() = Some(false);
        h.run_ok();
        std::thread::sleep(Duration::from_millis(300));
        h.run_ok();
        assert!(h.state().card.is_none(), "cursor left");
        // закреплённая не закрывается, пока не щёлкнуть в стороне
        open(&mut h);
        h.state_mut().card.as_mut().unwrap().pinned = true;
        *test_hooks::HELD.lock().unwrap() = Some(false);
        std::thread::sleep(Duration::from_millis(300));
        h.run_ok();
        assert!(h.state().card.is_some());
        *test_hooks::PRESSED.lock().unwrap() = Some(true);
        h.run_ok();
        assert!(h.state().card.is_none(), "click elsewhere");
        *test_hooks::PRESSED.lock().unwrap() = Some(false);
        // капсула скрылась
        open(&mut h);
        test_hooks::set_state(taskbar::TaskbarState { visible: false, ..taskbar::state() });
        h.run_ok();
        assert!(h.state().card.is_none(), "capsule hidden");
        visible_taskbar();
        // верхняя панель задач и узкая рабочая область — карточка всё равно на экране
        test_hooks::set_state(taskbar::TaskbarState { visible: true, edge: taskbar::Edge::Top, scale: 1.5, ..taskbar::state() });
        test_hooks::set_geometry([0, 0, 0, 0], [0, 0, 0, 0]);
        open(&mut h);
        h.run_ok();
    }

    #[test]
    fn floating_capsule() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let mut h = app_harness(|a| {
            a.cfg.floating.enabled = true;
            a.cfg.floating.x = Some(99999.0);
            a.cfg.floating.y = Some(10.0);
        });
        assert!(h.query_by_role_and_label(Role::Switch, "Щелчки сквозь капсулу").is_some());
        // значок переключает щелчки насквозь
        let badge = h.get_by_role_and_label(Role::Switch, "Щелчки сквозь капсулу").rect().center();
        click_at(&mut h, badge, egui::PointerButton::Primary);
        assert!(h.state().cfg.floating.click_through);
        click_at(&mut h, badge, egui::PointerButton::Primary);
        assert!(!h.state().cfg.floating.click_through);
        // режимы призрака: курсор над капсулой, Ctrl
        for (mode, over, ctrl) in [("ghost", true, false), ("fade", true, true), ("away", false, false), ("off", true, false)] {
            h.state_mut().cfg.floating.ghost = mode.into();
            test_hooks::set_ghost(over, ctrl, false);
            h.run_ok();
        }
        h.state_mut().cfg.floating.click_through = true;
        h.run_ok();
        h.state_mut().cfg.floating.click_through = false;
        test_hooks::set_ghost(false, false, false);
        // перетаскивание: нажатие и отпускание без сдвига — не перетаскивание
        let pill = h.get_by_role_and_label(Role::Switch, "Щелчки сквозь капсулу").rect().center() - egui::vec2(30.0, 0.0);
        h.hover_at(pill);
        h.event(egui::Event::PointerButton { pos: pill, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.run_ok();
        assert!(h.state().float_drag.is_some());
        h.state_mut().float_drag = Some((egui::pos2(-10000.0, -10000.0), egui::pos2(300.0, 200.0), false));
        h.run_ok();
        assert!(h.state().float_drag.unwrap().2, "сдвиг больше 4 px — перетаскивание");
        h.event(egui::Event::PointerButton { pos: pill, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.run_ok();
        assert!(h.state().float_drag.is_none());
        assert!(h.state().cfg.floating.x.is_some(), "место запомнено");
        // карточка из плавающей капсулы: строка и столбик, стороны
        for (vertical, side) in [(false, "auto"), (true, "auto"), (true, "left"), (true, "right")] {
            h.state_mut().cfg.floating.vertical = vertical;
            h.state_mut().cfg.floating.card_side = side.into();
            h.state_mut().close_card("test");
            h.state_mut().toggle_card(SensorId::Cpu, egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(60.0, 40.0)), Origin::Floating(egui::Rect::from_min_size(egui::pos2(500.0, 5.0), egui::vec2(80.0, 300.0))));
            h.run_ok();
        }
        // «Поверх игр»: полноэкранное приложение капсулу не прячет
        h.state_mut().float_hwnd = 1;
        h.state_mut().cfg.floating.over_games = true;
        test_hooks::set_state(taskbar::TaskbarState { fullscreen: true, ..taskbar::state() });
        h.run_ok();
        assert!(h.state().float_hwnd != 0 && taskbar::over_games());
        // без него полноэкранное приложение прячет капсулу и её карточку
        h.state_mut().cfg.floating.over_games = false;
        h.run_ok();
        assert!(h.state().card.is_none() && h.state().float_hwnd == 0 && !taskbar::over_games());
    }

    #[test]
    fn notices_and_their_buttons() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let _u = update::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::platform::SIDE_EFFECTS.lock().unwrap().clear();
        // состояние проверки обновлений глобальное: начинаем с чистого
        update::set_for_test(|s| *s = update::UpdateState { current: s.current.clone(), ..Default::default() });
        let today = chrono::Local::now();
        let soon = today + chrono::Duration::minutes(5);
        let mut h = app_harness(|a| {
            a.tasks.add(soon.date_naive(), &format!("Созвон {}", soon.format("%H:%M")));
            a.tasks.add(soon.date_naive(), &format!("Обед {}", soon.format("%H:%M")));
            a.started = Instant::now() - Duration::from_secs(60);
            a.set_metrics(Some(Metrics::default()), History::default());
        });
        // напоминания о задачах и подсказка про датчики
        assert!(h.state().notices.iter().any(|n| n.kind == NoticeKind::Sensors));
        assert!(h.state().cfg.system.sensors_hint_shown);
        assert_eq!(h.state().notices.iter().filter(|n| matches!(n.kind, NoticeKind::Task(_))).count(), 2);
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e == "chime"));
        h.get_all_by_role_and_label(Role::Button, "Готово").next().unwrap().click();
        h.run_ok();
        assert!(h.state().tasks.tasks.iter().any(|t| t.done));
        h.get_by_role_and_label(Role::Button, "Отложить на 10 минут").click();
        h.run_ok();
        assert!(h.state().tasks.tasks.iter().any(|t| t.snooze_until.is_some()));
        h.get_by_role_and_label(Role::Button, "Как подключить").click();
        h.run_ok();
        assert!(h.state().shows("settings") && h.state().settings_tab == "sources");
        // новая версия: карточка один раз
        update::set_for_test(|s| {
            s.latest = Some("9.9.9".into());
            s.newer = true;
            s.notes = Some(String::new());
            s.url = Some("https://github.com/DmitryGrigorov/windows_monitoring_system/releases/tag/v9.9.9".into());
        });
        h.run_ok();
        h.run_ok();
        assert_eq!(h.state().notices.iter().filter(|n| matches!(n.kind, NoticeKind::Update(_))).count(), 1, "{:?} {:?}", h.state().notices, update::state());
        assert!(h.state().notices.iter().any(|n| n.text.starts_with("Сейчас установлена")));
        h.get_by_role_and_label(Role::Button, "Что нового").click();
        h.run_ok();
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.contains("v9.9.9")));
        h.state_mut().update_notified.clear();
        h.run_ok();
        h.get_by_role_and_label(Role::Button, "Пропустить версию").click();
        h.run_ok();
        assert_eq!(h.state().cfg.system.updates.skipped, "9.9.9");
        // Pomodoro: конец фазы — сообщение, звук; больше четырёх карточек не бывает
        for _ in 0..6 {
            h.state_mut().notices.push(Notice { kind: NoticeKind::Task(0), title: "x".into(), text: "y".into(), at: Instant::now() });
        }
        h.state_mut().pomo.state = pomodoro::State { phase: pomodoro::Phase::Work, running: true, started_at: 0, accumulated: 0, duration: 60_000, completed_in_set: 0 };
        h.run_ok();
        assert!(h.state().notices.len() <= 4);
        assert!(h.state().notices.iter().any(|n| n.kind == NoticeKind::Pomo));
        h.state_mut().cfg.pomodoro.sound = false;
        h.state_mut().pomo.state = pomodoro::State { phase: pomodoro::Phase::Short, running: true, started_at: 0, accumulated: 0, duration: 60_000, completed_in_set: 0 };
        h.run_ok();
        while !h.state().notices.is_empty() {
            h.get_all_by_role_and_label(Role::Button, "Закрыть").next().unwrap().click();
            h.run_ok();
        }
        update::set_for_test(|s| {
            s.latest = None;
            s.newer = false;
        });
    }

    #[test]
    fn windows_open_and_settings_apply() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let mut h = app_harness(|a| a.cfg.system.interval_ms = 2000);
        // второй запуск приложения просит открыть настройки
        h.state().open_settings.store(true, Ordering::Relaxed);
        h.run_ok();
        assert!(h.state().shows("settings"));
        assert!(h.query_by_label("Настройки — Windows Monitoring System").is_some());
        // окна открываются повторно — выводятся вперёд
        h.state_mut().open_monitor(Some("ram"));
        h.state_mut().open_monitor(None);
        h.run_ok();
        assert_eq!(h.state().procs_want, Some(By::Memory), "страница памяти заказывает топ");
        h.state_mut().open_planner(Some("zones"));
        h.state_mut().open_planner(None);
        h.run_ok();
        assert!(!h.state().window_focus && h.state().shows("planner"));
        assert_eq!(h.state().procs_want, None, "монитор не на экране — топ не нужен");
        // смена темы, шрифта, языка, периода — рассылка и сохранение через 400 мс
        h.state_mut().cfg.theme.seed = "#009688".into();
        h.state_mut().cfg.system.interval_ms = 500;
        h.state_mut().cfg.system.language = "en".into();
        h.run_ok();
        assert!(h.state().save_at.is_some());
        assert_eq!(h.state().m3.primary, M3::build("#009688", true).primary);
        std::thread::sleep(Duration::from_millis(450));
        h.run_ok();
        assert!(h.state().save_at.is_none());
        assert_eq!(config::load().theme.seed, "#009688");
        i18n::set_lang("ru");
        h.state_mut().cfg.system.language = "ru".into();
        h.state_mut().cfg.taskbar.font = "Segoe UI".into();
        h.state_mut().fonts_family = "другой".into();
        h.run_ok();
        assert_eq!(h.state().fonts_family, "Segoe UI");
        // подложка капсулы, когда панель уехала, а курсор на капсуле
        test_hooks::set_state(taskbar::TaskbarState { held: true, light: true, ..taskbar::state() });
        h.run_ok();
        // плавающую капсулу включили — пункт трея (без трея ничего не делает)
        h.state_mut().cfg.floating.enabled = true;
        h.run_ok();
        assert_eq!(h.state().float_tray, Some(true));
        h.state_mut().sync_tray_autostart();
        h.state().check_update_now();
        // выход: всё сохраняется
        let mut app = testkit::app();
        app.cfg.taskbar.font_size = 15.0;
        <App as eframe::App>::on_exit(&mut app, None);
        assert_eq!(config::load().taskbar.font_size, 15.0);
    }

    #[test]
    fn logic_refuses_to_close_and_debug_switches() {
        let _t = guard();
        let mut h = app_harness(|_| {});
        h.event(egui::Event::WindowFocused(true));
        h.ctx.send_viewport_cmd(ViewportCommand::Close);
        h.run_ok();
        // переменные отладки: печать в stderr и остановка eframe
        std::env::set_var("MHUD_DEBUG_REPAINT", "1");
        std::env::set_var("MHUD_DEBUG_CARD", "1");
        std::env::set_var("MHUD_TEST_EXIT_AFTER", "0");
        let cpu = zone(&h, SensorId::Cpu).center();
        click_at(&mut h, cpu, egui::PointerButton::Primary);
        std::env::remove_var("MHUD_TEST_EXIT_AFTER");
        std::env::remove_var("MHUD_DEBUG_REPAINT");
        std::env::remove_var("MHUD_DEBUG_CARD");
        let _p = crate::journal::PANIC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("MHUD_TEST_PANIC_AFTER", "0");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h.run_ok()));
        std::env::remove_var("MHUD_TEST_PANIC_AFTER");
        assert!(r.is_err(), "тестовая паника");
    }

    #[test]
    fn tray_actions() {
        let _t = guard();
        let _u = update::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::platform::SIDE_EFFECTS.lock().unwrap().clear();
        let mut app = testkit::app();
        app.tray_action(TrayAction::Monitor);
        app.tray_action(TrayAction::Planner);
        assert!(app.shows("planner"));
        app.tray_action(TrayAction::Settings);
        assert!(app.shows("settings"));
        app.tray_action(TrayAction::Floating);
        assert!(app.cfg.floating.enabled);
        // обновления: новой версии нет — проверить сейчас и показать раздел «Система»
        update::set_for_test(|s| s.newer = false);
        app.window_open = false;
        app.tray_action(TrayAction::Update);
        assert!(app.shows("settings") && app.settings_tab == "system");
        update::set_for_test(|s| {
            s.newer = true;
            s.url = Some("https://github.com/DmitryGrigorov/windows_monitoring_system/releases/tag/v1".into());
        });
        app.tray_action(TrayAction::Update);
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.ends_with("/v1")));
        update::set_for_test(|s| s.newer = false);
        // автозапуск — в тестовом ключе реестра
        let before = platform::autostart_enabled();
        app.tray_action(TrayAction::Autostart);
        assert_ne!(platform::autostart_enabled(), before);
        app.tray_action(TrayAction::Autostart);
        assert_eq!(platform::autostart_enabled(), before);
        app.handle_tray();
    }

    /// Настоящий `App::new` из контекста стенда: потоки, значок в трее, конфиг из тестовой папки.
    /// Окна у стенда нет — поток панели задач не запускается.
    #[test]
    fn app_new_starts_from_command_line_options() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let h = Harness::builder()
            .with_size([800.0, 200.0])
            .allow_missing_glyphs()
            .build_eframe(|cc| App::new(cc, Some(Some("look".into())), Some(Some("ram".into())), "game".into(), Some(Some("zones".into()))));
        let app = h.state();
        assert!(app.shows("settings"));
        assert_eq!((app.settings_tab.as_str(), app.cfg.monitor.tab.as_str(), app.cfg.planner_tab.as_str()), ("look", "ram", "zones"));
        assert_eq!(app.hwnd, 0);
        drop(h);
        let h = Harness::builder().with_size([800.0, 200.0]).allow_missing_glyphs().build_eframe(|cc| App::new(cc, None, None, String::new(), None));
        assert!(!h.state().window_open && h.state().settings_tab == "taskbar");
    }

    /// Окна-спутники находятся по заголовку: в стенде это скрытые окна этого процесса с теми же заголовками.
    #[test]
    fn found_windows_cards_from_floating_capsule_and_close_requests() {
        use crate::platform::os_tests::Hidden;
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let (card_win, float_win, notify_win) = (Hidden::new(CARD_TITLE), Hidden::new(FLOAT_TITLE), Hidden::new(planner::NOTIFY_TITLE));
        let mut h = app_harness(|a| {
            a.cfg.floating.enabled = true;
            a.cfg.floating.y = Some(5000.0);
            a.cfg.floating.x = Some(100.0);
            a.started = Instant::now() - Duration::from_secs(60);
            a.notices.push(Notice { kind: NoticeKind::Pomo, title: "t".into(), text: "x".into(), at: Instant::now() });
        });
        assert_eq!(h.state().float_hwnd, float_win.raw());
        assert_eq!(h.state().notify_hwnd, notify_win.raw());
        // источник датчиков есть — подсказка больше не нужна
        assert!(h.state().cfg.system.sensors_hint_shown);
        // карточка из капсулы в панели: окно найдено и отдано потоку taskbar
        { let p = zone(&h, SensorId::Cpu).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        assert_eq!(h.state().card.as_ref().map(|c| c.hwnd), Some(card_win.raw()), "карточка: {}", card_trace());
        assert_eq!(test_hooks::card(), card_win.raw());
        // топ процессов приходит — карточка ставит его в спокойный порядок, каждое пятое — заново
        for seq in 1..=6 {
            {
                let mut top = h.state().top.lock().unwrap();
                top.seq = seq;
                top.by = Some(By::Cpu);
                top.list = vec![crate::metrics::model::ProcessInfo { pid: 1, name: "a.exe".into(), cpu: seq as f32, memory: 1 }];
            }
            h.run_ok();
        }
        assert_eq!(h.state().card.as_ref().unwrap().rows.len(), 1);
        // карточка памяти — топ по памяти
        { let p = zone(&h, SensorId::Ram).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        {
            let mut top = h.state().top.lock().unwrap();
            top.seq = 99;
            top.by = Some(By::Memory);
            top.list = vec![crate::metrics::model::ProcessInfo { pid: 1, name: "a.exe".into(), cpu: 1.0, memory: 1 << 30 }];
        }
        h.run_ok();
        assert_eq!(h.state().card.as_ref().map(|c| c.rows.len()), Some(1), "карточка: {}", card_trace());
        // столбик у нижнего края экрана поднимается целиком на экран
        h.state_mut().cfg.floating.vertical = true;
        h.state_mut().cfg.floating.y = Some(900.0);
        h.run_ok();
        // колесо над блоком, у которого колесу дела нет
        h.hover_at(zone(&h, SensorId::Ram).center());
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, 1.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: WHEEL });
        h.run_ok();
        // карточки плавающей капсулы: строка (над / под ней), столбик (стороны)
        for (vertical, side, y) in [(false, "auto", 500.0), (false, "auto", 0.0), (true, "auto", 300.0), (true, "auto", 300.0), (true, "left", 300.0), (true, "right", 300.0)] {
            h.state_mut().cfg.floating.vertical = vertical;
            h.state_mut().cfg.floating.card_side = side.into();
            h.state_mut().close_card("test");
            let x = if side == "auto" && vertical && h.state().card.is_none() { 1850.0 } else { 300.0 };
            h.state_mut().toggle_card(SensorId::Ram, egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(60.0, 40.0)), Origin::Floating(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(80.0, 60.0))));
            h.run_ok();
        }
        // плавающая капсула выключена, пока открыта её карточка
        h.state_mut().cfg.floating.enabled = false;
        h.run_ok();
        assert!(h.state().card.is_none() && h.state().float_hwnd == 0);
        // включена снова — окно найдено опять; полноэкранное приложение прячет, после него капсула возвращается
        h.state_mut().cfg.floating.enabled = true;
        h.run_ok();
        assert_eq!(h.state().float_hwnd, float_win.raw());
        let saved = taskbar::state();
        test_hooks::set_state(taskbar::TaskbarState { fullscreen: true, ..saved.clone() });
        h.run_ok();
        assert_eq!(h.state().float_hwnd, 0, "спрятана при полноэкранном приложении");
        test_hooks::set_state(saved);
        h.run_ok();
        assert_eq!(h.state().float_hwnd, float_win.raw(), "вернулась после полноэкранного приложения");
        // двойной щелчок по Pomodoro — его вкладка планировщика
        let pz = zone(&h, SensorId::Pomodoro);
        double_click_at(&mut h, egui::pos2(pz.max.x - 4.0, pz.center().y));
        assert_eq!(h.state().cfg.planner_tab, "pomodoro");
        // крестик: окна закрываются, капсулу закрыть нельзя
        h.state_mut().open_section("monitor");
        { let p = zone(&h, SensorId::Gpu).center(); click_at(&mut h, p, egui::PointerButton::Primary); }
        testkit::request_close(&mut h);
        h.run_ok();
        assert!(!h.state().window_open);
        assert!(h.state().card.is_none(), "window closed");
        drop((card_win, float_win, notify_win));
    }

    /// Настоящий `App` с настоящим значком в трее: пункты трея следуют настройкам.
    #[test]
    fn tray_follows_settings() {
        let _t = guard();
        let _l = i18n::lock_lang("ru");
        let _u = update::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::platform::TEST_INSTANCE.with(|s| *s.borrow_mut() = Some(format!(".tray-{}", std::process::id())));
        let mut h = Harness::builder().with_size([800.0, 200.0]).allow_missing_glyphs().build_eframe(|cc| App::new(cc, None, None, String::new(), None));
        if h.state().tray.is_none() {
            return;
        }
        // второй запуск приложения просит показать настройки
        assert!(!platform::claim_single_instance() || !platform::claim_single_instance());
        let t = Instant::now();
        while !h.state().shows("settings") && t.elapsed() < Duration::from_secs(5) {
            h.run_ok();
        }
        assert!(h.state().shows("settings"));
        h.state().sync_tray_autostart();
        h.state_mut().tray_action(TrayAction::Autostart);
        h.state_mut().tray_action(TrayAction::Autostart);
        h.state_mut().cfg.system.language = "en".into();
        h.state_mut().cfg.floating.enabled = true;
        update::set_for_test(|s| {
            s.latest = Some("9.9.9".into());
            s.newer = true;
        });
        h.run_ok();
        update::set_for_test(|s| *s = update::UpdateState { current: s.current.clone(), ..Default::default() });
        h.state_mut().cfg.system.language = "ru".into();
        h.run_ok();
        i18n::set_lang("ru");
    }

    #[test]
    fn skipped_viewport_frame_is_survived() {
        let _p = crate::journal::PANIC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = egui::Context::default();
        let id = ViewportId::from_hash_of("skip-test");
        SKIP_FOR_TEST.lock().unwrap().push(id);
        let mut called = false;
        ctx.run_ui(Default::default(), |ui| {
            let r = show_child(ui.ctx(), id, ViewportBuilder::default(), |_, _| called = true);
            assert!(r.is_none());
        })
        .textures_delta
        .clear();
        assert!(!called);
        SKIP_FOR_TEST.lock().unwrap().retain(|x| *x != id);
        // чужая паника не глотается
        let r = std::panic::catch_unwind(|| {
            let ctx = egui::Context::default();
            ctx.run_ui(Default::default(), |ui| {
                show_child(ui.ctx(), ViewportId::from_hash_of("boom"), ViewportBuilder::default(), |_, _| panic!("boom"));
            })
            .textures_delta
            .clear();
        });
        assert!(r.is_err());
    }

    #[test]
    fn helpers() {
        assert_eq!(tab_of(SensorId::Disk), "disk");
        assert_eq!(tab_of(SensorId::Power), "power");
        assert_eq!(tab_of(SensorId::Cpu), "cpu");
        assert_eq!(tab_of(SensorId::Time), "processes");
        assert_eq!(top_by(SensorId::Net), None);
        let (pill, off) = floating_pill(egui::vec2(100.0, 44.0), true);
        assert_eq!((pill, off), (egui::vec2(100.0, 62.0), egui::vec2(13.0, 13.0)));
        let app = testkit::app();
        assert_eq!(<App as eframe::App>::clear_color(&app, &egui::Visuals::dark()), [0.0; 4]);
        let mut h = History::default();
        let mut m = testkit::metrics();
        for _ in 0..HISTORY + 5 {
            h.add(&m);
        }
        assert_eq!(h.cpu.len(), HISTORY);
        m.memory.pressure_level = "critical";
        m.power.system_w = None;
        h.add(&m);
        assert_eq!(*h.pressure_level.last().unwrap(), 2);
    }

    /// Поток метрик: замер, смена периода, остановка.
    #[test]
    fn metrics_worker_thread() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let tx = spawn_worker(egui::Context::default(), shared.clone(), 300);
        let t = Instant::now();
        while shared.lock().unwrap().metrics.is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "нет замера");
            std::thread::sleep(Duration::from_millis(50));
        }
        tx.send(Cmd::Interval(250)).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(shared.lock().unwrap().hist.cpu.len() >= 2);
        drop(tx);
    }
}

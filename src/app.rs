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
}

fn push<T>(v: &mut Vec<T>, x: T) {
    if v.len() >= HISTORY {
        v.remove(0);
    }
    v.push(x);
}

impl History {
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
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let m = collector.collect(interval_ms);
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
    monitor_open: bool,
    /// Окно монитора нужно вывести вперёд (его открыли повторно).
    monitor_focus: bool,
    /// Pomodoro (состояние и история) и задачи планировщика; пишутся на диск при изменении.
    pomo: pomodoro::Store,
    pomo_saved: pomodoro::State,
    tasks: tasks::Store,
    tasks_saved: tasks::Store,
    planner: PlannerUi,
    planner_open: bool,
    planner_focus: bool,
    /// Карточки напоминаний (новые в конце) и HWND их окна (0 — окна нет).
    notices: Vec<Notice>,
    notify_hwnd: isize,
    m3: M3,
    m3_key: String,
    fonts_family: String,
    tray: Option<Tray>,
    tray_lang: String,
    open_settings: Arc<AtomicBool>,
    settings_open: bool,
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
            m3: M3::build(&cfg.theme.seed, true),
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
            monitor_open: monitor.is_some(),
            monitor_focus: false,
            pomo_saved: pomo.state.clone(),
            pomo,
            tasks_saved: tasks.clone(),
            tasks,
            planner: PlannerUi::default(),
            planner_open: planner_tab.is_some(),
            planner_focus: false,
            notices: vec![],
            notify_hwnd: 0,
            tray,
            tray_lang: String::new(),
            open_settings,
            settings_open: settings.is_some(),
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
        self.monitor_focus = self.monitor_open;
        self.monitor_open = true;
    }

    /// Сцена капсулы с текущими данными — для окна в панели задач и для Live Preview в настройках.
    pub fn capsule_scene(&self, ctx: &egui::Context, tb: &taskbar::TaskbarState, floating: bool) -> view::Scene {
        let s = self.shared.lock().unwrap();
        let utc = chrono::Utc::now();
        let zone = zones::at(&zones::active(&self.cfg.clocks), utc);
        let (st, ms) = (&self.pomo.state, utc.timestamp_millis());
        let pomo = view::Pomo { idle: st.phase == pomodoro::Phase::Idle, running: st.running, is_break: st.phase.is_break(), progress: st.progress(ms), text: pomodoro::clock(pomodoro::display_ms(st, &self.cfg.pomodoro, ms)) };
        view::build(ctx, &Input { cfg: &self.cfg, m3: &self.m3, metrics: s.metrics.as_ref(), cpu_hist: &s.hist.cpu, power_hist: &s.hist.power, tb, zone: &zone, pomo: &pomo, floating, vertical: floating && self.cfg.floating.vertical })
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
            self.notices.push(Notice { kind: NoticeKind::Update(version.clone()), title: format!("Material HUD {version} — {}", i18n::t("новая версия")), text: notes, at: Instant::now() });
        }
    }

    /// Нет ни LibreHardwareMonitor, ни AIDA64: один раз за всё время предлагаем скачать
    /// LibreHardwareMonitor. Не раньше чем через 20 с после старта — источник мог ещё не запуститься.
    fn sync_sensors_hint(&mut self) {
        if self.cfg.system.sensors_hint_shown || self.started.elapsed() < Duration::from_secs(20) {
            return;
        }
        let missing = self.shared.lock().unwrap().metrics.as_ref().map(|m| !m.sensors.lhm);
        match missing {
            Some(true) => {
                self.cfg.system.sensors_hint_shown = true;
                self.notices.push(Notice { kind: NoticeKind::Sensors, title: i18n::t("Нет датчиков процессора"), text: i18n::t("Температуру и мощность даёт бесплатный LibreHardwareMonitor"), at: Instant::now() });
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

    /// Открыть планировщик (на вкладке `tab`, если она задана) и вывести окно вперёд.
    pub fn open_planner(&mut self, tab: Option<&str>) {
        if let Some(tab) = tab {
            self.cfg.planner_tab = tab.to_string();
        }
        self.planner_focus = self.planner_open;
        self.planner_open = true;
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
            for id in self.tasks.due(local, self.cfg.notifications.minutes_before) {
                if let Some(t) = self.tasks.tasks.iter().find(|t| t.id == id) {
                    let time = t.time.map(|x| x.format("%H:%M").to_string()).unwrap_or_default();
                    self.notices.push(Notice { kind: NoticeKind::Task(id), title: t.title.clone(), text: format!("{} {time}", i18n::t("Сегодня в")), at: Instant::now() });
                    platform::chime();
                }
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
        let task_of = |n: &Notice| match n.kind {
            NoticeKind::Task(id) => Some(id),
            _ => None,
        };
        match action {
            Some(NoticeAction::Dismiss(i)) if i < self.notices.len() => {
                self.notices.remove(i);
            }
            Some(NoticeAction::Done(i)) if i < self.notices.len() => {
                if let Some(t) = task_of(&self.notices[i]).and_then(|id| self.tasks.get_mut(id)) {
                    t.done = true;
                }
                self.notices.remove(i);
            }
            Some(NoticeAction::OpenUpdate(i)) if i < self.notices.len() => {
                platform::open_url(update::state().url.as_deref().unwrap_or_default());
                self.notices.remove(i);
            }
            Some(NoticeAction::GetSensors(i)) if i < self.notices.len() => {
                platform::open_url(platform::LHM_URL);
                self.settings_tab = "sources".into();
                self.settings_open = true;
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
        let want = self.card.as_ref().and_then(|c| top_by(c.kind)).or_else(|| self.monitor_open.then(|| monitor::top_by(&self.cfg.monitor.tab)).flatten());
        if want != self.procs_want {
            self.procs_want = want;
            let _ = self.procs_tx.send(want);
        }
    }

    /// Капсула следует теме панели задач; пересчёт только при смене темы или seed-цвета.
    fn update_theme(&mut self, ctx: &egui::Context, taskbar_light: bool) {
        let key = format!("{taskbar_light}|{}", self.cfg.theme.seed);
        if key != self.m3_key {
            self.m3 = M3::build(&self.cfg.theme.seed, !taskbar_light);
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
                        self.settings_tab = "system".into();
                        self.settings_open = true;
                    }
                }
                TrayAction::Settings => self.settings_open = true,
                TrayAction::Floating => self.cfg.floating.enabled = !self.cfg.floating.enabled,
                TrayAction::Autostart => {
                    let _ = platform::set_autostart(!platform::autostart_enabled());
                    if let Some(tr) = &self.tray {
                        tr.set_autostart(platform::autostart_enabled());
                    }
                }
                TrayAction::Quit => {
                    crate::journal::write("exit: tray quit");
                    config::save(&self.cfg);
                    self.tasks.save();
                    self.pomo.save(chrono::Utc::now().timestamp_millis());
                    std::process::exit(0);
                }
            }
        }
        if self.open_settings.swap(false, Ordering::Relaxed) {
            self.settings_open = true;
        }
    }

    /* ───────────────────────────── карточка ───────────────────────────── */

    /// MHUD_DEBUG_CARD=1 — печатать в stderr, почему открылась или закрылась карточка.
    fn card_log(&self, what: &str) {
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
            painter.extend(scene.shapes.clone());
            let resp = ui.interact(scene.pin, ui.scope_id().with("pin"), Sense::click()).on_hover_text(i18n::t(if pinned { "Открепить" } else { "Закрепить" }));
            if resp.hovered() {
                painter.circle_filled(scene.pin.center(), 14.0, alpha(m3.on_surface, 0.08));
            }
            toggle_pin = resp.clicked();
            let planner_card = matches!(kind, SensorId::Time | SensorId::Pomodoro);
            let resp = ui.interact(scene.open, ui.scope_id().with("open"), Sense::click()).on_hover_text(i18n::t(if planner_card { "Открыть планировщик" } else { "Подробнее в Системном мониторе" }));
            if resp.hovered() {
                painter.circle_filled(scene.open.center(), 14.0, alpha(m3.on_surface, 0.08));
            }
            open_monitor = resp.clicked();
            for (k, (r, a)) in scene.actions.iter().enumerate() {
                let resp = ui.interact(*r, ui.scope_id().with(("act", k)), Sense::click());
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
                painter.rect_filled(*zone, CornerRadius::ZERO, alpha(theme::taskbar_fg(tb.light), 0.08));
            }
        }
        painter.extend(scene.shapes.clone());
        self.capsule_input(ctx, &scene, Origin::Taskbar, self.hwnd, true);
    }

    /// Щелчки, колесо и правая кнопка над капсулой — общие для капсулы в панели задач и плавающей.
    /// `click_ok` — можно ли считать отпускание кнопки щелчком (у плавающей это не конец перетаскивания).
    fn capsule_input(&mut self, ctx: &egui::Context, scene: &view::Scene, origin: Origin, hwnd: isize, click_ok: bool) {
        let hover = ctx.input(|i| i.pointer.hover_pos());
        // двойной щелчок по блоку датчика — его раздел в Системном мониторе (не общий список процессов)
        let double = ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
        if double {
            if let Some((_, id)) = ctx.input(|i| i.pointer.interact_pos()).and_then(|p| scene.zones.iter().find(|(r, _)| r.contains(p))) {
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
            let pos = ctx.input(|i| i.pointer.interact_pos());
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
        if ctx.input(|i| i.pointer.secondary_clicked()) {
            self.close_card("context menu");
            if let Some(tr) = &self.tray {
                tr.popup(hwnd);
            }
        }
    }

    /// Плавающая капсула поверх всех окон: те же блоки, что в панели задач, на своей подложке.
    /// Перетаскивается мышью (порог 4 px, иначе это щелчок по блоку), место запоминается.
    /// Прячется при полноэкранном приложении.
    fn floating_ui(&mut self, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        taskbar::set_ghost_watch(self.cfg.floating.enabled && self.cfg.floating.ghost_on());
        if !self.cfg.floating.enabled || tb.fullscreen {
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
        // окно не должно потеряться за краем после смены мониторов или разрешения
        if pos.x > monitor.x * 3.0 || pos.y > monitor.y * 3.0 || pos.x < -monitor.x || pos.y < -size.y {
            pos = egui::pos2(monitor.x - size.x - 16.0, 16.0);
        }
        // столбик выше строки: после смены раскладки капсула не должна уйти за нижний край
        if self.float_drag.is_none() && pos.y + size.y > monitor.y && monitor.y > size.y {
            pos.y = monitor.y - size.y;
        }
        // перетаскивание: окно следует за курсором (координаты экрана из WinAPI — окно едет под курсором)
        let scale = ctx.pixels_per_point();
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
        let opacity = self.cfg.floating.opacity / 100.0;
        let open = self.card.as_ref().filter(|c| matches!(c.origin, Origin::Floating(_))).map(|c| c.kind);
        let fg = theme::taskbar_fg(own.light);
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
            p.rect_filled(pill, r, alpha(m3.surface_container_high, opacity));
            p.rect_stroke(pill, r, egui::Stroke::new(1.0, alpha(m3.outline_variant, 0.6 * opacity)), egui::StrokeKind::Inside);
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
            self.capsule_input(ui.ctx(), &moved, Origin::Floating(rect), hwnd, !dragged && !on_badge);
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
        if self.monitor_open {
            let mut open = true;
            monitor::show(&ctx, self, &mut open);
            self.monitor_open = open;
            if std::mem::take(&mut self.monitor_focus) {
                ctx.send_viewport_cmd_to(monitor::viewport_id(), ViewportCommand::Focus);
            }
        }
        if self.planner_open {
            let mut open = true;
            planner::show(&ctx, self, &mut open);
            self.planner_open = open;
            if std::mem::take(&mut self.planner_focus) {
                ctx.send_viewport_cmd_to(planner::viewport_id(), ViewportCommand::Focus);
            }
        }
        self.notify_ui(&ctx, &tb);
        self.sync_procs_want();
        if self.float_tray != Some(self.cfg.floating.enabled) {
            self.float_tray = Some(self.cfg.floating.enabled);
            if let Some(tr) = &self.tray {
                tr.set_floating(self.cfg.floating.enabled);
            }
        }
        if self.settings_open {
            let mut open = true;
            crate::settings::show(&ctx, self, &mut open);
            self.settings_open = open;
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
        config::save(&self.cfg);
        self.tasks.save();
        self.pomo.save(chrono::Utc::now().timestamp_millis());
    }
}

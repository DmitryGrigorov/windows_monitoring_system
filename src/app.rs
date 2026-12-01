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
struct CardState {
    kind: SensorId,
    /// Блок капсулы, к которому привязана карточка: левый край и ширина в логических пикселях.
    anchor: (f32, f32),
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
        SensorId::Time => "processes",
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
    m3: M3,
    m3_key: String,
    fonts_family: String,
    tray: Option<Tray>,
    tray_lang: String,
    open_settings: Arc<AtomicBool>,
    settings_open: bool,
    card: Option<CardState>,
    hwnd: isize,
    last_content: egui::Vec2,
    started: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: bool, monitor: Option<Option<String>>, filter: String) -> Self {
        let mut cfg = config::load();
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
            tray,
            tray_lang: String::new(),
            open_settings,
            settings_open: settings,
            card: None,
            hwnd,
            last_content: egui::Vec2::ZERO,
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

    /// Топ процессов нужен открытой карточке или странице монитора; карточка важнее.
    fn sync_procs_want(&mut self) {
        let want = self.card.as_ref().and_then(|c| top_by(c.kind)).or_else(|| self.monitor_open.then(|| monitor::top_by(&self.cfg.monitor.tab)).flatten());
        if want != self.procs_want {
            self.procs_want = want;
            let _ = self.procs_tx.send(want);
        }
    }

    /// (датчики процессора, NVML) — для окна настроек; `None` до первого замера.
    pub fn sensor_status(&self) -> Option<(bool, bool)> {
        self.shared.lock().unwrap().metrics.as_ref().map(|m| (m.sensors.lhm, m.sensors.nvml))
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
                TrayAction::Settings => self.settings_open = true,
                TrayAction::Autostart => {
                    let _ = platform::set_autostart(!platform::autostart_enabled());
                    if let Some(tr) = &self.tray {
                        tr.set_autostart(platform::autostart_enabled());
                    }
                }
                TrayAction::Quit => {
                    config::save(&self.cfg);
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
    fn toggle_card(&mut self, kind: SensorId, zone: egui::Rect) {
        if self.card.as_ref().is_some_and(|c| c.kind == kind) {
            self.close_card("click on its block");
            return;
        }
        self.close_card("another block");
        self.card_log(&format!("open {kind:?}"));
        self.card = Some(CardState {
            kind,
            anchor: (zone.min.x, zone.width()),
            pinned: false,
            away_since: None,
            hwnd: 0,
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
        let close = if !taskbar::state().visible {
            Some("capsule hidden")
        } else if taskbar::cursor_held() {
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
            card::build(ctx, &card::Input { kind: c.kind, cfg: &self.cfg, m3: &self.m3, metrics: s.metrics.as_ref(), hist: &s.hist, cores: &c.cores, procs: &c.rows, now: chrono::Local::now(), pinned: c.pinned })
        };
        // Место: по центру своего блока, над нижней панелью задач (под верхней), в пределах рабочей
        // области. Позиция и размер идут через ViewportBuilder: egui шлёт команды окну только при изменении.
        let (band, work) = taskbar::geometry();
        let scale = tb.scale.max(1.0);
        let gap = 8.0 - card::MARGIN;
        let (bx, by, bb) = (band[0] as f32 / scale, band[1] as f32 / scale, band[3] as f32 / scale);
        let (wl, wt, wr, wb) = (work[0] as f32 / scale, work[1] as f32 / scale, work[2] as f32 / scale, work[3] as f32 / scale);
        let x = (bx + c.anchor.0 + c.anchor.1 / 2.0 - scene.size.x / 2.0).clamp(wl, (wr - scene.size.x).max(wl));
        let y = if tb.edge == taskbar::Edge::Top { bb + gap } else { by - scene.size.y - gap };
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
            .with_inner_size(scene.size);
        let m3 = self.m3.clone();
        let mut toggle_pin = false;
        let mut open_monitor = false;
        let mut close = false;
        let pinned = c.pinned;
        let kind = c.kind;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("card"), builder, |ui, _class| {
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
            if let Some(r) = scene.open {
                let resp = ui.interact(r, ui.scope_id().with("open"), Sense::click()).on_hover_text(i18n::t("Подробнее в Системном мониторе"));
                if resp.hovered() {
                    painter.circle_filled(r.center(), 14.0, alpha(m3.on_surface, 0.08));
                }
                open_monitor = resp.clicked();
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
        if c.hwnd == 0 {
            c.hwnd = platform::find_own_window(CARD_TITLE);
            if c.hwnd != 0 {
                platform::fix_mouse_reenter(c.hwnd);
                taskbar::set_card(c.hwnd);
            }
        }
        if open_monitor {
            self.close_card("opened the monitor");
            self.open_monitor(Some(tab_of(kind)));
        } else if close {
            self.close_card("window closed");
        }
    }

    fn capsule_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        let scene = {
            let s = self.shared.lock().unwrap();
            view::build(ctx, &Input { cfg: &self.cfg, m3: &self.m3, metrics: s.metrics.as_ref(), cpu_hist: &s.hist.cpu, power_hist: &s.hist.power, tb, now: chrono::Local::now() })
        };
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
        painter.extend(scene.shapes);
        // двойной щелчок по блоку датчика — его раздел в Системном мониторе (не общий список процессов)
        let double = ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
        if double {
            if let Some((_, id)) = ctx.input(|i| i.pointer.interact_pos()).and_then(|p| scene.zones.iter().find(|(r, _)| r.contains(p))) {
                if *id != SensorId::Time {
                    self.close_card("double click");
                    self.open_monitor(Some(tab_of(*id)));
                    return;
                }
            }
        }
        // щелчок по блоку — его карточка
        if ctx.input(|i| i.pointer.primary_clicked()) {
            if let Some((zone, id)) = ctx.input(|i| i.pointer.interact_pos()).and_then(|p| scene.zones.iter().find(|(r, _)| r.contains(p))) {
                self.toggle_card(*id, *zone);
            }
        }
        // правый щелчок в любом месте капсулы — меню трея прямо здесь
        if ctx.input(|i| i.pointer.secondary_clicked()) {
            self.close_card("context menu");
            if let Some(tr) = &self.tray {
                tr.popup(self.hwnd);
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray();
        self.watch_card(ctx);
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
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let tb = taskbar::state();
        self.update_theme(&ctx, tb.light);
        self.capsule_ui(ui, &ctx, &tb);
        self.card_ui(&ctx, &tb);
        if self.monitor_open {
            let mut open = true;
            monitor::show(&ctx, self, &mut open);
            self.monitor_open = open;
            if std::mem::take(&mut self.monitor_focus) {
                ctx.send_viewport_cmd_to(monitor::viewport_id(), ViewportCommand::Focus);
            }
        }
        self.sync_procs_want();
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
        config::save(&self.cfg);
    }
}

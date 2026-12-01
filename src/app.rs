//! Приложение: окно капсулы (корневое окно eframe; его место и видимость ведёт поток
//! `taskbar`), карточка блока и окно настроек (окна в том же процессе), фоновые потоки
//! метрик и топа процессов, трей.
use crate::card::{self, Cores, HISTORY, TOP_ROWS};
use crate::config::{self, AppConfig, SensorId};
use crate::fonts;
use crate::i18n;
use crate::metrics::model::Metrics;
use crate::metrics::Collector;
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
    hidden_paint_at: Instant,
    started: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: bool) -> Self {
        let cfg = config::load();
        i18n::set_lang(&cfg.system.language);
        cc.egui_ctx.set_fonts(fonts::build(&cfg.taskbar.font));
        let shared = Arc::new(Mutex::new(Shared::default()));
        let tx = spawn_worker(cc.egui_ctx.clone(), shared.clone(), cfg.system.interval_ms);
        let top = Arc::new(Mutex::new(Top::default()));
        let procs_tx = procs::spawn(cc.egui_ctx.clone(), top.clone());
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
            tray,
            tray_lang: String::new(),
            open_settings,
            settings_open: settings,
            card: None,
            hwnd,
            last_content: egui::Vec2::ZERO,
            hidden_paint_at: Instant::now(),
            started: Instant::now(),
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
            let _ = self.procs_tx.send(None);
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
        let _ = self.procs_tx.send(top_by(kind));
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
        let mut close = false;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("card"), builder, |ui, _class| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                close = true;
            }
            let painter = ui.painter().clone();
            painter.extend(scene.shapes.clone());
            let resp = ui.interact(scene.pin, ui.scope_id().with("pin"), Sense::click());
            if resp.hovered() {
                painter.circle_filled(scene.pin.center(), 14.0, alpha(m3.on_surface, 0.08));
            }
            toggle_pin = resp.clicked();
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
        if close {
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
        // Пока капсула скрыта (автоскрытие панели, полноэкранное приложение, выключена), `ui()` не
        // вызывается — а окно настроек живёт внутри него. Просим кадр, но не чаще 30 раз в секунду:
        // команда, отправленная каждый кадр, крутила бы перерисовку на частоте монитора.
        if self.settings_open && !taskbar::state().visible {
            if self.hidden_paint_at.elapsed() >= Duration::from_millis(33) {
                self.hidden_paint_at = Instant::now();
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            } else {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }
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

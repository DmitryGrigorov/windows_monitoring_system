//! Приложение: окно капсулы (корневое окно eframe; его место и видимость ведёт поток
//! `taskbar`), окно настроек (второе окно в том же процессе), фоновый поток метрик и трей.
use crate::config::{self, AppConfig};
use crate::fonts;
use crate::i18n;
use crate::metrics::model::Metrics;
use crate::metrics::Collector;
use crate::platform::{self, Tray, TrayAction};
use crate::taskbar;
use crate::theme::{self, alpha, M3};
use crate::view::{self, Input};
use egui::{CornerRadius, ViewportCommand};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Последний снимок метрик и короткая история — общие для UI и фонового потока.
#[derive(Default)]
pub struct Shared {
    pub metrics: Option<Metrics>,
    /// Загрузка CPU за последние 24 такта (спарклайн в капсуле).
    pub cpu_hist: VecDeque<f32>,
    /// Потребление системы за последнюю минуту.
    pub power_hist: VecDeque<f32>,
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
                    s.cpu_hist.push_back(m.cpu.usage);
                    while s.cpu_hist.len() > 24 {
                        s.cpu_hist.pop_front();
                    }
                    s.power_hist.push_back(m.power.system_w.or(m.power.battery_w).unwrap_or(0.0));
                    while s.power_hist.len() > 60 {
                        s.power_hist.pop_front();
                    }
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

pub struct App {
    pub cfg: AppConfig,
    saved: AppConfig,
    save_at: Option<Instant>,
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Cmd>,
    m3: M3,
    m3_key: String,
    fonts_family: String,
    tray: Option<Tray>,
    tray_lang: String,
    open_settings: Arc<AtomicBool>,
    settings_open: bool,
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
            tray,
            tray_lang: String::new(),
            open_settings,
            settings_open: settings,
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

    fn capsule_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, tb: &taskbar::TaskbarState) {
        let scene = {
            let s = self.shared.lock().unwrap();
            let (cpu_hist, power_hist) = (s.cpu_hist.iter().copied().collect::<Vec<_>>(), s.power_hist.iter().copied().collect::<Vec<_>>());
            view::build(ctx, &Input { cfg: &self.cfg, m3: &self.m3, metrics: s.metrics.as_ref(), cpu_hist: &cpu_hist, power_hist: &power_hist, tb, now: chrono::Local::now() })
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
        // подсветка блока под курсором — прямоугольная, как у кнопок самой панели задач
        if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
            if let Some((zone, _)) = scene.zones.iter().find(|(r, _)| r.contains(p)) {
                painter.rect_filled(*zone, CornerRadius::ZERO, alpha(theme::taskbar_fg(tb.light), 0.08));
            }
        }
        painter.extend(scene.shapes);
        // правый щелчок в любом месте капсулы — меню трея прямо здесь
        if ctx.input(|i| i.pointer.secondary_clicked()) {
            if let Some(tr) = &self.tray {
                tr.popup(self.hwnd);
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray();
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

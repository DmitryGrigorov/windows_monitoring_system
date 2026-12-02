//! Material HUD — системный монитор в панели задач Windows на чистом Rust + egui.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod card;
mod config;
mod fonts;
mod format;
mod i18n;
mod journal;
mod metrics;
mod monitor;
mod planner;
mod platform;
mod pomodoro;
mod procman;
mod procs;
mod settings;
mod taskbar;
mod tasks;
mod taskbar_layout;
mod theme;
mod update;
mod view;
mod zones;

/// `--dump-metrics <файл>` — два замера с паузой в секунду, второй пишется в файл как JSON.
/// Для проверки сборщика без окна; не требует единственного экземпляра.
fn dump_metrics(path: &str) {
    let mut c = metrics::Collector::new();
    std::thread::sleep(std::time::Duration::from_millis(1000));
    c.collect(1000);
    std::thread::sleep(std::time::Duration::from_millis(1000));
    let m = c.collect(1000);
    let _ = std::fs::write(path, serde_json::to_string_pretty(&m).unwrap_or_default());
}

/// Ошибки egui / eframe / winit (например, «Failed to initialize a window») — в журнал, не чаще раза в
/// минуту на строку; MHUD_DEBUG_LOG=1 — ещё и предупреждения в stderr. Без логгера они пропадают молча.
struct AppLog;

static LOG_STDERR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl log::Log for AppLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        if LOG_STDERR.load(std::sync::atomic::Ordering::Relaxed) {
            eprintln!("[{}] {}: {}", r.level(), r.target(), r.args());
        }
        if r.level() == log::Level::Error {
            journal::write_limited(&format!("error {}: {}", r.target(), r.args()));
        }
    }
    fn flush(&self) {}
}

fn main() -> eframe::Result {
    LOG_STDERR.store(std::env::var_os("MHUD_DEBUG_LOG").is_some(), std::sync::atomic::Ordering::Relaxed);
    let _ = log::set_logger(&AppLog);
    log::set_max_level(log::LevelFilter::Warn);
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--dump-metrics") {
        dump_metrics(args.get(i + 1).map(String::as_str).unwrap_or("metrics.json"));
        return Ok(());
    }
    // Перезапуск после неожиданного выхода: дождаться, пока прежний процесс завершится и отпустит
    // мьютекс единственного экземпляра, и дать системе отдышаться (игра могла сбросить видеодрайвер).
    let restarts: u32 = std::env::var("MHUD_RESTARTS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    if let Some(pid) = std::env::var("MHUD_WAIT_PID").ok().and_then(|v| v.parse::<u32>().ok()) {
        platform::wait_for_exit(pid, 10_000);
        std::thread::sleep(std::time::Duration::from_secs(2 * restarts.min(5) as u64));
    }
    // Повторный запуск открывает настройки уже работающего экземпляра.
    if !platform::claim_single_instance() {
        return Ok(());
    }
    let _ = STARTED.set((std::time::Instant::now(), restarts));
    journal::start(restart_self);
    let (rgba, width, height) = platform::icon_rgba(include_bytes!("../assets/icon.png"));
    // Окно капсулы: прозрачное, без рамки и кнопки на панели задач, поверх всех окон, не забирает
    // фокус. Создаётся видимым за пределами экрана: поток `taskbar` ставит его на место, как
    // только первый кадр сообщит размер содержимого.
    let viewport = egui::ViewportBuilder::default()
        .with_title("Material HUD")
        .with_app_id("MaterialHudNative")
        .with_transparent(true)
        .with_decorations(false)
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false)
        .with_always_on_top()
        .with_position([-32000.0, -32000.0])
        .with_inner_size([400.0, 48.0])
        .with_icon(egui::IconData { rgba, width, height });
    // --settings [раздел] — сразу открыть окно настроек (taskbar, sources, look, planner, system)
    let settings = args.iter().position(|a| a == "--settings").map(|i| args.get(i + 1).filter(|t| settings::TABS.contains(&t.as_str())).cloned());
    // --monitor [раздел] — сразу открыть Системный монитор (cpu, gpu, ram, net, disk, power, processes)
    let monitor = args.iter().position(|a| a == "--monitor").map(|i| args.get(i + 1).filter(|t| monitor::TABS.contains(&t.as_str())).cloned());
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    // --planner [вкладка] — сразу открыть планировщик (calendar, pomodoro, zones)
    let planner_tab = args.iter().position(|a| a == "--planner").map(|i| args.get(i + 1).filter(|t| planner::TABS.contains(&t.as_str())).cloned());
    // --filter <текст> — начальный фильтр списка процессов (для проверок)
    let filter = args.iter().position(|a| a == "--filter").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let result = eframe::run_native("Material HUD", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings, monitor, filter, planner_tab)))));
    // run_native возвращается, когда eframe остановился: выход из трея уже записан, всё остальное — здесь
    match &result {
        Ok(()) => journal::write("exit: event loop finished"),
        Err(e) => journal::write(&format!("exit: eframe error: {e}")),
    }
    // Выход из трея сюда не доходит (`process::exit`). Значит, приложение остановилось само — например,
    // видеодрайвер сбросил OpenGL во время полноэкранной игры.
    restart_self();
    result
}

static STARTED: std::sync::OnceLock<(std::time::Instant, u32)> = std::sync::OnceLock::new();

/// Запустить приложение заново после неожиданной остановки (eframe вернулся сам или паника — её хук
/// зовёт это перед завершением). Не при выходе из Windows и не по кругу: после 5 перезапусков подряд
/// (каждый прожил меньше 10 минут) — стоп. Окна, открытые аргументами (`--settings` и т. п.), не повторяются.
fn restart_self() {
    let Some(&(started, restarts)) = STARTED.get() else { return };
    let restarts = if started.elapsed() > std::time::Duration::from_secs(600) { 0 } else { restarts };
    if platform::session_ending() {
        journal::write("not restarting: Windows is shutting down");
    } else if restarts >= 5 {
        journal::write("not restarting: 5 restarts in a row");
    } else if let Ok(exe) = std::env::current_exe() {
        let mut args = Vec::new();
        let mut it = std::env::args().skip(1).peekable();
        while let Some(a) = it.next() {
            if matches!(a.as_str(), "--settings" | "--monitor" | "--planner" | "--filter") {
                // значение флага (раздел, фильтр) — тоже пропустить
                if it.peek().is_some_and(|v| !v.starts_with("--")) {
                    it.next();
                }
                continue;
            }
            args.push(a);
        }
        let r = std::process::Command::new(exe).args(args).env("MHUD_RESTARTS", (restarts + 1).to_string()).env("MHUD_WAIT_PID", std::process::id().to_string()).spawn();
        journal::write(&format!("restart #{}: {}", restarts + 1, if r.is_ok() { "started" } else { "failed" }));
    }
}

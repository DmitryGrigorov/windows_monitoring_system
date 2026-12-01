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

/// MHUD_DEBUG_LOG=1 — печатать в stderr предупреждения и ошибки egui / eframe / winit
/// (у них нет другого выхода: без логгера они пропадают молча).
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}: {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

fn main() -> eframe::Result {
    if std::env::var_os("MHUD_DEBUG_LOG").is_some() {
        let _ = log::set_logger(&StderrLog);
        log::set_max_level(log::LevelFilter::Warn);
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--dump-metrics") {
        dump_metrics(args.get(i + 1).map(String::as_str).unwrap_or("metrics.json"));
        return Ok(());
    }
    // Повторный запуск открывает настройки уже работающего экземпляра.
    if !platform::claim_single_instance() {
        return Ok(());
    }
    journal::start();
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
    result
}

//! Material HUD — системный монитор в панели задач Windows на чистом Rust + egui.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod card;
mod config;
mod fonts;
mod format;
mod i18n;
mod metrics;
mod platform;
mod procs;
mod settings;
mod taskbar;
mod taskbar_layout;
mod theme;
mod view;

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

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--dump-metrics") {
        dump_metrics(args.get(i + 1).map(String::as_str).unwrap_or("metrics.json"));
        return Ok(());
    }
    // Повторный запуск открывает настройки уже работающего экземпляра.
    if !platform::claim_single_instance() {
        return Ok(());
    }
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
    // --settings — сразу открыть окно настроек
    let settings = args.iter().any(|a| a == "--settings");
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    eframe::run_native("Material HUD", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings)))))
}

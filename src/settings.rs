//! Окно настроек — второе окно в том же процессе (immediate viewport внутри `App::ui`).
//! Пока это заготовка: язык, основные переключатели капсулы и состояние источников датчиков.
//! Полные настройки с боковым меню и Live Preview — следующий этап переноса.
//!
//! Параметры окна задаются только через `ViewportBuilder`: любая `ViewportCommand`, отправленная
//! каждый кадр, будит следующий кадр и даёт бесконечную перерисовку.
use crate::app::App;
use crate::config::SensorId;
use crate::i18n::t;
use egui::{RichText, ViewportBuilder, ViewportId};

fn sensor_label(id: SensorId) -> String {
    match id {
        SensorId::Time => t("Время"),
        SensorId::Pomodoro => "Pomodoro".into(),
        SensorId::Cpu => "CPU".into(),
        SensorId::Gpu => "GPU".into(),
        SensorId::Ram => "RAM".into(),
        SensorId::Power => t("Питание"),
        SensorId::Net => t("Сеть"),
        SensorId::Disk => t("Диск"),
    }
}

pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool) {
    let builder = ViewportBuilder::default().with_title(t("Настройки Material HUD")).with_inner_size([420.0, 560.0]).with_min_inner_size([360.0, 420.0]);
    ctx.show_viewport_immediate(ViewportId::from_hash_of("settings"), builder, |ui, _class| {
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            *open = false;
        }
        let sensors = app.sensor_status();
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading(t("Настройки Material HUD"));
                ui.label(RichText::new(t("Полные настройки с предпросмотром появятся на следующих этапах переноса.")).weak());
                ui.add_space(8.0);

                ui.label(RichText::new(t("Язык интерфейса")).strong());
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut app.cfg.system.language, "ru".to_string(), "Русский");
                    ui.selectable_value(&mut app.cfg.system.language, "en".to_string(), "English");
                });
                ui.add_space(8.0);

                let tb = &mut app.cfg.taskbar;
                ui.label(RichText::new(t("Капсула в панели задач")).strong());
                ui.checkbox(&mut tb.enabled, t("Показывать капсулу"));
                ui.checkbox(&mut tb.dividers, t("Разделители между блоками"));
                ui.add_enabled(tb.dividers, egui::Checkbox::new(&mut tb.edge_dividers, t("Разделители по внешним краям")));
                ui.checkbox(&mut tb.show_temps, t("Температуры"));
                ui.checkbox(&mut tb.show_date, t("Дата"));
                ui.checkbox(&mut tb.show_seconds, t("Секунды"));
                ui.add_space(8.0);

                ui.label(RichText::new(t("Блоки")).strong());
                for slot in &mut tb.sensors {
                    ui.checkbox(&mut slot.visible, sensor_label(slot.id));
                }
                ui.add_space(8.0);

                ui.label(RichText::new(t("Источники датчиков")).strong());
                let status = |on: Option<bool>| match on {
                    Some(true) => t("работает"),
                    Some(false) => t("нет"),
                    None => "…".into(),
                };
                ui.label(format!("{}: {}", t("Датчики процессора (AIDA64 или LibreHardwareMonitor)"), status(sensors.map(|s| s.0))));
                ui.label(format!("{}: {}", t("Видеокарта через NVML"), status(sensors.map(|s| s.1))));
            });
        });
    });
}

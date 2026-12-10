//! Главное окно «Windows Monitoring System»: Системный монитор, Планировщик и Настройки — разделы одного
//! окна, а не три отдельных (просил автор). Сверху — полоса разделов, под ней — содержимое раздела, как
//! раньше в его окне. Трей, двойные щелчки по капсуле и аргументы запуска открывают окно на нужном
//! разделе; уже открытое окно выводится вперёд, свёрнутое — разворачивается.

use egui::{pos2, vec2, Align2, CornerRadius, FontId, Sense, ViewportCommand, ViewportId};

use crate::app::App;
use crate::i18n::t;
use crate::theme::M3;

/// Разделы окна: id, значок Segoe Fluent, подпись.
pub const SECTIONS: [(&str, char, &str); 3] = [
    ("monitor", '\u{E9D9}', "Системный монитор"),
    ("planner", '\u{E787}', "Планировщик"),
    ("settings", '\u{E713}', "Настройки"),
];

/// Размер окна и наименьший размер: под полосой разделов должна помещаться рейка монитора.
pub const SIZE: egui::Vec2 = vec2(1280.0, 800.0);
pub const MIN_SIZE: egui::Vec2 = vec2(860.0, 590.0);

/// Высота полосы разделов.
const NAV_H: f32 = 48.0;

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("main")
}

/// Окно на разделе `app.section`; `focus` — вывести вперёд (окно открыли повторно).
pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool, focus: bool) {
    if !SECTIONS.iter().any(|s| s.0 == app.section) {
        app.section = "monitor".into();
    }
    let label = SECTIONS.iter().find(|s| s.0 == app.section).map(|s| s.2).unwrap_or_default();
    let builder = crate::app::fitted_window(format!("{} — Windows Monitoring System", t(label)), SIZE, MIN_SIZE);
    crate::app::show_child(ctx, viewport_id(), builder, |ui, _class| {
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            *open = false;
        }
        if focus {
            // свёрнутое окно Focus не разворачивает; развёрнутое на весь экран Minimized(false) уменьшило бы
            if ui.ctx().input(|i| i.viewport().minimized) == Some(true) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(false));
            }
            ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
        }
        let m3 = app.m3().clone();
        let mut section = app.section.clone();
        egui::Panel::top("main-nav")
            .exact_size(NAV_H)
            .resizable(false)
            .frame(egui::Frame::new().fill(m3.surface_container).inner_margin(egui::Margin::symmetric(10, 6)))
            .show(ui, |ui| nav(ui, &m3, &mut section));
        app.section = section;
        match app.section.as_str() {
            "planner" => crate::planner::body(ui, app),
            "settings" => crate::settings::body(ui, app),
            _ => crate::monitor::body(ui, app),
        }
    });
    // список процессов не на экране — поток `procman` засыпает, выбор сбрасывается
    if !*open || app.section != "monitor" {
        app.monitor_hidden();
    }
}

/// Полоса разделов: «таблетки» со значком, выбранная залита, как пункты меню настроек.
fn nav(ui: &mut egui::Ui, m3: &M3, section: &mut String) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (id, glyph, label) in SECTIONS {
            let text = t(label);
            let sel = section == id;
            let font = if sel { FontId::new(14.0, crate::fonts::ui_bold()) } else { FontId::proportional(14.0) };
            let w = ui.painter().layout_no_wrap(text.clone(), font.clone(), m3.on_surface).size().x + 58.0;
            let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, sel, &text));
            let p = ui.painter();
            if sel {
                p.rect_filled(r, CornerRadius::same(18), m3.secondary_container);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(18), crate::theme::alpha(m3.on_surface, 0.08));
            }
            let col = if sel { m3.on_secondary_container } else { m3.on_surface_variant };
            p.text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, glyph, FontId::new(16.0, crate::fonts::icons()), col);
            p.text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, text, font, if sel { col } else { m3.on_surface });
            if resp.clicked() {
                *section = id.to_string();
            }
        }
    });
}

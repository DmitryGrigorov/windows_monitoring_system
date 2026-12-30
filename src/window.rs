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

#[derive(Default)]
pub struct Navigation {
    pages: Vec<(String, String)>,
    index: usize,
}

impl Navigation {
    fn record(&mut self, section: &str, tab: &str) {
        if self.pages.get(self.index).is_some_and(|(s, t)| s == section && t == tab) {
            return;
        }
        self.pages.truncate(self.index + 1);
        if self.pages.len() >= 64 {
            self.pages.remove(0);
        }
        self.index = self.pages.len();
        self.pages.push((section.into(), tab.into()));
    }
}

fn remember(app: &mut App) {
    let tab = match app.section.as_str() {
        "planner" => &app.cfg.planner_tab,
        "settings" => &app.settings_tab,
        _ => &app.cfg.monitor.tab,
    };
    app.navigation.record(&app.section, tab);
}

fn travel(app: &mut App, delta: isize) {
    let nav = &mut app.navigation;
    let Some(i) = nav.index.checked_add_signed(delta) else { return };
    let Some((section, tab)) = nav.pages.get(i) else { return };
    nav.index = i;
    app.section.clone_from(section);
    match section.as_str() {
        "planner" => app.cfg.planner_tab.clone_from(tab),
        "settings" => app.settings_tab.clone_from(tab),
        _ => app.cfg.monitor.tab.clone_from(tab),
    }
}

fn tool(ui: &mut egui::Ui, glyph: char, key: &str, shortcut: &str, enabled: bool) -> bool {
    let label = t(key);
    let icon = egui::RichText::new(glyph).font(FontId::new(16., crate::fonts::icons()));
    let resp = ui
        .add_enabled(enabled, egui::Button::new(icon).min_size(vec2(34., 34.)).corner_radius(17))
        .on_hover_text(format!("{label}  {shortcut}"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
    resp.clicked()
}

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
        if ui.input(|i| i.pointer.any_down() || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::MouseWheel { .. }))) {
            app.last_window_action = Some(std::time::Instant::now());
        }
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
        remember(app);
        egui::Panel::top("main-nav")
            .exact_size(NAV_H)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(m3.surface_container)
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| nav(ui, &m3, app));
        match app.section.as_str() {
            "planner" => crate::planner::body(ui, app),
            "settings" => crate::settings::body(ui, app),
            _ => crate::monitor::body(ui, app),
        }
        remember(app);
    });
    // список процессов не на экране — поток `procman` засыпает, выбор сбрасывается
    if !*open || app.section != "monitor" {
        app.monitor_hidden();
    }
}

/// Полоса разделов: «таблетки» со значком, выбранная залита, как пункты меню настроек.
fn nav(ui: &mut egui::Ui, m3: &M3, app: &mut App) {
    use egui::{Key, Modifiers};
    let key = |m, k| ui.ctx().input_mut(|i| i.consume_key(m, k));
    let back = key(Modifiers::ALT, Key::ArrowLeft);
    let forward = key(Modifiers::ALT, Key::ArrowRight);
    let settings = key(Modifiers::CTRL, Key::Comma);
    let theme = key(Modifiers::CTRL | Modifiers::SHIFT, Key::L);
    if settings {
        app.section = "settings".into();
    }
    for (i, k) in [Key::Num1, Key::Num2, Key::Num3].into_iter().enumerate() {
        if key(Modifiers::CTRL, k) {
            app.section = SECTIONS[i].0.into();
        }
    }
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if tool(ui, '\u{E72B}', "Предыдущий экран", "Alt+←", app.navigation.index > 0) || back {
            travel(app, -1);
        }
        if tool(
            ui,
            '\u{E72A}',
            "Следующий экран",
            "Alt+→",
            app.navigation.index + 1 < app.navigation.pages.len(),
        ) || forward
        {
            travel(app, 1);
        }
        ui.add_space(6.);
        for (id, glyph, label) in SECTIONS {
            let text = t(label);
            let sel = app.section == id;
            let font = if sel {
                FontId::new(14.0, crate::fonts::ui_bold())
            } else {
                FontId::proportional(14.0)
            };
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
            p.text(
                pos2(r.left() + 22.0, r.center().y),
                Align2::CENTER_CENTER,
                glyph,
                FontId::new(16.0, crate::fonts::icons()),
                col,
            );
            p.text(
                pos2(r.left() + 40.0, r.center().y),
                Align2::LEFT_CENTER,
                text,
                font,
                if sel { col } else { m3.on_surface },
            );
            if resp.clicked() {
                app.section = id.to_string();
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let custom = app.cfg.theme.palette == "custom";
            let (glyph, label) = if custom {
                ('\u{E790}', "Настроить палитру")
            } else if m3.dark {
                ('\u{E706}', "Светлая тема")
            } else {
                ('\u{E708}', "Тёмная тема")
            };
            if tool(ui, glyph, label, "Ctrl+Shift+L", true) || theme {
                if custom {
                    app.section = "settings".into();
                    app.settings_tab = "look".into();
                } else {
                    app.cfg.theme.mode = if m3.dark { "light" } else { "dark" }.into();
                }
                ui.ctx().request_repaint();
            }
            if tool(ui, '\u{E774}', "Сравнить время", "", true) {
                app.section = "planner".into();
                app.cfg.planner_tab = "zones".into();
            }
            if tool(ui, '\u{E95E}', "Здоровье компонентов", "", true) {
                app.section = "monitor".into();
                app.cfg.monitor.tab = "health".into();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn back_forward_and_branch() {
        let mut app = crate::testkit::app();
        app.open_monitor(Some("health"));
        remember(&mut app);
        app.open_planner(Some("zones"));
        remember(&mut app);
        travel(&mut app, -1);
        assert!(app.shows("monitor") && app.cfg.monitor.tab == "health");
        travel(&mut app, 1);
        assert!(app.shows("planner") && app.cfg.planner_tab == "zones");
        travel(&mut app, -1);
        app.open_settings(Some("look"));
        remember(&mut app);
        travel(&mut app, 1);
        assert!(app.shows("settings"));
    }
}

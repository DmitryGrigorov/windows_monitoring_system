//! Окно настроек — окно в том же процессе (immediate viewport внутри `App::ui`). Компоновка как у
//! настроек World Clock: слева меню разделов по группам (значок + название), справа заголовок страницы
//! и секции-карточки M3 (значок, заголовок, пояснение; строки «подпись слева — переключатель справа»).
//! Предпросмотр использует ту же сцену (`view::build`), что и сама капсула.
//! Изменения применяются сразу и сами сохраняются в `config.json` (`App::sync_config`).
//!
//! Параметры окна задаются только через `ViewportBuilder`: любая `ViewportCommand`, отправленная
//! каждый кадр, будит следующий кадр и даёт бесконечную перерисовку.
use crate::app::App;
use crate::config::SensorId;
use crate::fonts;
use crate::i18n::t;
use crate::theme::{self, alpha, M3};
use crate::update;
use egui::{pos2, vec2, Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, ScrollArea, Sense, Slider, Stroke, Ui};

/// Разделы: id (он же аргумент `--settings`), значок, название в меню, заголовок страницы.
const PAGES: [(&str, char, &str, &str); 8] = [
    ("taskbar", ic::TASKBAR, "Панель задач", "Капсула в панели задач"),
    ("floating", ic::WINDOW, "Поверх окон", "Плавающая капсула"),
    ("blocks", ic::LAYOUT, "Блоки", "Блоки и датчики"),
    ("clocks", ic::GLOBE, "Часы", "Часы и часовые пояса"),
    ("calendar", ic::CALENDAR, "Календарь", "Календарь и задачи"),
    ("sources", ic::SENSORS, "Источники", "Источники данных"),
    ("look", ic::PALETTE, "Внешний вид", "Цвет и шрифт"),
    ("system", ic::SETTINGS, "Система", "Система и обновления"),
];
/// Меню слева — три группы разделов из `PAGES`.
const GROUPS: [(&str, &[&str]); 3] = [("Капсулы", &["taskbar", "floating", "blocks"]), ("Мини-приложения", &["clocks", "calendar"]), ("Приложение", &["sources", "look", "system"])];

pub const TABS: [&str; 8] = ["taskbar", "floating", "blocks", "clocks", "calendar", "sources", "look", "system"];

const SEEDS: [(&str, &str); 6] = [("Indigo", "#3F51B5"), ("Teal", "#009688"), ("Emerald", "#2E7D5B"), ("Deep Purple", "#673AB7"), ("Amber", "#FFB300"), ("Rose", "#C2185B")];

/// Значки Segoe Fluent Icons / MDL2 (семейство `icons`).
mod ic {
    pub const TASKBAR: char = '\u{E7F4}';
    pub const WINDOW: char = '\u{E737}';
    pub const LAYOUT: char = '\u{E80A}';
    pub const SENSORS: char = '\u{E9D9}';
    pub const CALENDAR: char = '\u{E787}';
    pub const PALETTE: char = '\u{E790}';
    /// «Тема» (Segoe Fluent: Personalize / контраст).
    pub const THEME: char = '\u{E771}';
    pub const SETTINGS: char = '\u{E713}';
    pub const GHOST: char = '\u{E7B3}';
    pub const TUNE: char = '\u{E9E9}';
    pub const CLOCK: char = '\u{E823}';
    pub const OPACITY: char = '\u{E81E}';
    pub const FONT: char = '\u{E8D2}';
    pub const GLOBE: char = '\u{E774}';
    pub const POWER: char = '\u{E7E8}';
    pub const SYNC: char = '\u{E895}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const UP: char = '\u{E74A}';
    pub const DOWN: char = '\u{E74B}';
}

fn sensor_label(id: SensorId) -> String {
    match id {
        SensorId::Time => t("Время и дата"),
        SensorId::Cpu => t("CPU: загрузка, °C, микро-график"),
        SensorId::Gpu => t("GPU: загрузка, °C, видеопамять"),
        SensorId::Ram => t("RAM: занято / всего + давление памяти"),
        SensorId::Power => t("Питание: общее потребление, Вт"),
        SensorId::Net => t("Сеть: приём / отдача"),
        SensorId::Disk => t("Диск: чтение / запись"),
    }
}

/* ───────────────────────────── элементы M3 ───────────────────────────── */

fn icon(ui: &mut Ui, c: char, size: f32, color: Color32) {
    ui.label(RichText::new(c.to_string()).font(FontId::new(size, fonts::icons())).color(color));
}

fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into()).size(size).family(fonts::ui_bold())
}

/// Карточка-секция M3: surface-container-low, обводка, скругление 16, заголовок со значком и пояснением.
fn section(ui: &mut Ui, m: &M3, glyph: char, title: &str, subtitle: Option<&str>, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(m.surface_container_low).stroke(Stroke::new(1.0, m.outline_variant)).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // без заголовка — только содержимое (образцы капсул говорят сами за себя)
        if title.is_empty() {
            ui.spacing_mut().item_spacing.y = 12.0;
            add(ui);
            return;
        }
        ui.horizontal(|ui| {
            icon(ui, glyph, 20.0, m.primary);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(bold(t(title), 15.5));
                if let Some(s) = subtitle {
                    ui.label(RichText::new(t(s)).size(12.5).color(m.on_surface_variant));
                }
            });
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 12.0;
        add(ui);
    });
    ui.add_space(14.0);
}

const ROW_LABEL: &str = "settings-row-label";

/// Подписать элемент управления строкой `row`, в которой он стоит (для экранного диктора).
fn labelled(ui: &Ui, resp: egui::Response) -> egui::Response {
    match ui.ctx().data(|d| d.get_temp::<egui::Id>(egui::Id::unique(ROW_LABEL))) {
        Some(id) => resp.labelled_by(id),
        None => resp,
    }
}

/// Строка настройки: подпись и пояснение слева, элемент управления справа.
fn row(ui: &mut Ui, m: &M3, label: &str, hint: Option<&str>, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        ui.allocate_ui_with_layout(vec2(w * 0.55, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let id = ui.label(RichText::new(t(label)).size(14.0)).id;
            // элемент справа подписывается этой строкой (`labelled`)
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(ROW_LABEL), id));
            if let Some(h) = hint {
                ui.label(RichText::new(t(h)).size(12.0).color(m.on_surface_variant));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// Переключатель M3. `label` — его имя для экранного диктора (сам он нарисован фигурами).
fn switch(ui: &mut Ui, m: &M3, on: &mut bool, enabled: bool, label: &str) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(48.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, enabled, *on, label));
    let k = ui.ctx().animate_bool(resp.id, *on);
    let mut p = ui.painter().clone();
    if !enabled {
        p.set_opacity(0.38);
    }
    let track = if *on { m.primary } else { m.surface_container_highest };
    p.rect(rect, CornerRadius::same(14), track, Stroke::new(2.0, if *on { m.primary } else { m.outline }), egui::StrokeKind::Inside);
    let r = 6.0 + 6.0 * k + if resp.hovered() && enabled { 1.0 } else { 0.0 };
    let cx = rect.left() + 14.0 + (rect.width() - 28.0) * k;
    p.circle_filled(pos2(cx, rect.center().y), r, if *on { m.on_primary } else { m.outline });
    resp
}

fn switch_row(ui: &mut Ui, m: &M3, label: &str, hint: Option<&str>, on: &mut bool) -> bool {
    switch_row_if(ui, m, label, hint, on, true)
}

fn switch_row_if(ui: &mut Ui, m: &M3, label: &str, hint: Option<&str>, on: &mut bool, enabled: bool) -> bool {
    let mut changed = false;
    row(ui, m, label, hint, |ui| {
        changed = switch(ui, m, on, enabled, &t(label)).changed();
    });
    changed
}

/// Сегментированные кнопки M3.
pub(crate) fn seg<T: PartialEq + Clone>(ui: &mut Ui, m: &M3, value: &mut T, items: &[(T, String)]) -> bool {
    let mut changed = false;
    // внутри выравнивания вправо элементы идут справа налево — добавляем их с конца
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let n = items.len();
        let order: Vec<usize> = if rtl { (0..n).rev().collect() } else { (0..n).collect() };
        for i in order {
            let (v, label) = &items[i];
            let sel = *value == *v;
            let cr = CornerRadius { nw: if i == 0 { 18 } else { 0 }, sw: if i == 0 { 18 } else { 0 }, ne: if i == n - 1 { 18 } else { 0 }, se: if i == n - 1 { 18 } else { 0 } };
            let text = if sel { RichText::new(label).color(m.on_secondary_container) } else { RichText::new(label) };
            let b = Button::new(text).fill(if sel { m.secondary_container } else { Color32::TRANSPARENT }).stroke(Stroke::new(1.0, m.outline)).corner_radius(cr).min_size(vec2(0.0, 32.0));
            if ui.add(b).clicked() && !sel {
                *value = v.clone();
                changed = true;
            }
        }
    });
    changed
}

fn str_items(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(v, l)| (v.to_string(), t(l))).collect()
}

/// Ползунок на всю ширину: подпись слева, значение цветом primary справа.
fn slider_row(ui: &mut Ui, m: &M3, label: &str, hint: Option<&str>, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64, unit: &str, enabled: bool) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let name = ui
                .horizontal(|ui| {
                    let id = ui.label(RichText::new(t(label)).size(14.0)).id;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let value = if v.fract().abs() > 0.01 { format!("{v:.1}") } else { format!("{}", *v as i64) };
                        ui.label(bold(format!("{value}{unit}"), 13.5).color(m.primary));
                    });
                    id
                })
                .inner;
            if let Some(h) = hint {
                ui.label(RichText::new(t(h)).size(12.0).color(m.on_surface_variant));
            }
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add(Slider::new(v, range).step_by(step).show_value(false)).labelled_by(name);
        });
    });
}

fn caption(ui: &mut Ui, m: &M3, text: &str) {
    ui.label(RichText::new(t(text)).size(12.0).color(m.on_surface_variant));
}

fn icon_button(ui: &mut Ui, glyph: char, tip: &str, enabled: bool) -> bool {
    let b = Button::new(RichText::new(glyph.to_string()).family(fonts::icons())).frame(false);
    let resp = ui.add_enabled(enabled, b);
    // подпись кнопки — значок шрифта; диктору нужно слово
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, t(tip)));
    resp.on_hover_text(t(tip)).clicked()
}

/* ───────────────────────────── Live Preview ───────────────────────────── */

/// Капсула в панели задач: сцена с живыми данными на полосе цвета панели.
fn preview(ui: &mut Ui, app: &App) {
    if !app.cfg.taskbar.sensors.iter().any(|s| s.visible) {
        caption(ui, app.m3(), "Для панели задач пока не выбрано ни одного блока.");
        return;
    }
    let tb = crate::taskbar::state();
    let scene = app.capsule_scene(ui.ctx(), &tb, false);
    let w = ui.available_width();
    // капсула шире окна (узкое окно на 4K с масштабом 300 %) — уменьшена целиком, а не обрезана
    let k = fit_scale(w - 16.0, scene.size.x);
    let (rect, _) = ui.allocate_exact_size(vec2(w, scene.size.y * k + 20.0), Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(10), theme::taskbar_backdrop(tb.light, tb.accent));
    let x = rect.min.x + ((w - scene.size.x * k) / 2.0).max(8.0);
    let at = egui::emath::TSTransform::new(vec2(x, rect.min.y + 10.0), k);
    p.extend(scene.shapes.into_iter().map(|mut s| {
        s.transform(at);
        s
    }));
}

/// Во сколько раз уменьшить образец шириной `need`, чтобы он поместился в `room` (не больше 1).
fn fit_scale(room: f32, need: f32) -> f32 {
    if need > room && need > 0.0 { (room / need).max(0.3) } else { 1.0 }
}

/// Плавающая капсула: таблетка на своей подложке, как на экране, — и рядом она же в тусклом состоянии.
fn floating_preview(ui: &mut Ui, app: &App, m: &M3, with_ghost: bool) {
    let tb = crate::taskbar::state();
    let own = crate::taskbar::TaskbarState { light: !m.dark, accent: None, thickness: 44.0, held: false, ..tb };
    let scene = app.capsule_scene(ui.ctx(), &own, true);
    let f = &app.cfg.floating;
    let w = ui.available_width();
    let ghost = with_ghost && f.ghost_on();
    // вторая капсула (призрак) — под первой, а у столбика — справа от него
    let (rows, cols) = match (ghost, f.vertical) {
        (false, _) => (1.0, 1.0),
        (true, false) => (2.0, 1.0),
        (true, true) => (1.0, 2.0),
    };
    let (pill_full, badge_off) = crate::app::floating_pill(scene.size, f.vertical);
    // таблетка шире окна (узкое окно на 4K с масштабом 300 %) — уменьшена целиком, а не обрезана
    let k = fit_scale(w - 16.0 - 32.0 * (cols - 1.0), pill_full.x * cols);
    let pill = pill_full * k;
    let (rect, _) = ui.allocate_exact_size(vec2(w, (pill.y + 16.0) * rows + 16.0), Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    // нейтральный «рабочий стол» под капсулой — видно и подложку, и прозрачность призрака
    p.rect_filled(rect, CornerRadius::same(10), if m.dark { Color32::from_rgb(52, 60, 84) } else { Color32::from_rgb(178, 190, 214) });
    let x = rect.min.x + ((w - pill.x * cols - 32.0 * (cols - 1.0)) / 2.0).max(8.0);
    let r = crate::view::radius(pill);
    let pal = theme::Capsule::floating(m, f.opacity / 100.0);
    let fg = pal.fg;
    let base = p.clone();
    let draw = |left: f32, top: f32, opacity: f32| {
        let mut p = p.clone();
        p.set_opacity(opacity);
        let rect = egui::Rect::from_min_size(pos2(left, top), pill);
        p.rect_filled(rect, r, alpha(pal.bg, pal.opacity));
        p.rect_stroke(rect, r, Stroke::new(1.0, alpha(pal.border, pal.opacity)), egui::StrokeKind::Inside);
        let at = egui::emath::TSTransform::new(vec2(left, top), k);
        p.extend(scene.shapes.iter().cloned().map(|mut s| {
            s.transform(at);
            s
        }));
        // призрак — у капсулы, значок остаётся непрозрачным
        crate::app::touch_badge(&base, rect.max - badge_off * k, f.click_through, m, fg, false);
    };
    draw(x, rect.min.y + 16.0, 1.0);
    if ghost {
        let dim = f.ghost_opacity / 100.0;
        if f.vertical {
            draw(x + pill.x + 32.0, rect.min.y + 16.0, dim);
        } else {
            draw(x, rect.min.y + 32.0 + pill.y, dim);
        }
    }
}

/// Образцы обеих капсул с подписями: в панели задач и плавающей (выключенная — подпись тусклая).
fn live_preview(ui: &mut Ui, app: &App, m: &M3) {
    section(ui, m, ic::OPACITY, "", None, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let label = |ui: &mut Ui, text: &str, on: bool| {
            let mut s = t(text);
            if !on {
                s = format!("{s} · {}", t("выключена"));
            }
            ui.label(RichText::new(s).size(12.5).color(if on { m.on_surface_variant } else { alpha(m.on_surface_variant, 0.6) }));
        };
        label(ui, "В панели задач", app.cfg.taskbar.enabled);
        preview(ui, app);
        ui.add_space(4.0);
        label(ui, "Поверх всех окон", app.cfg.floating.enabled);
        floating_preview(ui, app, m, false);
    });
}

/* ───────────────────────────── разделы ───────────────────────────── */

fn taskbar_page(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::TASKBAR, "Мониторинг на панели задач", Some("Следите за нагрузкой, температурой и скоростью сети, не открывая окно. Системный монитор работает и без капсулы."), |ui| {
        let tb = &mut app.cfg.taskbar;
        switch_row(ui, m, "Показывать капсулу в панели задач", None, &mut tb.enabled);
        if tb.enabled {
            caption(ui, m, "Выберите блоки для панели задач. Их порядок можно изменить в разделе «Блоки».");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for slot in &mut tb.sensors {
                    let name = match slot.id {
                        SensorId::Time => t("Время"),
                        SensorId::Cpu => "CPU".into(),
                        SensorId::Gpu => "GPU".into(),
                        SensorId::Ram => "RAM".into(),
                        SensorId::Power => t("Питание"),
                        SensorId::Disk => t("Диск"),
                        SensorId::Net => t("Сеть"),
                    };
                    let b = Button::new(&name).selected(slot.visible).corner_radius(14).min_size(vec2(54.0, 30.0));
                    let resp = ui.add(b).on_hover_text(sensor_label(slot.id));
                    if resp.clicked() {
                        slot.visible = !slot.visible;
                    }
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, slot.visible, name.as_str()));
                }
            });
        }
    });
    if app.cfg.taskbar.sensors.iter().any(|s| s.visible) || app.cfg.floating.enabled {
        live_preview(ui, app, m);
    }
    let tb = &mut app.cfg.taskbar;
    section(ui, m, ic::LAYOUT, "Расположение", None, |ui| {
        row(ui, m, "Место", Some("Авто: у левого края, когда значки Windows 11 по центру, иначе перед треем"), |ui| {
            seg(ui, m, &mut tb.position, &str_items(&[("auto", "Авто"), ("left", "Слева"), ("tray", "У трея")]));
        });
        slider_row(ui, m, "Отступ", None, &mut tb.offset, 0.0..=64.0, 1.0, " px", true);
    });
    section(ui, m, ic::TUNE, "Разделители", None, |ui| {
        switch_row(ui, m, "Линии между блоками", None, &mut tb.dividers);
        let on = tb.dividers;
        switch_row_if(ui, m, "И по внешним краям капсулы", None, &mut tb.edge_dividers, on);
        slider_row(ui, m, "Непрозрачность", None, &mut tb.divider_opacity, 10.0..=60.0, 1.0, " %", on);
        slider_row(ui, m, "Длина", Some("Доля высоты капсулы"), &mut tb.divider_length, 30.0..=100.0, 1.0, " %", on);
    });
}

fn floating_page(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::WINDOW, "Плавающая капсула", None, |ui| {
        let f = &mut app.cfg.floating;
        switch_row(ui, m, "Капсула поверх всех окон", Some("То же — в меню значка в трее"), &mut f.enabled);
        switch_row_if(ui, m, "Поверх игр", Some("Не прятать капсулу, пока открыта полноэкранная игра или приложение"), &mut f.over_games, f.enabled);
        if f.over_games {
            caption(ui, m, "В игре выберите режим «Без рамки» или «Оконный полноэкранный»: в эксклюзивном полноэкранном режиме Windows не показывает поверх игры другие окна. Чтобы капсула не перехватывала мышь, включите ниже «Щелчки сквозь капсулу».");
        }
        caption(ui, m, "Перетащите её мышью куда удобно; щелчок по блоку — карточка, двойной щелчок — Системный монитор, правый щелчок — меню.");
        row(ui, m, "Место", Some("По умолчанию — правый верхний угол основного монитора"), |ui| {
            if ui.add_enabled(f.x.is_some(), Button::new(t("Вернуть в угол"))).clicked() {
                f.x = None;
                f.y = None;
            }
        });
    });
    let on = app.cfg.floating.enabled;
    let hint = match (app.cfg.floating.ghost_on(), app.cfg.floating.vertical) {
        (false, _) => None,
        (true, false) => Some("Ниже — она же в состоянии призрака"),
        (true, true) => Some("Справа — она же в состоянии призрака"),
    };
    section(ui, m, ic::OPACITY, "", None, |ui| {
        if let Some(h) = hint {
            caption(ui, m, h);
        }
        floating_preview(ui, app, m, true);
    });
    section(ui, m, ic::OPACITY, "Вид", None, |ui| {
        let f = &mut app.cfg.floating;
        ui.add_enabled_ui(on, |ui| {
            row(ui, m, "Расположение блоков", Some("Столбиком — блоки друг под другом, карточка открывается сбоку"), |ui| {
                seg(ui, m, &mut f.vertical, &[(false, t("В строку")), (true, t("Столбиком"))]);
            });
            if f.vertical {
                row(ui, m, "Карточка блока", Some("С какой стороны столбика она открывается"), |ui| {
                    seg(ui, m, &mut f.card_side, &str_items(&[("auto", "Авто"), ("left", "Слева"), ("right", "Справа")]));
                });
            }
        });
        slider_row(ui, m, "Непрозрачность подложки", None, &mut f.opacity, 30.0..=100.0, 1.0, " %", on);
    });
    section(ui, m, ic::GHOST, "Призрак", Some("Капсула становится прозрачной и не мешает видеть то, что под ней"), |ui| {
        let f = &mut app.cfg.floating;
        ui.add_enabled_ui(on, |ui| {
            switch_row(ui, m, "Щелчки сквозь капсулу", Some("То же — значок в правом нижнем углу капсулы. Капсула при этом всегда тусклая"), &mut f.click_through);
            ui.label(RichText::new(t("Когда капсула тусклая")).size(14.0));
            seg(ui, m, &mut f.ghost, &str_items(&[("off", "Выключен"), ("ghost", "Под курсором"), ("fade", "Под курсором, щелчки насквозь"), ("away", "Пока курсор в стороне")]));
            if f.click_through {
                caption(ui, m, "Пока щелчки идут сквозь капсулу, она всегда тусклая. Зажмите Ctrl — капсула вернётся: её можно двигать и нажимать блоки. Значок в углу нажимается и без Ctrl.");
            } else {
                caption(
                    ui,
                    m,
                    match f.ghost.as_str() {
                        "ghost" => "Под курсором капсула становится полупрозрачной, щелчки по ней работают. Зажмите Ctrl — она снова непрозрачная.",
                        "fade" => "Под курсором капсула почти исчезает, а щелчки уходят в окно под ней. Зажмите Ctrl — капсула вернётся: её можно двигать и нажимать блоки.",
                        "away" => "Капсула тусклая, пока курсор в стороне, и становится непрозрачной, когда вы на неё наводите.",
                        _ => "Капсула всегда непрозрачная.",
                    },
                );
            }
            if f.ghost_on() {
                slider_row(ui, m, "Непрозрачность в тусклом состоянии", None, &mut f.ghost_opacity, 5.0..=90.0, 1.0, " %", true);
            }
        });
    });
}

fn blocks_page(ui: &mut Ui, app: &mut App, m: &M3) {
    live_preview(ui, app, m);
    let tb = &mut app.cfg.taskbar;
    let floating_on = app.cfg.floating.enabled;
    section(ui, m, ic::LAYOUT, "Блоки ленты", Some("Порядок общий, а набор блоков у капсулы в панели задач и у плавающей — свой. Блоки без данных (нет видеокарты, нет датчиков мощности) скрываются сами"), |ui| {
        let n = tb.sensors.len();
        let mut swap = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        // столбцы переключателей: справа — плавающая капсула, левее — панель задач
        const COL: f32 = 112.0;
        let column = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            ui.allocate_ui_with_layout(vec2(COL, 28.0), Layout::centered_and_justified(egui::Direction::TopDown), |ui| add(ui));
        };
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let head = |text: &str, dim: bool| RichText::new(t(text)).size(12.0).color(if dim { alpha(m.on_surface_variant, 0.6) } else { m.on_surface_variant });
                column(ui, &mut |ui| {
                    ui.label(head("Поверх окон", !floating_on)).on_hover_text(t("Плавающая капсула"));
                });
                column(ui, &mut |ui| {
                    ui.label(head("Панель задач", !tb.enabled));
                });
            });
        });
        for i in 0..n {
            ui.horizontal(|ui| {
                if icon_button(ui, ic::UP, "Выше", i > 0) {
                    swap = Some((i, i - 1));
                }
                if icon_button(ui, ic::DOWN, "Ниже", i + 1 < n) {
                    swap = Some((i, i + 1));
                }
                ui.add_space(4.0);
                // название не заходит под столбцы переключателей: в узком окне (4K, 300 %) — в две строки
                let lw = (ui.available_width() - COL * 2.0 - 8.0).max(60.0);
                ui.allocate_ui_with_layout(vec2(lw, 28.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_max_width(lw);
                    ui.add(egui::Label::new(RichText::new(sensor_label(tb.sensors[i].id)).size(14.0)).wrap());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let slot = &mut tb.sensors[i];
                    column(ui, &mut |ui| {
                        let mut on = slot.shown(true);
                        let name = format!("{} — {}", sensor_label(slot.id), t("Поверх окон"));
                        if switch(ui, m, &mut on, true, &name).changed() {
                            slot.floating = Some(on);
                        }
                    });
                    column(ui, &mut |ui| {
                        let name = format!("{} — {}", sensor_label(slot.id), t("Панель задач"));
                        switch(ui, m, &mut slot.visible, true, &name);
                    });
                });
            });
        }
        if let Some((a, b)) = swap {
            tb.sensors.swap(a, b);
        }
    });
    section(ui, m, ic::SENSORS, "Датчики", None, |ui| {
        switch_row(ui, m, "Температуры", None, &mut tb.show_temps);
        row(ui, m, "Микро-график CPU", None, |ui| {
            seg(ui, m, &mut tb.cpu_graph, &str_items(&[("breakdown", "Раскладка"), ("spark", "График"), ("none", "Нет")]));
        });
        let th = &mut app.cfg.thresholds;
        slider_row(ui, m, "Жёлтый с", None, &mut th.temp_warn, 50.0..=95.0, 1.0, " °C", true);
        slider_row(ui, m, "Красный с", None, &mut th.temp_crit, 60.0..=110.0, 1.0, " °C", true);
        if th.temp_crit < th.temp_warn {
            th.temp_crit = th.temp_warn;
        }
    });
}

/// Строка источника: слово состояния справа, под названием — что это даёт или что делать.
fn source_row(ui: &mut Ui, m: &M3, title: &str, ok: Option<bool>, works: &str, missing: &str) {
    row(ui, m, title, Some(if ok == Some(false) { missing } else { works }), |ui| {
        let (word, color) = match ok {
            Some(true) => (t("работает"), m.good),
            Some(false) => (t("нужно действие"), m.warn),
            None => ("…".to_string(), m.on_surface_variant),
        };
        ui.label(bold(word, 13.5).color(color));
    });
}

/// Инструкция для тех, у кого нет ни одного источника датчиков процессора: три способа на выбор.
/// Тон — вежливый: приложение ничего не ставит само и ничего не требует.
fn sensors_guide(ui: &mut Ui, m: &M3, pawnio: &str) {
    section(ui, m, ic::SENSORS, "Как включить датчики процессора", Some("Загрузка процессора, память, диск, сеть и видеокарта уже работают. Температуру и мощность процессора Windows отдаёт только через драйвер датчиков"), |ui| {
        caption(ui, m, "Мы ничего не устанавливаем и не скачиваем сами, не запускаем сторонние программы без вашего ведома и никуда не отправляем показания — они остаются на этом компьютере. Подключать датчики не обязательно: без них приложение работает, просто не показывает температуру и мощность процессора. Если захотите — выберите любой удобный способ:");
        ui.add_space(4.0);
        let pawnio_hint = if pawnio == "admin" {
            "Драйвер уже установлен — осталось запустить Windows Monitoring System от имени администратора"
        } else {
            "Проще всего: один небольшой драйвер с открытым кодом, подписанный Microsoft, без лишних программ. Установите его кнопкой или командой в терминале winget install namazso.PawnIO, затем запускайте приложение от имени администратора. Для процессоров AMD Ryzen и Intel"
        };
        row(ui, m, "1. Встроенный источник (PawnIO)", Some(pawnio_hint), |ui| {
            if pawnio != "admin" {
                if ui.button(t("Скачать PawnIO")).on_hover_text(crate::platform::PAWNIO_URL).clicked() {
                    crate::platform::open_url(crate::platform::PAWNIO_URL);
                }
                if ui.button(t("Копировать команду")).on_hover_text(crate::platform::PAWNIO_WINGET).clicked() {
                    ui.ctx().copy_text(crate::platform::PAWNIO_WINGET.to_string());
                }
            }
        });
        row(ui, m, "2. LibreHardwareMonitor", Some("Бесплатная программа с открытым кодом для любых процессоров. Распакуйте архив, запустите LibreHardwareMonitor.exe от имени администратора и оставьте работать в трее (Options → Run On Windows Startup, Start Minimized)"), |ui| {
            if ui.button(t("Скачать LibreHardwareMonitor")).on_hover_text(crate::platform::LHM_URL).clicked() {
                crate::platform::open_url(crate::platform::LHM_URL);
            }
        });
        row(ui, m, "3. AIDA64", Some("Если она у вас уже есть: Preferences → External Applications → включите Shared Memory"), |_| {});
        caption(ui, m, "Как только источник заработает, датчики появятся в капсуле сами, а эта подсказка исчезнет. Ссылки ведут на официальные страницы авторов.");
    });
}

fn sources_page(ui: &mut Ui, app: &mut App, m: &M3) {
    let (mt, _) = app.snapshot();
    let s = mt.as_ref().map(|m| &m.sensors);
    let src = &mut app.cfg.system.sensor_source;
    // Ни один источник не отвечает — знакомство: что это, зачем и как подключить, без давления.
    if src == "auto" && s.is_some_and(|s| !s.lhm) {
        sensors_guide(ui, m, s.map(|s| s.pawnio.as_str()).unwrap_or("missing"));
        ui.add_space(12.0);
    }
    section(ui, m, ic::SENSORS, "Датчики", Some("Загрузка процессора и видеокарты, память, диск и сеть читаются из самой Windows и работают всегда. Ниже — источники, от которых зависят остальные показания"), |ui| {
        // без пояснения: в узком окне при 250–300 % оно наезжает на четыре кнопки (hidpi-тест)
        row(ui, m, "Датчики процессора", None, |ui| {
            seg(ui, m, src, &str_items(&[("auto", "Авто"), ("lhm", "LHM"), ("aida", "AIDA64"), ("builtin", "Встроенный")]));
        });
        // Основной источник в «Авто» — LibreHardwareMonitor (бесплатный, открытый); AIDA64 — запасной; встроенный — последним.
        let works = match (src.as_str(), s) {
            ("lhm", _) => "Температура и мощность процессора приходят из LibreHardwareMonitor.",
            ("aida", _) => "Температура и мощность процессора приходят из AIDA64.",
            ("builtin", _) => "Температура и мощность процессора читаются самим приложением через драйвер PawnIO.",
            (_, Some(s)) if s.lhm_wmi && s.aida => "Температура и мощность процессора приходят из LibreHardwareMonitor; чего в нём нет, дополняет AIDA64.",
            (_, Some(s)) if s.aida && !s.lhm_wmi => "Температура и мощность процессора приходят из AIDA64. Бесплатная замена — LibreHardwareMonitor: если запустить его, данные будут браться из него.",
            (_, Some(s)) if s.builtin && !s.lhm_wmi => "Температура и мощность процессора читаются самим приложением через драйвер PawnIO.",
            _ => "Температура и мощность процессора приходят из LibreHardwareMonitor.",
        };
        let missing = match src.as_str() {
            "lhm" => "LibreHardwareMonitor не отвечает: запустите его от имени администратора.",
            "aida" => "AIDA64 не отвечает: запустите её и включите Shared Memory (Preferences → External Applications).",
            "builtin" if s.is_some_and(|s| s.pawnio == "admin") => "Драйвер PawnIO установлен, но открыть его Windows разрешает только программам, запущенным от имени администратора. Запустите Windows Monitoring System от имени администратора.",
            "builtin" if s.is_some_and(|s| s.pawnio == "cpu") => "Драйвер PawnIO установлен, но этот процессор встроенный источник пока не поддерживает (поддерживаются AMD Ryzen и Intel). Выберите другой источник.",
            "builtin" => "Нужен драйвер PawnIO: установите его кнопкой ниже.",
            _ => "Температура и мощность процессора и блок питания скрыты: Windows их не отдаёт. Нужна программа с драйвером датчиков — LibreHardwareMonitor — или встроенный источник с драйвером PawnIO.",
        };
        source_row(ui, m, "Состояние", s.map(|s| s.lhm), works, missing);
        // в «Авто» без единого источника всё это уже есть в инструкции выше
        if (src == "lhm" || (src == "auto" && s.is_some_and(|s| s.lhm))) && s.is_some_and(|s| !s.lhm_wmi) {
            row(ui, m, "LibreHardwareMonitor", Some("Бесплатная программа с открытым кодом"), |ui| {
                if ui.button(t("Скачать LibreHardwareMonitor")).on_hover_text(crate::platform::LHM_URL).clicked() {
                    crate::platform::open_url(crate::platform::LHM_URL);
                }
            });
            caption(ui, m, "Как подключить: скачайте архив с официальной страницы, распакуйте в любую папку и запустите LibreHardwareMonitor.exe от имени администратора. Чтобы он стартовал сам: Options → Run On Windows Startup и Start Minimized. Windows Monitoring System подхватит датчики сам за несколько секунд.");
        }
        if src == "builtin" && s.is_some_and(|s| s.pawnio == "missing") {
            row(ui, m, "PawnIO", Some("Драйвер с открытым кодом, подписан Microsoft"), |ui| {
                if ui.button(t("Скачать PawnIO")).on_hover_text(crate::platform::PAWNIO_URL).clicked() {
                    crate::platform::open_url(crate::platform::PAWNIO_URL);
                }
            });
            row(ui, m, "Или командой в терминале", Some(crate::platform::PAWNIO_WINGET), |ui| {
                if ui.button(t("Копировать команду")).clicked() {
                    ui.ctx().copy_text(crate::platform::PAWNIO_WINGET.to_string());
                }
            });
            caption(ui, m, "Как подключить: установите PawnIO — установщиком с официального сайта или командой winget в терминале (Windows попросит права администратора). Драйвер открывается только программам с правами администратора — запускайте Windows Monitoring System от имени администратора. Датчики появятся в течение 30 секунд. Поддерживаются процессоры AMD Ryzen и Intel.");
        }
        let gpu = mt.as_ref().and_then(|m| m.gpu.as_ref());
        match gpu {
            Some(g) if g.vendor == "NVIDIA" => source_row(ui, m, "Видеокарта NVIDIA", s.map(|s| s.nvml), "Загрузка, температура, мощность, вентилятор и видеопамять — из драйвера NVIDIA (NVML).", "Драйвер NVIDIA не отдаёт данные (NVML не найден): загрузка и видеопамять берутся из счётчиков Windows, температура и мощность — из AIDA64 / LibreHardwareMonitor."),
            Some(g) => source_row(ui, m, &format!("{} {}", t("Видеокарта"), g.vendor), Some(g.temp_c.is_some()), "Загрузка и видеопамять — из счётчиков Windows, температура и мощность — из AIDA64 / LibreHardwareMonitor.", "Загрузка и видеопамять есть (счётчики Windows). Для температуры и мощности запустите LibreHardwareMonitor или AIDA64."),
            None if mt.is_some() => caption(ui, m, "Видеокарта не найдена — блок GPU скрыт."),
            None => {}
        }
        source_row(ui, m, "Права администратора", s.map(|s| s.elevated), "Приложение запущено от администратора.", "Без прав администратора не видна память защищённых процессов (dwm, csrss) и нельзя завершать чужие процессы. Всё остальное работает.");
    });
}

/* ───────────────────────────── мини-приложения ───────────────────────────── */

fn clocks_page(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::GLOBE, "Часовые пояса", Some("Капсула показывает время главного пояса; колесо мыши на времени — следующий пояс"), |ui| {
        let now = chrono::Utc::now();
        let main = crate::zones::at(&crate::zones::active(&app.cfg.clocks), now);
        let hour12 = app.cfg.taskbar.hour12;
        let mut make_main = None;
        for z in &app.cfg.clocks.zones {
            let zt = crate::zones::at(z, now);
            let is_main = z.id == app.cfg.clocks.active_id;
            let time = zt.wall.format(if hour12 { "%I:%M %p" } else { "%H:%M" }).to_string();
            let mut hint = format!("{time} · {}", zt.code);
            if !is_main {
                hint = format!("{hint} · {}", crate::zones::diff_text(zt.offset_min - main.offset_min));
                let day = crate::zones::day_text(&zt, &main);
                if !day.is_empty() {
                    hint = format!("{hint} · {day}");
                }
            }
            row(ui, m, &zt.name, Some(&hint), |ui| {
                if is_main {
                    ui.label(bold(t("главный"), 13.5).color(m.primary));
                } else if ui.button(t("Сделать главным")).clicked() {
                    make_main = Some(z.id.clone());
                }
            });
        }
        if let Some(id) = make_main {
            app.cfg.clocks.active_id = id;
        }
        row(ui, m, "Добавить или убрать пояс", Some("Поиск по городам всей базы часовых поясов"), |ui| {
            if ui.button(t("Открыть часовые пояса")).clicked() {
                app.open_planner(Some("zones"));
            }
        });
        // время в списке идёт — обновлять раз в 10 секунд достаточно
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(10));
    });
    let tb = &mut app.cfg.taskbar;
    section(ui, m, ic::CLOCK, "Время в капсуле", None, |ui| {
        switch_row(ui, m, "Дата", None, &mut tb.show_date);
        switch_row(ui, m, "Секунды", None, &mut tb.show_seconds);
        switch_row(ui, m, "12-часовой формат", None, &mut tb.hour12);
    });
}

/// Время дня списком через 30 минут (минуты от полуночи).
fn time_combo(ui: &mut Ui, id: &str, label: &str, v: &mut u32) {
    let text = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
    let resp = egui::ComboBox::from_id_salt(id)
        .selected_text(text(*v))
        .width(80.0)
        .height(260.0)
        .show_ui(ui, |ui| {
            for m in (0..=24 * 60).step_by(30) {
                ui.selectable_value(v, m, text(m));
            }
        })
        .response;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t(label)));
}

/// Варианты повтора (как в Outlook): каждый день, по будням, по дням недели, раз в месяц.
const REPEATS: [(crate::config::Repeat, &str); 4] = [
    (crate::config::Repeat::Daily, "Каждый день"),
    (crate::config::Repeat::Workdays, "По будням"),
    (crate::config::Repeat::Weekly, "По дням недели"),
    (crate::config::Repeat::Monthly, "Раз в месяц"),
];

/// Список регулярно занятых промежутков: название, время, повтор; «+ Добавить промежуток».
fn blocks_editor(ui: &mut Ui, m: &M3, blocks: &mut Vec<crate::config::Block>) {
    use crate::config::{Block, Repeat};
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    let mut remove = None;
    for (k, b) in blocks.iter_mut().enumerate() {
        let n = k + 1;
        Frame::new().fill(m.surface_container).stroke(Stroke::new(1.0, m.outline_variant)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let hint = t("Название");
                let name = ui.add(egui::TextEdit::singleline(&mut b.title).hint_text(&hint).desired_width((ui.available_width() - 260.0).clamp(120.0, 260.0)));
                let now = b.title.clone();
                name.widget_info(|| {
                    let mut info = egui::WidgetInfo::text_edit(true, "", &now, &hint);
                    info.label = Some(format!("{} {n}", t("Название промежутка")));
                    info
                });
                minutes_combo(ui, &format!("block-start-{k}"), &format!("{} {n}", t("Начало промежутка")), &mut b.start);
                ui.label("–");
                minutes_combo(ui, &format!("block-end-{k}"), &format!("{} {n}", t("Конец промежутка")), &mut b.end);
                if b.end <= b.start {
                    b.end = (b.start + 15).min(24 * 60);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let del = ui.small_button("×").on_hover_text(t("Удалить"));
                    del.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {n}", t("Удалить промежуток"))));
                    if del.clicked() {
                        remove = Some(k);
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let label = REPEATS.iter().find(|(r, _)| *r == b.repeat).map(|(_, l)| t(l)).unwrap_or_default();
                let mut enabled = !b.disabled;
                if ui.checkbox(&mut enabled, t("Включено")).changed() { b.disabled = !enabled; }
                let before = b.repeat;
                let resp = egui::ComboBox::from_id_salt(format!("block-repeat-{k}"))
                    .selected_text(label)
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for (r, l) in REPEATS {
                            ui.selectable_value(&mut b.repeat, r, t(l));
                        }
                    })
                    .response;
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{} {n}", t("Повтор"))));
                if b.repeat != before {
                    // новый повтор считается с сегодняшнего дня
                    b.since = today;
                    b.every = 1;
                    if b.repeat == Repeat::Weekly && b.days.is_empty() {
                        b.days = vec![today.weekday().num_days_from_monday() as u8];
                    }
                    if b.repeat == Repeat::Monthly {
                        b.day = today.day();
                    }
                }
                // «каждый 2-й день», «каждую 3-ю неделю», «каждый 2-й месяц»
                let (unit, most) = match b.repeat {
                    Repeat::Daily => (Some(t("дн.")), 7),
                    Repeat::Weekly => (Some(t("нед.")), 4),
                    Repeat::Monthly => (Some(t("мес.")), 12),
                    Repeat::Workdays => (None, 1),
                };
                if let Some(unit) = unit {
                    ui.label(RichText::new(t("каждые")).color(m.on_surface_variant));
                    let before = b.every;
                    let resp = egui::ComboBox::from_id_salt(format!("block-every-{k}"))
                        .selected_text(b.every.to_string())
                        .width(44.0)
                        .show_ui(ui, |ui| {
                            for e in 1..=most {
                                ui.selectable_value(&mut b.every, e, e.to_string());
                            }
                        })
                        .response;
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{} {n}", t("Как часто"))));
                    if b.every != before {
                        b.since = today;
                    }
                    ui.label(RichText::new(unit).color(m.on_surface_variant));
                }
                if b.repeat == Repeat::Monthly {
                    ui.label(RichText::new(t("число")).color(m.on_surface_variant));
                    let resp = egui::ComboBox::from_id_salt(format!("block-day-{k}"))
                        .selected_text(b.day.to_string())
                        .width(44.0)
                        .height(260.0)
                        .show_ui(ui, |ui| {
                            for d in 1..=31 {
                                ui.selectable_value(&mut b.day, d, d.to_string());
                            }
                        })
                        .response;
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{} {n}", t("Число месяца"))));
                }
            });
            if b.repeat == Repeat::Weekly {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (d, name) in ["пн", "вт", "ср", "чт", "пт", "сб", "вс"].iter().enumerate() {
                        let on = b.days.contains(&(d as u8));
                        let text = if on { RichText::new(t(name)).color(m.on_secondary_container) } else { RichText::new(t(name)) };
                        let chip = Button::new(text).fill(if on { m.secondary_container } else { Color32::TRANSPARENT }).stroke(Stroke::new(1.0, m.outline)).corner_radius(CornerRadius::same(14)).min_size(vec2(36.0, 28.0));
                        let r = ui.add(chip);
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{} {n}: {}", t("День недели"), t(name))));
                        if r.clicked() {
                            if on {
                                b.days.retain(|x| *x != d as u8);
                            } else {
                                b.days.push(d as u8);
                                b.days.sort();
                            }
                        }
                    }
                });
                if b.days.is_empty() {
                    ui.label(RichText::new(t("Выберите хотя бы один день")).size(12.0).color(m.warn));
                }
            }
            if b.every > 1 {
                ui.label(RichText::new(format!("{} {}", t("Отсчёт с"), b.since.format("%d.%m.%Y"))).size(12.0).color(m.on_surface_variant));
            }
        });
        ui.add_space(8.0);
    }
    if let Some(k) = remove {
        blocks.remove(k);
    }
    if blocks.is_empty() {
        ui.label(RichText::new(t("Пока ничего: всё рабочее время свободно")).color(m.on_surface_variant));
        ui.add_space(4.0);
    }
    if ui.button(format!("+ {}", t("Добавить промежуток"))).clicked() {
        let wd = today.weekday().num_days_from_monday() as u8;
        blocks.push(Block { disabled: false, title: String::new(), start: 10 * 60, end: 11 * 60, repeat: Repeat::Weekly, days: vec![wd.min(4)], every: 1, day: today.day(), since: today });
    }
}

/// Выбор времени шагом 15 минут.
fn minutes_combo(ui: &mut Ui, id: &str, label: &str, v: &mut u32) {
    let text = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
    let resp = egui::ComboBox::from_id_salt(id)
        .selected_text(text(*v))
        .width(76.0)
        .height(260.0)
        .show_ui(ui, |ui| {
            for m in (0..=24 * 60).step_by(15) {
                ui.selectable_value(v, m, text(m));
            }
        })
        .response;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label.to_string()));
}

fn calendar_page(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::CLOCK, "Рабочий день", Some("По этим правилам планировщик проверяет встречи: конфликты, обед и буфер, и предлагает свободные окна"), |ui| {
        let now = chrono::Local::now().naive_local();
        let work = crate::agenda::work_zone(&app.cfg.work_day).to_string();
        let choices = crate::agenda::zone_choices(&app.cfg.clocks.zones);
        row(ui, m, "Рабочий пояс", Some("В нём записывается время встреч"), |ui| {
            let resp = egui::ComboBox::from_id_salt("settings-work-zone")
                .selected_text(crate::agenda::zone_label(&work, now))
                .width(220.0)
                .show_ui(ui, |ui| {
                    for z in choices {
                        let label = crate::agenda::zone_label(&z, now);
                        if ui.selectable_label(work == z, label).clicked() {
                            app.cfg.work_day.zone = z;
                        }
                    }
                })
                .response;
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Рабочий пояс")));
        });
        let w = &mut app.cfg.work_day;
        row(ui, m, "Рабочие часы", None, |ui| {
            time_combo(ui, "work-end", "Конец рабочего дня", &mut w.end);
            ui.label("–");
            time_combo(ui, "work-start", "Начало рабочего дня", &mut w.start);
        });
        if w.end <= w.start {
            w.end = (w.start + 30).min(24 * 60);
        }
        let mut buffer = w.buffer as f32;
        slider_row(ui, m, "Буфер между встречами", None, &mut buffer, 0.0..=30.0, 5.0, &format!(" {}", t("мин")), true);
        w.buffer = buffer as u32;
    });
    section(ui, m, ic::CALENDAR, "Регулярно занятое время", Some("Обед, планёрки, спорт — на ленте дня заштрихованы, встречи на них планировщик не ставит"), |ui| {
        blocks_editor(ui, m, &mut app.cfg.work_day.blocks);
    });
    section(ui, m, ic::CALENDAR, "Напоминания", Some("Карточка в правом нижнем углу экрана перед задачей со временем"), |ui| {
        let n = &mut app.cfg.notifications;
        switch_row(ui, m, "Напоминать о задачах со временем", None, &mut n.enabled);
        let mut minutes = n.minutes_before as f32;
        slider_row(ui, m, "За сколько минут", None, &mut minutes, 0.0..=60.0, 1.0, &format!(" {}", t("мин")), n.enabled);
        n.minutes_before = minutes as _;
        row(ui, m, "Календарь и задачи", Some("Двойной щелчок по времени в капсуле открывает его тоже"), |ui| {
            if ui.button(t("Открыть календарь")).clicked() {
                app.open_planner(Some("calendar"));
            }
        });
    });
}

/// Строка с цветом: поле HEX и образец, по щелчку — палитра egui. Негодный HEX показывается `fallback`.
fn color_row(ui: &mut Ui, m: &M3, label: &str, hint: Option<&str>, value: &mut String, fallback: Color32) {
    row(ui, m, label, hint, |ui| {
        let r = ui.add(egui::TextEdit::singleline(value).desired_width(84.0));
        labelled(ui, r);
        let mut c = theme::parse_hex(value).unwrap_or(fallback);
        ui.spacing_mut().interact_size = vec2(46.0, 30.0);
        let b = egui::widgets::color_picker::color_edit_button_srgba(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque);
        if labelled(ui, b).changed() {
            *value = theme::to_hex(c);
        }
    });
}

/// Тема оформления: режим, палитра, свои цвета и проверка контраста.
fn theme_section(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::THEME, "Тема оформления", Some("Окна, карточки и плавающая капсула"), |ui| {
        let th = &mut app.cfg.theme;
        let custom = th.palette == "custom";
        let hint = if custom { "У своей палитры тёмная она или светлая, решает цвет фона" } else { "Авто — как панель задач Windows" };
        row(ui, m, "Режим", Some(hint), |ui| {
            ui.add_enabled_ui(!custom, |ui| {
                seg(ui, m, &mut th.mode, &str_items(&[("auto", "Авто"), ("dark", "Тёмная"), ("light", "Светлая")]));
            });
        });
        row(ui, m, "Палитра", None, |ui| {
            seg(ui, m, &mut th.palette, &str_items(&[("material", "Material You"), ("graphite", "Графит"), ("contrast", "Контрастная"), ("custom", "Своя")]));
        });
        if custom {
            let c = &mut th.custom;
            color_row(ui, m, "Фон", None, &mut c.background, m.surface);
            color_row(ui, m, "Текст", None, &mut c.text, m.on_surface);
            color_row(ui, m, "Подписи", Some("Пояснения, второстепенный текст"), &mut c.muted, m.on_surface_variant);
            color_row(ui, m, "Границы", None, &mut c.border, m.outline_variant);
            color_row(ui, m, "Акцент", Some("Кнопки, выбранное, графики"), &mut c.accent, m.primary);
            if ui.button(t("Сбросить свои цвета")).clicked() {
                *c = crate::config::CustomPalette::default();
            }
        }
        // образцы ролей; контраст в цифрах — только у своей палитры, где цвета подбирает человек
        ui.horizontal_wrapped(|ui| {
            for c in [m.surface, m.surface_container_high, m.on_surface, m.on_surface_variant, m.outline_variant, m.primary, m.tertiary, m.good, m.warn, m.bad] {
                let (r, _) = ui.allocate_exact_size(vec2(34.0, 22.0), Sense::hover());
                ui.painter().rect(r, CornerRadius::same(6), c, Stroke::new(1.0, m.outline_variant), egui::StrokeKind::Inside);
            }
        });
        let bg = m.surface_container_high;
        let ratio = |c| theme::contrast(c, bg);
        if custom {
            ui.label(RichText::new(format!("{}: {} {:.1} : 1 · {} {:.1} : 1 · {} {:.1} : 1", t("Контраст"), t("текст"), ratio(m.on_surface), t("подписи"), ratio(m.on_surface_variant), t("акцент"), ratio(m.primary))).size(12.5).color(m.on_surface_variant));
        }
    });
}

/// Цвета капсул: текст в панели задач и подложка плавающей.
fn capsule_colors(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::TASKBAR, "Цвета капсул", None, |ui| {
        let tb = crate::taskbar::state();
        let th = &mut app.cfg.theme;
        let mut own = if th.capsule_text.is_empty() { "auto".to_string() } else { "custom".to_string() };
        row(ui, m, "Текст капсулы в панели задач", Some("Авто — как часы панели задач"), |ui| {
            if seg(ui, m, &mut own, &str_items(&[("auto", "Авто"), ("custom", "Свой")])) {
                th.capsule_text = if own == "custom" { theme::to_hex(theme::taskbar_fg(tb.light)) } else { String::new() };
            }
        });
        if !th.capsule_text.is_empty() {
            let fallback = theme::taskbar_fg(tb.light);
            color_row(ui, m, "Цвет текста", None, &mut th.capsule_text, fallback);
        }
        let pal = theme::Capsule::floating(m, app.cfg.floating.opacity / 100.0);
        let pct = (pal.opacity * 100.0).round();
        // только когда настройка не действует как задана: иначе ползунок «не работает» без объяснения
        if pal.opacity > app.cfg.floating.opacity / 100.0 + 0.005 {
            let note = format!("{} {pct} %", t("Непрозрачность плавающей капсулы на этом фоне — не меньше"));
            ui.label(RichText::new(note).size(12.5).color(m.on_surface_variant));
        }
    });
}

fn look_page(ui: &mut Ui, app: &mut App, m: &M3) {
    live_preview(ui, app, m);
    theme_section(ui, app, m);
    capsule_colors(ui, app, m);
    section(ui, m, ic::PALETTE, "Цвет Material You", Some("Акцент всех палитр; у палитры Material You из него строятся и поверхности"), |ui| {
        ui.horizontal(|ui| {
            for (name, hex) in SEEDS {
                let color = Color32::from_hex(hex).unwrap_or(m.primary);
                let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                let chosen = app.cfg.theme.seed.eq_ignore_ascii_case(hex);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, name));
                ui.painter().circle_filled(r.center(), 13.0, color);
                if app.cfg.theme.seed.eq_ignore_ascii_case(hex) {
                    ui.painter().circle_stroke(r.center(), 16.5, Stroke::new(2.0, m.on_surface));
                }
                if resp.on_hover_text(name).clicked() {
                    app.cfg.theme.seed = hex.to_string();
                }
            }
        });
        row(ui, m, "Свой цвет", Some("Палитра или #RRGGBB"), |ui| {
            // справа налево: поле HEX, левее — образец, по щелчку открывает палитру egui (оттенок / насыщенность / яркость)
            let r = ui.add(egui::TextEdit::singleline(&mut app.cfg.theme.seed).desired_width(90.0));
            labelled(ui, r);
            let mut c = Color32::from_hex(app.cfg.theme.seed.trim()).unwrap_or(m.primary);
            ui.spacing_mut().interact_size = vec2(46.0, 30.0);
            if egui::widgets::color_picker::color_edit_button_srgba(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque).changed() {
                app.cfg.theme.seed = format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
            }
        });
    });
    section(ui, m, ic::FONT, "Шрифт капсулы", Some("Любой шрифт, установленный в Windows; если такого нет — Segoe UI"), |ui| {
        slider_row(ui, m, "Размер", None, &mut app.cfg.taskbar.font_size, 10.0..=18.0, 0.5, " px", true);
        row(ui, m, "Семейство", None, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut app.cfg.taskbar.font).desired_width(200.0));
            labelled(ui, r);
        });
    });
}

fn system_page(ui: &mut Ui, app: &mut App, m: &M3) {
    section(ui, m, ic::POWER, "Запуск и опрос", None, |ui| {
        let mut auto = crate::platform::autostart_enabled();
        if switch_row(ui, m, "Автозапуск с Windows", None, &mut auto) {
            let _ = crate::platform::set_autostart(auto);
            app.sync_tray_autostart();
        }
        let mut ms = app.cfg.system.interval_ms as f32;
        slider_row(ui, m, "Период опроса датчиков", Some("Чем реже опрос, тем меньше нагрузка от самого монитора"), &mut ms, 250.0..=5000.0, 250.0, &format!(" {}", t("мс")), true);
        app.cfg.system.interval_ms = ms as _;
    });
    section(ui, m, ic::SYNC, "Обновления", Some("Проверка через HTTPS на 5.35.125.244 каждые 6 часов. Приложение проверяет подпись и целостность файла"), |ui| {
        switch_row(ui, m, "Проверять новые версии", None, &mut app.cfg.system.updates.check);
        ui.add_enabled_ui(app.cfg.system.updates.check, |ui| {
            switch_row(ui, m, "Автообновление", Some("Скачать в фоне и установить при следующем запуске"), &mut app.cfg.system.updates.install);
        });
        let st = update::state();
        let status = if st.downloading {
            t("Скачиваем обновление…")
        } else if st.checking {
            t("Проверяем…")
        } else if let Some(e) = &st.error {
            format!("{}: {e}", t("Не удалось проверить"))
        } else {
            match &st.latest {
                Some(v) if st.ready && app.cfg.system.updates.allows(v) => format!("{v} · {}", t("Установится при следующем запуске")),
                Some(v) if st.newer => format!("{} {v}", t("Доступна версия")),
                Some(_) => t("Установлена последняя версия"),
                None => t("Проверка ещё не выполнялась"),
            }
        };
        let label = format!("{} {}", t("Версия"), st.current);
        row(ui, m, &label, Some(&status), |ui| {
            if st.newer && ui.button(t("Открыть страницу версии")).clicked() {
                crate::platform::open_url(st.url.as_deref().unwrap_or_default());
            }
            if ui.add_enabled(!st.checking, Button::new(t("Проверить сейчас"))).clicked() {
                app.check_update_now();
            }
        });
        if !app.cfg.system.updates.skipped.is_empty() {
            let label = format!("{}: {}", t("Пропущена версия"), app.cfg.system.updates.skipped);
            row(ui, m, &label, None, |ui| {
                if ui.button(t("Вернуть")).clicked() {
                    app.cfg.system.updates.skipped.clear();
                }
            });
        }
    });
    section(ui, m, ic::FOLDER, "Файлы", None, |ui| {
        row(ui, m, "Папка настроек", Some("config.json, задачи и журнал log.txt"), |ui| {
            if ui.button(t("Открыть")).clicked() {
                crate::platform::open_folder(&crate::config::data_dir());
            }
        });
    });
}

/* ───────────────────────────── окно ───────────────────────────── */

pub fn body(ui: &mut egui::Ui, app: &mut App) {
    let m = app.m3().clone();
    let mut tab = app.settings_tab.clone();
    if !TABS.contains(&tab.as_str()) {
        tab = "taskbar".into();
    }
    egui::Panel::left("settings-menu")
        .exact_size(212.0)
        .resizable(false)
        .frame(Frame::new().fill(m.surface_container).inner_margin(Margin { left: 10, right: 10, top: 14, bottom: 12 }))
        .show(ui, |ui| rail(ui, app, &mut tab, &m));
    egui::CentralPanel::default().frame(Frame::new().fill(m.surface)).show(ui, |ui| {
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        // MHUD_SETTINGS_SCROLL=<px> — открыть раздел прокрученным (проверка снимком низа длинной страницы)
        if let Some(off) = std::env::var("MHUD_SETTINGS_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
            area = area.vertical_scroll_offset(off);
        }
        area.show(ui, |ui| {
            ui.add_space(22.0);
            // содержимое не шире 820: поля по 18, место под полосу прокрутки
            let avail = ui.available_width();
            let w = (avail - 62.0).clamp(200.0, 820.0);
            let pad = ((avail - w) / 2.0 - 13.0).max(18.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.set_max_width(w);
                    let title = PAGES.iter().find(|p| p.0 == tab).map(|p| p.3).unwrap_or_default();
                    ui.label(RichText::new(t(title)).size(24.0));
                    ui.add_space(12.0);
                    match tab.as_str() {
                        "floating" => floating_page(ui, app, &m),
                        "blocks" => blocks_page(ui, app, &m),
                        "sources" => sources_page(ui, app, &m),
                        "clocks" => clocks_page(ui, app, &m),
                        "calendar" => calendar_page(ui, app, &m),
                        "look" => look_page(ui, app, &m),
                        "system" => system_page(ui, app, &m),
                        _ => taskbar_page(ui, app, &m),
                    }
                    ui.add_space(8.0);
                });
            });
        });
    });
    app.settings_tab = tab;
}

/// Окно на этом разделе — для тестов (в приложении раздел открывает `window::show`).
#[cfg(test)]
pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool) {
    app.section = "settings".into();
    crate::window::show(ctx, app, open, false);
}

/// Меню разделов по группам; внизу — язык интерфейса и версия.
fn rail(ui: &mut Ui, app: &mut App, tab: &mut String, m: &M3) {
    ui.spacing_mut().item_spacing.y = 4.0;
    // Внизу — язык и версия на своём постоянном месте; разделы над ними прокручиваются, если окно низкое
    // (4K с масштабом 300 %: окно настроек всего 632 точки, а сжатое — 480).
    const FOOTER: f32 = 70.0;
    let list_h = (ui.available_height() - FOOTER).max(60.0);
    // строки разделов становятся ниже (до 34), прежде чем список начнёт прокручиваться
    let groups = GROUPS.len() as f32;
    let fixed = groups * 20.0 + (groups - 1.0) * 10.0 + 8.0;
    let item = ((list_h - fixed) / TABS.len() as f32 - 4.0).floor().clamp(34.0, 42.0);
    ScrollArea::vertical().id_salt("settings-rail").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| rail_items(ui, tab, m, item));
    rail_footer(ui, app, m);
}

fn rail_items(ui: &mut Ui, tab: &mut String, m: &M3, item: f32) {
    for (gi, (group, ids)) in GROUPS.iter().enumerate() {
        if gi > 0 {
            ui.add_space(10.0);
        }
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(bold(t(group), 12.0).color(m.on_surface_variant));
        });
        for id in ids.iter() {
            let Some(&(_, glyph, label, _)) = PAGES.iter().find(|p| p.0 == *id) else { continue };
            let sel = tab == id;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), item), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, sel, t(label)));
            let col = if sel { m.on_secondary_container } else { m.on_surface_variant };
            if sel {
                ui.painter().rect_filled(r, CornerRadius::same((item / 2.0) as u8), m.secondary_container);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same((item / 2.0) as u8), m.surface_container_high);
            }
            ui.painter().text(pos2(r.left() + 26.0, r.center().y), Align2::CENTER_CENTER, glyph, FontId::new(17.0, fonts::icons()), col);
            let font = if sel { FontId::new(14.0, fonts::ui_bold()) } else { FontId::proportional(14.0) };
            ui.painter().text(pos2(r.left() + 50.0, r.center().y), Align2::LEFT_CENTER, t(label), font, if sel { col } else { m.on_surface });
            if resp.clicked() {
                *tab = id.to_string();
            }
        }
    }
}

/// Язык интерфейса (на виду в любом разделе) и версия — прижаты к низу меню, сверху вниз без наложений.
fn rail_footer(ui: &mut Ui, app: &mut App, m: &M3) {
    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(format!("Windows Monitoring System {}", update::current())).size(12.0).color(m.on_surface_variant)).truncate());
        ui.add_space(6.0);
        // строка постоянной высоты: в раскладке снизу вверх `horizontal` с кнопками выше строки наезжал на версию
        let w = ui.available_width();
        ui.allocate_ui_with_layout(vec2(w, 34.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(34.0);
            ui.add_space((w - 96.0).max(0.0) / 2.0);
            icon(ui, ic::GLOBE, 16.0, m.on_surface_variant);
            seg(ui, m, &mut app.cfg.system.language, &[("ru".into(), "RU".into()), ("en".into(), "EN".into())]);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use crate::testkit::{self, click, has, has_text, harness};
    use egui::Role;

    fn settings<'a>(app: App) -> egui_kittest::Harness<'a, App> {
        let mut h = harness(app, |ui, app| {
            let mut open = true;
            show(ui.ctx(), app, &mut open);
            // крестик закрывает окно
            if !open {
                app.settings_tab = "closed".into();
            }
        });
        h.run();
        h
    }

    fn on(tab: &str) -> egui_kittest::Harness<'static, App> {
        let mut app = testkit::app();
        app.settings_tab = tab.into();
        let m = testkit::metrics();
        app.set_metrics(Some(m.clone()), testkit::history(&m, 30));
        settings(app)
    }

    /// Занятое время: добавить промежуток, выбрать дни недели и «каждую 2-ю неделю», удалить обед.
    #[test]
    fn recurring_busy_time_list() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("calendar");
        assert_eq!(h.state().cfg.work_day.blocks.len(), 1);
        click(&mut h, Role::Button, "+ Добавить промежуток");
        assert_eq!(h.state().cfg.work_day.blocks.len(), 2);
        h.get_by_role_and_label(Role::TextInput, "Название промежутка 2").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Название промежутка 2").type_text("Спорт");
        h.run();
        let days_before = h.state().cfg.work_day.blocks[1].days.clone();
        click(&mut h, Role::CheckBox, "День недели 2: сб");
        let b = &h.state().cfg.work_day.blocks[1];
        assert_eq!((b.title.as_str(), b.repeat), ("Спорт", crate::config::Repeat::Weekly));
        assert!(b.days.contains(&5) && b.days.len() == days_before.len() + 1);
        click(&mut h, Role::Button, "Удалить промежуток 1");
        assert_eq!(h.state().cfg.work_day.blocks.len(), 1);
        assert_eq!(h.state().cfg.work_day.blocks[0].title, "Спорт");
        click(&mut h, Role::Button, "Удалить промежуток 1");
        assert!(has(&h, "Пока ничего: всё рабочее время свободно"));
    }

    #[test]
    fn every_page_opens_from_the_menu() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("nonsense");
        // неизвестный раздел — «Панель задач»
        assert_eq!(h.state().settings_tab, "taskbar");
        for (id, _, label, title) in PAGES {
            click(&mut h, Role::Tab, &t(label));
            assert_eq!(h.state().settings_tab, id);
            assert!(has(&h, &t(title)), "заголовок «{title}»");
        }
        // язык интерфейса — в любом разделе
        click(&mut h, Role::Button, "EN");
        assert_eq!(h.state().cfg.system.language, "en");
        assert!(has_text(&h, "Windows Monitoring System "));
    }

    #[test]
    fn taskbar_page_controls() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("taskbar");
        assert!(!h.state().cfg.taskbar.enabled);
        assert!(h.state().cfg.taskbar.sensors.iter().all(|s| !s.visible));
        assert!(has_text(&h, "Системный монитор работает и без капсулы"));
        click(&mut h, Role::Switch, "Показывать капсулу в панели задач");
        assert!(h.state().cfg.taskbar.enabled);
        click(&mut h, Role::CheckBox, "CPU");
        let visible = |a: &App| a.cfg.taskbar.sensors.iter().filter(|s| s.visible).map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(visible(h.state()), vec![SensorId::Cpu]);
        assert!(has(&h, "В панели задач") && has_text(&h, "Поверх всех окон · выключена"));
        click(&mut h, Role::Button, "Слева");
        assert_eq!(h.state().cfg.taskbar.position, "left");
        // пока линий нет, «по краям» недоступно
        click(&mut h, Role::Switch, "И по внешним краям капсулы");
        assert!(!h.state().cfg.taskbar.edge_dividers, "выключенный переключатель не реагирует");
        click(&mut h, Role::Switch, "Линии между блоками");
        assert!(h.state().cfg.taskbar.dividers);
        click(&mut h, Role::Switch, "И по внешним краям капсулы");
        assert!(h.state().cfg.taskbar.edge_dividers);
        click(&mut h, Role::Switch, "Показывать капсулу в панели задач");
        assert!(!h.state().cfg.taskbar.enabled);
        assert!(has_text(&h, "В панели задач · выключена"));
        assert_eq!(visible(h.state()), vec![SensorId::Cpu]);
    }

    #[test]
    fn floating_page_controls() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("floating");
        h.state_mut().cfg.floating.x = Some(100.0);
        h.state_mut().cfg.floating.y = Some(100.0);
        h.run();
        click(&mut h, Role::Button, "Вернуть в угол");
        assert_eq!(h.state().cfg.floating.x, None);
        click(&mut h, Role::Switch, "Капсула поверх всех окон");
        assert!(h.state().cfg.floating.enabled);
        click(&mut h, Role::Button, "Столбиком");
        assert!(h.state().cfg.floating.vertical);
        click(&mut h, Role::Button, "Справа");
        assert_eq!(h.state().cfg.floating.card_side, "right");
        for (mode, label, hint) in [
            ("ghost", "Под курсором", "полупрозрачной"),
            ("fade", "Под курсором, щелчки насквозь", "почти исчезает"),
            ("away", "Пока курсор в стороне", "пока курсор в стороне"),
            ("off", "Выключен", "всегда непрозрачная"),
        ] {
            click(&mut h, Role::Button, label);
            assert_eq!(h.state().cfg.floating.ghost, mode);
            assert!(has_text(&h, hint), "{mode}");
        }
        assert!(!has_text(&h, "в состоянии призрака"));
        click(&mut h, Role::Switch, "Щелчки сквозь капсулу");
        assert!(h.state().cfg.floating.click_through);
        assert!(has_text(&h, "Значок в углу нажимается и без Ctrl"));
        // призрак у столбика — справа
        assert!(has_text(&h, "Справа — она же в состоянии призрака"));
        click(&mut h, Role::Button, "В строку");
        assert!(has_text(&h, "Ниже — она же в состоянии призрака"));
    }

    #[test]
    fn blocks_page_reorders_and_toggles() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("blocks");
        let first = h.state().cfg.taskbar.sensors[0].id;
        testkit::click_nth(&mut h, Role::Button, "Ниже", 0);
        assert_eq!(h.state().cfg.taskbar.sensors[1].id, first);
        testkit::click_nth(&mut h, Role::Button, "Выше", 1);
        assert_eq!(h.state().cfg.taskbar.sensors[0].id, first);
        let disk = format!("{} — {}", sensor_label(SensorId::Disk), t("Панель задач"));
        click(&mut h, Role::Switch, &disk);
        assert!(h.state().cfg.taskbar.sensors.iter().find(|s| s.id == SensorId::Disk).unwrap().visible);
        let cpu = format!("{} — {}", sensor_label(SensorId::Cpu), t("Поверх окон"));
        click(&mut h, Role::Switch, &cpu);
        assert_eq!(h.state().cfg.taskbar.sensors.iter().find(|s| s.id == SensorId::Cpu).unwrap().floating, Some(false));
        click(&mut h, Role::Button, "График");
        assert_eq!(h.state().cfg.taskbar.cpu_graph, "spark");
        click(&mut h, Role::Switch, "Температуры");
        assert!(!h.state().cfg.taskbar.show_temps);
        // «красный» не ниже «жёлтого»
        h.state_mut().cfg.thresholds.temp_crit = 60.0;
        h.state_mut().cfg.thresholds.temp_warn = 90.0;
        h.run();
        assert_eq!(h.state().cfg.thresholds.temp_crit, 90.0);
    }

    #[test]
    fn sources_page_states() {
        let _l = crate::i18n::lock_lang("ru");
        crate::platform::SIDE_EFFECTS.lock().unwrap().clear();
        let mut h = on("sources");
        assert!(has_text(&h, "приходят из AIDA64"));
        click(&mut h, Role::Button, "Скачать LibreHardwareMonitor");
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.contains(crate::platform::LHM_URL)));
        assert!(has(&h, "Видеокарта NVIDIA"));
        // другой производитель, нет видеокарты, нет данных
        let mut m = testkit::metrics();
        m.gpu.as_mut().unwrap().vendor = "AMD".into();
        m.sensors.lhm_wmi = true;
        h.state().set_metrics(Some(m.clone()), Default::default());
        h.run();
        assert!(has(&h, "Видеокарта AMD") && has_text(&h, "дополняет AIDA64"));
        m.gpu = None;
        m.sensors = Default::default();
        h.state().set_metrics(Some(m), Default::default());
        h.run();
        assert!(has_text(&h, "Видеокарта не найдена") && has(&h, "нужно действие"));
        // ни одного источника: вежливая инструкция с тремя способами
        assert!(has(&h, "Как включить датчики процессора") && has_text(&h, "никуда не отправляем показания"));
        assert!(has(&h, "Скачать PawnIO") && has(&h, "Копировать команду") && has(&h, "Скачать LibreHardwareMonitor"));
        let mut m = testkit::metrics();
        m.sensors = Default::default();
        m.sensors.pawnio = "admin".into();
        h.state().set_metrics(Some(m), Default::default());
        h.run();
        assert!(has_text(&h, "осталось запустить") && !has(&h, "Скачать PawnIO"));
        h.state().set_metrics(None, Default::default());
        h.run();
        assert!(has(&h, "…"));
    }

    #[test]
    fn sensor_source_choice() {
        let _l = crate::i18n::lock_lang("ru");
        crate::platform::SIDE_EFFECTS.lock().unwrap().clear();
        let mut h = on("sources");
        // встроенный источник без драйвера: ссылка на PawnIO
        click(&mut h, Role::Button, "Встроенный");
        assert_eq!(h.state().cfg.system.sensor_source, "builtin");
        let mut m = testkit::metrics();
        m.sensors.lhm = false;
        h.state().set_metrics(Some(m.clone()), Default::default());
        h.run();
        assert!(has_text(&h, "Нужен драйвер PawnIO"));
        click(&mut h, Role::Button, "Скачать PawnIO");
        click(&mut h, Role::Button, "Копировать команду");
        assert!(has_text(&h, crate::platform::PAWNIO_WINGET));
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.contains(crate::platform::PAWNIO_URL)));
        // драйвер есть, но нет прав / процессор не тот / работает
        for (state, text) in [("admin", "от имени администратора"), ("cpu", "AMD Ryzen и Intel")] {
            m.sensors.pawnio = state.into();
            h.state().set_metrics(Some(m.clone()), Default::default());
            h.run();
            assert!(has_text(&h, text) && !has(&h, "Скачать PawnIO"), "{state}");
        }
        m.sensors.pawnio = "ok".into();
        m.sensors.lhm = true;
        h.state().set_metrics(Some(m.clone()), Default::default());
        h.run();
        assert!(has_text(&h, "через драйвер PawnIO"));
        // только LHM / только AIDA64
        click(&mut h, Role::Button, "LHM");
        h.run();
        assert!(has_text(&h, "приходят из LibreHardwareMonitor.") && has(&h, "Скачать LibreHardwareMonitor"));
        click(&mut h, Role::Button, "AIDA64");
        h.run();
        assert!(has_text(&h, "приходят из AIDA64.") && !has(&h, "Скачать LibreHardwareMonitor"));
        m.sensors.lhm = false;
        h.state().set_metrics(Some(m), Default::default());
        h.run();
        assert!(has_text(&h, "Shared Memory"));
    }

    #[test]
    fn mini_app_pages_open_the_planner() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("clocks");
        click(&mut h, Role::Button, "Сделать главным");
        assert_eq!(h.state().cfg.clocks.active_id, "z-moscow");
        click(&mut h, Role::Switch, "12-часовой формат");
        assert!(h.state().cfg.taskbar.hour12);
        assert!(has_text(&h, " AM ·") || has_text(&h, " PM ·"));
        click(&mut h, Role::Button, "Открыть часовые пояса");
        assert_eq!(h.state().cfg.planner_tab, "zones");

        click(&mut h, Role::Tab, "Календарь");
        click(&mut h, Role::Switch, "Напоминать о задачах со временем");
        assert!(!h.state().cfg.notifications.enabled);
        click(&mut h, Role::Button, "Открыть календарь");
        assert_eq!(h.state().cfg.planner_tab, "calendar");
    }

    #[test]
    fn clocks_in_other_days_scroll_and_close() {
        let _l = crate::i18n::lock_lang("ru");
        let mut app = testkit::app();
        app.settings_tab = "clocks".into();
        // Киритимати (+14) и Паго-Паго (−11): у одного из них всегда другой день
        app.cfg.clocks.zones.push(crate::config::ClockZone { id: "z-k".into(), time_zone: "Pacific/Kiritimati".into(), label: String::new() });
        app.cfg.clocks.zones.push(crate::config::ClockZone { id: "z-p".into(), time_zone: "Pacific/Pago_Pago".into(), label: String::new() });
        std::env::set_var("MHUD_SETTINGS_SCROLL", "40");
        let mut h = settings(app);
        std::env::remove_var("MHUD_SETTINGS_SCROLL");
        assert!(has_text(&h, "Завтра") || has_text(&h, "Вчера"));
        // элемент вне строки `row` — без подписи строки
        h.state().m3();
        testkit::request_close(&mut h);
        h.run();
    }

    #[test]
    fn look_page_colors() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = on("look");
        click(&mut h, Role::RadioButton, "Teal");
        assert_eq!(h.state().cfg.theme.seed, "#009688");
        // свой цвет — в поле HEX; образец рядом открывает палитру
        h.get_by_role_and_label(Role::TextInput, "Свой цвет").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Свой цвет").type_text("0");
        h.run();
        assert!(h.state().cfg.theme.seed.len() == 8 && h.state().cfg.theme.seed != "#009688", "ввод дошёл до поля");
        // ни одна строка не подписана — подпись не нужна
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::unique(ROW_LABEL)));
        ctx.run_ui(Default::default(), |ui| {
            let r = ui.label("x");
            let _ = labelled(ui, r);
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn system_page_actions() {
        let _l = crate::i18n::lock_lang("ru");
        let _u = update::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::platform::SIDE_EFFECTS.lock().unwrap().clear();
        let _ = crate::platform::set_autostart(false);
        let mut h = on("system");
        click(&mut h, Role::Switch, "Автозапуск с Windows");
        assert!(crate::platform::autostart_enabled(), "тестовый ключ автозапуска");
        click(&mut h, Role::Switch, "Автозапуск с Windows");
        assert!(!crate::platform::autostart_enabled());
        click(&mut h, Role::Button, "Открыть");
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.starts_with("folder ")));
        click(&mut h, Role::Button, "Проверить сейчас");
        click(&mut h, Role::Switch, "Автообновление");
        assert!(!h.state().cfg.system.updates.install);
        click(&mut h, Role::Switch, "Автообновление");
        assert!(h.state().cfg.system.updates.install);
        h.state_mut().cfg.system.updates.skipped = "9.9.9".into();
        update::set_for_test(|s| {
            s.checking = false;
            s.error = None;
            s.latest = Some("9.9.9".into());
            s.newer = true;
            s.url = Some("https://github.com/DmitryGrigorov/windows_monitoring_system/releases/tag/v9.9.9".into());
        });
        h.run();
        assert!(has_text(&h, "Доступна версия 9.9.9"));
        click(&mut h, Role::Button, "Открыть страницу версии");
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e.contains("v9.9.9")));
        click(&mut h, Role::Button, "Вернуть");
        assert!(h.state().cfg.system.updates.skipped.is_empty());
        for (st, text) in [((true, None, false), "Проверяем…"), ((false, Some("boom"), false), "Не удалось проверить: boom"), ((false, None, false), "Установлена последняя версия")] {
            update::set_for_test(|s| {
                s.checking = st.0;
                s.error = st.1.map(String::from);
                s.newer = st.2;
            });
            h.run();
            assert!(has_text(&h, text), "{text}");
        }
        update::set_for_test(|s| {
            s.latest = None;
            s.checking = false;
        });
        h.run();
        assert!(has_text(&h, "Проверка ещё не выполнялась"));
    }
}

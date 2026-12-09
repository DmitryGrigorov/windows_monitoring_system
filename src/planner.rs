//! Окно «Планировщик» (immediate viewport внутри `App::ui`): календарь с задачами дня, Pomodoro
//! и мировые часы. И здесь же — карточки напоминаний в правом нижнем углу рабочей области.
//!
//! Перенесено из версии на Tauri в урезанном виде: без подписок .ics, производственного
//! календаря, разбора задач на естественном языке, фоновых звуков и своих профилей Pomodoro.
use crate::app::App;
use crate::calendar::{self, Calendar};
use crate::config::ClockZone;
use crate::fonts::ui_bold;
use crate::format as fmt;
use crate::i18n::t;
use crate::pomodoro::{self, Phase};
use crate::theme::{alpha, M3};
use crate::zones;
use chrono::Utc;
use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, ViewportId};

pub const TABS: [&str; 3] = ["calendar", "pomodoro", "zones"];
pub const NOTIFY_TITLE: &str = "Material HUD notify";

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("planner")
}

/// Состояние окна, которое не хранится в конфиге.
#[derive(Default)]
pub struct PlannerUi {
    /// Календарь (создаётся при первом показе: нужен сегодняшний день и режим из конфига).
    cal: Option<Calendar>,
    new_task: String,
    zone_query: String,
}

#[cfg(test)]
impl PlannerUi {
    pub fn cal(&self) -> Option<&Calendar> {
        self.cal.as_ref()
    }
}

/// Команды Pomodoro из любого окна.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PomoCmd {
    Toggle,
    Skip,
    Reset,
    Plus,
    Minus,
}

/* ───────────────────────────── напоминания ───────────────────────────── */

#[derive(Clone, Debug, PartialEq)]
pub enum NoticeKind {
    /// Напоминание о задаче (идентификатор).
    Task(u64),
    /// Сообщение Pomodoro — закрывается само.
    Pomo,
    /// Вышла новая версия (её номер).
    Update(String),
    /// Нет источника датчиков процессора — предложение скачать LibreHardwareMonitor.
    Sensors,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    pub title: String,
    pub text: String,
    pub at: std::time::Instant,
}

/// Что пользователь сделал с карточкой.
pub enum NoticeAction {
    Dismiss(usize),
    Done(usize),
    Snooze(usize),
    /// Открыть страницу новой версии / больше не напоминать об этой версии.
    OpenUpdate(usize),
    SkipUpdate(usize),
    /// Открыть страницу загрузки LibreHardwareMonitor.
    GetSensors(usize),
}

const CARD_W: f32 = 340.0;
const CARD_H: f32 = 96.0;
const PAD: f32 = 12.0;

/// Размер окна напоминаний для `n` карточек.
pub fn notify_size(n: usize) -> egui::Vec2 {
    vec2(CARD_W + PAD * 2.0, n as f32 * (CARD_H + 8.0) - 8.0 + PAD * 2.0)
}

/// Карточки напоминаний; новые сверху. Возвращает действие пользователя.
pub fn notify_ui(ui: &mut Ui, m3: &M3, notices: &[Notice]) -> Option<NoticeAction> {
    let mut action = None;
    for (i, n) in notices.iter().enumerate() {
        let r = Rect::from_min_size(pos2(PAD, PAD + i as f32 * (CARD_H + 8.0)), vec2(CARD_W, CARD_H));
        let p = ui.painter();
        p.add(egui::epaint::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(90) }.as_shape(r, CornerRadius::same(12)));
        p.rect_filled(r, CornerRadius::same(12), m3.surface_container_high);
        p.rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, alpha(m3.outline_variant, 0.7)), StrokeKind::Inside);
        let accent = if n.kind == NoticeKind::Pomo { m3.tertiary } else { m3.primary };
        p.rect_filled(Rect::from_min_size(r.min + vec2(12.0, 14.0), vec2(3.0, 34.0)), CornerRadius::same(2), accent);
        let text_w = CARD_W - 24.0 - 12.0 - 30.0;
        let elide = |text: &str, font: FontId, color: Color32| {
            let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat { font_id: font, color, ..Default::default() });
            job.wrap = egui::text::TextWrapping { max_width: text_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            ui.painter().layout_job(job)
        };
        p.galley(r.min + vec2(24.0, 12.0), elide(&n.title, FontId::new(14.0, ui_bold()), m3.on_surface), m3.on_surface);
        p.galley(r.min + vec2(24.0, 32.0), elide(&n.text, FontId::proportional(12.5), m3.on_surface_variant), m3.on_surface_variant);
        // закрыть
        let close = Rect::from_min_size(pos2(r.max.x - 34.0, r.min.y + 8.0), vec2(26.0, 26.0));
        let resp = ui.interact(close, ui.scope_id().with(("x", i)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Закрыть")));
        if resp.hovered() {
            p.circle_filled(close.center(), 13.0, alpha(m3.on_surface, 0.08));
        }
        p.text(close.center(), Align2::CENTER_CENTER, '\u{E711}', FontId::new(11.0, crate::fonts::icons()), m3.on_surface_variant);
        if resp.clicked() {
            action = Some(NoticeAction::Dismiss(i));
        }
        let buttons = match n.kind {
            NoticeKind::Task(_) => vec![(t("Готово"), 0), (t("Отложить на 10 минут"), 1)],
            NoticeKind::Update(_) => vec![(t("Что нового"), 2), (t("Пропустить версию"), 3)],
            NoticeKind::Sensors => vec![(t("Как подключить"), 4), (t("Не сейчас"), 5)],
            NoticeKind::Pomo => vec![],
        };
        {
            let mut x = r.min.x + 24.0;
            for (label, act) in buttons {
                let w = p.layout_no_wrap(label.clone(), FontId::proportional(12.5), Color32::WHITE).size().x + 24.0;
                let b = Rect::from_min_size(pos2(x, r.max.y - 38.0), vec2(w, 28.0));
                let resp = ui.interact(b, ui.scope_id().with(("b", i, act)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                p.rect_stroke(b, CornerRadius::same(14), Stroke::new(1.0, if resp.hovered() { m3.primary } else { m3.outline }), StrokeKind::Inside);
                p.text(b.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), m3.on_surface);
                if resp.clicked() {
                    action = Some(match act {
                        0 => NoticeAction::Done(i),
                        1 => NoticeAction::Snooze(i),
                        2 => NoticeAction::OpenUpdate(i),
                        4 => NoticeAction::GetSensors(i),
                        5 => NoticeAction::Dismiss(i),
                        _ => NoticeAction::SkipUpdate(i),
                    });
                }
                x += w + 8.0;
            }
        }
    }
    action
}

/* ───────────────────────────── календарь ───────────────────────────── */

fn calendar_tab(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3) {
    let today = chrono::Local::now().date_naive();
    let cal = st.cal.get_or_insert_with(|| Calendar::new(today, calendar::Mode::from_id(&app.cfg.planner_view)));
    // в режиме «Год» карточка плавно расширяется на всё окно, задачи дня уходят
    let full = ui.available_width();
    let target = if cal.mode == calendar::Mode::Year { full } else { calendar::WIDTH };
    let w = ui.ctx().animate_value_with_time(ui.scope_id().with("calendar-width"), target, calendar::ANIM);
    // по высоте карточка занимает всё окно во всех режимах (не меньше `calendar::HEIGHT`)
    let h = ui.available_height();
    ui.horizontal_top(|ui| {
        cal.ui(ui, m3, today, app.tasks(), w, h);
        app.cfg.planner_view = cal.mode.id().into();
        let selected = cal.selected;
        if full - w < 260.0 {
            return;
        }
        ui.add_space(20.0);
        // задачи выбранного дня
        ui.vertical(|ui| {
            let date = chrono::NaiveDateTime::new(selected, chrono::NaiveTime::MIN);
            ui.label(RichText::new(fmt::long_date(&date)).size(16.0).strong());
            ui.add_space(4.0);
            let mut submit = false;
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut st.new_task).hint_text(t("Новая задача, время можно в конце: «Созвон 14:30»")).desired_width(ui.available_width() - 100.0));
                edit.widget_info(|| {
                    let mut info = egui::WidgetInfo::text_edit(true, "", &st.new_task, t("Новая задача, время можно в конце: «Созвон 14:30»"));
                    info.label = Some(t("Новая задача"));
                    info
                });
                submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                submit |= ui.button(t("Добавить")).clicked();
                if submit {
                    edit.request_focus();
                }
            });
            if submit && app.tasks_mut().add(selected, &st.new_task) {
                st.new_task.clear();
            }
            ui.add_space(6.0);
            let list: Vec<(u64, bool, String, String)> = app.tasks().on(selected).iter().map(|t| (t.id, t.done, t.time.map(|x| x.format("%H:%M").to_string()).unwrap_or_default(), t.title.clone())).collect();
            if list.is_empty() {
                ui.label(RichText::new(t("На этот день задач нет")).color(m3.on_surface_variant));
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (id, done, time, title) in list {
                    ui.horizontal(|ui| {
                        let mut d = done;
                        let check = ui.checkbox(&mut d, "").on_hover_text(t("Сделано"));
                        check.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, d, &title));
                        if check.changed() {
                            if let Some(task) = app.tasks_mut().get_mut(id) {
                                task.done = d;
                            }
                        }
                        // время в колонке постоянной ширины: названия стоят ровно
                        ui.add_sized(vec2(44.0, 20.0), egui::Label::new(RichText::new(time).color(m3.primary).strong()));
                        let mut text = RichText::new(title);
                        if done {
                            text = text.strikethrough().color(m3.on_surface_variant);
                        }
                        ui.add(egui::Label::new(text).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let del = ui.small_button("×").on_hover_text(t("Удалить"));
                            del.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Удалить")));
                            if del.clicked() {
                                app.tasks_mut().remove(id);
                            }
                        });
                    });
                }
            });
        });
    });
}

/* ───────────────────────────── pomodoro ───────────────────────────── */

fn pomodoro_tab(ui: &mut Ui, app: &mut App, m3: &M3) {
    let now = Utc::now().timestamp_millis();
    let s = app.pomo().state.clone();
    let color = if s.phase.is_break() { m3.tertiary } else { m3.primary };
    let idle = s.phase == Phase::Idle;
    let mut cmd = None;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(260.0);
            let (rect, ring) = ui.allocate_exact_size(vec2(260.0, 220.0), Sense::hover());
            let clock = pomodoro::clock(pomodoro::display_ms(&s, &app.cfg.pomodoro, now));
            // циферблат нарисован фигурами: диктору — текстом
            ring.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{clock} · {}", t(s.phase.label()))));
            let (c, r) = (rect.center(), 92.0);
            let p = ui.painter();
            p.circle_stroke(c, r, Stroke::new(10.0, if idle { alpha(m3.on_surface, 0.12) } else { alpha(color, 0.22) }));
            let progress = s.progress(now);
            if !idle && progress > 0.0 {
                let n = ((progress * 160.0).ceil() as usize).max(2);
                let pts: Vec<Pos2> = (0..=n).map(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * progress * k as f32 / n as f32;
                    c + vec2(a.cos(), a.sin()) * r
                }).collect();
                p.add(Shape::Path(PathShape::line(pts, PathStroke::new(10.0, if s.running { color } else { alpha(color, 0.55) }))));
            }
            p.text(c - vec2(0.0, 8.0), Align2::CENTER_CENTER, clock, FontId::proportional(40.0), m3.on_surface);
            p.text(c + vec2(0.0, 26.0), Align2::CENTER_CENTER, t(s.phase.label()), FontId::proportional(13.0), if idle { m3.on_surface_variant } else { color });
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                let label = if idle { t("Старт") } else if s.running { t("Пауза") } else { t("Продолжить") };
                if ui.add_sized(vec2(96.0, 32.0), egui::Button::new(RichText::new(label).strong())).clicked() {
                    cmd = Some(PomoCmd::Toggle);
                }
                if ui.add_enabled(!idle, egui::Button::new(t("Пропустить")).min_size(vec2(0.0, 32.0))).clicked() {
                    cmd = Some(PomoCmd::Skip);
                }
                if ui.add_enabled(!idle, egui::Button::new(t("Сброс")).min_size(vec2(0.0, 32.0))).clicked() {
                    cmd = Some(PomoCmd::Reset);
                }
            });
        });
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(t("Профиль")).strong());
            for p in &pomodoro::PROFILES {
                ui.radio_value(&mut app.cfg.pomodoro.profile_id, p.id.to_string(), format!("{} — {} / {} / {} {}", t(p.name), p.work, p.short, p.long, t("мин")));
            }
            ui.add_space(10.0);
            ui.checkbox(&mut app.cfg.pomodoro.auto_start_breaks, t("Перерыв начинается сам"));
            ui.checkbox(&mut app.cfg.pomodoro.auto_start_work, t("Фокус после перерыва начинается сам"));
            ui.checkbox(&mut app.cfg.pomodoro.sound, t("Звук в конце фазы"));
            ui.add_space(10.0);
            ui.label(RichText::new(t("Сегодня")).strong());
            ui.label(app.pomo_today());
            let done = s.completed_in_set;
            ui.label(RichText::new(format!("{}: {} / {}", t("До длинного перерыва"), done, pomodoro::profile(&app.cfg.pomodoro.profile_id).cycles)).color(m3.on_surface_variant));
            ui.add_space(10.0);
            ui.label(RichText::new(t("В капсуле: щелчок по кольцу — старт / пауза, колесо мыши — ± минуты.")).color(m3.on_surface_variant));
        });
    });
    if let Some(c) = cmd {
        app.pomo_cmd(c);
    }
}

/* ───────────────────────────── пояса ───────────────────────────── */

fn zones_tab(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3) {
    let now = Utc::now();
    let base = zones::at(&zones::active(&app.cfg.clocks), now);
    ui.label(RichText::new(t("Главный пояс показывается в капсуле; разница считается от него.")).color(m3.on_surface_variant));
    ui.add_space(6.0);
    let mut remove = None;
    let count = app.cfg.clocks.zones.len();
    let hour12 = app.cfg.taskbar.hour12;
    let clocks = &mut app.cfg.clocks;
    for z in clocks.zones.iter_mut() {
        let zt = zones::at(z, now);
        let city = if zones::is_local(z) { t("Время Windows") } else { zones::city_name(&z.time_zone) };
        ui.horizontal(|ui| {
            let main = ui.radio_value(&mut clocks.active_id, z.id.clone(), "").on_hover_text(t("Сделать главным"));
            main.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, clocks.active_id == z.id, format!("{}: {city}", t("Сделать главным"))));
            ui.add_sized(vec2(64.0, 22.0), egui::Label::new(RichText::new(fmt::time_text(&zt.wall, hour12, false)).size(16.0).strong()));
            ui.add_sized(vec2(60.0, 22.0), egui::Label::new(RichText::new(&zt.code).color(m3.on_surface_variant)));
            ui.add_sized(vec2(190.0, 22.0), egui::Label::new(if zones::is_local(z) { format!("{} ({})", t("Время Windows"), fmt::utc_offset_code(zt.offset_min)) } else { format!("{} ({})", zones::city_name(&z.time_zone), fmt::utc_offset_code(zt.offset_min)) }).truncate().halign(egui::Align::LEFT));
            let diff = zt.offset_min - base.offset_min;
            let day = zones::day_text(&zt, &base);
            let note = if diff == 0 && day.is_empty() { String::new() } else if day.is_empty() { zones::diff_text(diff) } else { format!("{} · {day}", zones::diff_text(diff)) };
            ui.add_sized(vec2(110.0, 22.0), egui::Label::new(RichText::new(note).color(m3.on_surface_variant)).halign(egui::Align::LEFT));
            let name = ui.add(egui::TextEdit::singleline(&mut z.label).hint_text(t("Своё название")).desired_width(120.0));
            name.widget_info(|| {
                let mut info = egui::WidgetInfo::text_edit(true, "", &z.label, t("Своё название"));
                info.label = Some(format!("{}: {city}", t("Своё название")));
                info
            });
            let del = ui.add_enabled(count > 1, egui::Button::new("×").small()).on_hover_text(t("Удалить"));
            del.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, count > 1, t("Удалить")));
            if del.clicked() {
                remove = Some(z.id.clone());
            }
        });
    }
    if let Some(id) = remove {
        clocks.zones.retain(|z| z.id != id);
        if clocks.active_id == id {
            clocks.active_id = clocks.zones[0].id.clone();
        }
    }
    ui.add_space(12.0);
    let title = ui.label(RichText::new(t("Добавить город")).strong()).id;
    ui.add(egui::TextEdit::singleline(&mut st.zone_query).hint_text(t("Город или пояс: Токио, Berlin, America/…")).desired_width(320.0)).labelled_by(title);
    if !clocks.zones.iter().any(zones::is_local) && ui.button(t("Время Windows")).clicked() {
        clocks.zones.push(ClockZone::local());
    }
    if !st.zone_query.trim().is_empty() {
        let mut add = None;
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            for (id, name, off) in zones::search(&st.zone_query, now, 12) {
                let known = clocks.zones.iter().any(|z| z.time_zone == id);
                if ui.add_enabled(!known, egui::Button::new(format!("{name} — {} ({id})", fmt::utc_offset_code(off))).frame(false)).clicked() {
                    add = Some(id);
                }
            }
        });
        if let Some(tz) = add {
            let id = format!("z-{}", tz.to_lowercase().replace('/', "-"));
            clocks.zones.push(ClockZone { id, time_zone: tz, label: String::new() });
            st.zone_query.clear();
        }
    }
}

/* ───────────────────────────── окно ───────────────────────────── */

pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool) {
    let builder = crate::app::fitted_window(t("Планировщик — Windows Monitoring System"), egui::vec2(920.0, 660.0), egui::vec2(700.0, 530.0));
    let mut st = app.take_planner();
    crate::app::show_child(ctx, viewport_id(), builder, |ui, _class| {
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            *open = false;
        }
        let m3 = app.m3().clone();
        let mut tab = app.cfg.planner_tab.clone();
        if !TABS.contains(&tab.as_str()) {
            tab = "calendar".into();
        }
        egui::Panel::top("planner-tabs").frame(egui::Frame::new().fill(m3.surface_container_low).inner_margin(egui::Margin::symmetric(12, 8))).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (id, label) in [("calendar", "Календарь и задачи"), ("pomodoro", "Pomodoro"), ("zones", "Часовые пояса")] {
                    if ui.selectable_label(tab == id, RichText::new(t(label)).size(14.0)).clicked() {
                        tab = id.to_string();
                    }
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(m3.surface).inner_margin(16)).show(ui, |ui| match tab.as_str() {
            "pomodoro" => pomodoro_tab(ui, app, &m3),
            "zones" => zones_tab(ui, app, &mut st, &m3),
            _ => calendar_tab(ui, app, &mut st, &m3),
        });
        app.cfg.planner_tab = tab;
    });
    app.put_planner(st);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, NaiveDate};
    use crate::testkit::{self, click, has, has_text, harness};
    use egui::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn planner<'a>(tab: &str) -> egui_kittest::Harness<'a, App> {
        let mut app = testkit::app();
        app.cfg.planner_tab = tab.into();
        let mut h = harness(app, |ui, app| {
            let mut open = true;
            show(ui.ctx(), app, &mut open);
        });
        h.run();
        h
    }

    #[test]
    fn tabs_switch() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("nonsense");
        testkit::request_close(&mut h);
        h.run();
        assert_eq!(h.state().cfg.planner_tab, "calendar");
        click(&mut h, Role::Button, "Pomodoro");
        assert_eq!(h.state().cfg.planner_tab, "pomodoro");
        click(&mut h, Role::Button, "Часовые пояса");
        assert_eq!(h.state().cfg.planner_tab, "zones");
        click(&mut h, Role::Button, "Календарь и задачи");
        assert_eq!(h.state().cfg.planner_tab, "calendar");
    }

    #[test]
    fn calendar_adds_checks_and_removes_tasks() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("calendar");
        let today = chrono::Local::now().date_naive();
        assert!(has(&h, &fmt::month_title(today.year(), today.month0() as usize)));
        assert!(has(&h, "На этот день задач нет"));
        h.get_by_role_and_label(Role::TextInput, "Новая задача").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Новая задача").type_text("Созвон 14:30");
        h.run();
        click(&mut h, Role::Button, "Добавить");
        assert_eq!(h.state().tasks().on(today).len(), 1);
        assert_eq!(h.state().tasks().on(today)[0].title, "Созвон");
        assert!(has(&h, "14:30") && has(&h, "Созвон"));
        // пустое название не добавляется
        click(&mut h, Role::Button, "Добавить");
        assert_eq!(h.state().tasks().tasks.len(), 1);
        click(&mut h, Role::CheckBox, "Созвон");
        assert!(h.state().tasks().tasks[0].done);
        click(&mut h, Role::Button, "Удалить");
        assert!(h.state().tasks().tasks.is_empty());
        // месяцы вперёд и назад, «Сегодня» возвращает
        click(&mut h, Role::Button, "Вперёд");
        let next = today.with_day(1).unwrap().checked_add_months(chrono::Months::new(1)).unwrap();
        assert!(has(&h, &fmt::month_title(next.year(), next.month0() as usize)));
        click(&mut h, Role::Button, "Назад");
        click(&mut h, Role::Button, "Назад");
        click(&mut h, Role::Button, "Сегодня");
        assert!(has(&h, &fmt::month_title(today.year(), today.month0() as usize)));
        // щелчок по дню соседнего месяца переключает месяц
        let first = today.with_day(1).unwrap();
        let before = first - chrono::Days::new(1);
        let start = first - chrono::Days::new(first.weekday().num_days_from_monday() as u64);
        let day = if start < first { start } else { first.checked_add_months(chrono::Months::new(1)).unwrap() + chrono::Days::new(0) };
        let label = fmt::long_date(&day);
        if h.query_all_by_label(&label).next().is_some() {
            click(&mut h, Role::Button, &label);
            assert!(has(&h, &fmt::month_title(day.year(), day.month0() as usize)));
        }
        let _ = before;
    }

    fn cal(h: &egui_kittest::Harness<'_, App>) -> (calendar::Mode, NaiveDate, Option<calendar::Picker>) {
        let c = h.state().planner_cal().expect("календарь создан");
        (c.mode, c.shown(), c.picker)
    }

    #[test]
    fn calendar_modes_and_pickers() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("calendar");
        let today = chrono::Local::now().date_naive();
        // режим «Год»: двенадцать месяцев, щелчок по месяцу — назад в «Месяц»
        click(&mut h, Role::Button, "Год");
        h.run();
        assert_eq!(h.state().cfg.planner_view, "year");
        for m0 in 0..12 {
            assert!(has(&h, &fmt::month_title(today.year(), m0)), "нет месяца {m0}");
        }
        assert!(!has(&h, "Новая задача"), "в режиме «Год» задачи дня уходят");
        click(&mut h, Role::Button, &fmt::month_title(today.year(), 2));
        h.run();
        let (mode, shown, _) = cal(&h);
        assert_eq!((mode, shown.month(), shown.year()), (calendar::Mode::Month, 3, today.year()));
        assert!(has(&h, "Новая задача"));
        // пикер месяца
        click(&mut h, Role::Button, &fmt::month_title(today.year(), 2));
        assert_eq!(cal(&h).2, Some(calendar::Picker::Month));
        click(&mut h, Role::Button, "Октябрь");
        assert_eq!((cal(&h).1.month(), cal(&h).2), (10, None));
        // пикер года: листание десятилетий, выбор года
        click(&mut h, Role::Button, "Выбрать год");
        assert_eq!(cal(&h).2, Some(calendar::Picker::Year));
        click(&mut h, Role::Button, "Вперёд");
        let y = today.year() - today.year().rem_euclid(10) + 13;
        click(&mut h, Role::Button, &y.to_string());
        assert_eq!((cal(&h).1.year(), cal(&h).1.month(), cal(&h).2), (y, 10, None));
        // неделя: семь дней, стрелки листают по неделе; «Сегодня» возвращает
        click(&mut h, Role::Button, "Неделя");
        click(&mut h, Role::Button, "Сегодня");
        let ws = calendar::week_start(today);
        for i in 0..7 {
            assert!(has(&h, &fmt::long_date(&(ws + chrono::Days::new(i)))));
        }
        click(&mut h, Role::Button, "Вперёд");
        assert!(has(&h, &fmt::long_date(&(ws + chrono::Days::new(7)))));
        let day = ws + chrono::Days::new(9);
        click(&mut h, Role::Button, &fmt::long_date(&day));
        assert_eq!(h.state().planner_cal().unwrap().selected, day);
        // день недели раскрывается и сворачивается повторным щелчком
        assert_eq!(h.state().planner_cal().unwrap().open, Some(day));
        click(&mut h, Role::Button, &fmt::long_date(&day));
        assert_eq!(h.state().planner_cal().unwrap().open, None);
        assert_eq!(h.state().cfg.planner_view, "week");
    }

    #[test]
    fn crowded_days_scroll_in_the_week() {
        let _l = crate::i18n::lock_lang("ru");
        let mut app = testkit::app();
        let today = chrono::Local::now().date_naive();
        for i in 0..50 {
            app.tasks_mut().add(today, &format!("Дело {i} {:02}:{:02}", 8 + i / 6, (i % 6) * 10));
        }
        app.cfg.planner_tab = "calendar".into();
        app.cfg.planner_view = "week".into();
        let mut h = harness(app, |ui, app| {
            let mut open = true;
            show(ui.ctx(), app, &mut open);
        });
        h.run();
        assert_eq!(h.state().planner_cal().unwrap().open, Some(today));
        // колесо над списком раскрытого дня прокручивает его, но не дальше конца
        let day = h.get_by_role_and_label(Role::Button, &fmt::long_date(&today)).rect();
        let at = egui::pos2(day.center().x, day.max.y - 20.0);
        h.hover_at(at);
        for _ in 0..40 {
            h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -120.0), modifiers: egui::Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
            h.run();
        }
        let s = h.state().planner_cal().unwrap().scroll;
        assert!(s > 0.0 && s <= 50.0 * 21.0, "прокрутка {s}");
        // в месяце тот же день — с тремя точками; просто рисуется без паники
        click(&mut h, Role::Button, "Месяц");
    }

    #[test]
    fn pomodoro_buttons_drive_the_timer() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("pomodoro");
        assert!(has(&h, "25:00 · Готов к фокусу"));
        click(&mut h, Role::Button, "Старт");
        assert!(h.state().pomo().state.running);
        click(&mut h, Role::Button, "Пауза");
        assert!(!h.state().pomo().state.running);
        click(&mut h, Role::Button, "Продолжить");
        click(&mut h, Role::Button, "Пропустить");
        assert!(h.state().pomo().state.phase.is_break());
        click(&mut h, Role::Button, "Сброс");
        assert_eq!(h.state().pomo().state.phase, Phase::Idle);
        click(&mut h, Role::CheckBox, "Перерыв начинается сам");
        assert!(!h.state().cfg.pomodoro.auto_start_breaks);
        assert!(has_text(&h, "До длинного перерыва: 0 / 4"));
    }

    #[test]
    fn zones_add_rename_and_remove() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("zones");
        assert!(has_text(&h, "Время Windows ("));
        h.get_by_role_and_label(Role::TextInput, "Добавить город").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Добавить город").type_text("Токио");
        h.run();
        let tokyo = h.query_all_by_label_contains("Токио — UTC+9").next().map(|n| n.accesskit_node().label().unwrap_or_default()).expect("поиск нашёл Токио");
        click(&mut h, Role::Button, &tokyo);
        assert!(h.state().cfg.clocks.zones.iter().any(|z| z.time_zone == "Asia/Tokyo"));
        click(&mut h, Role::RadioButton, "Сделать главным: Токио");
        assert_eq!(h.state().cfg.clocks.active_id, "z-asia-tokyo");
        // убрать главный — главным становится первый
        let n = h.state().cfg.clocks.zones.len();
        testkit::click_nth(&mut h, Role::Button, "Удалить", n - 1);
        assert_eq!(h.state().cfg.clocks.active_id, h.state().cfg.clocks.zones[0].id);
        // без «Времени Windows» появляется кнопка его вернуть
        testkit::click_nth(&mut h, Role::Button, "Удалить", 0);
        click(&mut h, Role::Button, "Время Windows");
        assert!(h.state().cfg.clocks.zones.iter().any(zones::is_local));
    }

    #[test]
    fn notice_cards_report_actions() {
        let _l = crate::i18n::lock_lang("ru");
        let m3 = M3::build("#3F51B5", true);
        let notices = vec![
            Notice { kind: NoticeKind::Task(7), title: "Созвон".into(), text: "Сегодня в 14:30".into(), at: std::time::Instant::now() },
            Notice { kind: NoticeKind::Update("9.9.9".into()), title: "Windows Monitoring System 9.9.9".into(), text: "".into(), at: std::time::Instant::now() },
            Notice { kind: NoticeKind::Sensors, title: "Нет датчиков".into(), text: "".into(), at: std::time::Instant::now() },
            Notice { kind: NoticeKind::Pomo, title: "Фокус завершён".into(), text: "".into(), at: std::time::Instant::now() },
        ];
        let size = notify_size(notices.len());
        assert_eq!(size.x, CARD_W + PAD * 2.0);
        let mut got: Vec<String> = vec![];
        for (label, n) in [("Готово", 0), ("Отложить на 10 минут", 0), ("Что нового", 0), ("Пропустить версию", 0), ("Как подключить", 0), ("Не сейчас", 0), ("Закрыть", 3)] {
            let action = std::cell::Cell::new(None);
            let mut h = egui_kittest::Harness::builder().with_size(size).allow_missing_glyphs().build_ui(|ui| {
                if let Some(a) = notify_ui(ui, &m3, &notices) {
                    action.set(Some(match a {
                        NoticeAction::Dismiss(i) => format!("dismiss {i}"),
                        NoticeAction::Done(i) => format!("done {i}"),
                        NoticeAction::Snooze(i) => format!("snooze {i}"),
                        NoticeAction::OpenUpdate(i) => format!("open {i}"),
                        NoticeAction::SkipUpdate(i) => format!("skip {i}"),
                        NoticeAction::GetSensors(i) => format!("sensors {i}"),
                    }));
                }
            });
            h.run();
            h.get_all_by_role_and_label(Role::Button, label).nth(n).unwrap_or_else(|| panic!("нет «{label}»")).click();
            h.run();
            got.push(action.take().unwrap_or_default());
        }
        assert_eq!(got, ["done 0", "snooze 0", "open 1", "skip 1", "sensors 2", "dismiss 2", "dismiss 3"]);
    }
}

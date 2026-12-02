//! Окно «Планировщик» (immediate viewport внутри `App::ui`): календарь с задачами дня, Pomodoro
//! и мировые часы. И здесь же — карточки напоминаний в правом нижнем углу рабочей области.
//!
//! Перенесено из версии на Tauri в урезанном виде: без подписок .ics, производственного
//! календаря, разбора задач на естественном языке, фоновых звуков и своих профилей Pomodoro.
use crate::app::App;
use crate::config::ClockZone;
use crate::fonts::ui_bold;
use crate::format as fmt;
use crate::i18n::t;
use crate::pomodoro::{self, Phase};
use crate::theme::{alpha, M3};
use crate::zones;
use chrono::{Datelike, NaiveDate, Utc};
use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, ViewportBuilder, ViewportId};

pub const TABS: [&str; 3] = ["calendar", "pomodoro", "zones"];
pub const NOTIFY_TITLE: &str = "Material HUD notify";

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("planner")
}

/// Состояние окна, которое не хранится в конфиге.
#[derive(Default)]
pub struct PlannerUi {
    /// Первый день показанного месяца и выбранный день; `None` — сегодня.
    month: Option<NaiveDate>,
    selected: Option<NaiveDate>,
    new_task: String,
    zone_query: String,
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
            NoticeKind::Sensors => vec![(t("Скачать LibreHardwareMonitor"), 4)],
            NoticeKind::Pomo => vec![],
        };
        {
            let mut x = r.min.x + 24.0;
            for (label, act) in buttons {
                let w = p.layout_no_wrap(label.clone(), FontId::proportional(12.5), Color32::WHITE).size().x + 24.0;
                let b = Rect::from_min_size(pos2(x, r.max.y - 38.0), vec2(w, 28.0));
                let resp = ui.interact(b, ui.scope_id().with(("b", i, act)), Sense::click());
                p.rect_stroke(b, CornerRadius::same(14), Stroke::new(1.0, if resp.hovered() { m3.primary } else { m3.outline }), StrokeKind::Inside);
                p.text(b.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), m3.on_surface);
                if resp.clicked() {
                    action = Some(match act {
                        0 => NoticeAction::Done(i),
                        1 => NoticeAction::Snooze(i),
                        2 => NoticeAction::OpenUpdate(i),
                        4 => NoticeAction::GetSensors(i),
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
    let selected = *st.selected.get_or_insert(today);
    let month = *st.month.get_or_insert(today.with_day(1).unwrap_or(today));
    ui.horizontal_top(|ui| {
        // месяц
        ui.vertical(|ui| {
            ui.set_width(7.0 * 46.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(fmt::month_title(month.year(), month.month0() as usize)).size(16.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("›").clicked() {
                        st.month = month.checked_add_months(chrono::Months::new(1));
                    }
                    if ui.button(t("Сегодня")).clicked() {
                        st.month = today.with_day(1);
                        st.selected = Some(today);
                    }
                    if ui.button("‹").clicked() {
                        st.month = month.checked_sub_months(chrono::Months::new(1));
                    }
                });
            });
            ui.add_space(4.0);
            let (cw, ch) = (46.0, 40.0);
            let (head, _) = ui.allocate_exact_size(vec2(7.0 * cw, 22.0), Sense::hover());
            for (i, wd) in fmt::weekdays_short().iter().enumerate() {
                ui.painter().text(pos2(head.min.x + (i as f32 + 0.5) * cw, head.center().y), Align2::CENTER_CENTER, wd, FontId::proportional(12.0), m3.on_surface_variant);
            }
            let start = month - chrono::Days::new(month.weekday().num_days_from_monday() as u64);
            let (grid, _) = ui.allocate_exact_size(vec2(7.0 * cw, 6.0 * ch), Sense::hover());
            // всегда шесть недель: высота окна не зависит от месяца
            for i in 0..42u64 {
                let d = start + chrono::Days::new(i);
                let cell = Rect::from_min_size(grid.min + vec2((i % 7) as f32 * cw, (i / 7) as f32 * ch), vec2(cw, ch));
                let resp = ui.interact(cell, ui.scope_id().with(("day", i)), Sense::click());
                let c = cell.center();
                let p = ui.painter();
                let color = if d == today {
                    p.circle_filled(c, 15.0, m3.primary);
                    m3.on_primary
                } else if d.month() == month.month() {
                    m3.on_surface
                } else {
                    alpha(m3.on_surface_variant, 0.5)
                };
                if d == selected && d != today {
                    p.circle_stroke(c, 15.0, Stroke::new(1.5, m3.primary));
                } else if resp.hovered() && d != today {
                    p.circle_filled(c, 15.0, alpha(m3.on_surface, 0.08));
                }
                p.text(c, Align2::CENTER_CENTER, d.day(), FontId::proportional(13.0), color);
                if app.tasks().has_open(d) {
                    p.circle_filled(c + vec2(0.0, 13.0), 1.8, if d == today { m3.on_primary } else { m3.tertiary });
                }
                if resp.clicked() {
                    st.selected = Some(d);
                    if d.month() != month.month() {
                        st.month = d.with_day(1);
                    }
                }
            }
        });
        ui.add_space(20.0);
        // задачи выбранного дня
        ui.vertical(|ui| {
            let date = chrono::NaiveDateTime::new(selected, chrono::NaiveTime::MIN);
            ui.label(RichText::new(fmt::long_date(&date)).size(16.0).strong());
            ui.add_space(4.0);
            let mut submit = false;
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut st.new_task).hint_text(t("Новая задача, время можно в конце: «Созвон 14:30»")).desired_width(ui.available_width() - 100.0));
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
                        if ui.checkbox(&mut d, "").changed() {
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
                            if ui.small_button("×").on_hover_text(t("Удалить")).clicked() {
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
            let (rect, _) = ui.allocate_exact_size(vec2(260.0, 220.0), Sense::hover());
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
            p.text(c - vec2(0.0, 8.0), Align2::CENTER_CENTER, pomodoro::clock(pomodoro::display_ms(&s, &app.cfg.pomodoro, now)), FontId::proportional(40.0), m3.on_surface);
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
        ui.horizontal(|ui| {
            ui.radio_value(&mut clocks.active_id, z.id.clone(), "").on_hover_text(t("Сделать главным"));
            ui.add_sized(vec2(64.0, 22.0), egui::Label::new(RichText::new(fmt::time_text(&zt.wall, hour12, false)).size(16.0).strong()));
            ui.add_sized(vec2(60.0, 22.0), egui::Label::new(RichText::new(&zt.code).color(m3.on_surface_variant)));
            ui.add_sized(vec2(190.0, 22.0), egui::Label::new(if zones::is_local(z) { format!("{} ({})", t("Время Windows"), fmt::utc_offset_code(zt.offset_min)) } else { format!("{} ({})", zones::city_name(&z.time_zone), fmt::utc_offset_code(zt.offset_min)) }).truncate().halign(egui::Align::LEFT));
            let diff = zt.offset_min - base.offset_min;
            let day = zones::day_text(&zt, &base);
            let note = if diff == 0 && day.is_empty() { String::new() } else if day.is_empty() { zones::diff_text(diff) } else { format!("{} · {day}", zones::diff_text(diff)) };
            ui.add_sized(vec2(110.0, 22.0), egui::Label::new(RichText::new(note).color(m3.on_surface_variant)).halign(egui::Align::LEFT));
            ui.add(egui::TextEdit::singleline(&mut z.label).hint_text(t("Своё название")).desired_width(120.0));
            if ui.add_enabled(count > 1, egui::Button::new("×").small()).on_hover_text(t("Удалить")).clicked() {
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
    ui.label(RichText::new(t("Добавить город")).strong());
    ui.add(egui::TextEdit::singleline(&mut st.zone_query).hint_text(t("Город или пояс: Токио, Berlin, America/…")).desired_width(320.0));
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
    let builder = ViewportBuilder::default().with_title(t("Планировщик — Material HUD")).with_inner_size([780.0, 500.0]).with_min_inner_size([700.0, 460.0]);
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

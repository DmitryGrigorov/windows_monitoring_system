//! All rows share a UTC instant. A local day can contain 23 or 25 hours.
use super::*;
use crate::config::{Block, WorkDay};
use chrono::{DateTime, Duration, Local, TimeZone};

#[derive(Default)]
pub(super) struct Comparison {
    pub(super) instant: Option<DateTime<Utc>>,
    adding: bool,
    editing: Option<String>,
}

fn from_wall(zone: &str, wall: NaiveDateTime) -> Option<DateTime<Utc>> {
    let tz = zone.parse::<chrono_tz::Tz>().ok();
    // At a missing local time advance to the first real minute. A repeated hour
    // can also be selected explicitly by using the second segment of the scale.
    for delta in 0..=180 {
        let w = wall.checked_add_signed(Duration::minutes(delta))?;
        let time = match tz {
            Some(tz) => tz.from_local_datetime(&w).earliest().map(|d| d.with_timezone(&Utc)),
            None => Local.from_local_datetime(&w).earliest().map(|d| d.with_timezone(&Utc)),
        };
        if time.is_some() {
            return time;
        }
    }
    None
}

struct Day {
    start: DateTime<Utc>,
    minutes: i64,
    selected: DateTime<Utc>,
}

impl Day {
    fn new(zone: &str, wall: NaiveDateTime, selected: DateTime<Utc>) -> Self {
        let midnight = wall.date().and_time(NaiveTime::MIN);
        let start = from_wall(zone, midnight).unwrap_or(selected);
        let end = from_wall(zone, midnight + Duration::days(1)).unwrap_or(start + Duration::days(1));
        Self {
            start,
            minutes: (end - start).num_minutes().max(1),
            selected,
        }
    }
    fn pick(&self, x: f32) -> DateTime<Utc> {
        let minute = (x.clamp(0., 1.) * self.minutes as f32 / 15.).floor() as i64 * 15;
        self.start + Duration::minutes(minute.min((self.minutes - 1) / 15 * 15))
    }
}
fn offset(m: i32) -> String {
    format!("UTC{}{:02}:{:02}", if m < 0 { "−" } else { "+" }, m.abs() / 60, m.abs() % 60)
}
fn frame(m: &M3, active: bool) -> egui::Frame {
    egui::Frame::new()
        .corner_radius(16)
        .fill(m.surface_container_low)
        .stroke(Stroke::new(1., if active { m.primary } else { m.outline_variant }))
        .inner_margin(15)
}
fn pair(ui: &mut Ui, a: &mut u32, b: &mut u32, names: [&str; 2], span: u32) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(t(names[0])).size(12.));
            let before = *a;
            minute_combo(ui, "start", names[0], a, 0, 1440 - span);
            if before != *a {
                *b = (*b).max(*a + span);
            }
        });
        ui.add_space(8.);
        ui.vertical(|ui| {
            ui.label(RichText::new(t(names[1])).size(12.));
            let earliest = (*a + span).min(1440);
            minute_combo(ui, "end", names[1], b, earliest, 1440);
        });
    });
}

fn schedule(ui: &mut Ui, w: &mut WorkDay, date: NaiveDate, m: &M3) {
    ui.label(RichText::new(t("Рабочий день")).size(18.).strong());
    ui.add_space(8.);
    ui.push_id("work", |ui| pair(ui, &mut w.start, &mut w.end, ["Начало", "Конец"], 30));
    ui.add_space(10.);
    let lunch = w.blocks.iter().position(|b| b.title == "Обед" || b.title == "Lunch");
    let mut enabled = lunch.is_some_and(|k| !w.blocks[k].disabled);
    if ui.checkbox(&mut enabled, t("Обед")).changed() {
        if let Some(k) = lunch {
            w.blocks[k].disabled = !enabled;
        } else if enabled {
            w.blocks.push(Block::lunch(780, 840));
        }
    }
    if let Some(b) = lunch.and_then(|k| w.blocks.get_mut(k)).filter(|b| !b.disabled) {
        ui.push_id("lunch", |ui| {
            pair(ui, &mut b.start, &mut b.end, ["Начало обеда", "Конец обеда"], 15)
        });
    }
    ui.add_space(12.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
    ui.painter().rect_filled(r, 3., m.surface_container_highest);
    let at = |min: u32| r.left() + r.width() * min as f32 / 1440.;
    let mut total = 0;
    let mut start = None;
    let blocks: Vec<_> = w.blocks.iter().filter(|b| b.on(date)).collect();
    for minute in w.start..=w.end {
        if minute < w.end && !blocks.iter().any(|b| b.start <= minute && minute < b.end) {
            start.get_or_insert(minute);
            total += 1;
        } else if let Some(a) = start.take() {
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(at(a), r.top()), pos2(at(minute), r.bottom())),
                3.,
                m.primary,
            );
        }
    }
    ui.add_space(6.);
    ui.label(
        RichText::new(format!(
            "{}  ·  {} {} {:02} {}",
            t("Рабочее время"),
            total / 60,
            t("ч"),
            total % 60,
            t("мин")
        ))
        .size(12.5)
        .color(m.on_surface_variant),
    );
}
fn sidebar(ui: &mut Ui, work: &mut WorkDay, state: &mut Comparison, base: &zones::ZoneTime, m: &M3) {
    frame(m, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t("Время сравнения")).size(18.).strong());
        ui.add_space(9.);
        let wall = base.wall;
        ui.horizontal(|ui| {
            if ui.button("‹").on_hover_text(t("Назад")).clicked() {
                state.instant = from_wall(agenda::work_zone(work), wall - Duration::days(1));
            }
            ui.label(RichText::new(fmt::long_date(&wall)).size(12.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("›").on_hover_text(t("Вперёд")).clicked() {
                    state.instant = from_wall(agenda::work_zone(work), wall + Duration::days(1));
                }
            });
        });
        ui.add_space(9.);
        ui.horizontal(|ui| {
            let text = RichText::new(fmt::time_text(&wall, false, false))
                .size(28.)
                .strong()
                .color(m.primary);
            let picker = egui::ComboBox::from_id_salt("comparison-time")
                .selected_text(text)
                .width(119.)
                .height(260.)
                .show_ui(ui, |ui| {
                    for minute in (0..1440).step_by(15) {
                        let time = NaiveTime::from_hms_opt(minute / 60, minute % 60, 0).unwrap();
                        if ui
                            .selectable_label(
                                wall.time().hour() == time.hour() && wall.minute() == time.minute(),
                                fmt::time_text(&time, false, false),
                            )
                            .clicked()
                        {
                            state.instant = from_wall(agenda::work_zone(work), wall.date().and_time(time));
                        }
                    }
                });
            picker.response.widget_info(||egui::WidgetInfo::labeled(egui::Role::ComboBox,true,t("Время сравнения")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Сейчас")).clicked() {
                    state.instant = None;
                }
            });
        });
        ui.add_space(6.);
        ui.add(
            egui::Label::new(
                RichText::new(format!("{}  ·  {}", base.name, offset(base.offset_min)))
                    .color(m.on_surface_variant)
                    .size(12.5),
            )
            .truncate(),
        );
    });
    ui.add_space(10.);
    frame(m, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        schedule(ui, work, base.wall.date(), m);
    });
    ui.add_space(10.);
    ui.label(
        RichText::new(t("Смена рабочего пояса не переносит встречи."))
            .size(12.)
            .color(m.on_surface_variant),
    );
}

fn dial(ui: &mut Ui, wall: NaiveDateTime, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
    let p = ui.painter();
    let o = r.center();
    p.circle(o, 21., alpha(color, 0.12), Stroke::new(1., alpha(color, 0.7)));
    let dir = |turn: f32| egui::Vec2::angled((turn - 0.25) * std::f32::consts::TAU);
    for hour in 0..12 {
        p.circle_filled(o + dir(hour as f32 / 12.) * 17., 1.15, color);
    }
    let minute = wall.minute() as f32 / 60.;
    p.line_segment([o, o + dir(minute) * 14.], Stroke::new(1.6, color));
    p.line_segment([o, o + dir((wall.hour() as f32 + minute) / 12.) * 10.], Stroke::new(2.6, color));
    p.circle_filled(o, 2., color);
}

fn tones(m: &M3) -> [Color32; 2] {
    if m.dark {
        [Color32::from_rgb(255, 195, 105), Color32::from_rgb(163, 181, 255)]
    } else {
        [Color32::from_rgb(150, 83, 0), Color32::from_rgb(60, 77, 164)]
    }
}
fn scale(ui: &mut Ui, z: &ClockZone, day: &Day, m: &M3) -> Option<DateTime<Utc>> {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click_and_drag());
    let colors = tones(m);
    let p = ui.painter();
    let x = |minute: i64| r.left() + r.width() * minute as f32 / day.minutes as f32;
    let selected = (day.selected - day.start).num_minutes().clamp(0, day.minutes - 1);
    let tz = z.time_zone.parse::<chrono_tz::Tz>().ok();
    let local = |v: DateTime<Utc>| match tz {
        Some(tz) => v.with_timezone(&tz).naive_local(),
        None => v.with_timezone(&Local).naive_local(),
    };
    for minute in (0..day.minutes).step_by(60) {
        let wall = local(day.start + Duration::minutes(minute));
        let color = colors[(!zones::daylight(&wall)) as usize];
        let active = (minute..minute + 60).contains(&selected);
        let segment = Rect::from_min_max(
            pos2(x(minute) + 1., r.top() + 7.),
            pos2(x((minute + 60).min(day.minutes)) - 1., r.top() + 21.),
        );
        p.rect_filled(segment, 4., if active { m.primary } else { alpha(color, 0.36) });
        if minute % 180 == 0 && segment.left() < r.right() - 31. {
            let time = if wall.minute() == 0 {
                format!("{:02}", wall.hour())
            } else {
                fmt::time_text(&wall, false, false)
            };
            p.text(
                pos2(segment.left(), r.top() + 27.),
                Align2::LEFT_TOP,
                time,
                FontId::proportional(11.5),
                m.on_surface_variant,
            );
        }
    }
    let marker = pos2(x(selected), r.top() + 4.);
    p.circle_filled(marker, 3., m.primary);
    p.line_segment([marker, marker + vec2(0., 21.)], Stroke::new(1.6, m.primary));
    let pick = |pos: egui::Pos2| day.pick((pos.x - r.left()) / r.width());
    if let Some(pos) = resp.hover_pos() {
        resp.clone().on_hover_text(fmt::time_text(&local(pick(pos)), false, false));
    }
    if resp.clicked() || resp.dragged() {
        resp.interact_pointer_pos().map(pick)
    } else {
        None
    }
}

fn icon(ui: &mut Ui, glyph: char, key: &str, enabled: bool) -> bool {
    let label = t(key);
    let r = ui
        .add_enabled(
            enabled,
            egui::Button::new(RichText::new(glyph).font(FontId::new(15., crate::fonts::icons()))).frame(false),
        )
        .on_hover_text(&label);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
    r.clicked()
}

fn search(ui: &mut Ui, clocks: &mut crate::config::Clocks, query: &mut String, instant: DateTime<Utc>) -> bool {
    let mut add = None;
    ui.horizontal(|ui| {
        let name = t("Добавить город");
        let r = ui.add(
            egui::TextEdit::singleline(query)
                .desired_width(300.)
                .hint_text(t("Город или пояс: Токио, Berlin, America/…")),
        );
        r.widget_info(|| {
            let mut i = egui::WidgetInfo::text_edit(true, "", query.as_str(), &name);
            i.label = Some(name.clone());
            i
        });
        if !clocks.zones.iter().any(zones::is_local) && ui.button(t("Время Windows")).clicked() {
            add = Some(ClockZone::local());
        }
    });
    if !query.trim().is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("city-results")
            .max_height(155.)
            .show(ui, |ui| {
                let found = zones::search(query, instant, 12);
                if found.is_empty() {
                    ui.label(t("Ничего не найдено"));
                }
                for (tz, name, off) in found {
                    let known = clocks.zones.iter().any(|z| z.time_zone == tz);
                    if ui
                        .add_enabled(
                            !known,
                            egui::Button::new(format!("{name} — {} ({tz})", fmt::utc_offset_code(off))).frame(false),
                        )
                        .clicked()
                    {
                        add = Some(ClockZone {
                            id: format!("z-{}", tz.to_lowercase().replace('/', "-")),
                            time_zone: tz,
                            label: String::new(),
                        });
                    }
                }
            });
    }
    if let Some(z) = add {
        clocks.zones.push(z);
        query.clear();
        return true;
    }
    ui.add_space(10.);
    false
}

pub(super) fn show(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m: &M3) {
    let state = &mut st.compare;
    let instant = state.instant.unwrap_or_else(Utc::now);
    let work = &mut app.cfg.work_day;
    let work_id = agenda::work_zone(work).to_string();
    let base = zones::at(
        &ClockZone {
            id: String::new(),
            time_zone: work_id.clone(),
            label: String::new(),
        },
        instant,
    );
    let day = Day::new(&work_id, base.wall, instant);
    let clocks = &mut app.cfg.clocks;
    let side = (ui.available_width() * 0.25).clamp(253., 312.);
    let height = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(side, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("comparison-side")
                .auto_shrink([false, false])
                .show(ui, |ui| sidebar(ui, work, state, &base, m));
        });
        ui.add_space(12.);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Мои города")).strong().size(22.));
                ui.label(RichText::new(clocks.zones.len().to_string()).size(16.).color(m.primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(format!("+ {}", t("Добавить город"))).color(m.on_primary).strong())
                                .fill(m.primary),
                        )
                        .clicked()
                    {
                        state.adding = !state.adding;
                    }
                });
            });
            ui.add_space(8.);
            let [sun, night] = tones(m);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(t("Выберите время на любой шкале"))
                        .size(12.5)
                        .color(m.on_surface_variant),
                );
                ui.colored_label(sun, format!("• {}", t("День||пояс")));
                ui.colored_label(night, format!("• {}", t("Ночь")));
            });
            ui.add_space(12.);
            if state.adding && search(ui, clocks, &mut st.zone_query, instant) {
                state.adding = false;
            }
            let count = clocks.zones.len();
            let mut remove = None;
            egui::ScrollArea::vertical()
                .id_salt("cities")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for z in &mut clocks.zones {
                        let city = zones::at(z, instant);
                        let active = z.time_zone == work_id;
                        ui.push_id(z.id.clone(), |ui| {
                            frame(m, active).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let width = ui.available_width();
                                let compact = width < 690.;
                                ui.allocate_ui_with_layout(vec2(width, 50.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    dial(ui, city.wall, if zones::daylight(&city.wall) { sun } else { night });
                                    ui.allocate_ui_with_layout(
                                        vec2((width * 0.49 - 68.).max(142.), 47.),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.spacing_mut().item_spacing.y = 4.;
                                            ui.add(egui::Label::new(RichText::new(&city.name).size(18.).strong()).truncate())
                                                .on_hover_text(&z.time_zone);
                                            let diff = if active {
                                                String::new()
                                            } else {
                                                format!("{}  ·  ", zones::diff_text(city.offset_min - base.offset_min))
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("{diff}{}", offset(city.offset_min)))
                                                        .size(12.)
                                                        .color(m.on_surface_variant),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                    ui.allocate_ui_with_layout(
                                        vec2(if app.cfg.taskbar.hour12 { 120. } else { 105. }, 48.),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.;
                                            ui.label(
                                                RichText::new(fmt::time_text(&city.wall, app.cfg.taskbar.hour12, false))
                                                    .size(21.)
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(fmt::date_text(&city.wall, false))
                                                    .size(12.)
                                                    .color(m.on_surface_variant),
                                            );
                                        },
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = if compact { 3. } else { 9. };
                                        if icon(ui, '\u{E74D}', "Удалить", count > 1) {
                                            remove = Some(z.id.clone());
                                        }
                                        if icon(ui, '\u{E70F}', "Переименовать", true) {
                                            state.editing = if state.editing.as_ref() == Some(&z.id) {
                                                None
                                            } else {
                                                Some(z.id.clone())
                                            };
                                        }
                                        let main = ui
                                            .radio_value(&mut clocks.active_id, z.id.clone(), "")
                                            .on_hover_text(t("Показывать на панели задач"));
                                        main.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::RadioButton,
                                                true,
                                                clocks.active_id == z.id,
                                                format!("{}: {}", t("Сделать главным"), city.name),
                                            )
                                        });
                                        if active {
                                            ui.label(
                                                RichText::new(t(if compact { "Рабочий" } else { "Рабочий пояс" }))
                                                    .color(m.primary)
                                                    .size(12.)
                                                    .strong(),
                                            );
                                        } else if ui
                                            .button(
                                                RichText::new(t(if compact {
                                                    "Выбрать"
                                                } else {
                                                    "Сделать рабочим"
                                                }))
                                                .size(12.),
                                            )
                                            .on_hover_text(t("Сделать рабочим"))
                                            .clicked()
                                        {
                                            work.zone = z.time_zone.clone();
                                        }
                                    });
                                });
                                if state.editing.as_ref() == Some(&z.id) {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(&z.time_zone);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut z.label)
                                                .hint_text(t("Своё название"))
                                                .desired_width(160.),
                                        );
                                        if ui.button(t("Сохранить")).clicked() {
                                            state.editing = None;
                                        }
                                    });
                                }
                                ui.add_space(10.);
                                if let Some(picked) = scale(ui, z, &day, m) {
                                    state.instant = Some(picked);
                                }
                            });
                        });
                    }
                });
            if let Some(id) = remove {
                clocks.zones.retain(|z| z.id != id);
                if clocks.active_id == id {
                    clocks.active_id = clocks.zones[0].id.clone();
                }
                if state.editing.as_ref() == Some(&id) {
                    state.editing = None;
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_instant_includes_dst_and_fractional_offsets() {
        for (month, d, hours) in [(3, 29, 23), (10, 25, 25)] {
            let wall = NaiveDate::from_ymd_opt(2026, month, d).unwrap().and_hms_opt(12, 0, 0).unwrap();
            let at = from_wall("Europe/Berlin", wall).unwrap();
            let day = Day::new("Europe/Berlin", wall, at);
            assert_eq!(day.minutes, 60 * hours);
            assert_eq!(day.pick(1.), day.start + Duration::minutes(day.minutes - 15));
        }
        let wall = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap().and_hms_opt(10, 0, 0).unwrap();
        let at = from_wall("Europe/Moscow", wall).unwrap();
        assert_eq!(at.with_timezone(&chrono_tz::Europe::Helsinki).hour(), 9);
        assert_eq!(at.with_timezone(&chrono_tz::Asia::Kolkata).minute(), 30);
    }
}

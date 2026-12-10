//! Окно «Планировщик» (immediate viewport внутри `App::ui`): календарь с задачами дня, Pomodoro
//! и мировые часы. И здесь же — карточки напоминаний в правом нижнем углу рабочей области.
//!
//! Перенесено из версии на Tauri в урезанном виде: без подписок .ics, производственного
//! календаря, разбора задач на естественном языке, фоновых звуков и своих профилей Pomodoro.
use crate::agenda::{self, Draft, Intent, Issue, Slot};
use crate::app::App;
use crate::calendar::{self, Calendar};
use crate::config::ClockZone;
use crate::fonts::ui_bold;
use crate::format as fmt;
use crate::i18n::t;
use crate::pomodoro::{self, Phase};
use crate::theme::{alpha, M3};
use crate::zones;
use crate::tasks::{Kind, Priority, Status, Task};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui};

pub const TABS: [&str; 4] = ["calendar", "board", "pomodoro", "zones"];
pub const NOTIFY_TITLE: &str = "Material HUD notify";

/// Состояние окна, которое не хранится в конфиге.
#[derive(Default)]
pub struct PlannerUi {
    /// Календарь (создаётся при первом показе: нужен сегодняшний день и режим из конфига).
    cal: Option<Calendar>,
    new_task: String,
    zone_query: String,
    ask_zone: Option<AskZone>,
    pending: Option<Pending>,
    outcome: Option<Outcome>,
    /// Открытая карточка дела (справа от ленты вместо списка).
    edit: Option<Edit>,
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

/* ───────────────────────────── ввод: встречи и задачи ───────────────────────────── */

/// Дело ждёт решения: слот с конфликтом или вне правил рабочего дня.
#[derive(Clone, Debug)]
struct Pending {
    task: Task,
    /// Перенос существующего дела (иначе — новое).
    editing: Option<u64>,
    issues: Vec<Issue>,
    slots: Vec<Slot>,
}

/// Что получилось после ввода — карточка под строкой ввода.
#[derive(Clone, Debug)]
enum Outcome {
    Added(u64),
    Moved(u64),
    Cancelled(Box<Task>),
    Info(String),
}

/// Черновик ждёт выбора рабочего пояса (пояс ещё не задан, а время названо без пояса).
#[derive(Clone, Debug)]
struct AskZone {
    draft: Draft,
    date: NaiveDate,
}

fn now_wall(zone: &str) -> NaiveDateTime {
    agenda::to_wall(chrono::Local::now().naive_local(), zone)
}

/// Черновик → дело: время переводится из названного (или рабочего) пояса в пояс Windows.
fn draft_task(d: &Draft, date: NaiveDate, work: &str) -> Task {
    let date = d.when.date.unwrap_or(date);
    let mut t = Task::new(0, date, None, d.title.clone());
    t.kind = d.kind;
    t.priority = d.priority;
    t.minutes = d.when.duration();
    t.people = d.people.iter().cloned().chain(d.optional.iter().map(|p| format!("{p}?"))).collect();
    t.place = d.place.clone();
    t.agenda = d.agenda.clone();
    t.tentative = d.tentative;
    if let Some(time) = d.when.time {
        let entry = d.when.zone.as_deref().unwrap_or(work);
        let local = agenda::to_local(date.and_time(time), entry);
        t.date = local.date();
        t.time = Some(local.time());
        t.zone = d.when.zone.clone().filter(|z| z != work);
    }
    t
}

/// Дело на слот рабочего пояса.
fn on_slot(task: &Task, slot: Slot, work: &str) -> Task {
    let mut t = task.clone();
    let local = agenda::to_local(slot.start, work);
    t.date = local.date();
    t.time = Some(local.time());
    t.minutes = Some((slot.end - slot.start).num_minutes().max(5) as u32);
    t.reminded = false;
    t.snooze_until = None;
    t
}

/// Проверить слот: без замечаний — сразу в план, иначе — карточка с конфликтом и свободными окнами.
fn place(app: &mut App, st: &mut PlannerUi, task: Task, editing: Option<u64>) {
    let work = agenda::work_zone(&app.cfg.work_day).to_string();
    if let Some(slot) = agenda::wall_slot(&task, &work) {
        let issues = agenda::check(app.tasks(), &app.cfg.work_day, &work, slot, editing, now_wall(&work));
        if !issues.is_empty() {
            let from = slot.start.date().max(now_wall(&work).date());
            let slots = agenda::free_slots(app.tasks(), &app.cfg.work_day, &work, from, task.minutes(), editing, now_wall(&work), 2);
            st.pending = Some(Pending { task, editing, issues, slots });
            st.outcome = None;
            return;
        }
    }
    commit(app, st, task, editing);
}

fn commit(app: &mut App, st: &mut PlannerUi, task: Task, editing: Option<u64>) {
    st.pending = None;
    let id = match editing.and_then(|id| app.tasks_mut().get_mut(id)) {
        Some(t) => {
            let id = t.id;
            *t = task;
            t.id = id;
            if t.status() == Status::Backlog && t.time.is_some() {
                t.set_status(Status::Scheduled);
            }
            st.outcome = Some(Outcome::Moved(id));
            id
        }
        None => {
            let id = app.tasks_mut().push(task);
            st.outcome = Some(Outcome::Added(id));
            id
        }
    };
    let work = agenda::work_zone(&app.cfg.work_day).to_string();
    match st.edit.as_mut() {
        // сохранили из редактора: он закрывается; у изменённого дела карточка «Перенесено» не нужна
        Some(e) if e.saving => {
            if e.id.is_some() {
                st.outcome = None;
            }
            st.edit = None;
        }
        // дело в редакторе перетащили по ленте — его время в редакторе тоже новое
        Some(e) if e.id == Some(id) => {
            if let Some(t) = app.tasks().get(id) {
                let fresh = Edit::of(t, &work);
                (e.date, e.start, e.end) = (fresh.date, fresh.start, fresh.end);
                (e.task.date, e.task.time, e.task.minutes) = (t.date, t.time, t.minutes);
            }
            st.outcome = None;
        }
        _ => {}
    }
}

/// Строка ввода: добавить, отменить, перенести, сменить пояс, сводка. Возвращает день, который показать.
fn submit(app: &mut App, st: &mut PlannerUi, text: &str, date: NaiveDate) -> Option<NaiveDate> {
    let today = chrono::Local::now().date_naive();
    let work = agenda::work_zone(&app.cfg.work_day).to_string();
    st.ask_zone = None;
    match agenda::parse(text, today) {
        Intent::Add(d) => {
            if d.when.time.is_some() && d.when.zone.is_none() && app.cfg.work_day.zone.is_empty() {
                st.ask_zone = Some(AskZone { draft: d, date });
                st.pending = None;
                st.outcome = None;
                return None;
            }
            let t = draft_task(&d, date, &work);
            let day = agenda::day_of(&t, &work);
            place(app, st, t, None);
            return Some(day);
        }
        Intent::Cancel(what) => match agenda::find(app.tasks(), &what, date, &work) {
            Some(id) => {
                let t = app.tasks().get(id).cloned();
                app.tasks_mut().remove(id);
                st.pending = None;
                st.outcome = t.map(|t| Outcome::Cancelled(Box::new(t)));
            }
            None => st.outcome = Some(Outcome::Info(format!("{} «{what}»", t("Не нашёл")))),
        },
        Intent::Move { what, when } => match agenda::find(app.tasks(), &what, date, &work).and_then(|id| app.tasks().get(id).cloned()) {
            Some(old) => {
                let wall = agenda::wall_slot(&old, &work);
                let day = when.date.or(wall.map(|s| s.start.date())).unwrap_or(old.date);
                let mut t = old.clone();
                t.minutes = when.duration().or(old.minutes);
                match when.time.or(wall.map(|s| s.start.time())) {
                    Some(time) => {
                        let entry = when.zone.as_deref().unwrap_or(&work);
                        let local = agenda::to_local(day.and_time(time), entry);
                        t.date = local.date();
                        t.time = Some(local.time());
                        if when.zone.is_some() {
                            t.zone = when.zone.clone().filter(|z| *z != work);
                        }
                    }
                    None => t.date = day,
                }
                t.reminded = false;
                t.snooze_until = None;
                let shown = agenda::day_of(&t, &work);
                place(app, st, t, Some(old.id));
                return Some(shown);
            }
            None => st.outcome = Some(Outcome::Info(format!("{} «{what}»", t("Не нашёл")))),
        },
        Intent::Zone(z) => {
            app.cfg.work_day.zone = z.clone();
            st.outcome = Some(Outcome::Info(format!("{}: {}", t("Рабочий пояс"), agenda::zone_label(&z, chrono::Local::now().naive_local()))));
        }
        Intent::Status(d) => {
            let d = d.unwrap_or(date);
            let dt = NaiveDateTime::new(d, NaiveTime::MIN);
            st.outcome = Some(Outcome::Info(format!("{}: {}", fmt::long_date(&dt), agenda::summary(app.tasks(), &app.cfg.work_day, &work, d))));
            return Some(d);
        }
    }
    None
}

fn input_row(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, date: NaiveDate) -> Option<NaiveDate> {
    let hint = t("Задача или встреча: «Созвон с @Петей завтра 15:00 45 мин по Берлину !high — повестка»");
    let mut submit_now = false;
    ui.horizontal(|ui| {
        let edit = ui.add(egui::TextEdit::singleline(&mut st.new_task).hint_text(&hint).desired_width(ui.available_width() - 100.0));
        edit.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, "", &st.new_task, &hint);
            info.label = Some(t("Новая задача"));
            info
        });
        submit_now = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        submit_now |= ui.button(t("Добавить")).clicked();
        if submit_now {
            edit.request_focus();
        }
    });
    let text = st.new_task.trim().to_string();
    if submit_now && !text.is_empty() {
        st.new_task.clear();
        return submit(app, st, &text, date);
    }
    None
}

fn card_frame(ui: &mut Ui, m3: &M3, accent: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(m3.surface_container)
        .stroke(Stroke::new(1.0, alpha(accent, 0.6)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

/// Строки приглашения: «Тема: …» — подпись приглушена, значение обычным цветом.
fn invite_lines(ui: &mut Ui, m3: &M3, text: &str) {
    for line in text.lines() {
        match line.split_once(": ") {
            Some((k, v)) if !k.starts_with(' ') && !k.starts_with('*') => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new(format!("{k}:")).color(m3.on_surface_variant));
                    ui.label(v);
                });
            }
            _ => {
                ui.label(RichText::new(line.trim_start()).color(if line.starts_with(' ') { m3.on_surface_variant } else { m3.on_surface }));
            }
        }
    }
}

fn copy_ics(ui: &Ui, app: &App, task: &Task) {
    let work = agenda::work_zone(&app.cfg.work_day);
    let tzid = if work == "local" { crate::platform::time_zone_key() } else { work.to_string() };
    let tzid = if tzid.is_empty() { "UTC".to_string() } else { tzid };
    if let Some(text) = agenda::ics(task, work, &tzid, app.cfg.notifications.minutes_before, chrono::Utc::now()) {
        ui.ctx().copy_text(text);
    }
}

/// Подпись регулярного промежутка: «Обед» переводится, свои названия — как есть, пустое — «Занято».
pub fn block_title(title: &str) -> String {
    if title.trim().is_empty() {
        t("Занято")
    } else {
        t(title.trim())
    }
}

fn issue_text(app: &App, i: &Issue) -> String {
    let w = &app.cfg.work_day;
    let work = agenda::work_zone(w);
    let hm = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
    let names = |ids: &[u64]| {
        ids.iter()
            .filter_map(|id| app.tasks().get(*id))
            .map(|t| format!("«{}» {}", t.title, agenda::wall_slot(t, work).map(agenda::span_text).unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match i {
        Issue::Conflict(ids) => format!("{} {} (Busy)", t("Конфликт: пересекается с"), names(ids)),
        Issue::Buffer(ids) => format!("{} {} {} {}", t("Меньше"), w.buffer, t("мин до или после"), names(ids)),
        Issue::OutsideHours => format!("{} ({} – {})", t("Вне рабочих часов"), hm(w.start), hm(w.end)),
        Issue::Blocked(title, a, b) => format!("{} «{}» ({} – {})", t("Попадает на"), block_title(title), hm(*a), hm(*b)),
        Issue::Weekend => t("Выходной день"),
        Issue::Past => t("Это время уже прошло"),
    }
}

/// Карточки под строкой ввода: выбор пояса, конфликт со свободными окнами, итог.
fn cards_ui(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3) -> Option<NaiveDate> {
    let mut jump = None;
    let work = agenda::work_zone(&app.cfg.work_day).to_string();
    let now = chrono::Local::now().naive_local();
    if let Some(ask) = st.ask_zone.clone() {
        let mut chosen = None;
        let mut close = false;
        card_frame(ui, m3, m3.primary, |ui| {
            ui.label(RichText::new(t("В каком часовом поясе вы работаете?")).strong());
            ui.label(RichText::new(t("В нём записывается время встреч и считаются рабочие часы. Сменить можно в любой момент — справа вверху.")).color(m3.on_surface_variant));
            ui.horizontal_wrapped(|ui| {
                for z in agenda::zone_choices(&app.cfg.clocks.zones).into_iter().take(8) {
                    if ui.button(agenda::zone_label(&z, now)).clicked() {
                        chosen = Some(z);
                    }
                }
                if ui.button(t("Отмена")).clicked() {
                    close = true;
                }
            });
        });
        if let Some(z) = chosen {
            app.cfg.work_day.zone = z.clone();
            st.ask_zone = None;
            let t = draft_task(&ask.draft, ask.date, &z);
            jump = Some(agenda::day_of(&t, &z));
            place(app, st, t, None);
        } else if close {
            st.ask_zone = None;
        }
        ui.add_space(8.0);
    }
    if let Some(p) = st.pending.clone() {
        let mut act: Option<Option<Task>> = None;
        card_frame(ui, m3, m3.bad, |ui| {
            let slot = agenda::wall_slot(&p.task, &work);
            let what = match slot {
                Some(s) => format!("«{}» · {} {}", p.task.title, fmt::date_text(&s.start, true), agenda::span_text(s)),
                None => format!("«{}»", p.task.title),
            };
            ui.label(RichText::new(what).strong());
            for i in &p.issues {
                let color = if matches!(i, Issue::Conflict(_)) { m3.bad } else { m3.warn };
                ui.label(RichText::new(issue_text(app, i)).color(color));
            }
            if !p.slots.is_empty() {
                ui.label(RichText::new(t("Свободные окна:")).color(m3.on_surface_variant));
            }
            ui.horizontal_wrapped(|ui| {
                for s in &p.slots {
                    if ui.button(format!("{} {}", fmt::date_text(&s.start, true), agenda::span_text(*s))).clicked() {
                        act = Some(Some(on_slot(&p.task, *s, &work)));
                    }
                }
                let anyway = if p.editing.is_some() { t("Всё равно перенести") } else { t("Всё равно добавить") };
                if ui.button(anyway).clicked() {
                    act = Some(Some(p.task.clone()));
                }
                if ui.button(t("Отмена")).clicked() {
                    act = Some(None);
                }
            });
        });
        match act {
            Some(Some(task)) => {
                jump = Some(agenda::day_of(&task, &work));
                commit(app, st, task, p.editing);
            }
            Some(None) => {
                st.pending = None;
                if let Some(e) = st.edit.as_mut() {
                    e.saving = false;
                }
            }
            None => {}
        }
        ui.add_space(8.0);
    }
    if let Some(o) = st.outcome.clone() {
        let mut close = false;
        let mut undo = None;
        card_frame(ui, m3, m3.primary, |ui| {
            ui.horizontal(|ui| {
                let head = match &o {
                    Outcome::Added(_) => t("Добавлено"),
                    Outcome::Moved(_) => t("Перенесено"),
                    Outcome::Cancelled(_) => t("Отменено"),
                    Outcome::Info(_) => String::new(),
                };
                if let Outcome::Info(text) = &o {
                    ui.label(text);
                } else {
                    ui.label(RichText::new(head).strong().color(m3.primary));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let x = ui.small_button("×").on_hover_text(t("Закрыть"));
                    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Закрыть")));
                    close = x.clicked();
                });
            });
            match &o {
                Outcome::Added(id) | Outcome::Moved(id) => {
                    if let Some(task) = app.tasks().get(*id).cloned() {
                        if task.kind == Kind::Meeting {
                            let text = agenda::invite(&task, &work, app.cfg.notifications.minutes_before);
                            invite_lines(ui, m3, &text);
                            ui.horizontal(|ui| {
                                if ui.button(t("Копировать приглашение")).clicked() {
                                    ui.ctx().copy_text(text.clone());
                                }
                                if task.time.is_some() && ui.button(t("Копировать .ics")).clicked() {
                                    copy_ics(ui, app, &task);
                                }
                            });
                        } else {
                            ui.label(task_line(&task, &work));
                            if task.time.is_some() && ui.button(t("Копировать .ics")).clicked() {
                                copy_ics(ui, app, &task);
                            }
                        }
                    }
                }
                Outcome::Cancelled(task) => {
                    ui.label(task_line(task, &work));
                    if ui.button(t("Вернуть")).clicked() {
                        undo = Some((**task).clone());
                    }
                }
                Outcome::Info(_) => {}
            }
        });
        if let Some(task) = undo {
            let id = app.tasks_mut().push(task);
            st.outcome = Some(Outcome::Added(id));
        } else if close {
            st.outcome = None;
        }
        ui.add_space(8.0);
    }
    jump
}

/// «Задача · Написать отчёт · приоритет высокий · 2 ч · В календаре, чт, 10 15:00 – 17:00».
fn task_line(task: &Task, work: &str) -> String {
    let kind = if task.kind == Kind::Meeting { t("Встреча") } else { t("Задача") };
    let mut parts = vec![kind, task.title.clone(), format!("{} {}", t("приоритет"), t(task.priority.label()).to_lowercase()), agenda::duration_text(task.minutes())];
    let when = match agenda::wall_slot(task, work) {
        Some(s) => format!("{}, {} {}", t(task.status().label()), fmt::date_text(&s.start, true), agenda::span_text(s)),
        None => format!("{}, {}", t(task.status().label()), fmt::date_text(&task.date, true)),
    };
    parts.push(when);
    parts.join(" · ")
}

fn priority_color(m3: &M3, p: Priority) -> Color32 {
    match p {
        Priority::High => m3.bad,
        Priority::Medium => m3.warn,
        Priority::Low => m3.on_surface_variant,
    }
}

/* ───────────────────────────── карточка дела: редактирование ───────────────────────────── */

/// Дело в редакторе (боковая панель справа от ленты, как у события в Outlook): время — в рабочем поясе,
/// остальное — копия дела. В план попадает только по «Сохранить» и через те же правила (`place`).
#[derive(Clone, Debug)]
struct Edit {
    /// Существующее дело; `None` — новое, ещё не сохранено.
    id: Option<u64>,
    task: Task,
    date: NaiveDate,
    /// Начало в минутах от полуночи рабочего пояса; `None` — без времени.
    start: Option<u32>,
    end: u32,
    /// Участники через запятую («Петя, Аня?»).
    people: String,
    status: Status,
    /// Нажали «Сохранить», а слот ждёт решения по конфликту: редактор закроется, когда дело встанет в план.
    saving: bool,
    /// Только открыли новое дело — курсор в название.
    focus_title: bool,
}

/// Наибольшая минута ленты: конец дня.
const DAY_END: u32 = 24 * 60;

impl Edit {
    fn of(task: &Task, work: &str) -> Self {
        let (date, start, end) = match agenda::wall_slot(task, work) {
            Some(s) => {
                let a = s.start.hour() * 60 + s.start.minute();
                let b = if s.end.date() > s.start.date() { DAY_END } else { s.end.hour() * 60 + s.end.minute() };
                (s.start.date(), Some(a), b.max(a + SNAP as u32).min(DAY_END))
            }
            None => (task.date, None, 0),
        };
        Edit { id: (task.id != 0).then_some(task.id), task: task.clone(), date, start, end, people: task.people.join(", "), status: task.status(), saving: false, focus_title: false }
    }

    /// Новое дело на промежуток ленты.
    fn new_at(date: NaiveDate, a: u32, b: u32) -> Self {
        let task = Task::new(0, date, None, String::new());
        Edit { id: None, task, date, start: Some(a), end: b.min(DAY_END), people: String::new(), status: Status::Scheduled, saving: false, focus_title: true }
    }

    /// Поля редактора → дело (время — по часам Windows).
    fn build(&self, work: &str) -> Task {
        let mut t = self.task.clone();
        let before = t.span();
        t.title = t.title.trim().to_string();
        t.people = self.people.split([',', ';']).map(|s| s.trim().trim_start_matches('@').to_string()).filter(|s| !s.is_empty()).collect();
        match self.start {
            Some(a) => {
                let local = agenda::to_local(self.date.and_time(NaiveTime::MIN) + chrono::Duration::minutes(a as i64), work);
                t.date = local.date();
                t.time = Some(local.time());
                t.minutes = Some(self.end.saturating_sub(a).max(SNAP as u32));
            }
            None => {
                t.date = self.date;
                t.time = None;
            }
        }
        if t.span() != before {
            // время сменили: пояс, в котором его назвали, больше не тот, напоминание — заново
            t.zone = None;
            t.reminded = false;
            t.snooze_until = None;
        }
        if self.status != t.status() {
            t.set_status(self.status);
        }
        t
    }
}

/// Подпись поля редактора.
fn field_label(ui: &mut Ui, m3: &M3, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(t(text)).size(12.0).color(m3.on_surface_variant));
}

/// Выбор времени шагом 15 минут в пределах `lo..=hi`.
fn minute_combo(ui: &mut Ui, id: &str, label: &str, v: &mut u32, lo: u32, hi: u32) {
    let text = |m: u32| format!("{:02}:{:02}", m / 60 % 24, m % 60);
    let resp = egui::ComboBox::from_id_salt(id)
        .selected_text(text(*v))
        .width(76.0)
        .height(280.0)
        .show_ui(ui, |ui| {
            for m in (lo..=hi).step_by(SNAP as usize) {
                ui.selectable_value(v, m, text(m));
            }
        })
        .response;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t(label)));
}

/// Однострочное поле с подписью для диктора.
fn text_field(ui: &mut Ui, value: &mut String, label: &str, hint: &str) -> egui::Response {
    let hint = t(hint);
    let resp = ui.add(egui::TextEdit::singleline(value).hint_text(&hint).desired_width(f32::INFINITY));
    let now = value.clone();
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, "", &now, &hint);
        info.label = Some(t(label));
        info
    });
    resp
}

/// Боковая панель «Новое дело» / «Изменить дело»: тип, название, когда, приоритет, колонка доски,
/// участники и место (у встреч), описание; внизу «Сохранить», «Отмена», «Удалить».
fn editor_ui(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3, work: &str, height: f32) {
    let Some(mut e) = st.edit.take() else { return };
    // дело удалили в другом месте — редактировать нечего
    if e.id.is_some_and(|id| app.tasks().get(id).is_none()) {
        return;
    }
    let (mut close, mut save, mut delete) = (false, false, false);
    egui::Frame::new()
        .fill(m3.surface_container)
        .stroke(Stroke::new(1.0, m3.outline_variant))
        .corner_radius(12)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(if e.id.is_some() { t("Изменить дело") } else { t("Новое дело") }).size(15.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let x = ui.small_button("×").on_hover_text(t("Закрыть"));
                    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Закрыть редактор")));
                    close |= x.clicked();
                });
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("task-editor").max_height((height - 112.0).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                crate::settings::seg(ui, m3, &mut e.task.kind, &[(Kind::Meeting, t("Встреча")), (Kind::Task, t("Задача"))]);
                ui.add_space(2.0);
                let hint = t("Название");
                let title = ui.add(egui::TextEdit::singleline(&mut e.task.title).hint_text(&hint).font(FontId::proportional(16.0)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
                title.widget_info(|| {
                    let mut info = egui::WidgetInfo::text_edit(true, "", &e.task.title, &hint);
                    info.label = Some(t("Название"));
                    info
                });
                if std::mem::take(&mut e.focus_title) {
                    title.request_focus();
                }
                save |= title.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                field_label(ui, m3, "Когда");
                ui.horizontal(|ui| {
                    let prev = ui.button("‹").on_hover_text(t("Предыдущий день"));
                    prev.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Предыдущий день")));
                    if prev.clicked() {
                        e.date = e.date.pred_opt().unwrap_or(e.date);
                    }
                    let d = NaiveDateTime::new(e.date, NaiveTime::MIN);
                    ui.label(RichText::new(fmt::long_date(&d)).strong());
                    let next = ui.button("›").on_hover_text(t("Следующий день"));
                    next.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Следующий день")));
                    if next.clicked() {
                        e.date = e.date.succ_opt().unwrap_or(e.date);
                    }
                });
                let mut timed = e.start.is_some();
                if ui.checkbox(&mut timed, t("Ко времени")).changed() {
                    e.start = timed.then(|| app.cfg.work_day.start.min(DAY_END - 60));
                    if let Some(a) = e.start {
                        e.end = (a + e.task.kind.default_minutes()).min(DAY_END);
                    }
                }
                if let Some(a) = e.start {
                    ui.horizontal(|ui| {
                        let mut a2 = a;
                        minute_combo(ui, "edit-start", "Начало", &mut a2, 0, DAY_END - SNAP as u32);
                        ui.label("–");
                        if a2 != a {
                            // сдвинули начало — длительность сохраняется
                            let len = e.end - a;
                            e.start = Some(a2);
                            e.end = (a2 + len).min(DAY_END);
                        }
                        let lo = e.start.unwrap_or(a2) + SNAP as u32;
                        e.end = e.end.max(lo);
                        minute_combo(ui, "edit-end", "Конец", &mut e.end, lo, DAY_END);
                        ui.label(RichText::new(agenda::duration_text(e.end - e.start.unwrap_or(a2))).color(m3.on_surface_variant));
                    });
                    if work != "local" || app.cfg.work_day.zone.is_empty() {
                        ui.label(RichText::new(agenda::zone_label(work, chrono::Local::now().naive_local())).size(12.0).color(m3.on_surface_variant));
                    }
                }

                field_label(ui, m3, "Приоритет");
                crate::settings::seg(ui, m3, &mut e.task.priority, &[(Priority::High, t(Priority::High.label())), (Priority::Medium, t(Priority::Medium.label())), (Priority::Low, t(Priority::Low.label()))]);

                field_label(ui, m3, "Колонка доски");
                let resp = egui::ComboBox::from_id_salt("edit-status")
                    .selected_text(t(e.status.label()))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for s in Status::ALL {
                            ui.selectable_value(&mut e.status, s, t(s.label()));
                        }
                    })
                    .response;
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Колонка доски")));

                if e.task.kind == Kind::Meeting {
                    field_label(ui, m3, "Участники");
                    text_field(ui, &mut e.people, "Участники", "Петя, Аня? — «?» значит по желанию");
                    field_label(ui, m3, "Место или ссылка на ВКС");
                    text_field(ui, &mut e.task.place, "Место или ссылка на ВКС", "Переговорная или https://…");
                    ui.checkbox(&mut e.task.tentative, t("Под вопросом"));
                }

                field_label(ui, m3, "Описание");
                let hint = t("Повестка и заметки; пункты — через «;»");
                let desc = ui.add(egui::TextEdit::multiline(&mut e.task.agenda).hint_text(&hint).desired_rows(4).desired_width(f32::INFINITY));
                desc.widget_info(|| {
                    let mut info = egui::WidgetInfo::text_edit(true, "", &e.task.agenda, &hint);
                    info.label = Some(t("Описание"));
                    info
                });

                // приглашение и .ics — у сохранённого дела со временем
                if e.id.is_some() && e.start.is_some() {
                    ui.add_space(4.0);
                    let built = e.build(work);
                    ui.horizontal_wrapped(|ui| {
                        if built.kind == Kind::Meeting && ui.button(t("Копировать приглашение")).clicked() {
                            ui.ctx().copy_text(agenda::invite(&built, work, app.cfg.notifications.minutes_before));
                        }
                        if ui.button(t("Копировать .ics")).clicked() {
                            copy_ics(ui, app, &built);
                        }
                    });
                }
            });
            ui.add_space(6.0);
            ui.separator();
            ui.horizontal(|ui| {
                let ok = !e.task.title.trim().is_empty();
                let b = egui::Button::new(RichText::new(t("Сохранить")).color(m3.on_primary).strong()).fill(m3.primary).corner_radius(16).min_size(vec2(0.0, 32.0));
                save |= ui.add_enabled(ok, b).on_disabled_hover_text(t("Введите название")).clicked();
                if ui.add(egui::Button::new(t("Отмена")).corner_radius(16).min_size(vec2(0.0, 32.0))).clicked() {
                    close = true;
                }
                if e.id.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let del = egui::Button::new(RichText::new(t("Удалить")).color(m3.bad)).fill(Color32::TRANSPARENT).corner_radius(16).min_size(vec2(0.0, 32.0));
                        delete = ui.add(del).clicked();
                    });
                }
            });
        });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().any_popup_open() {
        close = true;
    }
    if delete {
        if let Some(id) = e.id {
            if let Some(task) = app.tasks().get(id).cloned() {
                app.tasks_mut().remove(id);
                st.outcome = Some(Outcome::Cancelled(Box::new(task)));
            }
        }
    } else if save && !e.task.title.trim().is_empty() {
        let task = e.build(work);
        let id = e.id;
        e.saving = true;
        st.edit = Some(e);
        place(app, st, task, id);
    } else if !close {
        st.edit = Some(e);
    }
}

/* ───────────────────────────── календарь ───────────────────────────── */

/// Ширина списка дел справа от ленты дня.
const LIST_W: f32 = 300.0;
/// Ширина карточки дела на месте списка.
const EDIT_W: f32 = 360.0;
/// Наименьшая высота ленты со списком; ниже — они прокручиваются вместе.
const MIN_DAY_H: f32 = 360.0;

fn calendar_tab(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3) {
    let today = chrono::Local::now().date_naive();
    let mut cal = st.cal.take().unwrap_or_else(|| Calendar::new(today, calendar::Mode::from_id(&app.cfg.planner_view)));
    // в режиме «Год» карточка плавно расширяется на всё окно, задачи дня уходят
    let full = ui.available_width();
    let target = if cal.mode == calendar::Mode::Year { full } else { calendar::WIDTH };
    let w = ui.ctx().animate_value_with_time(ui.scope_id().with("calendar-width"), target, calendar::ANIM);
    // по высоте карточка занимает всё окно во всех режимах (не меньше `calendar::HEIGHT`)
    let h = ui.available_height();
    let mut jump = None;
    ui.horizontal_top(|ui| {
        cal.ui(ui, m3, today, app.tasks(), w, h);
        app.cfg.planner_view = cal.mode.id().into();
        let selected = cal.selected;
        if full - w < 260.0 {
            return;
        }
        ui.add_space(20.0);
        // дела выбранного дня
        ui.vertical(|ui| {
            let work = agenda::work_zone(&app.cfg.work_day).to_string();
            let date = NaiveDateTime::new(selected, NaiveTime::MIN);
            ui.horizontal(|ui| {
                ui.label(RichText::new(fmt::long_date(&date)).size(16.0).strong());
                ui.add(egui::Label::new(RichText::new(agenda::summary(app.tasks(), &app.cfg.work_day, &work, selected)).color(m3.on_surface_variant)).truncate());
            });
            ui.add_space(4.0);
            jump = input_row(ui, app, st, selected);
            ui.add_space(6.0);
            jump = cards_ui(ui, app, st, m3).or(jump);
            // карточки над лентой бывают высокими: если под ними мало места, ниже всё прокручивается
            let room = ui.available_height();
            if room >= MIN_DAY_H {
                day_body(ui, app, st, m3, selected, &work, room);
            } else {
                egui::ScrollArea::vertical().id_salt("day-body").auto_shrink([false, false]).show(ui, |ui| day_body(ui, app, st, m3, selected, &work, MIN_DAY_H));
            }
        });
    });
    if let Some(d) = jump {
        if d != cal.selected {
            cal.go_today(d);
        }
    }
    st.cal = Some(cal);
}

/// Лента и список дел выбранного дня высотой `height`.
fn day_body(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3, selected: NaiveDate, work: &str, height: f32) {
    let work = work.to_string();
    // лента — главная, на всю ширину; список дел — колонкой справа, в узком окне — над лентой
    let avail = ui.available_width();
    let gap = 20.0;
    if avail >= 720.0 {
        let list_w = if st.edit.is_some() { EDIT_W } else { LIST_W };
        // между лентой и списком — отступ и два промежутка между элементами строки
        let tl_w = avail - list_w - gap - ui.spacing().item_spacing.x * 3.0;
        ui.horizontal_top(|ui| {
            timeline_scroll(ui, app, st, m3, selected, &work, vec2(tl_w, height.max(240.0)));
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_width(list_w);
                if st.edit.is_some() {
                    editor_ui(ui, app, st, m3, &work, height);
                } else {
                    day_list(ui, app, st, m3, selected, &work, height);
                }
            });
        });
    } else if st.edit.is_some() {
        // в узком окне карточка дела занимает всё место
        editor_ui(ui, app, st, m3, &work, height);
    } else {
        let list_h = (height * 0.35).clamp(90.0, 220.0);
        ui.allocate_ui_with_layout(vec2(avail, list_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(avail);
            day_list(ui, app, st, m3, selected, &work, list_h);
        });
        ui.add_space(8.0);
        let rest = ui.available_height();
        timeline_scroll(ui, app, st, m3, selected, &work, vec2(avail, rest.max(200.0)));
    }
}

/// Список дел дня справа от ленты: две строки на дело — название и «время · тип · приоритет».
fn day_list(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3, selected: NaiveDate, work: &str, height: f32) {
    let mut list: Vec<Task> = app.tasks().tasks.iter().filter(|t| agenda::day_of(t, work) == selected).cloned().collect();
    list.sort_by_key(|t| (t.done, t.time.is_none(), agenda::wall_slot(t, work).map(|s| s.start), t.priority, t.id));
    ui.label(RichText::new(t("Дела дня")).strong());
    ui.add_space(4.0);
    if list.is_empty() {
        ui.label(RichText::new(t("На этот день задач нет")).color(m3.on_surface_variant));
        return;
    }
    egui::ScrollArea::vertical().id_salt("day-list").max_height(height - 28.0).auto_shrink([false, true]).show(ui, |ui| {
        for task in list {
            let id = task.id;
            let kind_color = if task.kind == Kind::Meeting { m3.primary } else { m3.tertiary };
            ui.horizontal_top(|ui| {
                let mut d = task.done;
                let check = ui.checkbox(&mut d, "").on_hover_text(t("Сделано"));
                check.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, d, &task.title));
                if check.changed() {
                    if let Some(t) = app.tasks_mut().get_mut(id) {
                        t.set_done(d);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    let del = ui.small_button("×").on_hover_text(t("Удалить"));
                    del.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Удалить")));
                    if del.clicked() {
                        app.tasks_mut().remove(id);
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let mut text = RichText::new(&task.title);
                        if task.done {
                            text = text.strikethrough().color(m3.on_surface_variant);
                        }
                        let open = ui.add(egui::Label::new(text).truncate().sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("Открыть карточку"));
                        if open.clicked() {
                            st.pending = None;
                            st.outcome = None;
                            st.edit = Some(Edit::of(&task, work));
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            match agenda::wall_slot(&task, work) {
                                Some(s) => ui.label(RichText::new(agenda::span_text(s)).size(12.0).color(m3.on_surface)),
                                None => ui.label(RichText::new(t("без времени")).size(12.0).color(m3.on_surface_variant)),
                            };
                            ui.label(RichText::new(if task.kind == Kind::Meeting { t("Встреча") } else { t("Задача") }).size(12.0).color(kind_color));
                            if task.priority != Priority::Medium {
                                ui.label(RichText::new(t(task.priority.label())).size(12.0).color(priority_color(m3, task.priority)));
                            }
                        });
                    });
                });
            });
            ui.add_space(6.0);
        }
    });
}

/// Что тянут мышью на ленте дня.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// Блок целиком.
    Move,
    /// Верхний край — начало.
    Top,
    /// Нижний край — конец.
    Bottom,
    /// Новое дело по пустому месту.
    New,
}

/// Перетаскивание на ленте: минуты от полуночи дня в рабочем поясе.
#[derive(Clone, Copy, Debug)]
struct TlDrag {
    id: u64,
    grab: Grab,
    /// Минута под курсором в момент нажатия.
    anchor: f32,
    start: f32,
    end: f32,
}

/// Шаг ленты при перетаскивании.
const SNAP: f32 = 15.0;
/// Наименьшая высота часа на ленте: ниже — лента прокручивается.
const HOUR_MIN: f32 = 44.0;
/// Поле под подписи часов слева.
const GUTTER: f32 = 54.0;
/// Отступ сетки сверху и снизу — чтобы подписи крайних часов не обрезались.
const TL_PAD: f32 = 10.0;

fn snap(m: f32) -> f32 {
    (m / SNAP).round() * SNAP
}

/// Новое дело на слот ленты: в строке ввода уже есть название — сразу в план, иначе открывается карточка
/// нового дела с этим временем, курсор — в названии.
fn timeline_new(app: &mut App, st: &mut PlannerUi, day: NaiveDate, a: f32, b: f32) {
    let hm = |m: f32| format!("{:02}:{:02}", m as u32 / 60, m as u32 % 60);
    let range = format!("{}-{}", hm(a), hm(b));
    let text = st.new_task.trim().to_string();
    // в строке только время, без названия, — тоже карточка, а не дело с названием «14:00-14:30»
    let titled = matches!(agenda::parse(&text, day), Intent::Add(d) if !d.title.trim().is_empty());
    if text.is_empty() || !titled {
        st.pending = None;
        st.outcome = None;
        st.edit = Some(Edit::new_at(day, a as u32, b as u32));
    } else {
        st.new_task.clear();
        // время — в начале: «14:00-15:30 Ревью», дата — выбранный день
        submit(app, st, &format!("{range} {text}"), day);
    }
}

/// Часы, которые показывает лента: рабочие и по часу до и после, а если дела выходят за них — и их часы.
fn timeline_hours(app: &App, day: NaiveDate, work: &str) -> (u32, u32) {
    let w = &app.cfg.work_day;
    let mut a = (w.start / 60).saturating_sub(1);
    let mut b = (w.end.div_ceil(60) + 1).min(24);
    for t in &app.tasks().tasks {
        if let Some(s) = agenda::wall_slot(t, work).filter(|s| s.start.date() == day) {
            a = a.min(s.start.hour());
            let end = if s.end.date() > day { 24 } else { (s.end.hour() * 60 + s.end.minute()).div_ceil(60) };
            b = b.max(end.min(24));
        }
    }
    (a, b.max(a + 1))
}

/// Лента дня с прокруткой: высота часа не меньше `HOUR_MIN`; при первом показе дня прокручено к «сейчас»
/// или к первому делу.
fn timeline_scroll(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3, day: NaiveDate, work: &str, size: egui::Vec2) {
    let (h0, h1) = timeline_hours(app, day, work);
    let hours = (h1 - h0) as f32;
    let hour_h = ((size.y - TL_PAD * 2.0) / hours).max(HOUR_MIN);
    let full = hour_h * hours + TL_PAD * 2.0;
    if full <= size.y + 0.5 {
        timeline(ui, app, st, m3, day, work, vec2(size.x, size.y), (h0, h1));
        return;
    }
    let seen = ui.scope_id().with(("timeline-scrolled", day));
    let mut area = egui::ScrollArea::vertical().id_salt("timeline-scroll").max_height(size.y).scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..egui::scroll_area::ScrollSource::ALL }).auto_shrink([false, false]);
    if !ui.data(|d| d.get_temp::<bool>(seen).unwrap_or(false)) {
        ui.data_mut(|d| d.insert_temp(seen, true));
        let now = now_wall(work);
        let first = app.tasks().tasks.iter().filter_map(|t| agenda::wall_slot(t, work)).filter(|s| s.start.date() == day).map(|s| s.start.hour()).min();
        let focus = if now.date() == day { now.hour().saturating_sub(1) } else { first.unwrap_or(app.cfg.work_day.start / 60) };
        area = area.vertical_scroll_offset((focus.saturating_sub(h0)) as f32 * hour_h);
    }
    // прокрутка занимает ровно свою ширину, иначе список справа уезжает за край окна
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(size.x);
        area.show(ui, |ui| timeline(ui, app, st, m3, day, work, vec2(size.x - 10.0, full), (h0, h1)));
    });
}

/// Лента дня в рабочем поясе (как вид «День» в Outlook): часы с получасами, нерабочее время приглушено,
/// обед заштрихован, блоки дел. Щелчок по пустому месту — новое дело на полчаса, протяжка — на выбранный
/// промежуток; блок можно перетащить, а за верхний или нижний край — растянуть (шаг 15 минут).
/// Щелчок по блоку — его карточка.
#[allow(clippy::too_many_arguments)]
fn timeline(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3, day: NaiveDate, work: &str, size: egui::Vec2, (h0, h1): (u32, u32)) {
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let w = app.cfg.work_day.clone();
    let rect = Rect::from_x_y_ranges(outer.x_range(), outer.top() + TL_PAD..=outer.bottom() - TL_PAD);
    let row_h = rect.height() / ((h1 - h0) * 2) as f32;
    let (lo, hi) = ((h0 * 60) as f32, (h1 * 60) as f32);
    let y_of = |m: f32| rect.top() + (m - lo) / 30.0 * row_h;
    let min_at = |y: f32| lo + (y - rect.top()) / row_h * 30.0;
    let area = Rect::from_x_y_ranges(rect.left() + GUTTER..=rect.right() - 8.0, rect.y_range());
    let drag_id = ui.scope_id().with("timeline-drag");
    let mut drag: Option<TlDrag> = ui.data(|d| d.get_temp(drag_id));
    let preview: Option<(f32, f32)> = ui.data(|d| d.get_temp(drag_id.with("preview")));
    let pointer = ui.input(|i| i.pointer.interact_pos());
    // протяжка начинается, когда курсор уже сдвинулся: где взяли блок — по точке нажатия
    let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
    let hm = |m: f32| format!("{:02}:{:02}", m as u32 / 60 % 24, m as u32 % 60);

    // пустое место: щелчок — полчаса, протяжка — промежуток
    let bg = ui.interact(area, ui.scope_id().with("timeline-bg"), Sense::click_and_drag());
    bg.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Лента дня")));
    if bg.drag_started() {
        if let Some(p) = origin {
            let m = (min_at(p.y) / SNAP).floor() * SNAP;
            drag = Some(TlDrag { id: 0, grab: Grab::New, anchor: m, start: m, end: m + 30.0 });
        }
    }
    if bg.clicked() {
        if let Some(p) = bg.interact_pointer_pos() {
            let m = ((min_at(p.y) / 30.0).floor() * 30.0).clamp(lo, hi - 30.0);
            timeline_new(app, st, day, m, m + 30.0);
        }
    }

    let p = ui.painter_at(outer);
    p.rect_filled(outer, CornerRadius::same(12), m3.surface_container_low);
    // рабочие часы светлее, нерабочие остаются фоном карточки
    let (ws, we) = (w.start as f32, w.end as f32);
    let work_r = Rect::from_x_y_ranges(area.x_range(), y_of(ws.max(lo))..=y_of(we.min(hi)));
    p.rect_filled(work_r, CornerRadius::same(4), alpha(m3.on_surface, 0.035));
    // регулярно занятое время (обед и др.): лёгкая штриховка и подпись
    for b in w.blocks.iter().filter(|b| b.on(day)) {
        if (b.end as f32) <= lo || (b.start as f32) >= hi {
            continue;
        }
        let r = Rect::from_x_y_ranges(area.x_range(), y_of((b.start as f32).max(lo))..=y_of((b.end as f32).min(hi)));
        let hp = p.with_clip_rect(r);
        hp.rect_filled(r, CornerRadius::ZERO, alpha(m3.on_surface, 0.03));
        let mut x = r.left() - r.height();
        while x < r.right() {
            hp.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.0, alpha(m3.on_surface, 0.05)));
            x += 10.0;
        }
        hp.text(r.left_top() + vec2(8.0, 4.0), Align2::LEFT_TOP, block_title(&b.title), FontId::proportional(11.0), m3.on_surface_variant);
    }
    // сетка: часы — линия и подпись на её высоте, получасы — пунктир
    for k in 0..=(h1 - h0) * 2 {
        let y = rect.top() + k as f32 * row_h;
        if k % 2 == 0 {
            p.line_segment([pos2(area.left() - 6.0, y), pos2(area.right(), y)], Stroke::new(1.0, alpha(m3.outline_variant, 0.55)));
            let hour = h0 + k / 2;
            if hour < 24 {
                p.text(pos2(area.left() - 12.0, y), Align2::RIGHT_CENTER, format!("{hour:02}:00"), FontId::proportional(11.5), m3.on_surface_variant);
            }
        } else {
            let mut x = area.left();
            while x < area.right() {
                p.line_segment([pos2(x, y), pos2((x + 3.0).min(area.right()), y)], Stroke::new(1.0, alpha(m3.outline_variant, 0.35)));
                x += 7.0;
            }
        }
    }

    // блоки: пересекающиеся делят ширину; перетаскиваемый рисуется там, куда его тянут
    let minute = |d: NaiveDateTime| (d.hour() * 60 + d.minute()) as f32 + if d.date() > day { 24.0 * 60.0 } else { 0.0 };
    let mut items: Vec<(Task, f32, f32)> = app
        .tasks()
        .tasks
        .iter()
        .filter_map(|t| agenda::wall_slot(t, work).filter(|s| s.start.date() == day).map(|s| (t.clone(), minute(s.start), minute(s.end))))
        .map(|(t, a, b)| match drag {
            Some(d) if d.id == t.id && d.grab != Grab::New => {
                let (a, b) = preview.unwrap_or((d.start, d.end));
                (t, a, b)
            }
            _ => (t, a, b),
        })
        .collect();
    items.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0.id.cmp(&y.0.id)));
    let mut lanes: Vec<usize> = vec![0; items.len()];
    let mut cols: Vec<usize> = vec![1; items.len()];
    let mut i = 0;
    while i < items.len() {
        // группа пересекающихся подряд
        let mut j = i + 1;
        let mut end = items[i].2;
        while j < items.len() && items[j].1 < end {
            end = end.max(items[j].2);
            j += 1;
        }
        let mut lane_end: Vec<f32> = vec![];
        for k in i..j {
            let lane = lane_end.iter().position(|e| *e <= items[k].1).unwrap_or(lane_end.len());
            if lane == lane_end.len() {
                lane_end.push(items[k].2);
            } else {
                lane_end[lane] = items[k].2;
            }
            lanes[k] = lane;
        }
        for c in cols.iter_mut().take(j).skip(i) {
            *c = lane_end.len();
        }
        i = j;
    }
    let mut hover_text = None;
    let mut over_block = false;
    for (k, (task, a_min, b_min)) in items.iter().enumerate() {
        let (a, b) = (y_of(*a_min).max(rect.top()), y_of(*b_min).min(rect.bottom()));
        if b <= a + 1.0 {
            continue;
        }
        let lw = area.width() / cols[k] as f32;
        let r = Rect::from_x_y_ranges(area.left() + lw * lanes[k] as f32 + 2.0..=area.left() + lw * (lanes[k] + 1) as f32 - 2.0, a + 1.0..=b - 1.0);
        let span = format!("{} – {}", hm(*a_min), hm(*b_min));
        let resp = ui.interact(r, ui.scope_id().with(("timeline-item", task.id)), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {span}", task.title)));
        over_block |= resp.hovered();
        // за край тянется длительность, за середину — весь блок
        let edge = 6.0_f32.min(r.height() / 4.0);
        let zone = |y: f32| {
            if y <= r.top() + edge {
                Grab::Top
            } else if y >= r.bottom() - edge {
                Grab::Bottom
            } else {
                Grab::Move
            }
        };
        if let (Some(h), None) = (resp.hover_pos(), drag) {
            ui.ctx().set_cursor_icon(match zone(h.y) {
                Grab::Move => egui::CursorIcon::Grab,
                _ => egui::CursorIcon::ResizeVertical,
            });
        }
        if resp.drag_started() {
            if let Some(pp) = origin {
                drag = Some(TlDrag { id: task.id, grab: zone(pp.y), anchor: min_at(pp.y), start: *a_min, end: *b_min });
            }
        }
        if resp.clicked() {
            st.pending = None;
            st.outcome = None;
            st.edit = Some(Edit::of(task, work));
        }
        let dragging = drag.is_some_and(|d| d.id == task.id && d.grab != Grab::New);
        let editing = st.edit.as_ref().is_some_and(|e| e.id == Some(task.id));
        let conflict = cols[k] > 1 && !task.done;
        let color = if conflict { m3.bad } else if task.kind == Kind::Meeting { m3.primary } else { m3.tertiary };
        let hot = dragging || resp.hovered();
        let fill = alpha(color, if task.done { 0.10 } else if hot || editing { 0.32 } else { 0.20 });
        p.rect_filled(r, CornerRadius::same(6), fill);
        p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, color);
        if editing {
            // дело открыто в карточке справа
            p.rect_stroke(r, CornerRadius::same(6), Stroke::new(2.0, color), StrokeKind::Inside);
        } else if hot {
            p.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, alpha(color, 0.8)), StrokeKind::Inside);
        }
        if task.tentative {
            // штриховка «под вопросом»
            let hp = p.with_clip_rect(r);
            let mut x = r.left() - r.height();
            while x < r.right() {
                hp.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.0, alpha(color, 0.35)));
                x += 7.0;
            }
        }
        // текст: название, ниже — время, ещё ниже — участники (сколько влезет)
        let tp = p.with_clip_rect(r.shrink2(vec2(8.0, 2.0)));
        let prefix = if task.kind == Kind::Task { format!("[{}] ", t("Задача")) } else { String::new() };
        let text_color = if task.done { m3.on_surface_variant } else { m3.on_surface };
        let short = r.height() < 34.0;
        let x0 = r.left() + 11.0;
        if short {
            tp.text(pos2(x0, r.center().y), Align2::LEFT_CENTER, format!("{} {prefix}{}", hm(*a_min), task.title), FontId::new(12.0, ui_bold()), text_color);
        } else {
            tp.text(pos2(x0, r.top() + 4.0), Align2::LEFT_TOP, format!("{prefix}{}", task.title), FontId::new(12.5, ui_bold()), text_color);
            tp.text(pos2(x0, r.top() + 20.0), Align2::LEFT_TOP, span.clone(), FontId::proportional(11.5), m3.on_surface_variant);
            if r.height() > 52.0 && !task.people.is_empty() {
                let people = task.people.iter().map(|x| x.trim_end_matches('?')).collect::<Vec<_>>().join(", ");
                tp.text(pos2(x0, r.top() + 35.0), Align2::LEFT_TOP, people, FontId::proportional(11.5), m3.on_surface_variant);
            }
        }
        if resp.hovered() && drag.is_none() {
            let state = if conflict { "Conflict" } else if task.tentative { "Tentative" } else { "Busy" };
            hover_text = Some((resp.clone(), format!("{} · {span} · {state}", task.title)));
        }
    }

    // новое дело из карточки — контуром на своём месте
    if let Some(e) = st.edit.as_ref().filter(|e| e.id.is_none() && e.date == day) {
        if let Some(a) = e.start {
            let (a, b) = (a as f32, e.end as f32);
            let r = Rect::from_x_y_ranges(area.left() + 2.0..=area.right() - 2.0, y_of(a.max(lo)) + 1.0..=y_of(b.min(hi)) - 1.0);
            if r.height() > 2.0 {
                p.rect_filled(r, CornerRadius::same(6), alpha(m3.primary, 0.15));
                p.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.5, m3.primary), StrokeKind::Inside);
                let title = if e.task.title.trim().is_empty() { t("Новое дело") } else { e.task.title.clone() };
                p.with_clip_rect(r.shrink2(vec2(8.0, 2.0))).text(pos2(r.left() + 10.0, r.top() + 4.0), Align2::LEFT_TOP, format!("{} – {} · {title}", hm(a), hm(b)), FontId::new(12.0, ui_bold()), m3.on_surface);
            }
        }
    }
    // подсказка под курсором на пустом месте: сюда встанет новое дело
    if drag.is_none() && !over_block {
        if let Some(hp) = bg.hover_pos() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let m = ((min_at(hp.y) / 30.0).floor() * 30.0).clamp(lo, hi - 30.0);
            let r = Rect::from_x_y_ranges(area.left() + 2.0..=area.right() - 2.0, y_of(m) + 1.0..=y_of(m + 30.0) - 1.0);
            p.rect_filled(r, CornerRadius::same(6), alpha(m3.primary, 0.08));
            p.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, alpha(m3.primary, 0.45)), StrokeKind::Inside);
            p.text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, format!("+ {} – {}", hm(m), hm(m + 30.0)), FontId::proportional(12.0), m3.primary);
        }
    }
    // пустой день — подсказка, как пользоваться лентой
    if items.is_empty() && drag.is_none() && bg.hover_pos().is_none() {
        let c = pos2(area.center().x, y_of(((w.start + w.end) / 2) as f32).clamp(rect.top() + 20.0, rect.bottom() - 20.0));
        p.text(c, Align2::CENTER_CENTER, t("Щёлкните по времени или протяните, чтобы запланировать"), FontId::proportional(12.5), alpha(m3.on_surface_variant, 0.9));
    }

    // ход перетаскивания и его конец
    let released = ui.input(|i| !i.pointer.primary_down());
    if let Some(d) = drag {
        if let Some(pp) = pointer {
            let m = min_at(pp.y);
            let range = match d.grab {
                // сдвиг считается от исходного места: anchor и start не меняются, пока тянут
                Grab::Move => {
                    let len = d.end - d.start;
                    let start = snap(d.start + m - d.anchor).clamp(lo, hi - len);
                    (start, start + len)
                }
                Grab::Top => (snap(m).clamp(lo, d.end - SNAP), d.end),
                Grab::Bottom => (d.start, snap(m).clamp(d.start + SNAP, hi)),
                Grab::New => {
                    let cur = snap(m).clamp(lo, hi);
                    let (a, b) = (d.anchor.min(cur), d.anchor.max(cur));
                    (a, b.max(a + SNAP))
                }
            };
            ui.data_mut(|x| x.insert_temp(drag_id.with("preview"), range));
        }
        let (a, b): (f32, f32) = ui.data(|x| x.get_temp(drag_id.with("preview"))).unwrap_or((d.start, d.end));
        if d.grab == Grab::New {
            // будущее дело — контуром
            let r = Rect::from_x_y_ranges(area.left() + 2.0..=area.right() - 2.0, y_of(a) + 1.0..=y_of(b) - 1.0);
            p.rect_filled(r, CornerRadius::same(6), alpha(m3.primary, 0.15));
            p.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.5, m3.primary), StrokeKind::Inside);
            p.text(r.left_top() + vec2(10.0, 4.0), Align2::LEFT_TOP, format!("{} – {} · {}", hm(a), hm(b), agenda::duration_text((b - a) as u32)), FontId::new(12.0, ui_bold()), m3.on_surface);
        }
        if released {
            ui.data_mut(|x| {
                x.remove::<TlDrag>(drag_id);
                x.remove::<(f32, f32)>(drag_id.with("preview"));
            });
            if d.grab == Grab::New {
                timeline_new(app, st, day, a, b);
            } else if (a, b) != (d.start, d.end) {
                if let Some(task) = app.tasks().get(d.id).cloned() {
                    let at = |m: f32| day.and_time(NaiveTime::MIN) + chrono::Duration::minutes(m as i64);
                    let moved = on_slot(&task, Slot { start: at(a), end: at(b) }, work);
                    place(app, st, moved, Some(d.id));
                }
            }
        } else {
            // превью видно со следующего кадра: блок рисуется на новом месте
            ui.data_mut(|x| x.insert_temp(drag_id, d));
            ui.ctx().set_cursor_icon(match d.grab {
                Grab::Move => egui::CursorIcon::Grabbing,
                Grab::New => egui::CursorIcon::PointingHand,
                _ => egui::CursorIcon::ResizeVertical,
            });
        }
    }

    // сейчас: линия и метка времени в поле подписей
    let now = now_wall(work);
    if now.date() == day {
        let m = minute(now);
        if m >= lo && m <= hi {
            let y = y_of(m);
            p.line_segment([pos2(area.left(), y), pos2(area.right(), y)], Stroke::new(1.5, m3.bad));
            let label = Rect::from_center_size(pos2(rect.left() + GUTTER / 2.0 - 2.0, y), vec2(44.0, 18.0));
            p.rect_filled(label, CornerRadius::same(9), m3.bad);
            p.text(label.center(), Align2::CENTER_CENTER, now.format("%H:%M").to_string(), FontId::new(11.0, ui_bold()), Color32::WHITE);
        }
    }
    if let Some((resp, text)) = hover_text {
        resp.on_hover_text_at_pointer(text);
    }
}

/* ───────────────────────────── доска ───────────────────────────── */

fn board_tab(ui: &mut Ui, app: &mut App, st: &mut PlannerUi, m3: &M3) {
    let today = chrono::Local::now().date_naive();
    let work = agenda::work_zone(&app.cfg.work_day).to_string();
    let mut jump = input_row(ui, app, st, today);
    ui.add_space(6.0);
    jump = cards_ui(ui, app, st, m3).or(jump);
    if let (Some(d), Some(cal)) = (jump, st.cal.as_mut()) {
        cal.go_today(d);
    }
    let mut tasks: Vec<Task> = app.tasks().tasks.iter().filter(|t| !t.done || t.date >= today - chrono::Duration::days(14)).cloned().collect();
    tasks.sort_by_key(|t| (agenda::day_of(t, &work), t.time.is_none(), t.time, t.priority, t.id));
    let gap = 12.0;
    let col_w = ((ui.available_width() - gap * 3.0) / 4.0).floor();
    let h = ui.available_height();
    let mut moves: Vec<(u64, Status)> = vec![];
    let mut remove = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for status in Status::ALL {
            let col: Vec<&Task> = tasks.iter().filter(|t| t.status() == status).collect();
            ui.allocate_ui_with_layout(vec2(col_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(col_w);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t(status.label())).strong());
                    ui.label(RichText::new(col.len().to_string()).color(m3.on_surface_variant));
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt(("board", status)).auto_shrink([false, false]).max_height(h - 28.0).show(ui, |ui| {
                    ui.set_width(col_w - 8.0);
                    for task in col {
                        board_card(ui, app, m3, task, &work, &mut moves, &mut remove);
                        ui.add_space(8.0);
                    }
                });
            });
        }
    });
    for (id, s) in moves {
        if let Some(t) = app.tasks_mut().get_mut(id) {
            t.set_status(s);
        }
    }
    if let Some(id) = remove {
        app.tasks_mut().remove(id);
    }
}

fn board_card(ui: &mut Ui, app: &App, m3: &M3, task: &Task, work: &str, moves: &mut Vec<(u64, Status)>, remove: &mut Option<u64>) {
    let color = if task.kind == Kind::Meeting { m3.primary } else { m3.tertiary };
    egui::Frame::new()
        .fill(m3.surface_container)
        .stroke(Stroke::new(1.0, m3.outline_variant))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut title = RichText::new(&task.title).strong();
            if task.done {
                title = title.strikethrough().color(m3.on_surface_variant);
            }
            ui.add(egui::Label::new(title).wrap());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(if task.kind == Kind::Meeting { t("Встреча") } else { t("Задача") }).color(color).size(12.0));
                ui.label(RichText::new(t(task.priority.label())).color(priority_color(m3, task.priority)).size(12.0));
                ui.label(RichText::new(agenda::duration_text(task.minutes())).color(m3.on_surface_variant).size(12.0));
            });
            let when = match agenda::wall_slot(task, work) {
                Some(s) => format!("{} · {}", fmt::date_text(&s.start, true), agenda::span_text(s)),
                None => format!("{} · {}", fmt::date_text(&task.date, true), t("без времени")),
            };
            ui.label(RichText::new(when).color(m3.on_surface_variant).size(12.0));
            ui.horizontal(|ui| {
                let s = task.status();
                if let Some(prev) = s.prev() {
                    let b = ui.small_button("←").on_hover_text(format!("{} «{}»", t("В колонку"), t(prev.label())));
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {} «{}»", task.title, t("в колонку"), t(prev.label()))));
                    if b.clicked() {
                        moves.push((task.id, prev));
                    }
                }
                if let Some(next) = s.next() {
                    let b = ui.small_button("→").on_hover_text(format!("{} «{}»", t("В колонку"), t(next.label())));
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {} «{}»", task.title, t("в колонку"), t(next.label()))));
                    if b.clicked() {
                        moves.push((task.id, next));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let del = ui.small_button("×").on_hover_text(t("Удалить"));
                    del.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", task.title, t("удалить"))));
                    if del.clicked() {
                        *remove = Some(task.id);
                    }
                    if task.time.is_some() {
                        let ics = ui.small_button(".ics").on_hover_text(t("Копировать .ics для Outlook"));
                        ics.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", task.title, t("копировать .ics"))));
                        if ics.clicked() {
                            copy_ics(ui, app, task);
                        }
                    }
                });
            });
        });
}

/// Выбор рабочего пояса — справа в полосе вкладок планировщика.
fn zone_picker(ui: &mut Ui, app: &mut App) {
    let now = chrono::Local::now().naive_local();
    let current = agenda::work_zone(&app.cfg.work_day).to_string();
    let muted = app.m3().on_surface_variant;
    let resp = egui::ComboBox::from_id_salt("work-zone")
        .selected_text(agenda::zone_label(&current, now))
        .width(220.0)
        .show_ui(ui, |ui| {
            for z in agenda::zone_choices(&app.cfg.clocks.zones) {
                let label = agenda::zone_label(&z, now);
                if ui.selectable_label(current == z, label).clicked() {
                    app.cfg.work_day.zone = z;
                }
            }
        })
        .response;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Рабочий пояс")));
    ui.label(RichText::new(t("Рабочий пояс")).color(muted));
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

pub fn body(ui: &mut egui::Ui, app: &mut App) {
    let mut st = app.take_planner();
    let m3 = app.m3().clone();
    let mut tab = app.cfg.planner_tab.clone();
    if !TABS.contains(&tab.as_str()) {
        tab = "calendar".into();
    }
    egui::Panel::top("planner-tabs").frame(egui::Frame::new().fill(m3.surface_container_low).inner_margin(egui::Margin::symmetric(12, 8))).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (id, label) in [("calendar", "Календарь и задачи"), ("board", "Доска"), ("pomodoro", "Pomodoro"), ("zones", "Часовые пояса")] {
                if ui.selectable_label(tab == id, RichText::new(t(label)).size(14.0)).clicked() {
                    tab = id.to_string();
                }
            }
            if matches!(tab.as_str(), "calendar" | "board") {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| zone_picker(ui, app));
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(m3.surface).inner_margin(16)).show(ui, |ui| match tab.as_str() {
        "pomodoro" => pomodoro_tab(ui, app, &m3),
        "zones" => zones_tab(ui, app, &mut st, &m3),
        "board" => board_tab(ui, app, &mut st, &m3),
        _ => calendar_tab(ui, app, &mut st, &m3),
    });
    app.cfg.planner_tab = tab;
    app.put_planner(st);
}

/// Окно на этом разделе — для тестов (в приложении раздел открывает `window::show`).
#[cfg(test)]
pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool) {
    app.section = "planner".into();
    crate::window::show(ctx, app, open, false);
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

    fn add_line(h: &mut egui_kittest::Harness<'_, App>, text: &str) {
        h.get_by_role_and_label(Role::TextInput, "Новая задача").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Новая задача").type_text(text);
        h.run();
        click(h, Role::Button, "Добавить");
    }

    /// Встреча: пояс спрашивается один раз, конфликт предлагает свободные окна, отмена возвращается,
    /// перенос по названию, доска двигает карточки по колонкам.
    #[test]
    fn meetings_conflicts_and_the_board() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("calendar");
        h.set_size(egui::vec2(1280.0, 900.0));
        let today = chrono::Local::now().date_naive();
        let mon = today + chrono::Days::new(7 - today.weekday().num_days_from_monday() as u64);
        let d = mon.format("%d.%m.%Y");
        add_line(&mut h, &format!("Стендап {d} 10:00 @Петя"));
        assert!(has(&h, "В каком часовом поясе вы работаете?"));
        assert!(h.state().tasks().tasks.is_empty());
        click(&mut h, Role::Button, &agenda::zone_label("local", chrono::Local::now().naive_local()));
        assert_eq!(h.state().cfg.work_day.zone, "local");
        let t0 = h.state().tasks().tasks[0].clone();
        assert_eq!((t0.kind, t0.status(), t0.date, t0.people.clone()), (Kind::Meeting, Status::Scheduled, mon, vec!["Петя".to_string()]));
        assert!(has(&h, "Добавлено") && has(&h, "Тема:") && has(&h, "Копировать .ics"));
        assert_eq!(h.state().planner_cal().map(|c| c.selected), Some(mon));
        // пересечение — не добавляется, а предлагает окна: 9:00 до стендапа и 10:45 после буфера
        add_line(&mut h, &format!("Ревью {d} 10:15 30 мин"));
        assert!(has(&h, "Свободные окна:"));
        assert_eq!(h.state().tasks().tasks.len(), 1);
        let at = |hh: u32, mm: u32| fmt::date_text(&mon.and_hms_opt(hh, mm, 0).unwrap(), true);
        assert!(has(&h, &format!("{} 09:00 – 09:30", at(9, 0))));
        click(&mut h, Role::Button, &format!("{} 10:45 – 11:15", at(10, 45)));
        let review = h.state().tasks().tasks.iter().find(|t| t.title == "Ревью").cloned().unwrap();
        assert_eq!(review.time, chrono::NaiveTime::from_hms_opt(10, 45, 0));
        // отмена и возврат
        add_line(&mut h, "отмени ревью");
        assert!(has(&h, "Отменено"));
        assert_eq!(h.state().tasks().tasks.len(), 1);
        click(&mut h, Role::Button, "Вернуть");
        assert_eq!(h.state().tasks().tasks.len(), 2);
        // перенос по названию
        add_line(&mut h, "перенеси стендап на 16:00");
        assert!(has(&h, "Перенесено"));
        let st = h.state().tasks().tasks.iter().find(|t| t.title.starts_with("Стендап")).cloned().unwrap();
        assert_eq!((st.date, st.time), (mon, chrono::NaiveTime::from_hms_opt(16, 0, 0)));
        // сводка и смена пояса словами
        add_line(&mut h, "статус");
        assert!(has_text(&h, "1 встреча, 1 задача"));
        // доска
        click(&mut h, Role::Button, "Доска");
        assert_eq!(h.state().cfg.planner_tab, "board");
        assert!(has(&h, "В календаре") && has(&h, "В работе"));
        click(&mut h, Role::Button, &format!("{}: в колонку «В работе»", st.title));
        assert_eq!(h.state().tasks().get(st.id).map(|t| t.status()), Some(Status::InProgress));
        click(&mut h, Role::Button, &format!("{}: в колонку «Готово»", st.title));
        assert!(h.state().tasks().get(st.id).unwrap().done);
        click(&mut h, Role::Button, &format!("{}: в колонку «В работе»", st.title));
        assert!(!h.state().tasks().get(st.id).unwrap().done);
        click(&mut h, Role::Button, "Ревью: копировать .ics");
        click(&mut h, Role::Button, "Ревью: удалить");
        assert_eq!(h.state().tasks().tasks.len(), 1);
        // задача без времени — в бэклог, без вопросов о поясе
        add_line(&mut h, "Написать отчёт 2ч !high");
        let rep = h.state().tasks().tasks.iter().find(|t| t.title == "Написать отчёт").cloned().unwrap();
        assert_eq!((rep.kind, rep.status(), rep.minutes(), rep.priority), (Kind::Task, Status::Backlog, 120, Priority::High));
        add_line(&mut h, "пояс Берлин");
        assert_eq!(h.state().cfg.work_day.zone, "Europe/Berlin");
    }

    /// Протяжка мышью событиями egui: нажать, сдвинуть в несколько шагов, отпустить.
    fn drag(h: &mut egui_kittest::Harness<'_, App>, from: egui::Pos2, to: egui::Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        h.event(egui::Event::PointerMoved(from));
        h.run();
        h.event(button(from, true));
        h.run();
        for k in 1..=6 {
            h.event(egui::Event::PointerMoved(from + (to - from) * k as f32 / 6.0));
            h.run();
        }
        h.event(button(to, false));
        h.run();
        h.run();
    }

    /// Лента дня: щелчок по пустому месту кладёт время в строку ввода, протяжка с названием в строке
    /// создаёт дело, блок перетаскивается и растягивается за нижний край (шаг 15 минут).
    #[test]
    fn timeline_creates_moves_and_resizes() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("calendar");
        h.set_size(egui::vec2(1280.0, 900.0));
        h.state_mut().cfg.work_day.zone = "local".into();
        let today = chrono::Local::now().date_naive();
        let mon = today + chrono::Days::new(7 - today.weekday().num_days_from_monday() as u64);
        add_line(&mut h, &format!("Стендап {} 10:00", mon.format("%d.%m.%Y")));
        let id = h.state().tasks().tasks[0].id;
        let at = |hh, mm| chrono::NaiveTime::from_hms_opt(hh, mm, 0);
        let tl = h.get_by_label("Лента дня").rect();
        // рабочие часы и по часу до и после: 8:00–20:00 по полчаса
        let row = tl.height() / 24.0;
        let b = h.get_by_label("Стендап 10:00 – 10:30").rect();
        drag(&mut h, b.center(), b.center() + egui::vec2(0.0, row * 4.0));
        assert_eq!(h.state().tasks().get(id).and_then(|t| t.time), at(12, 0));
        let b = h.get_by_label("Стендап 12:00 – 12:30").rect();
        drag(&mut h, egui::pos2(b.center().x, b.bottom() - 2.0), egui::pos2(b.center().x, b.bottom() - 2.0 + row));
        assert_eq!(h.state().tasks().get(id).map(|t| t.minutes()), Some(60));
        // щелчок по блоку — карточка дела вместо списка; приоритет меняется и сохраняется
        click(&mut h, Role::Button, "Стендап 12:00 – 13:00");
        assert!(has(&h, "Изменить дело"));
        click(&mut h, Role::Button, "Высокий");
        click(&mut h, Role::Button, "Сохранить");
        assert!(!has(&h, "Изменить дело"));
        assert_eq!(h.state().tasks().get(id).map(|t| (t.priority, t.time, t.minutes())), Some((Priority::High, at(12, 0), 60)));
        // щелчок по пустому месту: середина ленты — 14:00, открывается новое дело с этим временем
        h.get_by_label("Лента дня").click();
        h.run();
        h.run();
        assert!(has(&h, "Новое дело"));
        let n = h.state().tasks().tasks.len();
        h.get_by_role_and_label(Role::TextInput, "Название").type_text("Ревью");
        h.run();
        click(&mut h, Role::Button, "Сохранить");
        assert_eq!(h.state().tasks().tasks.len(), n + 1);
        let review = h.state().tasks().tasks.iter().find(|t| t.title == "Ревью").cloned().unwrap();
        assert_eq!((review.date, review.time, review.minutes()), (mon, at(14, 0), 30));
        // «Отмена» ничего не меняет, «Удалить» убирает дело, «Вернуть» возвращает
        click(&mut h, Role::Button, "Ревью 14:00 – 14:30");
        h.get_by_role_and_label(Role::TextInput, "Название").type_text(" релиза");
        h.run();
        click(&mut h, Role::Button, "Отмена");
        assert!(h.state().tasks().tasks.iter().any(|t| t.title == "Ревью"));
        click(&mut h, Role::Button, "Ревью 14:00 – 14:30");
        click(&mut h, Role::Button, "Удалить");
        assert!(!h.state().tasks().tasks.iter().any(|t| t.title == "Ревью"));
        click(&mut h, Role::Button, "Вернуть");
        assert!(h.state().tasks().tasks.iter().any(|t| t.title == "Ревью"));
        // протяжка по пустому месту с названием в строке ввода — дело сразу на этот промежуток
        h.get_by_role_and_label(Role::TextInput, "Новая задача").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Новая задача").type_text("Синк");
        h.run();
        // карточки над лентой меняют её место — берём заново
        let tl = h.get_by_label("Лента дня").rect();
        let row = tl.height() / 24.0;
        let x = tl.center().x;
        drag(&mut h, egui::pos2(x, tl.top() + row * 18.0 + 2.0), egui::pos2(x, tl.top() + row * 20.0));
        let sync = h.state().tasks().tasks.iter().find(|t| t.title == "Синк").cloned().expect("создан «Синк»");
        assert_eq!((sync.time, sync.minutes()), (at(17, 0), 60));
    }

    #[test]
    fn calendar_adds_checks_and_removes_tasks() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = planner("calendar");
        let today = chrono::Local::now().date_naive();
        assert!(has(&h, &fmt::month_title(today.year(), today.month0() as usize)));
        assert!(has(&h, "На этот день задач нет"));
        h.state_mut().cfg.work_day.zone = "local".into();
        add_line(&mut h, "Созвон 14:30");
        // днём 14:30 может быть уже в прошлом — тогда карточка просит подтвердить
        if has(&h, "Всё равно добавить") {
            click(&mut h, Role::Button, "Всё равно добавить");
        }
        assert_eq!(h.state().tasks().on(today).len(), 1);
        assert_eq!(h.state().tasks().on(today)[0].title, "Созвон");
        assert!(has_text(&h, "14:30") && has(&h, "Созвон"));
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

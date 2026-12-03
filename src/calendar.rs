//! Календарь планировщика — минималистичная карточка M3. Шапка: раздельные «Месяц» и «Год» (щелчок
//! открывает внутри карточки сетку выбора: 12 месяцев или 12 лет с листанием десятилетий), стрелки
//! «Назад» / «Вперёд», «Сегодня» и режимы Год | Месяц | Неделя.
//!
//! Всё нарисовано фигурами; у каждого нажимаемого места есть подпись для экранного диктора (по ней же
//! ищут тесты) и курсор-рука. Смена вида — короткое проявление со сдвигом в сторону листания (`ANIM`),
//! выбранный режим подсвечивается плашкой, которая переезжает. Высота карточки во всех режимах одна —
//! окно не «прыгает».
use crate::fonts::ui_bold;
use crate::format as fmt;
use crate::i18n::t;
use crate::tasks::Store;
use crate::theme::{alpha, M3};
use chrono::{Datelike, Days, Months, NaiveDate};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui};

const PAD: f32 = 14.0;
/// Ширина дня в режимах «Месяц» и «Неделя».
const CELL: f32 = 48.0;
/// Ширина карточки в режимах «Месяц» и «Неделя» (в режиме «Год» — вся ширина окна).
pub const WIDTH: f32 = 7.0 * CELL + 2.0 * PAD;
const HEAD_H: f32 = 32.0;
const BAR_H: f32 = 30.0;
const BODY_H: f32 = 330.0;
/// Высота карточки — одна для всех режимов и пикеров.
pub const HEIGHT: f32 = PAD + HEAD_H + 8.0 + BAR_H + 12.0 + BODY_H + PAD;
/// Длительность перехода между видами, с.
pub const ANIM: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Year,
    Month,
    Week,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Year, Mode::Month, Mode::Week];

    pub fn id(self) -> &'static str {
        match self {
            Mode::Year => "year",
            Mode::Month => "month",
            Mode::Week => "week",
        }
    }

    /// Из конфига; неизвестное и пустое — месяц.
    pub fn from_id(s: &str) -> Self {
        match s {
            "year" => Mode::Year,
            "week" => Mode::Week,
            _ => Mode::Month,
        }
    }

    fn label(self) -> String {
        t(match self {
            Mode::Year => "Год",
            Mode::Month => "Месяц",
            Mode::Week => "Неделя",
        })
    }
}

/// Сетка быстрого выбора внутри карточки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    Month,
    Year,
}

/// Что сделал пользователь (применяется после рисования кадра).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Step(i32),
    Today,
    Mode(Mode),
    Picker(Picker),
    PickMonth(u32),
    PickYear(i32),
    OpenMonth(u32),
    Select(NaiveDate),
    Toggle(NaiveDate),
    /// Колесо над списком раскрытого дня: сдвиг и предел прокрутки.
    Scroll(f32, f32),
    Close,
}

pub struct Calendar {
    pub mode: Mode,
    /// Опорная дата: в режимах «Год» и «Месяц» — первое число показанного месяца, в «Неделе» — любой
    /// день показанной недели.
    pub cursor: NaiveDate,
    pub selected: NaiveDate,
    pub picker: Option<Picker>,
    /// Первый год десятилетия в пикере года.
    pub decade: i32,
    /// Раскрытый день в режиме «Неделя» (аккордеон: раскрыт не больше одного).
    pub open: Option<NaiveDate>,
    /// Прокрутка списка задач раскрытого дня, px.
    pub scroll: f32,
    /// Новый вид ждёт начала перехода: направление (−1 назад, 1 вперёд, 0 — смена режима или пикера).
    kick: Option<f32>,
    changed_at: f64,
    dir: f32,
}

pub fn week_start(d: NaiveDate) -> NaiveDate {
    d - Days::new(d.weekday().num_days_from_monday() as u64)
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn ym(year: i32, month0: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month0 + 1, 1).unwrap_or_default()
}

fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let r = if n >= 0 { d.checked_add_months(Months::new(n as u32)) } else { d.checked_sub_months(Months::new(n.unsigned_abs())) };
    r.unwrap_or(d)
}

fn decade_of(year: i32) -> i32 {
    year - year.rem_euclid(10)
}

impl Calendar {
    pub fn new(today: NaiveDate, mode: Mode) -> Self {
        let cursor = if mode == Mode::Week { today } else { first_of(today) };
        Self { mode, cursor, selected: today, picker: None, decade: decade_of(today.year()), open: Some(today), scroll: 0.0, kick: None, changed_at: f64::NEG_INFINITY, dir: 0.0 }
    }

    /// Месяц и год в шапке. У недели — месяц её четверга: в нём бо́льшая часть её дней.
    pub fn shown(&self) -> NaiveDate {
        match self.mode {
            Mode::Week => week_start(self.cursor) + Days::new(3),
            _ => self.cursor,
        }
    }

    fn kick(&mut self, dir: f32) {
        self.kick = Some(dir);
    }

    /// Стрелки: шаг зависит от того, что на экране.
    pub fn step(&mut self, n: i32) {
        match (self.picker, self.mode) {
            (Some(Picker::Year), _) => self.decade += 10 * n,
            (Some(Picker::Month), _) | (None, Mode::Year) => self.cursor = add_months(self.cursor, 12 * n),
            (None, Mode::Month) => self.cursor = add_months(first_of(self.cursor), n),
            (None, Mode::Week) => self.cursor = self.cursor + chrono::Duration::days(7 * n as i64),
        }
        self.kick(n.signum() as f32);
    }

    pub fn go_today(&mut self, today: NaiveDate) {
        let dir = match today.cmp(&self.shown()) {
            std::cmp::Ordering::Less => -1.0,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => 1.0,
        };
        self.picker = None;
        self.selected = today;
        self.cursor = if self.mode == Mode::Week { today } else { first_of(today) };
        self.decade = decade_of(today.year());
        self.open = Some(today);
        self.scroll = 0.0;
        self.kick(dir);
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode && self.picker.is_none() {
            return;
        }
        let anchor = self.shown();
        self.cursor = match mode {
            // неделя выбранного дня, если он в показанном месяце, иначе — первая неделя месяца
            Mode::Week if (self.selected.year(), self.selected.month()) == (anchor.year(), anchor.month()) => self.selected,
            _ => first_of(anchor),
        };
        self.mode = mode;
        self.picker = None;
        self.kick(0.0);
    }

    pub fn toggle_picker(&mut self, p: Picker) {
        self.picker = if self.picker == Some(p) { None } else { Some(p) };
        self.decade = decade_of(self.shown().year());
        self.kick(0.0);
    }

    pub fn pick_month(&mut self, month0: u32) {
        self.cursor = ym(self.shown().year(), month0);
        self.picker = None;
        self.kick(0.0);
    }

    pub fn pick_year(&mut self, year: i32) {
        self.cursor = ym(year, self.shown().month0());
        self.picker = None;
        self.kick(0.0);
    }

    /// Щелчок по месяцу в режиме «Год».
    pub fn open_month(&mut self, month0: u32) {
        self.cursor = ym(self.cursor.year(), month0);
        self.mode = Mode::Month;
        self.kick(0.0);
    }

    /// Щелчок по дню недели: выбрать его и раскрыть или свернуть.
    pub fn toggle_day(&mut self, d: NaiveDate) {
        self.selected = d;
        self.open = if self.open == Some(d) { None } else { Some(d) };
        self.scroll = 0.0;
    }

    pub fn select(&mut self, d: NaiveDate) {
        self.selected = d;
        if self.mode == Mode::Month && (d.year(), d.month()) != (self.cursor.year(), self.cursor.month()) {
            self.kick(if d < self.cursor { -1.0 } else { 1.0 });
            self.cursor = first_of(d);
        }
    }

    fn apply(&mut self, a: Act, today: NaiveDate) {
        match a {
            Act::Step(n) => self.step(n),
            Act::Today => self.go_today(today),
            Act::Mode(m) => self.set_mode(m),
            Act::Picker(p) => self.toggle_picker(p),
            Act::PickMonth(m) => self.pick_month(m),
            Act::PickYear(y) => self.pick_year(y),
            Act::OpenMonth(m) => self.open_month(m),
            Act::Select(d) => self.select(d),
            Act::Toggle(d) => self.toggle_day(d),
            Act::Scroll(dy, max) => self.scroll = (self.scroll - dy).clamp(0.0, max),
            Act::Close => {
                self.picker = None;
                self.kick(0.0);
            }
        }
    }

    /// Рисует карточку `width` × `height` (не ниже `HEIGHT`; в планировщике — на всю высоту окна).
    pub fn ui(&mut self, ui: &mut Ui, m3: &M3, today: NaiveDate, tasks: &Store, width: f32, height: f32) {
        let height = height.max(HEIGHT);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let base = ui.scope_id().with("calendar");
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::same(16), m3.surface_container_low);
        p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, m3.outline_variant), StrokeKind::Inside);

        let now = ui.input(|i| i.time);
        if let Some(dir) = self.kick.take() {
            self.changed_at = now;
            self.dir = dir;
        }
        let k = ((now - self.changed_at) as f32 / ANIM).clamp(0.0, 1.0);
        if k < 1.0 {
            ui.ctx().request_repaint();
        }
        let e = 1.0 - (1.0 - k).powi(3);

        let inner = rect.shrink(PAD);
        let mut act = None;
        let head = Rect::from_min_size(inner.min, vec2(inner.width(), HEAD_H));
        self.header(ui, &p, m3, head, base, &mut act);
        let bar = Rect::from_min_size(pos2(inner.min.x, head.max.y + 8.0), vec2(inner.width(), BAR_H));
        self.bar(ui, &p, m3, bar, base, &mut act);

        let body = Rect::from_min_size(pos2(inner.min.x, bar.max.y + 12.0), vec2(inner.width(), BODY_H + height - HEIGHT));
        let off = if self.dir != 0.0 { vec2(self.dir * 24.0 * (1.0 - e), 0.0) } else { vec2(0.0, 10.0 * (1.0 - e)) };
        let mut bp = p.with_clip_rect(body.expand2(vec2(PAD - 2.0, 4.0)));
        bp.set_opacity(e);
        let b = body.translate(off);
        match (self.picker, self.mode) {
            (Some(Picker::Month), _) => self.month_picker(ui, &bp, m3, b, today, base, &mut act),
            (Some(Picker::Year), _) => self.year_picker(ui, &bp, m3, b, today, base, &mut act),
            (None, Mode::Year) => self.year_view(ui, &bp, m3, b, today, base, &mut act),
            (None, Mode::Month) => self.month_view(ui, &bp, m3, b, today, tasks, base, &mut act),
            (None, Mode::Week) => self.week_view(ui, &bp, m3, b, today, tasks, base, &mut act),
        }
        if self.picker.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            act = Some(Act::Close);
        }
        if let Some(a) = act {
            self.apply(a, today);
            ui.ctx().request_repaint();
        }
    }

    /* ─────────────────────────── шапка ─────────────────────────── */

    fn header(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, base: Id, act: &mut Option<Act>) {
        let shown = self.shown();
        // текст «чипов» стоит вровень с сеткой, подложка при наведении выступает влево
        let mut x = r.min.x - 8.0;
        if self.mode != Mode::Year {
            let name = fmt::month_name(shown.month0() as usize);
            let font = FontId::new(18.0, ui_bold());
            let on = self.picker == Some(Picker::Month);
            let resp = chip(ui, p, m3, x, r, base.with("m"), &fmt::month_title(shown.year(), shown.month0() as usize), name, font, m3.on_surface, on);
            if resp.clicked() {
                *act = Some(Act::Picker(Picker::Month));
            }
            x = resp.rect.max.x + 2.0;
        }
        let on = self.picker == Some(Picker::Year);
        let resp = chip(ui, p, m3, x, r, base.with("y"), &t("Выбрать год"), &shown.year().to_string(), FontId::proportional(18.0), m3.on_surface_variant, on);
        if resp.clicked() {
            *act = Some(Act::Picker(Picker::Year));
        }

        // стрелки
        for (i, (label, n)) in [(t("Вперёд"), 1), (t("Назад"), -1)].into_iter().enumerate() {
            let c = pos2(r.max.x - 16.0 - i as f32 * 36.0, r.center().y);
            let hit_r = Rect::from_center_size(c, vec2(32.0, 32.0));
            let resp = hit(ui, hit_r, base.with(("arrow", n)), &label, None);
            if resp.hovered() {
                p.circle_filled(c, 16.0, alpha(m3.on_surface, 0.08));
            }
            chevron(p, c, n < 0, m3.on_surface_variant);
            if resp.clicked() {
                *act = Some(Act::Step(n));
            }
        }
    }

    fn bar(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, base: Id, act: &mut Option<Act>) {
        // сегментированный переключатель режимов; выбранная плашка переезжает
        let font = FontId::proportional(13.0);
        let labels: Vec<String> = Mode::ALL.iter().map(|m| m.label()).collect();
        let widest = labels.iter().map(|l| text_width(ui, l, &font)).fold(0.0, f32::max);
        let seg_w = (widest + 28.0).max(64.0);
        let seg = Rect::from_min_size(r.min, vec2(seg_w * 3.0, BAR_H));
        let index = Mode::ALL.iter().position(|m| *m == self.mode).unwrap_or(1) as f32;
        let slide = ui.ctx().animate_value_with_time(base.with("seg"), index, ANIM);
        let cr = CornerRadius::same((BAR_H / 2.0) as u8);
        let pill = Rect::from_min_size(pos2(seg.min.x + slide * seg_w, seg.min.y), vec2(seg_w, BAR_H));
        let dim = self.picker.is_some();
        p.rect_filled(pill, cr, if dim { alpha(m3.secondary_container, 0.5) } else { m3.secondary_container });
        p.rect_stroke(seg, cr, Stroke::new(1.0, m3.outline_variant), StrokeKind::Inside);
        for (i, (mode, label)) in Mode::ALL.iter().zip(&labels).enumerate() {
            let cell = Rect::from_min_size(pos2(seg.min.x + i as f32 * seg_w, seg.min.y), vec2(seg_w, BAR_H));
            let sel = *mode == self.mode;
            let resp = hit(ui, cell, base.with(("mode", i)), label, Some(sel));
            if resp.hovered() && !sel {
                p.rect_filled(cell.shrink(2.0), cr, alpha(m3.on_surface, 0.06));
            }
            let color = if sel { m3.on_secondary_container } else { m3.on_surface_variant };
            p.text(cell.center(), Align2::CENTER_CENTER, label, font.clone(), color);
            if resp.clicked() {
                *act = Some(Act::Mode(*mode));
            }
        }

        // «Сегодня» справа
        let label = t("Сегодня");
        let w = text_width(ui, &label, &font) + 28.0;
        let tr = Rect::from_min_size(pos2(r.max.x - w, r.min.y), vec2(w, BAR_H));
        let resp = hit(ui, tr, base.with("today"), &label, None);
        if resp.hovered() {
            p.rect_filled(tr, cr, alpha(m3.on_surface, 0.08));
        }
        p.rect_stroke(tr, cr, Stroke::new(1.0, m3.outline_variant), StrokeKind::Inside);
        p.text(tr.center(), Align2::CENTER_CENTER, &label, font, m3.primary);
        if resp.clicked() {
            *act = Some(Act::Today);
        }
    }

    /* ─────────────────────────── виды ─────────────────────────── */

    #[allow(clippy::too_many_arguments)]
    fn month_view(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, today: NaiveDate, tasks: &Store, base: Id, act: &mut Option<Act>) {
        let cw = r.width() / 7.0;
        let ox = r.min.x;
        weekday_row(p, m3, pos2(ox, r.min.y), cw, 22.0, 12.0);
        let ch = (r.height() - 22.0) / 6.0;
        let month = self.cursor;
        let start = week_start(month);
        // всегда шесть недель: высота не зависит от месяца
        for i in 0..42u64 {
            let d = start + Days::new(i);
            let cell = Rect::from_min_size(pos2(ox + (i % 7) as f32 * cw, r.min.y + 22.0 + (i / 7) as f32 * ch), vec2(cw, ch));
            let resp = hit(ui, cell, base.with(("day", i)), &fmt::long_date(&d), Some(d == self.selected));
            let c = cell.center();
            let rad = 17.0;
            let mine = d.month() == month.month();
            let color = if d == today {
                p.circle_filled(c, rad, m3.primary);
                m3.on_primary
            } else if mine {
                m3.on_surface
            } else {
                alpha(m3.on_surface_variant, 0.45)
            };
            if d == self.selected && d != today {
                p.circle_stroke(c, rad, Stroke::new(1.5, m3.primary));
            } else if resp.hovered() && d != today {
                p.circle_filled(c, rad, alpha(m3.on_surface, 0.08));
            }
            let font = if d == today { FontId::new(14.0, ui_bold()) } else { FontId::proportional(14.0) };
            p.text(c, Align2::CENTER_CENTER, d.day(), font, color);
            // загруженность дня — одна, две или три точки (1, 2–4, 5 и больше дел)
            let n = tasks.on(d).iter().filter(|t| !t.done).count();
            if n > 0 {
                let dot = if d == today { m3.on_primary } else if mine { m3.tertiary } else { alpha(m3.tertiary, 0.5) };
                let dots = match n {
                    1 => 1,
                    2..=4 => 2,
                    _ => 3,
                };
                for j in 0..dots {
                    let dx = (j as f32 - (dots - 1) as f32 / 2.0) * 5.0;
                    p.circle_filled(c + vec2(dx, 11.0), 1.8, dot);
                }
            }
            if resp.clicked() {
                *act = Some(Act::Select(d));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn week_view(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, today: NaiveDate, tasks: &Store, base: Id, act: &mut Option<Act>) {
        // аккордеон: строка дня — дата столбиком, сводка задач и «+» справа; щелчок раскрывает день
        // («−»), под датой — его задачи списком, остальные строки сжимаются. Высоты меняются плавно,
        // сумма всегда равна высоте карточки
        // свёрнутая строка — 30–40 px: раскрытому дню остаётся не меньше 150
        let collapsed = ((r.height() - 150.0) / 6.0).clamp(30.0, 40.0);
        let ws = week_start(self.cursor);
        let open_i = self.open.and_then(|o| (0..7u64).find(|i| ws + Days::new(*i) == o));
        let open_h = r.height() - 6.0 * collapsed;
        let even = r.height() / 7.0;
        let month = self.shown().month();
        let wd = fmt::weekdays_short();
        let font = FontId::proportional(12.0);
        let time_font = FontId::new(12.0, ui_bold());
        let mut y = r.min.y;
        for i in 0..7u64 {
            let d = ws + Days::new(i);
            let target = match open_i {
                Some(o) if o == i => open_h,
                Some(_) => collapsed,
                None => even,
            };
            let h = ui.ctx().animate_value_with_time(base.with(("wh", i)), target, ANIM);
            let k = ui.ctx().animate_value_with_time(base.with(("wk", i)), if open_i == Some(i) { 1.0 } else { 0.0 }, ANIM);
            let row = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), h));
            y += h;
            let head = Rect::from_min_size(row.min, vec2(row.width(), collapsed.min(h)));
            let resp = hit(ui, row, base.with(("wday", i)), &fmt::long_date(&d), Some(d == self.selected));
            let bg = row.expand2(vec2(6.0, -2.0));
            let cr = CornerRadius::same(12);
            let is_today = d == today;
            if k > 0.01 {
                p.rect_filled(bg, cr, alpha(m3.on_surface, 0.05 * k));
            }
            if is_today {
                p.rect_filled(bg, cr, alpha(m3.primary, 0.12));
            } else if resp.hovered() {
                p.rect_filled(bg, cr, alpha(m3.on_surface, 0.05));
            }
            if d == self.selected && !is_today {
                p.rect_stroke(bg, cr, Stroke::new(1.0, alpha(m3.primary, 0.7)), StrokeKind::Inside);
            }
            let rp = p.with_clip_rect(row.intersect(p.clip_rect()));
            let cy = head.center().y;
            let past = d < today;
            let cx = row.min.x + 18.0;
            let wd_color = if is_today { m3.primary } else { alpha(m3.on_surface_variant, if i >= 5 || past { 0.6 } else { 0.9 }) };
            rp.text(pos2(cx, cy - 8.0), Align2::CENTER_CENTER, wd[i as usize], FontId::proportional(10.0), wd_color);
            let color = if is_today {
                m3.primary
            } else if past || d.month() != month {
                alpha(m3.on_surface_variant, 0.7)
            } else {
                m3.on_surface
            };
            rp.text(pos2(cx, cy + 6.5), Align2::CENTER_CENTER, d.day(), FontId::new(14.0, ui_bold()), color);

            // «+» / «−» справа, как у раскрывающихся блоков
            let sc = pos2(row.max.x - 10.0, cy);
            let sign = alpha(m3.on_surface_variant, if resp.hovered() { 1.0 } else { 0.7 });
            rp.hline(sc.x - 5.0..=sc.x + 5.0, sc.y, Stroke::new(1.5, sign));
            let v = 5.0 * (1.0 - k);
            if v > 0.2 {
                rp.vline(sc.x, sc.y - v..=sc.y + v, Stroke::new(1.5, sign));
            }

            let list = tasks.on(d);
            let quiet_of = |done: bool| done || past;
            if k < 0.5 {
                // свёрнутый день: задачи в строку, что не влезает целиком — «+N»
                let mut sp = rp.clone();
                sp.multiply_opacity(1.0 - k * 2.0);
                let mut x = row.min.x + 48.0;
                let right = row.max.x - 26.0;
                for (j, task) in list.iter().enumerate() {
                    let left = list.len() - j;
                    let reserve = if left > 1 { 28.0 } else { 0.0 };
                    let time = task.time.map(|tm| tm.format("%H:%M").to_string());
                    let tw = time.as_ref().map(|s| text_width(ui, s, &time_font) + 6.0).unwrap_or(0.0);
                    let full = tw + text_width(ui, &task.title, &font) + 20.0;
                    let room = right - x - reserve;
                    let title = if full <= room {
                        task.title.clone()
                    } else if j == 0 {
                        fit(ui, &task.title, &font, room - 20.0 - tw)
                    } else {
                        sp.text(pos2(x + 2.0, cy), Align2::LEFT_CENTER, format!("+{left}"), font.clone(), m3.on_surface_variant);
                        break;
                    };
                    let w = (tw + text_width(ui, &title, &font) + 20.0).min(room);
                    let pill = Rect::from_min_size(pos2(x, cy - 12.0), vec2(w, 24.0));
                    let quiet = quiet_of(task.done);
                    let (fill, fg) = if quiet { (alpha(m3.on_surface_variant, 0.08), alpha(m3.on_surface_variant, 0.7)) } else { (alpha(m3.tertiary, 0.14), m3.on_surface) };
                    sp.rect_filled(pill, CornerRadius::same(12), fill);
                    let mut tx = pill.min.x + 10.0;
                    if let Some(time) = time {
                        sp.text(pos2(tx, cy), Align2::LEFT_CENTER, time, time_font.clone(), if quiet { fg } else { m3.primary });
                        tx += tw;
                    }
                    let tr = sp.text(pos2(tx, cy), Align2::LEFT_CENTER, &title, font.clone(), fg);
                    if task.done {
                        sp.hline(tr.x_range(), cy, Stroke::new(1.0, fg));
                    }
                    x = pill.max.x + 6.0;
                }
            } else {
                // раскрытый день: сводка в шапке, ниже — задачи списком
                let mut ep = rp.clone();
                ep.multiply_opacity((k - 0.5) * 2.0);
                let done_n = list.iter().filter(|t| t.done).count();
                let summary = if list.is_empty() {
                    t("Задач нет")
                } else if done_n == list.len() {
                    format!("{} · {}", fmt::tasks_count(list.len()), t("всё сделано"))
                } else if done_n > 0 {
                    format!("{} · {} {done_n}", fmt::tasks_count(list.len()), t("сделано"))
                } else {
                    fmt::tasks_count(list.len())
                };
                ep.text(pos2(row.min.x + 48.0, cy), Align2::LEFT_CENTER, summary, font.clone(), m3.on_surface_variant);
                // список прокручивается колесом; справа тонкая полоса, если не влезает
                let line_h = 21.0;
                let area = Rect::from_min_max(pos2(row.min.x + 44.0, head.max.y), pos2(row.max.x, row.max.y - 4.0));
                let content = list.len() as f32 * line_h;
                let max = (content - area.height()).max(0.0);
                let off = self.scroll.min(max);
                if max > 0.0 && ui.rect_contains_pointer(area) {
                    let dy = ui.input(|i| i.smooth_scroll_delta().y);
                    if dy != 0.0 {
                        *act = Some(Act::Scroll(dy, max));
                    }
                }
                let lp = ep.with_clip_rect(area.intersect(ep.clip_rect()));
                for (j, task) in list.iter().enumerate() {
                    let ly = area.min.y + j as f32 * line_h + line_h / 2.0 - off;
                    if ly < area.min.y - line_h || ly > area.max.y + line_h {
                        continue;
                    }
                    let quiet = quiet_of(task.done);
                    let fg = if quiet { alpha(m3.on_surface_variant, 0.7) } else { m3.on_surface };
                    lp.circle_filled(pos2(row.min.x + 52.0, ly), 2.5, if quiet { alpha(m3.on_surface_variant, 0.4) } else { m3.tertiary });
                    let mut tx = row.min.x + 62.0;
                    if let Some(tm) = task.time {
                        lp.text(pos2(tx, ly), Align2::LEFT_CENTER, tm.format("%H:%M").to_string(), time_font.clone(), if quiet { fg } else { m3.primary });
                    }
                    tx += 44.0;
                    let title = fit(ui, &task.title, &font, row.max.x - 26.0 - tx);
                    let tr = lp.text(pos2(tx, ly), Align2::LEFT_CENTER, &title, font.clone(), fg);
                    if task.done {
                        lp.hline(tr.x_range(), ly, Stroke::new(1.0, fg));
                    }
                }
                if max > 0.0 {
                    let track = Rect::from_min_max(pos2(row.max.x - 12.0, area.min.y + 2.0), pos2(row.max.x - 9.0, area.max.y - 2.0));
                    let th = (track.height() * area.height() / content).max(16.0);
                    let ty = track.min.y + (track.height() - th) * off / max;
                    ep.rect_filled(track, CornerRadius::same(2), alpha(m3.on_surface_variant, 0.12));
                    ep.rect_filled(Rect::from_min_size(pos2(track.min.x, ty), vec2(track.width(), th)), CornerRadius::same(2), alpha(m3.on_surface_variant, 0.55));
                }
            }
            if resp.clicked() {
                *act = Some(Act::Toggle(d));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn year_view(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, today: NaiveDate, base: Id, act: &mut Option<Act>) {
        // в духе календаря Apple: просторная сетка месяцев с почти квадратными днями, крупные названия
        // месяцев акцентным цветом, дни недели одной буквой, выходные тише, сегодня — залитый кружок.
        // Широкая карточка — 6 × 2 (иначе строки сплющиваются), узкая (во время расширения) — 4 × 3
        let year = self.cursor.year();
        // сетку месяцев (3, 4 или 6 столбцов) выбираем под размер карточки: чтобы дни были крупнее
        let gap = vec2(32.0, 22.0);
        let head = 26.0 + 16.0;
        let cell = |cols: u32| {
            let rows = 12 / cols;
            let cw = (r.width() - gap.x * (cols - 1) as f32) / cols as f32 / 7.0;
            let rh = ((r.height() - gap.y * (rows - 1) as f32) / rows as f32 - head) / 6.0;
            cw.min(rh * 1.4)
        };
        let cols = [3u32, 4, 6].into_iter().max_by(|a, b| cell(*a).total_cmp(&cell(*b))).unwrap_or(4);
        let rows = 12 / cols;
        let mw = (r.width() - gap.x * (cols - 1) as f32) / cols as f32;
        let mh = (r.height() - gap.y * (rows - 1) as f32) / rows as f32;
        let wd = fmt::weekdays_short();
        for m0 in 0..12u32 {
            let (cx, cy) = ((m0 % cols) as f32, (m0 / cols) as f32);
            let mr = Rect::from_min_size(pos2(r.min.x + cx * (mw + gap.x), r.min.y + cy * (mh + gap.y)), vec2(mw, mh));
            let resp = hit(ui, mr, base.with(("mini", m0)), &fmt::month_title(year, m0 as usize), None);
            if resp.hovered() {
                p.rect_filled(mr.expand(6.0), CornerRadius::same(12), alpha(m3.on_surface, 0.04));
            }
            let this = year == today.year() && m0 == today.month0();
            let title_h = 26.0;
            p.text(pos2(mr.min.x + 1.0, mr.min.y + 10.0), Align2::LEFT_CENTER, fmt::month_name(m0 as usize), FontId::new(16.0, ui_bold()), if this || resp.hovered() { m3.primary } else { alpha(m3.primary, 0.85) });
            let cw = mw / 7.0;
            let wd_h = 16.0;
            for (i, w) in wd.iter().enumerate() {
                let letter: String = w.chars().take(1).collect::<String>().to_uppercase();
                p.text(pos2(mr.min.x + (i as f32 + 0.5) * cw, mr.min.y + title_h + wd_h / 2.0), Align2::CENTER_CENTER, letter, FontId::proportional(10.0), alpha(m3.on_surface_variant, if i >= 5 { 0.55 } else { 0.8 }));
            }
            let top = mr.min.y + title_h + wd_h;
            let rh = (mr.max.y - top) / 6.0;
            let size = (rh * 0.6).min(cw * 0.48).clamp(9.0, 13.0);
            let first = ym(year, m0);
            let lead = first.weekday().num_days_from_monday();
            let mut d = first;
            while d.month0() == m0 {
                let i = lead + d.day0();
                let col = i % 7;
                let c = pos2(mr.min.x + (col as f32 + 0.5) * cw, top + ((i / 7) as f32 + 0.5) * rh);
                let (color, font) = if d == today {
                    p.circle_filled(c, (rh.min(cw) / 2.0).min(11.0), m3.primary);
                    (m3.on_primary, FontId::new(size, ui_bold()))
                } else if col >= 5 {
                    (alpha(m3.on_surface_variant, 0.75), FontId::proportional(size))
                } else {
                    (m3.on_surface, FontId::proportional(size))
                };
                p.text(c, Align2::CENTER_CENTER, d.day(), font, color);
                d = d + Days::new(1);
            }
            if resp.clicked() {
                *act = Some(Act::OpenMonth(m0));
            }
        }
    }

    /* ─────────────────────────── пикеры ─────────────────────────── */

    #[allow(clippy::too_many_arguments)]
    fn month_picker(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, today: NaiveDate, base: Id, act: &mut Option<Act>) {
        let shown = self.shown();
        let year = shown.year();
        p.text(pos2(r.min.x, r.min.y + 10.0), Align2::LEFT_CENTER, year.to_string(), FontId::proportional(13.0), m3.on_surface_variant);
        let items: Vec<(String, String, bool, bool)> = (0..12u32)
            .map(|m0| {
                let now = year == today.year() && m0 == today.month0();
                (fmt::month_short(m0 as usize).to_string(), fmt::month_name(m0 as usize).to_string(), now, m0 == shown.month0())
            })
            .collect();
        if let Some(i) = pick_grid(ui, p, m3, r, base.with("mpick"), &items, |_| false) {
            *act = Some(Act::PickMonth(i as u32));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn year_picker(&self, ui: &Ui, p: &Painter, m3: &M3, r: Rect, today: NaiveDate, base: Id, act: &mut Option<Act>) {
        let shown = self.shown().year();
        let (a, b) = (self.decade, self.decade + 9);
        p.text(pos2(r.min.x, r.min.y + 10.0), Align2::LEFT_CENTER, format!("{a} – {b}"), FontId::proportional(13.0), m3.on_surface_variant);
        // десятилетие и по году с краёв, как в календаре Windows
        let years: Vec<i32> = (a - 1..=b + 1).collect();
        let items: Vec<(String, String, bool, bool)> = years.iter().map(|y| (y.to_string(), y.to_string(), *y == today.year(), *y == shown)).collect();
        if let Some(i) = pick_grid(ui, p, m3, r, base.with("ypick"), &items, |i| i == 0 || i == 11) {
            *act = Some(Act::PickYear(years[i]));
        }
    }
}

/* ─────────────────────────── мелочи ─────────────────────────── */

/// Нажимаемое место: подпись для диктора, курсор-рука.
fn hit(ui: &Ui, rect: Rect, id: Id, label: &str, selected: Option<bool>) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let label = label.to_string();
    match selected {
        Some(s) => resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, s, &label)),
        None => resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label)),
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// «Чип» в шапке: текст без рамки, подложка — при наведении и пока открыт его пикер.
#[allow(clippy::too_many_arguments)]
fn chip(ui: &Ui, p: &Painter, m3: &M3, x: f32, row: Rect, id: Id, label: &str, text: &str, font: FontId, color: Color32, on: bool) -> Response {
    let w = text_width(ui, text, &font) + 16.0;
    let r = Rect::from_min_size(pos2(x, row.min.y), vec2(w, row.height()));
    let resp = hit(ui, r, id, label, Some(on));
    let cr = CornerRadius::same(10);
    if on {
        p.rect_filled(r, cr, m3.secondary_container);
    } else if resp.hovered() {
        p.rect_filled(r, cr, alpha(m3.on_surface, 0.08));
    }
    p.text(r.center(), Align2::CENTER_CENTER, text, font, if on { m3.on_secondary_container } else { color });
    resp
}

fn chevron(p: &Painter, c: Pos2, left: bool, color: Color32) {
    let s = if left { 1.0 } else { -1.0 };
    let pts = vec![c + vec2(2.5 * s, -5.0), c + vec2(-2.5 * s, 0.0), c + vec2(2.5 * s, 5.0)];
    p.line(pts, Stroke::new(1.8, color));
}

fn weekday_row(p: &Painter, m3: &M3, at: Pos2, cw: f32, h: f32, size: f32) {
    for (i, wd) in fmt::weekdays_short().iter().enumerate() {
        p.text(pos2(at.x + (i as f32 + 0.5) * cw, at.y + h / 2.0), Align2::CENTER_CENTER, wd, FontId::proportional(size), alpha(m3.on_surface_variant, if i >= 5 { 0.7 } else { 1.0 }));
    }
}

/// Сетка выбора 4 × 3 под строкой-подписью. `items`: (текст, подпись для диктора, «сейчас», «показан»).
fn pick_grid(ui: &Ui, p: &Painter, m3: &M3, r: Rect, base: Id, items: &[(String, String, bool, bool)], faded: impl Fn(usize) -> bool) -> Option<usize> {
    let top = r.min.y + 28.0;
    let (cw, ch) = (r.width() / 4.0, (r.max.y - top) / 3.0);
    let mut out = None;
    for (i, (text, label, now, shown)) in items.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(r.min.x + (i % 4) as f32 * cw, top + (i / 4) as f32 * ch), vec2(cw, ch));
        let pill = Rect::from_center_size(cell.center(), vec2((cw - 12.0).min(72.0), 40.0));
        let resp = hit(ui, pill, base.with(i), label, Some(*shown));
        let cr = CornerRadius::same(20);
        let color = if *now {
            p.rect_filled(pill, cr, m3.primary);
            m3.on_primary
        } else if faded(i) {
            alpha(m3.on_surface_variant, 0.5)
        } else {
            m3.on_surface
        };
        if *shown && !*now {
            p.rect_stroke(pill, cr, Stroke::new(1.5, m3.primary), StrokeKind::Inside);
        } else if resp.hovered() && !*now {
            p.rect_filled(pill, cr, alpha(m3.on_surface, 0.08));
        }
        let font = if *now || *shown { FontId::new(14.0, ui_bold()) } else { FontId::proportional(14.0) };
        p.text(pill.center(), Align2::CENTER_CENTER, text, font, color);
        if resp.clicked() {
            out = Some(i);
        }
    }
    out
}

fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.ctx().fonts_mut(|f| f.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)).size().x
}

/// Текст, урезанный до ширины `w` с «…».
fn fit(ui: &Ui, text: &str, font: &FontId, w: f32) -> String {
    if text_width(ui, text, font) <= w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (1..chars.len()).rev() {
        let s: String = chars[..n].iter().collect::<String>() + "…";
        if text_width(ui, &s, font) <= w {
            return s;
        }
    }
    "…".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn arrows_step_by_what_is_shown() {
        let today = d(2026, 12, 3);
        let mut c = Calendar::new(today, Mode::Month);
        assert_eq!(c.cursor, d(2026, 12, 1));
        c.step(1);
        assert_eq!(c.cursor, d(2027, 1, 1));
        c.step(-2);
        assert_eq!(c.cursor, d(2026, 11, 1));
        c.set_mode(Mode::Year);
        c.step(1);
        assert_eq!(c.cursor.year(), 2027);
        c.set_mode(Mode::Week);
        let before = c.cursor;
        c.step(1);
        assert_eq!(c.cursor, before + Days::new(7));
        // пикер года листает десятилетия, пикер месяца — годы
        c.toggle_picker(Picker::Year);
        assert_eq!(c.decade, 2020);
        c.step(1);
        assert_eq!(c.decade, 2030);
        c.toggle_picker(Picker::Month);
        assert_eq!(c.picker, Some(Picker::Month));
        let y = c.shown().year();
        c.step(-1);
        assert_eq!(c.shown().year(), y - 1);
    }

    #[test]
    fn week_shows_the_month_of_its_thursday() {
        // неделя 28 дек 2026 – 3 янв 2027: четверг — 31 декабря
        let mut c = Calendar::new(d(2026, 12, 30), Mode::Week);
        assert_eq!(week_start(c.cursor), d(2026, 12, 28));
        assert_eq!((c.shown().year(), c.shown().month()), (2026, 12));
        c.step(1);
        assert_eq!((c.shown().year(), c.shown().month()), (2027, 1));
    }

    #[test]
    fn modes_keep_the_place() {
        let today = d(2026, 12, 3);
        let mut c = Calendar::new(today, Mode::Month);
        c.select(d(2026, 12, 17));
        c.set_mode(Mode::Week);
        assert_eq!(week_start(c.cursor), d(2026, 12, 14));
        c.set_mode(Mode::Month);
        assert_eq!(c.cursor, d(2026, 12, 1));
        c.set_mode(Mode::Year);
        c.open_month(2);
        assert_eq!((c.mode, c.cursor), (Mode::Month, d(2026, 3, 1)));
        // выбранный день не из показанного месяца — неделя начинается с 1-го числа
        c.set_mode(Mode::Week);
        assert_eq!(week_start(c.cursor), week_start(d(2026, 3, 1)));
        c.go_today(today);
        assert_eq!((c.selected, week_start(c.cursor)), (today, week_start(today)));
    }

    #[test]
    fn task_counts_read_naturally() {
        let _l = crate::i18n::lock_lang("ru");
        let words: Vec<String> = [1, 2, 5, 11, 21, 22, 50].iter().map(|n| fmt::tasks_count(*n)).collect();
        assert_eq!(words, ["1 задача", "2 задачи", "5 задач", "11 задач", "21 задача", "22 задачи", "50 задач"]);
    }

    #[test]
    fn pickers_jump_and_close() {
        let today = d(2026, 12, 3);
        let mut c = Calendar::new(today, Mode::Month);
        c.toggle_picker(Picker::Month);
        c.pick_month(4);
        assert_eq!((c.picker, c.cursor), (None, d(2026, 5, 1)));
        c.toggle_picker(Picker::Year);
        c.pick_year(2031);
        assert_eq!((c.picker, c.cursor), (None, d(2031, 5, 1)));
        c.toggle_picker(Picker::Year);
        c.toggle_picker(Picker::Year);
        assert_eq!(c.picker, None);
        // щелчок по «хвосту» соседнего месяца переключает месяц
        c.select(d(2031, 4, 28));
        assert_eq!(c.cursor, d(2031, 4, 1));
        assert_eq!(Mode::from_id(""), Mode::Month);
        assert_eq!(Mode::from_id(Mode::Week.id()), Mode::Week);
    }

    /// Карточка календаря сама по себе: состояние и задачи.
    fn card(cal: Calendar, store: Store, today: NaiveDate) -> egui_kittest::Harness<'static, (Calendar, Store)> {
        let m3 = M3::build("#3F51B5", true);
        egui_kittest::Harness::builder()
            .with_size([WIDTH + 40.0, HEIGHT + 40.0])
            .with_max_steps(8)
            .allow_missing_glyphs()
            .with_context_setup(|ctx| ctx.set_fonts(crate::fonts::test_definitions()))
            .build_ui_state(move |ui, (cal, store): &mut (Calendar, Store)| cal.ui(ui, &m3, today, store, WIDTH, HEIGHT), (cal, store))
    }

    #[test]
    fn week_rows_show_tasks_as_pills() {
        let _l = crate::i18n::lock_lang("ru");
        // четверг 3 декабря 2026, неделя 30 ноября – 6 декабря; раскрыт сегодняшний день
        let today = d(2026, 12, 3);
        let mut store = Store::default();
        // прошедший день: задача со временем, сделанная — тихая и зачёркнутая
        assert!(store.add(d(2026, 11, 30), "Созвон 09:30"));
        store.tasks[0].done = true;
        // длинное название первой задачи урезается «…»
        store.add(d(2026, 12, 1), &"Очень длинное название задачи, которое не помещается в строку ".repeat(3));
        // много задач: что не влезло — «+N»
        for i in 0..6 {
            store.add(d(2026, 12, 4), &format!("Задача номер {i} 1{i}:00"));
        }
        store.add(d(2026, 12, 5), "Короткая");
        // сегодня: длинный список, одна задача сделана — строки ниже видимой области не рисуются
        store.add(today, "Сегодня 12:00");
        for i in 0..30 {
            store.add(today, &format!("Дело {i}"));
        }
        let first_today = store.on(today)[0].id;
        store.get_mut(first_today).unwrap().done = true;
        let mut h = card(Calendar::new(today, Mode::Week), store, today);
        h.run();
        let (c, _) = h.state();
        assert_eq!((c.mode, c.open), (Mode::Week, Some(today)));
        let shapes = h.output().shapes.len();
        assert!(shapes > 0);
        // щелчок по свёрнутому дню раскрывает его, повторный — сворачивает
        let label = fmt::long_date(&d(2026, 12, 4));
        egui_kittest::kittest::Queryable::get_by_label(&h, &label).click();
        h.run();
        assert_eq!(h.state().0.open, Some(d(2026, 12, 4)));
        egui_kittest::kittest::Queryable::get_by_label(&h, &label).click();
        h.run();
        assert_eq!(h.state().0.open, None);
        // раскрыт прошедший день, где всё сделано
        egui_kittest::kittest::Queryable::get_by_label(&h, &fmt::long_date(&d(2026, 11, 30))).click();
        h.run();
        assert_eq!(h.state().0.open, Some(d(2026, 11, 30)));
    }

    #[test]
    fn fit_cuts_with_an_ellipsis() {
        let ctx = crate::fonts::test_context();
        let font = FontId::proportional(12.0);
        let mut out = vec![];
        let mut o = ctx.run_ui(Default::default(), |ui| {
            out = vec![fit(ui, "Короткая", &font, 500.0), fit(ui, "Очень длинное название", &font, 60.0), fit(ui, "Очень", &font, 0.0)];
        });
        o.textures_delta.clear();
        assert_eq!(out[0], "Короткая");
        assert!(out[1].ends_with('…') && out[1].chars().count() < 22);
        assert_eq!(out[2], "…");
    }

    #[test]
    fn escape_closes_the_picker_and_today_stays_put() {
        let today = d(2026, 12, 3);
        let mut c = Calendar::new(today, Mode::Week);
        c.toggle_picker(Picker::Month);
        let mut h = card(c, Store::default(), today);
        h.run();
        h.key_press(egui::Key::Escape);
        h.run();
        assert_eq!(h.state().0.picker, None);
        // «Сегодня», когда сегодня уже на экране, — без сдвига; повторный выбор того же режима ничего не меняет
        let c = &mut h.state_mut().0;
        c.go_today(today);
        assert_eq!(c.kick, Some(0.0));
        let before = c.cursor;
        c.set_mode(Mode::Week);
        assert_eq!((c.mode, c.cursor), (Mode::Week, before));
    }
}

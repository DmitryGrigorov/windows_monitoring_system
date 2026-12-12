//! Сцена капсулы: из конфига, метрик и состояния панели задач строит набор фигур epaint
//! с координатами от (0,0) и размер. Сцену рисует окно капсулы; тот же `build` пойдёт в
//! Live Preview настроек.
//!
//! Правило «ничего не прыгает»: у каждого числа зарезервирована ширина (в «ch» — ширине
//! цифры шрифта), строки не переносятся, ячейка рисуется и без показаний (прочерк).
//! Исключение — датчики, для которых нет источника (AIDA64 / LibreHardwareMonitor):
//! их подписи скрываются целиком, а не показывают прочерки.
use crate::config::{AppConfig, SensorId};
use crate::fonts::weight_family;
use crate::format as fmt;
use crate::i18n::t;
use crate::metrics::model::Metrics;
use crate::taskbar::TaskbarState;
use crate::theme::{alpha, ensure_contrast, Capsule, M3};
use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Color32, CornerRadius, FontId, Galley, Pos2, Rect, Shape, Vec2};
use std::sync::Arc;

pub struct Input<'a> {
    pub cfg: &'a AppConfig,
    pub m3: &'a M3,
    pub metrics: Option<&'a Metrics>,
    /// Загрузка CPU за последние такты (спарклайн).
    pub cpu_hist: &'a [f32],
    pub tb: &'a TaskbarState,
    /// Время в главном поясе виджета.
    pub zone: &'a crate::zones::ZoneTime,
    pub pomo: &'a Pomo,
    /// Сцена плавающей капсулы: свой набор блоков (`SensorSlot::floating`).
    pub floating: bool,
    /// Столбик: блоки друг под другом, разделители горизонтальные (только плавающая капсула).
    pub vertical: bool,
}

/// Состояние Pomodoro для кольца в капсуле.
#[derive(Clone, Debug, Default)]
pub struct Pomo {
    pub idle: bool,
    pub running: bool,
    pub is_break: bool,
    /// 0..1.
    pub progress: f32,
    /// «24:15».
    pub text: String,
}

/// Ширина кольца Pomodoro в блоке: щелчок по нему — старт / пауза, по остальному блоку — карточка.
pub const POMO_RING: f32 = 22.0;

pub struct Scene {
    pub shapes: Vec<Shape>,
    pub size: Vec2,
    /// Области блоков — для подсветки под курсором и (на следующих этапах) карточек.
    pub zones: Vec<(Rect, SensorId)>,
}

/// Отступы как в версии на React: между элементами ленты, по краям ленты, внутри блоков.
const ROOT_GAP: f32 = 4.0;
const ROOT_PAD: f32 = 4.0;
const TIME_PAD: f32 = 8.0;
const SENSOR_PAD: f32 = 6.0;
const ITEM_GAP: f32 = 4.0;
const LINE_K: f32 = 1.15;

/// Элемент строки: текст или микро-график.
struct Item {
    /// Зарезервированный размер.
    size: Vec2,
    /// Ширина самого текста и его сдвиг внутри зарезервированной ширины (текст прижат вправо) —
    /// по ним столбик ставит текст по центру.
    ink: f32,
    dx: f32,
    draw: Box<dyn Fn(Pos2, &mut Vec<Shape>)>,
}

impl Item {
    fn new(size: Vec2, draw: Box<dyn Fn(Pos2, &mut Vec<Shape>)>) -> Self {
        Self { size, ink: size.x, dx: 0.0, draw }
    }
}

struct Line {
    items: Vec<Item>,
    gap: f32,
    /// Высота строки (line-height), по ней строки складываются в ячейку.
    height: f32,
}

impl Line {
    fn width(&self) -> f32 {
        self.items.iter().map(|i| i.size.x).sum::<f32>() + self.gap * self.items.len().saturating_sub(1) as f32
    }

    /// `spread`: первый элемент слева, последний прижат к правому краю ячейки.
    fn draw(&self, origin: Pos2, width: f32, spread: bool, out: &mut Vec<Shape>) {
        let mut x = origin.x;
        let n = self.items.len();
        for (i, it) in self.items.iter().enumerate() {
            let ix = if spread && n > 1 && i == n - 1 { origin.x + width - it.size.x } else { x };
            (it.draw)(pos2(ix, origin.y + (self.height - it.size.y) / 2.0), out);
            x += it.size.x + self.gap;
        }
    }
}

struct Cell {
    top: Line,
    bottom: Option<Line>,
    /// Зарезервированная ширина.
    min_w: f32,
    spread: bool,
}

struct Ctx<'a> {
    egui: &'a egui::Context,
    /// Базовый размер шрифта (1em).
    em: f32,
    fg: Color32,
    /// Цвета капсулы по теме: фон и уровни текста с проверенным контрастом.
    pal: Capsule,
}

impl Ctx<'_> {
    fn galley(&self, text: &str, size: f32, weight: u32) -> Arc<Galley> {
        let font = FontId::new(size, weight_family(weight));
        self.egui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE))
    }

    /// Ширина цифры — единица резервирования ширины.
    fn ch(&self, size: f32, weight: u32) -> f32 {
        self.galley("0", size, weight).size().x
    }

    /// Текст с зарезервированной шириной `min_ch` (в цифрах), при `right` прижат вправо.
    fn text(&self, text: &str, size: f32, weight: u32, color: Color32, min_ch: f32, right: bool) -> Item {
        let g = self.galley(text, size, weight);
        // любой непрозрачный текст капсулы читается на её фоне (предупреждения, акцент Pomodoro)
        let color = if color.a() == 255 { ensure_contrast(color, self.pal.bg, 4.5) } else { color };
        let w = g.size().x.max(min_ch * self.ch(size, weight));
        let dx = if right { w - g.size().x } else { 0.0 };
        let h = g.size().y;
        let ink = g.size().x;
        Item { size: vec2(w, h), ink, dx, draw: Box::new(move |p, out| out.push(Shape::galley_with_override_text_color(p + vec2(dx, 0.0), g.clone(), color))) }
    }

    /// Верх и низ «чернил» текста (сами глифы, без межстрочных полей) от верха галереи.
    fn ink(&self, text: &str, size: f32, weight: u32) -> (f32, f32) {
        let g = self.galley(text, size, weight);
        let (mut top, mut bottom) = (f32::MAX, f32::MIN);
        for r in &g.rows {
            for gl in &r.row.glyphs {
                if gl.uv_rect.size.y > 0.0 {
                    let y = r.pos.y + gl.pos.y + gl.uv_rect.offset.y;
                    top = top.min(y);
                    bottom = bottom.max(y + gl.uv_rect.size.y);
                }
            }
        }
        if top > bottom {
            (0.0, g.size().y)
        } else {
            (top, bottom)
        }
    }

    /// Ширина образца в цифрах — резерв под самое длинное значение («100%»: знак % шире цифры).
    fn chars(&self, sample: &str, size: f32, weight: u32) -> f32 {
        self.galley(sample, size, weight).size().x / self.ch(size, weight)
    }

    /// Процент в верхней строке блока с местом под «100%».
    fn pct(&self, text: &str, color: Color32) -> Item {
        let size = self.top_size();
        self.text(text, size, 600, color, self.chars("100%", size, 600), true)
    }

    /// Подпись блока («CPU»): мелкая, полужирная, приглушённая — обычный текст, не плашка.
    fn label(&self, text: &str) -> Item {
        self.text(text, self.em * 0.78, 700, self.pal.label, 0.0, false)
    }

    fn top(&self, items: Vec<Item>) -> Line {
        Line { items, gap: ITEM_GAP, height: self.em * 1.08 * LINE_K }
    }

    fn bottom(&self, items: Vec<Item>) -> Line {
        Line { items, gap: ITEM_GAP, height: self.em * 0.9 * LINE_K }
    }

    fn top_size(&self) -> f32 {
        self.em * 1.08
    }

    fn bottom_size(&self) -> f32 {
        self.em * 0.9
    }
}

/// Полоса загрузки CPU: user / kernel / io / low (цвета htop).
fn cpu_bar(m: Option<&Metrics>, m3: &M3, fg: Color32) -> Item {
    let (w, h) = (34.0, 5.0);
    let segs: Vec<(f32, Color32)> = match m {
        Some(m) => {
            let b = m.cpu.total_breakdown;
            vec![(b.user, m3.user), (b.kernel, m3.kernel), (b.io, m3.io), (b.low, m3.low)]
        }
        None => vec![],
    };
    let bg = alpha(fg, 0.15);
    Item::new(
        vec2(w, h),
        Box::new(move |p, out| {
            out.push(Shape::rect_filled(Rect::from_min_size(p, vec2(w, h)), CornerRadius::same(3), bg));
            let mut x = 0.0;
            for (i, (v, col)) in segs.iter().enumerate() {
                let sw = (v.clamp(0.0, 100.0) / 100.0 * w).min(w - x);
                if sw > 0.2 {
                    let r = CornerRadius { nw: if i == 0 || x < 0.5 { 3 } else { 0 }, sw: if i == 0 || x < 0.5 { 3 } else { 0 }, ne: 0, se: 0 };
                    out.push(Shape::rect_filled(Rect::from_min_size(p + vec2(x, 0.0), vec2(sw, h)), r, *col));
                }
                x += sw;
            }
        }),
    )
}

/// Спарклайн фиксированного размера: `slots` точек по ширине, масштаб по `max`.
fn spark(values: &[f32], slots: usize, max: f32, w: f32, h: f32, color: Color32) -> Item {
    let vals: Vec<f32> = values.iter().rev().take(slots).rev().copied().collect();
    Item::new(
        vec2(w, h),
        Box::new(move |p, out| {
            if vals.len() < 2 {
                return;
            }
            let pts: Vec<Pos2> = vals
                .iter()
                .enumerate()
                .map(|(i, v)| p + vec2(i as f32 / (slots - 1).max(1) as f32 * w, h - (v / max).clamp(0.0, 1.0) * h))
                .collect();
            out.push(Shape::Path(PathShape::line(pts, PathStroke::new(1.4, color))));
        }),
    )
}

fn temp_color(cfg: &AppConfig, m3: &M3, c: Option<f32>, normal: Color32) -> Color32 {
    match c {
        Some(c) if c >= cfg.thresholds.temp_crit => m3.bad,
        Some(c) if c >= cfg.thresholds.temp_warn => m3.warn,
        _ => normal,
    }
}

fn sensor_cell(c: &Ctx, id: SensorId, i: &Input) -> Option<Cell> {
    let (cfg, m, m3) = (i.cfg, i.metrics, i.m3);
    let (ts, bs) = (c.top_size(), c.bottom_size());
    let dim = c.pal.dim;
    let pct = |v: Option<f32>| v.map(|v| format!("{:.0}%", v)).unwrap_or_else(|| "—".into());
    // Температура и мощность CPU есть только с AIDA64 или LibreHardwareMonitor: без источника
    // подписи скрыты. До первого замера считаем, что источник есть, — чтобы блок не прыгал.
    let cpu_sensors = m.is_none_or(|m| m.sensors.lhm || m.cpu.temp_c.is_some());
    Some(match id {
        SensorId::Time | SensorId::Pomodoro => return None,
        SensorId::Cpu => {
            let mut bottom = vec![];
            if cfg.taskbar.show_temps && cpu_sensors {
                let t = m.and_then(|m| m.cpu.temp_c);
                bottom.push(c.text(&fmt::temp(t), bs, 400, temp_color(cfg, m3, t, dim), 3.5, false));
            }
            match cfg.taskbar.cpu_graph.as_str() {
                "breakdown" => bottom.push(cpu_bar(m, m3, c.fg)),
                "spark" => bottom.push(spark(i.cpu_hist, 24, 100.0, 34.0, 10.0, m3.primary)),
                _ => {}
            }
            Cell {
                top: c.top(vec![c.label("CPU"), c.pct(&pct(m.map(|m| m.cpu.usage)), c.fg)]),
                bottom: Some(c.bottom(bottom)),
                min_w: 0.0,
                spread: true,
            }
        }
        SensorId::Gpu => {
            // Видеокарты нет вовсе — блока нет (до первого замера место зарезервировано).
            if m.is_some_and(|m| m.gpu.is_none()) {
                return None;
            }
            let g = m.and_then(|m| m.gpu.as_ref());
            let mut bottom = vec![];
            if cfg.taskbar.show_temps {
                let t = g.and_then(|g| g.temp_c);
                bottom.push(c.text(&fmt::temp(t), bs, 400, temp_color(cfg, m3, t, dim), 3.5, false));
            }
            // от 10 ГБ — без десятых: место нужно под «9.9» или «24», а не под «24.0» (просил автор)
            let gb = |b: u64| {
                let v = b as f64 / 1024.0 / 1024.0 / 1024.0;
                if v < 9.95 { format!("{v:.1}") } else { format!("{v:.0}") }
            };
            let vram = g.filter(|g| g.vram_total > 0).map(|g| format!("{}\u{a0}{}", gb(g.vram_used), t("ГБ"))).unwrap_or_default();
            let big = g.is_some_and(|g| g.vram_total as f64 >= 9.95 * 1024.0 * 1024.0 * 1024.0);
            let widest = ["9.9", if big { "99" } else { "9.9" }].iter().map(|n| c.chars(&format!("{n}\u{a0}{}", t("ГБ")), bs, 400)).fold(0.0, f32::max);
            bottom.push(c.text(&vram, bs, 400, dim, widest, true));
            Cell {
                top: c.top(vec![c.label("GPU"), c.pct(&pct(g.map(|g| g.usage)), c.fg)]),
                bottom: Some(c.bottom(bottom)),
                min_w: 0.0,
                spread: true,
            }
        }
        SensorId::Ram => {
            // Давление памяти окрашивает процент (норма — обычный цвет): отдельная точка не нужна.
            let color = match m.map(|m| m.memory.pressure_level) {
                Some("critical") => m3.bad,
                Some("warn") => m3.warn,
                _ => c.fg,
            };
            // Не больше 99 %: ровно 100 % занятой памяти не бывает, а без места под третью цифру блок
            // уже — процент стоит ближе к подписи, и под ним меньше пустоты (просил автор).
            let used = m.map(|m| (m.memory.in_use as f32 / m.memory.total.max(1) as f32 * 100.0).min(99.0));
            let (text, reserve) = match m {
                // узкий столбик: только занятое
                Some(m) if i.vertical => (format!("{}\u{a0}{}", fmt::gb(m.memory.in_use, 1), t("ГБ")), String::new()),
                Some(m) => {
                    let total = fmt::gb(m.memory.total, 0);
                    // ширина под самое длинное значение «NN.N/всего»: 9.9 → 10.0 не двигает блок
                    (format!("{}/{}\u{a0}{}", fmt::gb(m.memory.in_use, 1), total, t("ГБ")), format!("{}0.0/{}\u{a0}{}", "0".repeat(total.len().max(2) - 1), total, t("ГБ")))
                }
                None => ("—".into(), String::new()),
            };
            let reserve_ch = c.galley(&reserve, bs, 400).size().x / c.ch(bs, 400);
            Cell {
                top: c.top(vec![c.label("RAM"), c.text(&pct(used), ts, 600, color, c.chars("99%", ts, 600), true)]),
                bottom: Some(c.bottom(vec![c.text(&text, bs, 400, dim, reserve_ch, false)])),
                min_w: 0.0,
                spread: true,
            }
        }
        SensorId::Power => {
            // Блоку питания нужна мощность CPU (AIDA64 / LibreHardwareMonitor) или батарея.
            let has = m.is_none_or(|m| m.sensors.lhm || m.power.system_w.is_some() || m.power.battery_w.is_some());
            if !has {
                return None;
            }
            // Сумма CPU + GPU, только когда известны оба (одна видеокарта вводила бы в заблуждение); на ноутбуке — батарея.
            let total = m.and_then(|m| m.power.system_w.or(m.power.battery_w));
            let text = match total {
                Some(w) => format!("{:.0}\u{a0}{}", w, t("Вт")),
                None => format!("—\u{a0}{}", t("Вт")),
            };
            // компактно (просил автор): подпись сверху, мощность под ней, без графика
            Cell {
                top: c.top(vec![c.label("PWR")]),
                bottom: Some(c.bottom(vec![c.text(&text, bs, 600, c.fg, c.chars(&format!("999\u{a0}{}", t("Вт")), bs, 600), false)])),
                min_w: 0.0,
                spread: false,
            }
        }
        SensorId::Net | SensorId::Disk => {
            let (a, b, la, lb) = match (id, m) {
                (SensorId::Net, Some(m)) => (fmt::speed_short(m.net.rx_bps), fmt::speed_short(m.net.tx_bps), "↓", "↑"),
                (SensorId::Net, None) => ("—".into(), "—".into(), "↓", "↑"),
                (_, Some(m)) => (fmt::speed_short(m.disk.read_bps), fmt::speed_short(m.disk.write_bps), "R", "W"),
                (_, None) => ("—".into(), "—".into(), "R", "W"),
            };
            if i.vertical {
                let parts = |bps: Option<f64>| bps.map(fmt::speed_parts).unwrap_or_else(|| ("—".into(), String::new()));
                let (a, b) = match (id, m) {
                    (SensorId::Net, Some(m)) => (parts(Some(m.net.rx_bps)), parts(Some(m.net.tx_bps))),
                    (_, Some(m)) => (parts(Some(m.disk.read_bps)), parts(Some(m.disk.write_bps))),
                    _ => (parts(None), parts(None)),
                };
                let unit = |s: &str| c.text(s, c.em * 0.74, 400, c.pal.quiet, 0.0, false);
                let mark = |s: &str| c.text(s, bs, 400, c.pal.label, 0.0, false);
                // строки столбика: «↓ 406» и под ним «Б/с» (`rows` делит тройку на две строки)
                return Some(Cell {
                    top: c.top(vec![mark(la), c.text(&a.0, ts, 600, c.fg, 0.0, false), unit(&a.1)]),
                    bottom: Some(c.bottom(vec![mark(lb), c.text(&b.0, bs, 400, dim, 0.0, false), unit(&b.1)])),
                    min_w: 0.0,
                    spread: false,
                });
            }
            let mark = |s: &str, size: f32| if id == SensorId::Net { c.text(s, size, 400, c.pal.label, 1.0, false) } else { c.text(s, c.em * 0.78, 700, c.pal.label, 1.2, false) };
            // место под самую длинную скорость из трёх значащих цифр («99.9 МБ/с», «999 КБ/с»)
            let widest = fmt::speed_short_widest();
            let reserve = |size: f32, weight: u32| widest.iter().map(|w| c.chars(w, size, weight)).fold(0.0, f32::max);
            Cell {
                top: c.top(vec![mark(la, ts), c.text(&a, ts, 600, c.fg, reserve(ts, 600), false)]),
                bottom: Some(c.bottom(vec![mark(lb, bs), c.text(&b, bs, 400, dim, reserve(bs, 400), false)])),
                min_w: 0.0,
                spread: false,
            }
        }
    })
}

/// Кольцо Pomodoro: покой — контур с ▶, фокус — primary, перерыв — tertiary, пауза — приглушено с ‖.
fn pomo_ring(p: &Pomo, color: Color32, fg: Color32) -> Item {
    let (size, r) = (POMO_RING, 9.0);
    let (idle, running, progress) = (p.idle, p.running, p.progress);
    Item::new(
        vec2(size, size),
        Box::new(move |pos, out| {
            let c = pos + vec2(size / 2.0, size / 2.0);
            out.push(Shape::circle_stroke(c, r, egui::Stroke::new(2.2, if idle { alpha(fg, 0.35) } else { alpha(color, 0.25) })));
            if !idle && progress > 0.0 {
                let n = ((progress * 48.0).ceil() as usize).max(2);
                let pts: Vec<Pos2> = (0..=n).map(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * progress * k as f32 / n as f32;
                    c + vec2(a.cos(), a.sin()) * r
                }).collect();
                out.push(Shape::Path(PathShape::line(pts, PathStroke::new(2.2, if running { color } else { alpha(color, 0.55) }))));
            }
            if running {
                return; // состояние видно по цвету; значок появляется только когда таймер стоит
            }
            if idle {
                out.push(Shape::convex_polygon(vec![c + vec2(-2.4, -3.8), c + vec2(3.8, 0.0), c + vec2(-2.4, 3.8)], fg, egui::Stroke::NONE));
            } else {
                for dx in [-2.8, 0.8] {
                    out.push(Shape::rect_filled(Rect::from_min_size(c + vec2(dx, -3.5), vec2(2.0, 7.0)), CornerRadius::same(1), color));
                }
            }
        }),
    )
}

/// Блок Pomodoro: кольцо и время одной строкой. Подписи нет: значок показывает состояние, цвет — фазу.
fn pomo_cell(c: &Ctx, i: &Input) -> Cell {
    let p = i.pomo;
    let color = if p.is_break { i.m3.tertiary } else { i.m3.primary };
    let text_color = if !p.idle && p.running { color } else { c.pal.label };
    let items = vec![pomo_ring(p, color, c.fg), c.text(&p.text, c.top_size(), 600, text_color, 5.0, false)];
    Cell { top: Line { items, gap: 6.0, height: POMO_RING }, bottom: None, min_w: 0.0, spread: false }
}

/// Мини-тег пояса у времени — смещение от UTC («+3», «−5», «+5:30»): тихий мелкий текст, не плашка.
/// Раньше справа от времени стоял код («МСК»), и под ним, правее даты, оставалась пустота (заметил автор).
fn zone_tag(i: &Input) -> String {
    crate::zones::offset_tag(i.zone.offset_min)
}

/// Резерв под тег в цифрах: самое широкое смещение среди поясов из списка часов (колесо мыши над
/// временем листает только их) и текущего — блок не меняет ширину под курсором.
fn tag_ch(c: &Ctx, i: &Input, size: f32) -> f32 {
    let now = chrono::Utc::now();
    i.cfg.clocks.zones.iter().map(|z| crate::zones::offset_tag(crate::zones::at(z, now).offset_min)).chain([zone_tag(i)]).map(|s| c.chars(&s, size, 600)).fold(0.0, f32::max)
}

/// Блок времени: «09:43» с мини-тегом пояса «+3» у верхнего края цифр, под ним дата.
/// Тег — тихий текст, не плашка; названий городов и кодов поясов в капсуле нет.
fn time_cell(c: &Ctx, i: &Input, one_line: bool) -> Cell {
    let tb = &i.cfg.taskbar;
    let now = &i.zone.wall;
    let time = fmt::time_text(now, tb.hour12, tb.show_seconds);
    let tag = zone_tag(i);
    let time_ch = if tb.hour12 && tb.show_seconds {
        11.0
    } else if tb.hour12 || tb.show_seconds {
        8.0
    } else {
        5.0
    };
    let quiet = c.pal.quiet;
    let dim = c.pal.dim;
    let tag_size = c.em * 0.72;
    if one_line {
        let mut items = vec![c.text(&time, c.em, 600, c.fg, time_ch, false), c.text(&tag, tag_size, 600, quiet, tag_ch(c, i, tag_size), false)];
        if tb.show_date {
            items.push(c.text(&fmt::date_text(now, false), c.em * 0.92, 400, dim, 0.0, false));
        }
        return Cell { top: Line { items, gap: 6.0, height: c.em * LINE_K }, bottom: None, min_w: 0.0, spread: false };
    }
    let ts = c.em * 1.2;
    let time_item = c.text(&time, ts, 600, c.fg, time_ch, false);
    let mut small = c.text(&tag, tag_size, 600, quiet, tag_ch(c, i, tag_size), false);
    if !i.vertical {
        // надстрочный: высота как у времени (строка ставит элементы по центру), текст — у верха цифр
        let (inner, lift) = (small.draw, (ts - tag_size) * 0.2);
        small.size.y = time_item.size.y;
        small.draw = Box::new(move |p, out| inner(p + vec2(0.0, lift), out));
    }
    let mut bottom = vec![];
    if tb.show_date {
        bottom.push(c.text(&fmt::date_text(now, tb.show_seconds || i.vertical), c.em * 0.92, 400, dim, 0.0, false));
    }
    Cell {
        top: Line { items: vec![time_item, small], gap: 3.0, height: ts * LINE_K },
        bottom: (!bottom.is_empty()).then(|| Line { items: bottom, gap: 6.0, height: c.em * 0.92 * LINE_K }),
        min_w: 0.0,
        spread: false,
    }
}

/// Тег пояса в правом верхнем углу блока времени (просил автор): над цифрами, у самого края.
struct Corner {
    item: Item,
    /// Верх и низ чернил тега внутри его элемента.
    ink: (f32, f32),
    /// Верх чернил времени от верха ячейки — тег должен закончиться выше.
    below: f32,
}

/// Блок времени без тега в строке и сам тег для угла (только в две строки и не в столбике).
fn time_corner(c: &Ctx, i: &Input, tag_size: f32) -> (Cell, Corner) {
    let tb = &i.cfg.taskbar;
    let now = &i.zone.wall;
    let time = fmt::time_text(now, tb.hour12, tb.show_seconds);
    let mut cell = time_cell(c, i, false);
    // убрать тег из строки времени
    cell.top.items.truncate(1);
    let ts = c.em * 1.2;
    let time_h = c.galley(&time, ts, 600).size().y;
    let below = (cell.top.height - time_h) / 2.0 + c.ink(&time, ts, 600).0;
    // в углу места хватает на буквенный код пояса («МСК», «NYC», «UTC+2»; просил автор), без кода — смещение
    let tag = if i.zone.code.is_empty() { zone_tag(i) } else { i.zone.code.clone() };
    // мелкий и аккуратный (автор: «буквы меньше и аккуратнее»), но читаемый — цветом подписи блока
    let item = c.text(&tag, tag_size, 600, c.pal.label, 0.0, false);
    (cell, Corner { item, ink: c.ink(&tag, tag_size, 600), below })
}

/// Отступ тега от правого края блока.
const CORNER_EDGE: f32 = 2.0;
/// Отступ тега от верха капсулы.
const CORNER_TOP: f32 = 2.0;
/// Размеры тега в углу (в em), от крупного к мелкому: берётся самый крупный, что помещается над цифрами.
const CORNER_SIZES: [f32; 3] = [0.75, 0.7, 0.65];

pub fn build(ctx: &egui::Context, i: &Input) -> Scene {
    // На панели задач капсула не шире свободного места (`TaskbarState::room`): много значков по
    // центру — блоки убираются с конца ленты, время остаётся. Иначе капсула ложилась на значки.
    let room = if i.floating { None } else { i.tb.room };
    let mut skip: Vec<SensorId> = vec![];
    loop {
        let s = layout(ctx, i, &skip);
        if room.is_none_or(|r| s.size.x <= r) {
            return s;
        }
        match s.zones.iter().rev().map(|z| z.1).find(|id| *id != SensorId::Time) {
            Some(id) if s.zones.len() > 1 => skip.push(id),
            _ => return s,
        }
    }
}

fn layout(ctx: &egui::Context, i: &Input, skip: &[SensorId]) -> Scene {
    let tb = &i.cfg.taskbar;
    let pal = if i.floating { Capsule::floating(i.m3, i.cfg.floating.opacity / 100.0) } else { Capsule::taskbar(&i.cfg.theme, i.tb.light, i.tb.accent) };
    let c = Ctx { egui: ctx, em: tb.font_size.clamp(9.0, 20.0), fg: pal.fg, pal };
    let thickness = i.tb.thickness.max(24.0);
    // Узкая панель задач («мелкие значки»): блоки в одну строку.
    let one_line = thickness < 36.0 && !i.vertical;
    let ch = c.ch(c.em, 400);

    let mut cells: Vec<(SensorId, Cell)> = vec![];
    let mut corner: Option<Item> = None;
    for slot in tb.sensors.iter().filter(|s| s.shown(i.floating) && !skip.contains(&s.id)) {
        let cell = match slot.id {
            SensorId::Time if !one_line && !i.vertical && !i.floating => {
                // тег — в угол, если над цифрами хватает места; иначе остаётся справа от времени.
                // У плавающей капсулы угол скруглён — там тег всегда справа.
                let fits = CORNER_SIZES.iter().map(|k| time_corner(&c, i, c.em * k)).find(|(cell, tag)| {
                    let height = cell.top.height + cell.bottom.as_ref().map_or(0.0, |b| b.height);
                    let digits_top = ((thickness - height) / 2.0).round() + tag.below;
                    // и по ширине не вылезает из блока времени
                    let width = cell.top.width().max(cell.bottom.as_ref().map_or(0.0, |b| b.width())) + TIME_PAD * 2.0;
                    CORNER_TOP + (tag.ink.1 - tag.ink.0) + 2.0 <= digits_top && CORNER_EDGE + tag.item.size.x <= width - CORNER_EDGE
                });
                if let Some((cell, tag)) = fits {
                    let (inner, lift) = (tag.item.draw, CORNER_TOP - tag.ink.0);
                    corner = Some(Item { size: tag.item.size, ink: tag.item.ink, dx: 0.0, draw: Box::new(move |p, out| inner(p + vec2(0.0, lift), out)) });
                    Some(cell)
                } else {
                    Some(time_cell(&c, i, false))
                }
            }
            SensorId::Time => Some(time_cell(&c, i, one_line)),
            SensorId::Pomodoro => Some(pomo_cell(&c, i)),
            id => sensor_cell(&c, id, i),
        };
        if let Some(cell) = cell {
            cells.push((slot.id, cell));
        }
    }

    let div_len = tb.divider_length.clamp(30.0, 100.0) / 100.0 * thickness;
    let div_color = alpha(c.fg, tb.divider_opacity.clamp(10.0, 60.0) / 100.0);
    let edges = tb.dividers && tb.edge_dividers && !cells.is_empty();

    if i.vertical {
        return column(cells, tb, thickness, div_color);
    }

    let mut shapes = vec![];
    let mut zones = vec![];
    let mut x = ROOT_PAD;
    let divider = |x: &mut f32, shapes: &mut Vec<Shape>| {
        shapes.push(Shape::rect_filled(Rect::from_min_size(pos2(*x, (thickness - div_len) / 2.0), vec2(1.0, div_len)), CornerRadius::ZERO, div_color));
        *x += 1.0 + ROOT_GAP;
    };
    if edges {
        divider(&mut x, &mut shapes);
    }
    let count = cells.len();
    for (n, (id, cell)) in cells.into_iter().enumerate() {
        if tb.dividers && n > 0 {
            divider(&mut x, &mut shapes);
        }
        let pad = if id == SensorId::Time { TIME_PAD } else { SENSOR_PAD };
        let (width, height) = match (&cell.bottom, one_line) {
            (Some(b), true) => (cell.top.width() + 6.0 + b.width(), cell.top.height.max(b.height)),
            (Some(b), false) => (cell.top.width().max(b.width()), cell.top.height + b.height),
            (None, _) => (cell.top.width(), cell.top.height),
        };
        let width = width.max(cell.min_w * ch);
        let origin = pos2(x + pad, ((thickness - height) / 2.0).round());
        match (&cell.bottom, one_line) {
            (Some(b), true) => {
                cell.top.draw(pos2(origin.x, origin.y + (height - cell.top.height) / 2.0), cell.top.width(), false, &mut shapes);
                b.draw(pos2(origin.x + cell.top.width() + 6.0, origin.y + (height - b.height) / 2.0), b.width(), false, &mut shapes);
            }
            (Some(b), false) => {
                cell.top.draw(origin, width, cell.spread, &mut shapes);
                b.draw(origin + vec2(0.0, cell.top.height), width, cell.spread, &mut shapes);
            }
            (None, _) => cell.top.draw(origin, width, cell.spread, &mut shapes),
        }
        let zone = Rect::from_min_size(pos2(x, 0.0), vec2(width + pad * 2.0, thickness));
        if id == SensorId::Time {
            if let Some(tag) = corner.take() {
                // правый верхний угол блока (просил автор): текст прижат к правому краю
                (tag.draw)(pos2(zone.max.x - CORNER_EDGE - tag.size.x, 0.0), &mut shapes);
            }
        }
        zones.push((zone, id));
        x = zone.max.x + if n + 1 < count { ROOT_GAP } else { 0.0 };
    }
    if edges {
        x += ROOT_GAP;
        shapes.push(Shape::rect_filled(Rect::from_min_size(pos2(x, (thickness - div_len) / 2.0), vec2(1.0, div_len)), CornerRadius::ZERO, div_color));
        x += 1.0;
    }
    Scene { shapes, size: vec2((x + ROOT_PAD).ceil(), thickness), zones }
}

/// Столбик: ширина (в два раза уже строки блока), поля сверху и снизу у блока; по бокам полей нет.
const COL_WIDTH: f32 = 50.0;
const COL_PAD_Y: f32 = 5.0;

/// Скругление подложки плавающей капсулы: у строки — таблетка (половина высоты), у столбика — 14.
pub fn radius(size: Vec2) -> CornerRadius {
    CornerRadius::same(if size.x < size.y { 14 } else { (size.y / 2.0).min(255.0) as u8 })
}

/// Строка столбика: один элемент блока или пара «значок + число» (сеть, диск).
struct Row<'a> {
    items: Vec<&'a Item>,
    gap: f32,
    height: f32,
}

impl Row<'_> {
    fn reserved(&self) -> f32 {
        self.items.iter().map(|i| i.size.x).sum::<f32>() + self.gap * self.items.len().saturating_sub(1) as f32
    }

    fn ink(&self) -> f32 {
        self.items.iter().map(|i| i.ink).sum::<f32>() + self.gap * self.items.len().saturating_sub(1) as f32
    }

    /// По центру `width` от `x0`, по самому тексту.
    fn draw(&self, x0: f32, y: f32, width: f32, out: &mut Vec<Shape>) {
        let mut x = (x0 + (width - self.ink()) / 2.0).round();
        for it in &self.items {
            (it.draw)(pos2(x - it.dx, y + (self.height - it.size.y) / 2.0), out);
            x += it.ink + self.gap;
        }
    }
}

/// Строки блока: каждый элемент — своя строка (подпись, число, второе показание, график); у сети и
/// диска значок остаётся рядом с числом, а единица уходит строкой ниже.
fn rows(id: SensorId, cell: &Cell) -> Vec<Row<'_>> {
    let keep = matches!(id, SensorId::Net | SensorId::Disk);
    let mut out = vec![];
    for line in std::iter::once(&cell.top).chain(cell.bottom.as_ref()) {
        if keep {
            let (pair, rest) = line.items.split_at(line.items.len().min(2));
            out.push(Row { items: pair.iter().collect(), gap: line.gap, height: line.height });
            for it in rest {
                out.push(Row { items: vec![it], gap: 0.0, height: it.size.y });
            }
        } else {
            for it in &line.items {
                // у текста — высота строки, у графиков и кольца — своя, с небольшим запасом
                let graphic = it.ink == it.size.x && it.dx == 0.0 && it.size.y < line.height * 0.7;
                let height = if graphic { it.size.y + 3.0 } else { line.height.max(it.size.y) };
                out.push(Row { items: vec![it], gap: 0.0, height });
            }
        }
    }
    out
}

/// Вертикальная раскладка (столбик): прежняя капсула, повёрнутая на 90°, — блоки друг под другом,
/// а внутри блока элементы строками по центру; текст остаётся горизонтальным, разделители —
/// горизонтальные. Ширина — по самому широкому зарезервированному элементу, от показаний не зависит.
fn column(cells: Vec<(SensorId, Cell)>, tb: &crate::config::Taskbar, thickness: f32, div_color: Color32) -> Scene {
    let laid: Vec<(SensorId, Vec<Row>)> = cells.iter().map(|(id, cell)| (*id, rows(*id, cell))).collect();
    // Ширина постоянная; шире её только время с секундами / 12-часовое (у него ширина зарезервирована,
    // так что столбик всё равно не «прыгает»). Остальное в узком столбике короче: дата без месяца,
    // память — только занятая, у скорости единица строкой ниже.
    let time_w = laid.iter().filter(|(id, _)| *id == SensorId::Time).flat_map(|(_, r)| r.iter().map(Row::reserved)).fold(0.0, f32::max);
    let width = COL_WIDTH.max(time_w + 4.0).ceil();
    let inner = width;
    let div_len = (tb.divider_length.clamp(30.0, 100.0) / 100.0 * width).round();
    let divider = |y: f32, shapes: &mut Vec<Shape>| {
        shapes.push(Shape::rect_filled(Rect::from_min_size(pos2(((width - div_len) / 2.0).round(), y), vec2(div_len, 1.0)), CornerRadius::ZERO, div_color));
    };
    let edges = tb.dividers && tb.edge_dividers && !laid.is_empty();
    let mut shapes = vec![];
    let mut zones = vec![];
    let mut y = ROOT_PAD + 4.0;
    if edges {
        divider(y, &mut shapes);
        y += 1.0 + ROOT_GAP;
    }
    let count = laid.len();
    for (n, (id, rows)) in laid.iter().enumerate() {
        if tb.dividers && n > 0 {
            divider(y, &mut shapes);
            y += 1.0 + ROOT_GAP;
        }
        let top = y;
        let mut ry = (y + COL_PAD_Y).round();
        for r in rows {
            r.draw(0.0, ry, inner, &mut shapes);
            ry += r.height;
        }
        let zone = Rect::from_min_max(pos2(0.0, top), pos2(width, (ry + COL_PAD_Y).round()));
        zones.push((zone, *id));
        y = zone.max.y + if n + 1 < count { ROOT_GAP } else { 0.0 };
    }
    if edges {
        y += ROOT_GAP;
        divider(y, &mut shapes);
        y += 1.0;
    }
    Scene { shapes, size: vec2(width, (y + ROOT_PAD + 4.0).ceil().max(thickness)), zones }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SensorSlot;
    use chrono::Timelike;
    use crate::metrics::model::{CoreLoad, GpuMetrics};

    fn zone() -> crate::zones::ZoneTime {
        crate::zones::ZoneTime {
            wall: chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap().and_hms_opt(9, 43, 7).unwrap(),
            offset_min: 180,
            code: "МСК".into(),
            name: "Москва".into(),
        }
    }

    /// Самые «короткие» показания.
    fn low() -> Metrics {
        let mut m = Metrics::default();
        m.cpu.usage = 3.0;
        m.cpu.temp_c = Some(35.0);
        m.cpu.total_breakdown = CoreLoad { user: 2.0, kernel: 1.0, io: 0.0, low: 0.0, total: 3.0 };
        m.gpu = Some(GpuMetrics { usage: 0.0, temp_c: Some(30.0), vram_used: 300 << 20, vram_total: 24 << 30, ..Default::default() });
        m.memory.total = 32 << 30;
        m.memory.in_use = 1 << 30;
        m.memory.pressure_level = "normal";
        m.power.system_w = Some(5.0);
        m.sensors.lhm = true;
        m
    }

    /// Самые «длинные» показания.
    fn high() -> Metrics {
        let mut m = low();
        m.cpu.usage = 100.0;
        m.cpu.temp_c = Some(99.0);
        m.cpu.total_breakdown = CoreLoad { user: 60.0, kernel: 30.0, io: 6.0, low: 4.0, total: 100.0 };
        m.gpu = Some(GpuMetrics { usage: 100.0, temp_c: Some(95.0), vram_used: (23 << 30) + (900 << 20), vram_total: 24 << 30, ..Default::default() });
        m.memory.in_use = (31 << 30) + (900 << 20);
        m.memory.pressure_level = "critical";
        m.power.system_w = Some(888.0);
        // самые широкие короткие скорости: «99.9 МБ/с», «999 КБ/с», «999 МБ/с», «3.5 ГБ/с»
        m.net.rx_bps = 99.94 * fmt::MB;
        m.net.tx_bps = 999.0 * 1024.0;
        m.disk.read_bps = 3.5 * fmt::GB;
        m.disk.write_bps = 999.0 * fmt::MB;
        m
    }

    struct Fx {
        cfg: AppConfig,
        m3: M3,
        tb: TaskbarState,
        zone: crate::zones::ZoneTime,
        pomo: Pomo,
        hist: Vec<f32>,
    }

    impl Fx {
        fn new() -> Self {
            let mut cfg = AppConfig::default();
            for s in &mut cfg.taskbar.sensors {
                s.visible = true;
            }
            Fx { cfg, m3: M3::build("#3F51B5", true), tb: TaskbarState::default(), zone: zone(), pomo: Pomo { idle: true, text: "25:00".into(), ..Default::default() }, hist: (0..80).map(|i| (i * 7 % 100) as f32).collect() }
        }

        fn scene(&self, ctx: &egui::Context, m: Option<&Metrics>, floating: bool, vertical: bool) -> Scene {
            build(ctx, &Input { cfg: &self.cfg, m3: &self.m3, metrics: m, cpu_hist: &self.hist, tb: &self.tb, zone: &self.zone, pomo: &self.pomo, floating, vertical })
        }
    }

    fn ids(s: &Scene) -> Vec<SensorId> {
        s.zones.iter().map(|z| z.1).collect()
    }

    fn same_layout(a: &Scene, b: &Scene) {
        assert_eq!(a.zones.len(), b.zones.len());
        for (za, zb) in a.zones.iter().zip(&b.zones) {
            assert_eq!(za, zb, "область блока {:?}", za.1);
        }
        assert_eq!(a.size, b.size, "размер капсулы");
    }

    /// Главное правило капсулы: от показаний ничего не двигается.
    /// Мало места между значками на панели задач: блоки уходят с конца ленты, время остаётся, и капсула
    /// не шире свободного места. Плавающая капсула от места на панели не зависит.
    #[test]
    fn capsule_fits_the_free_taskbar_space() {
        let metrics = crate::testkit::metrics;
        let ctx = crate::fonts::test_context();
        let mut fx = Fx::new();
        let full = fx.scene(&ctx, Some(&metrics()), false, false);
        fx.tb.room = Some(full.size.x * 0.6);
        let narrow = fx.scene(&ctx, Some(&metrics()), false, false);
        assert!(narrow.size.x <= full.size.x * 0.6, "{} > {}", narrow.size.x, full.size.x * 0.6);
        assert!(narrow.zones.len() < full.zones.len() && narrow.zones.len() >= 1);
        assert_eq!(narrow.zones.iter().map(|z| z.1).collect::<Vec<_>>(), full.zones.iter().take(narrow.zones.len()).map(|z| z.1).collect::<Vec<_>>(), "уходят блоки с конца");
        let floating_full = { fx.tb.room = None; fx.scene(&ctx, Some(&metrics()), true, false).size.x };
        fx.tb.room = Some(10.0);
        assert_eq!(fx.scene(&ctx, Some(&metrics()), true, false).size.x, floating_full, "плавающей капсуле место на панели не важно");
        // места нет совсем — остаётся одно время
        let tiny = fx.scene(&ctx, Some(&metrics()), false, false);
        assert_eq!(tiny.zones.len(), 1);
    }

    #[test]
    fn nothing_jumps_in_a_row() {
        for ctx in [crate::fonts::test_context(), crate::fonts::windows_context()] {
        for lang in ["ru", "en"] {
            let _l = crate::i18n::lock_lang(lang);
            let mut fx = Fx::new();
            for graph in ["breakdown", "spark", "none"] {
                fx.cfg.taskbar.cpu_graph = graph.into();
                for floating in [false, true] {
                    same_layout(&fx.scene(&ctx, Some(&low()), floating, false), &fx.scene(&ctx, Some(&high()), floating, false));
                }
            }
            // узкая панель задач — блоки в одну строку
            fx.tb.thickness = 30.0;
            same_layout(&fx.scene(&ctx, Some(&low()), false, false), &fx.scene(&ctx, Some(&high()), false, false));
        }
        }
    }

    #[test]
    fn nothing_jumps_in_a_column() {
        for ctx in [crate::fonts::test_context(), crate::fonts::windows_context()] {
            for lang in ["ru", "en"] {
                let _l = crate::i18n::lock_lang(lang);
                let fx = Fx::new();
                let a = fx.scene(&ctx, Some(&low()), true, true);
                let b = fx.scene(&ctx, Some(&high()), true, true);
                same_layout(&a, &b);
                assert_eq!(a.size.x, COL_WIDTH, "столбик постоянной ширины");
            }
        }
    }

    #[test]
    fn time_and_pomodoro_keep_their_width() {
        for ctx in [crate::fonts::test_context(), crate::fonts::windows_context()] {
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        // резерв под код — по поясам из списка часов: в нём есть и длинные коды
        for (id, tz) in [("z-p12", "Etc/GMT-12"), ("z-m11", "Etc/GMT+11")] {
            fx.cfg.clocks.zones.push(crate::config::ClockZone { id: id.into(), time_zone: tz.into(), label: String::new() });
        }
        let normal = fx.tb.thickness;
        // обычная панель задач и узкая (блоки в одну строку)
        for thickness in [normal, 30.0] {
        fx.tb.thickness = thickness;
        for ((h12, sec), long) in [(false, false), (true, false), (false, true), (true, true)].into_iter().flat_map(|v| [(v, "UTC+12"), (v, "UTC−11")]) {
            fx.cfg.taskbar.hour12 = h12;
            fx.cfg.taskbar.show_seconds = sec;
            fx.pomo = Pomo { idle: true, text: "25:00".into(), ..Default::default() };
            fx.zone.code = long.into();
            let a = fx.scene(&ctx, None, false, false);
            fx.pomo = Pomo { running: true, progress: 0.5, text: "1:00".into(), ..Default::default() };
            fx.zone.code = "МСК".into();
            fx.zone.wall = fx.zone.wall.with_hour(1).unwrap();
            let b = fx.scene(&ctx, None, false, false);
            fx.zone.wall = fx.zone.wall.with_hour(9).unwrap();
            same_layout(&a, &b);
        }
        }
        }
    }

    /// Тег пояса мелкий: даже самое длинное смещение в списке часов почти не расширяет блок времени.
    #[test]
    fn time_block_fits_the_codes_in_use() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        fx.zone.code = "МСК".into();
        fx.cfg.clocks.zones = vec![crate::config::ClockZone { id: "z-moscow".into(), time_zone: "Europe/Moscow".into(), label: String::new() }];
        let short = fx.scene(&ctx, None, false, false).size.x;
        fx.cfg.clocks.zones.push(crate::config::ClockZone { id: "z-p12".into(), time_zone: "Etc/GMT-12".into(), label: String::new() });
        let long = fx.scene(&ctx, None, false, false).size.x;
        assert!(long >= short && long < short + 10.0, "{short} {long}");
    }

    #[test]
    fn blocks_follow_config_order_and_do_not_overlap() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        fx.cfg.taskbar.sensors.reverse();
        let s = fx.scene(&ctx, Some(&low()), false, false);
        let want: Vec<SensorId> = fx.cfg.taskbar.sensors.iter().map(|s| s.id).collect();
        assert_eq!(ids(&s), want);
        for w in s.zones.windows(2) {
            assert!(w[0].0.max.x <= w[1].0.min.x, "блоки {:?} и {:?} наложились", w[0].1, w[1].1);
        }
        let last = s.zones.last().unwrap().0;
        assert!(last.max.x <= s.size.x && s.size.y == fx.tb.thickness);
        // все фигуры — внутри капсулы
        let bounds = Rect::from_min_size(Pos2::ZERO, s.size).expand(1.0);
        for sh in &s.shapes {
            assert!(bounds.contains_rect(sh.visual_bounding_rect()), "фигура за краем: {:?}", sh.visual_bounding_rect());
        }

        let v = fx.scene(&ctx, Some(&low()), true, true);
        assert_eq!(ids(&v), want);
        for w in v.zones.windows(2) {
            assert!(w[0].0.max.y <= w[1].0.min.y);
        }
    }

    #[test]
    fn missing_sources_hide_blocks() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let fx = Fx::new();
        // до первого замера место зарезервировано под все блоки
        assert_eq!(fx.scene(&ctx, None, false, false).zones.len(), 8);
        let mut m = low();
        m.gpu = None;
        m.sensors.lhm = false;
        m.cpu.temp_c = None;
        m.power = Default::default();
        let s = fx.scene(&ctx, Some(&m), false, false);
        assert!(!ids(&s).contains(&SensorId::Gpu), "нет видеокарты — нет блока");
        assert!(!ids(&s).contains(&SensorId::Power), "нет датчиков мощности — нет блока");
        // батарея ноутбука включает блок питания и без датчиков
        m.power.battery_w = Some(12.0);
        assert!(ids(&fx.scene(&ctx, Some(&m), false, false)).contains(&SensorId::Power));
    }

    #[test]
    fn floating_capsule_has_its_own_blocks() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        fx.cfg.taskbar.sensors = vec![
            SensorSlot { id: SensorId::Cpu, visible: true, floating: Some(false) },
            SensorSlot { id: SensorId::Ram, visible: false, floating: Some(true) },
            SensorSlot { id: SensorId::Net, visible: true, floating: None },
        ];
        assert_eq!(ids(&fx.scene(&ctx, None, false, false)), vec![SensorId::Cpu, SensorId::Net]);
        assert_eq!(ids(&fx.scene(&ctx, None, true, false)), vec![SensorId::Ram, SensorId::Net]);
        fx.cfg.taskbar.sensors.clear();
        let empty = fx.scene(&ctx, None, false, false);
        assert!(empty.zones.is_empty() && empty.shapes.is_empty());
    }

    #[test]
    fn dividers_add_lines_between_and_around() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        fx.cfg.taskbar.dividers = false;
        let plain = fx.scene(&ctx, Some(&low()), false, false);
        fx.cfg.taskbar.dividers = true;
        fx.cfg.taskbar.edge_dividers = false;
        let inner = fx.scene(&ctx, Some(&low()), false, false);
        fx.cfg.taskbar.edge_dividers = true;
        let edges = fx.scene(&ctx, Some(&low()), false, false);
        let n = plain.zones.len();
        assert_eq!(inner.shapes.len(), plain.shapes.len() + n - 1);
        assert_eq!(edges.shapes.len(), inner.shapes.len() + 2);
        assert!(plain.size.x < inner.size.x && inner.size.x < edges.size.x);
        let col_plain = { fx.cfg.taskbar.dividers = false; fx.scene(&ctx, Some(&low()), true, true) };
        let col_edges = { fx.cfg.taskbar.dividers = true; fx.scene(&ctx, Some(&low()), true, true) };
        assert_eq!(col_edges.shapes.len(), col_plain.shapes.len() + n + 1);
        assert!(col_plain.size.y < col_edges.size.y);
    }

    #[test]
    fn one_line_mode_on_small_taskbar() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        let two = fx.scene(&ctx, Some(&low()), false, false);
        fx.tb.thickness = 30.0;
        let one = fx.scene(&ctx, Some(&low()), false, false);
        assert_eq!(one.size.y, 30.0);
        assert!(one.size.x > two.size.x, "в одну строку блоки шире");
        // слишком тонкая панель — не тоньше 24
        fx.tb.thickness = 10.0;
        assert_eq!(fx.scene(&ctx, None, false, false).size.y, 24.0);
        // время без даты в одну строку
        fx.tb.thickness = 30.0;
        fx.cfg.taskbar.show_date = false;
        assert!(fx.scene(&ctx, None, false, false).size.x < one.size.x);
    }

    #[test]
    fn column_width_grows_only_for_long_time() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        assert_eq!(fx.scene(&ctx, None, true, true).size.x, COL_WIDTH);
        fx.cfg.taskbar.hour12 = true;
        fx.cfg.taskbar.show_seconds = true;
        let wide = fx.scene(&ctx, None, true, true);
        assert!(wide.size.x > COL_WIDTH);
        // без даты блок времени ниже
        fx.cfg.taskbar.show_date = false;
        let no_date = fx.scene(&ctx, None, true, true);
        assert!(no_date.size.y < wide.size.y);
    }

    #[test]
    fn temperature_colors_follow_thresholds() {
        let cfg = AppConfig::default();
        let m3 = M3::build("#3F51B5", true);
        let normal = Color32::WHITE;
        assert_eq!(temp_color(&cfg, &m3, None, normal), normal);
        assert_eq!(temp_color(&cfg, &m3, Some(cfg.thresholds.temp_warn - 1.0), normal), normal);
        assert_eq!(temp_color(&cfg, &m3, Some(cfg.thresholds.temp_warn), normal), m3.warn);
        assert_eq!(temp_color(&cfg, &m3, Some(cfg.thresholds.temp_crit), normal), m3.bad);
    }

    #[test]
    fn pill_and_column_radius() {
        assert_eq!(radius(vec2(200.0, 44.0)), CornerRadius::same(22));
        assert_eq!(radius(vec2(50.0, 300.0)), CornerRadius::same(14));
        assert_eq!(radius(vec2(2000.0, 1000.0)), CornerRadius::same(255));
    }

    #[test]
    fn pomodoro_ring_shows_state() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        fx.cfg.taskbar.sensors = vec![SensorSlot { id: SensorId::Pomodoro, visible: true, floating: None }];
        let count = |fx: &Fx| fx.scene(&ctx, None, false, false).shapes.len();
        // покой: контур, ▶, текст
        let idle = count(&fx);
        // идёт: контур, дуга, текст — без значка
        fx.pomo = Pomo { running: true, progress: 0.3, text: "17:00".into(), ..Default::default() };
        let running = count(&fx);
        // пауза перерыва: контур, дуга, ‖ (две палочки), текст
        fx.pomo = Pomo { is_break: true, progress: 0.3, text: "03:00".into(), ..Default::default() };
        let paused = count(&fx);
        assert_eq!((idle, running, paused), (3, 3, 5));
    }

    #[test]
    fn sparkline_and_bar_edges() {
        let fg = Color32::WHITE;
        let m3 = M3::build("#3F51B5", true);
        let mut out = vec![];
        // одна точка — линии нет
        (spark(&[5.0], 24, 100.0, 34.0, 10.0, fg).draw)(Pos2::ZERO, &mut out);
        assert!(out.is_empty());
        (spark(&[5.0, 500.0, -5.0], 24, 100.0, 34.0, 10.0, fg).draw)(Pos2::ZERO, &mut out);
        let r = out[0].visual_bounding_rect();
        assert!(r.min.y >= -1.0 && r.max.y <= 11.0, "значения за шкалой прижимаются к краю");
        out.clear();
        // без метрик — только подложка; перегруженная раскладка не вылезает за полосу
        (cpu_bar(None, &m3, fg).draw)(Pos2::ZERO, &mut out);
        assert_eq!(out.len(), 1);
        out.clear();
        let mut m = high();
        m.cpu.total_breakdown = CoreLoad { user: 90.0, kernel: 90.0, io: 0.0, low: 0.0, total: 100.0 };
        (cpu_bar(Some(&m), &m3, fg).draw)(Pos2::ZERO, &mut out);
        assert!(out.iter().all(|s| s.visual_bounding_rect().max.x <= 34.5));
    }
}

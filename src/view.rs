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
use crate::theme::{alpha, taskbar_fg, M3};
use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Color32, CornerRadius, FontId, Galley, Pos2, Rect, Shape, Vec2};
use std::sync::Arc;

pub struct Input<'a> {
    pub cfg: &'a AppConfig,
    pub m3: &'a M3,
    pub metrics: Option<&'a Metrics>,
    /// Загрузка CPU за последние такты (спарклайн) и потребление за минуту.
    pub cpu_hist: &'a [f32],
    pub power_hist: &'a [f32],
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
        let w = g.size().x.max(min_ch * self.ch(size, weight));
        let dx = if right { w - g.size().x } else { 0.0 };
        let h = g.size().y;
        let ink = g.size().x;
        Item { size: vec2(w, h), ink, dx, draw: Box::new(move |p, out| out.push(Shape::galley_with_override_text_color(p + vec2(dx, 0.0), g.clone(), color))) }
    }

    /// Подпись блока («CPU»): мелкая, полужирная, приглушённая — обычный текст, не плашка.
    fn label(&self, text: &str) -> Item {
        self.text(text, self.em * 0.78, 700, alpha(self.fg, 0.7), 0.0, false)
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
    let dim = alpha(c.fg, 0.8);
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
                top: c.top(vec![c.label("CPU"), c.text(&pct(m.map(|m| m.cpu.usage)), ts, 600, c.fg, 4.0, true)]),
                bottom: Some(c.bottom(bottom)),
                min_w: 9.0,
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
            let vram = g.filter(|g| g.vram_total > 0).map(|g| format!("{}\u{a0}{}", fmt::gb(g.vram_used, 1), t("ГБ"))).unwrap_or_default();
            bottom.push(c.text(&vram, bs, 400, dim, 6.5, true));
            Cell {
                top: c.top(vec![c.label("GPU"), c.text(&pct(g.map(|g| g.usage)), ts, 600, c.fg, 4.0, true)]),
                bottom: Some(c.bottom(bottom)),
                min_w: 9.0,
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
            let used = m.map(|m| m.memory.in_use as f32 / m.memory.total.max(1) as f32 * 100.0);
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
                top: c.top(vec![c.label("RAM"), c.text(&pct(used), ts, 600, color, 4.0, true)]),
                bottom: Some(c.bottom(vec![c.text(&text, bs, 400, dim, reserve_ch, false)])),
                min_w: 10.0,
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
            let max = i.power_hist.iter().copied().fold(1.0, f32::max) * 1.1;
            Cell {
                top: c.top(vec![c.label("PWR"), c.text(&text, ts, 600, c.fg, 6.0, true)]),
                bottom: Some(c.bottom(vec![spark(i.power_hist, 60, max, if i.vertical { 40.0 } else { 52.0 }, 10.0, m3.warn)])),
                min_w: 6.0,
                spread: true,
            }
        }
        SensorId::Net | SensorId::Disk => {
            let (a, b, la, lb) = match (id, m) {
                (SensorId::Net, Some(m)) => (fmt::speed(m.net.rx_bps), fmt::speed(m.net.tx_bps), "↓", "↑"),
                (SensorId::Net, None) => ("—".into(), "—".into(), "↓", "↑"),
                (_, Some(m)) => (fmt::speed(m.disk.read_bps), fmt::speed(m.disk.write_bps), "R", "W"),
                (_, None) => ("—".into(), "—".into(), "R", "W"),
            };
            if i.vertical {
                let parts = |bps: Option<f64>| bps.map(fmt::speed_parts).unwrap_or_else(|| ("—".into(), String::new()));
                let (a, b) = match (id, m) {
                    (SensorId::Net, Some(m)) => (parts(Some(m.net.rx_bps)), parts(Some(m.net.tx_bps))),
                    (_, Some(m)) => (parts(Some(m.disk.read_bps)), parts(Some(m.disk.write_bps))),
                    _ => (parts(None), parts(None)),
                };
                let unit = |s: &str| c.text(s, c.em * 0.74, 400, alpha(c.fg, 0.6), 0.0, false);
                let mark = |s: &str| c.text(s, bs, 400, alpha(c.fg, 0.7), 0.0, false);
                // строки столбика: «↓ 406» и под ним «Б/с» (`rows` делит тройку на две строки)
                return Some(Cell {
                    top: c.top(vec![mark(la), c.text(&a.0, ts, 600, c.fg, 0.0, false), unit(&a.1)]),
                    bottom: Some(c.bottom(vec![mark(lb), c.text(&b.0, bs, 400, dim, 0.0, false), unit(&b.1)])),
                    min_w: 0.0,
                    spread: false,
                });
            }
            let mark = |s: &str, size: f32| if id == SensorId::Net { c.text(s, size, 400, alpha(c.fg, 0.7), 1.0, false) } else { c.text(s, c.em * 0.78, 700, alpha(c.fg, 0.7), 1.2, false) };
            Cell {
                top: c.top(vec![mark(la, ts), c.text(&a, ts, 600, c.fg, 9.0, false)]),
                bottom: Some(c.bottom(vec![mark(lb, bs), c.text(&b, bs, 400, dim, 9.0, false)])),
                min_w: 7.0,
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
    let text_color = if !p.idle && p.running { color } else { alpha(c.fg, 0.7) };
    let items = vec![pomo_ring(p, color, c.fg), c.text(&p.text, c.top_size(), 600, text_color, 5.0, false)];
    Cell { top: Line { items, gap: 6.0, height: POMO_RING }, bottom: None, min_w: 0.0, spread: false }
}

/// Блок времени: «09:43 МСК» над датой; с секундами код пояса уходит во вторую строку.
/// Код пояса — тихий текст, не плашка; названий городов в капсуле нет.
fn time_cell(c: &Ctx, i: &Input, one_line: bool) -> Cell {
    let tb = &i.cfg.taskbar;
    let now = &i.zone.wall;
    let time = fmt::time_text(now, tb.hour12, tb.show_seconds);
    let code = i.zone.code.clone();
    let time_ch = if tb.hour12 && tb.show_seconds {
        11.0
    } else if tb.hour12 || tb.show_seconds {
        8.0
    } else {
        5.0
    };
    let quiet = alpha(c.fg, 0.6);
    let dim = alpha(c.fg, 0.8);
    if one_line {
        let mut items = vec![c.text(&time, c.em, 600, c.fg, time_ch, false), c.text(&code, c.em * 0.78, 600, quiet, 0.0, false)];
        if tb.show_date {
            items.push(c.text(&fmt::date_text(now, false), c.em * 0.92, 400, dim, 0.0, false));
        }
        return Cell { top: Line { items, gap: 8.0, height: c.em * LINE_K }, bottom: None, min_w: 0.0, spread: false };
    }
    let ts = c.em * 1.2;
    let badge = tb.show_seconds;
    let mut top = vec![c.text(&time, ts, 600, c.fg, time_ch, false)];
    if !badge {
        top.push(c.text(&code, c.em * 0.78, 600, quiet, 0.0, false));
    }
    let mut bottom = vec![];
    if tb.show_date {
        bottom.push(c.text(&fmt::date_text(now, badge || i.vertical), c.em * 0.92, 400, dim, 0.0, false));
    }
    if badge {
        // ширина зарезервирована: коды поясов разной длины
        bottom.push(c.text(&code, c.em * 0.74, 600, quiet, 5.0, false));
    }
    Cell {
        top: Line { items: top, gap: 6.0, height: ts * LINE_K },
        bottom: (!bottom.is_empty()).then(|| Line { items: bottom, gap: 6.0, height: c.em * 0.92 * LINE_K }),
        min_w: 0.0,
        spread: false,
    }
}

pub fn build(ctx: &egui::Context, i: &Input) -> Scene {
    let tb = &i.cfg.taskbar;
    let c = Ctx { egui: ctx, em: tb.font_size.clamp(9.0, 20.0), fg: taskbar_fg(i.tb.light) };
    let thickness = i.tb.thickness.max(24.0);
    // Узкая панель задач («мелкие значки»): блоки в одну строку.
    let one_line = thickness < 36.0 && !i.vertical;
    let ch = c.ch(c.em, 400);

    let mut cells: Vec<(SensorId, Cell)> = vec![];
    for slot in tb.sensors.iter().filter(|s| s.shown(i.floating)) {
        let cell = match slot.id {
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

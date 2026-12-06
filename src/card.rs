//! Карточки блоков капсулы: сцена (фигуры от (0,0) + размер) для окна карточки над панелью задач.
//! Размер известен до показа окна, поэтому окно сразу создаётся нужного размера и не «прыгает».
//!
//! Вид: всплывающая панель Windows 11 в цветах Material You — непрозрачная поверхность,
//! тонкая обводка, мягкая тень; заголовки разделов обычным регистром, одно крупное число
//! на карточку, второстепенные факты — тихим текстом, без чипов и плашек.
use crate::app::History;
use crate::config::{AppConfig, SensorId};
use crate::fonts::{icons, weight_family};
use crate::format as fmt;
use crate::i18n::t;
use crate::metrics::model::Metrics;
use crate::procs::Row;
use crate::theme::{alpha, M3};
use chrono::{Datelike, NaiveDate};
use egui::epaint::{Mesh, PathShape, PathStroke, Shadow};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{pos2, vec2, Color32, CornerRadius, FontId, Galley, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::sync::Arc;

/// Поля окна вокруг карточки — под тень.
pub const MARGIN: f32 = 12.0;
const PAD: f32 = 16.0;
/// Сколько замеров помещается в графики (≈ 2 минуты при такте в секунду).
pub const HISTORY: usize = 120;
/// Строк в списке «кто нагружает» на карточке — всегда столько, чтобы она не меняла высоту.
pub const TOP_ROWS: usize = 5;

/// Состояние тепловой карты ядер: сглаженные значения и «липкий» маркер самого загруженного.
#[derive(Default, Clone)]
pub struct Cores {
    pub ema: Vec<f32>,
    pub busiest: usize,
}

impl Cores {
    /// Экспоненциальное сглаживание: посекундные всплески отдельных ядер заставляли сетку мерцать.
    /// Маркер остаётся на своём ядре, пока другое не станет заметно (на 10 пунктов) загруженнее.
    pub fn update(&mut self, raw: &[f32]) {
        if self.ema.len() != raw.len() {
            self.ema = raw.to_vec();
        } else {
            for (e, r) in self.ema.iter_mut().zip(raw) {
                *e = *e * 0.6 + r * 0.4;
            }
        }
        let top = self.ema.iter().enumerate().fold(0, |b, (i, v)| if *v > self.ema[b] { i } else { b });
        if self.busiest >= self.ema.len() || self.ema.get(top).copied().unwrap_or(0.0) > self.ema[self.busiest] + 10.0 {
            self.busiest = top;
        }
    }
}

pub struct Input<'a> {
    pub kind: SensorId,
    pub cfg: &'a AppConfig,
    pub m3: &'a M3,
    pub metrics: Option<&'a Metrics>,
    pub hist: &'a History,
    pub cores: &'a Cores,
    /// Строки списка «кто нагружает» (уже в спокойном порядке).
    pub procs: &'a [Row],
    /// Время в главном поясе виджета и остальные пояса: (название, время, разница, день).
    pub zone: &'a crate::zones::ZoneTime,
    pub others: &'a [(String, String, String, String)],
    /// Несделанные задачи на сегодня: (время или пусто, название).
    pub agenda: &'a [(String, String)],
    /// Дни с несделанными задачами — точки в календаре.
    pub busy: &'a dyn Fn(NaiveDate) -> bool,
    pub pomo: &'a PomoCard,
    pub pinned: bool,
}

/// Pomodoro для карточки.
#[derive(Clone, Debug, Default)]
pub struct PomoCard {
    pub idle: bool,
    pub running: bool,
    pub is_break: bool,
    pub progress: f32,
    /// «24:15».
    pub text: String,
    /// Подпись фазы и строка «сегодня».
    pub phase: String,
    pub today: String,
    pub profile: String,
}

/// Кнопки внутри карточки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PomoToggle,
    PomoSkip,
    PomoReset,
}

pub struct Scene {
    pub shapes: Vec<Shape>,
    /// Размер окна (карточка + поля под тень).
    pub size: Vec2,
    /// Кнопка «закрепить» в координатах окна.
    pub pin: Rect,
    /// Кнопка «открыть окно»: Системный монитор у датчиков, планировщик у времени и Pomodoro.
    pub open: Rect,
    /// Кнопки внутри карточки (Pomodoro).
    pub actions: Vec<(Rect, Action)>,
}

pub fn width(kind: SensorId) -> f32 {
    match kind {
        SensorId::Cpu => 360.0,
        SensorId::Gpu | SensorId::Ram | SensorId::Net => 340.0,
        SensorId::Time | SensorId::Disk | SensorId::Power => 320.0,
        SensorId::Pomodoro => 300.0,
    }
}

/// Столбец содержимого: рисует сверху вниз и считает высоту. Им же рисуются панели
/// Системного монитора (`monitor.rs`).
pub struct Col<'a> {
    egui: &'a egui::Context,
    m: &'a M3,
    pub x: f32,
    pub w: f32,
    pub y: f32,
    pub out: Vec<Shape>,
    /// Кнопки, нарисованные столбцом.
    pub actions: Vec<(Rect, Action)>,
}

impl<'a> Col<'a> {
    pub fn new(egui: &'a egui::Context, m: &'a M3, x: f32, y: f32, w: f32) -> Self {
        Col { egui, m, x, w, y, out: vec![], actions: vec![] }
    }

    pub fn galley(&self, text: &str, size: f32, weight: u32) -> Arc<Galley> {
        self.egui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), FontId::new(size, weight_family(weight)), Color32::WHITE))
    }

    /// Одна строка с многоточием, если не помещается в `max_w`.
    pub fn elided(&self, text: &str, size: f32, weight: u32, max_w: f32) -> Arc<Galley> {
        let mut job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: FontId::new(size, weight_family(weight)), color: Color32::WHITE, ..Default::default() });
        job.wrap = TextWrapping { max_width: max_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        self.egui.fonts_mut(|f| f.layout_job(job))
    }

    /// Текст с переносами по ширине столбца.
    pub fn wrapped(&self, text: &str, size: f32, weight: u32) -> Arc<Galley> {
        self.egui.fonts_mut(|f| f.layout(text.to_string(), FontId::new(size, weight_family(weight)), Color32::WHITE, self.w))
    }

    pub fn put(&mut self, p: Pos2, g: &Arc<Galley>, color: Color32) {
        self.out.push(Shape::galley_with_override_text_color(p, g.clone(), color));
    }

    pub fn space(&mut self, h: f32) {
        self.y += h;
    }

    /// Строка текста высотой `size * lh`.
    pub fn line(&mut self, text: &str, size: f32, weight: u32, color: Color32, lh: f32) {
        let g = self.elided(text, size, weight, self.w);
        let h = size * lh;
        self.put(pos2(self.x, self.y + (h - g.size().y) / 2.0), &g, color);
        self.y += h;
    }

    pub fn paragraph(&mut self, text: &str, size: f32, color: Color32) {
        let g = self.wrapped(text, size, 400);
        self.put(pos2(self.x, self.y), &g, color);
        self.y += g.size().y;
    }

    /// Тихий заголовок раздела (обычный регистр).
    pub fn label(&mut self, text: &str) {
        self.space(14.0);
        self.line(text, 12.0, 600, self.m.on_surface_variant, 1.4);
        self.space(6.0);
    }

    /// «ключ … значение» во всю ширину.
    pub fn kv(&mut self, k: &str, v: &str, color: Option<Color32>) {
        let h = 12.5 * 1.7;
        let gv = self.galley(v, 12.5, 600);
        let gk = self.elided(k, 12.5, 400, self.w - gv.size().x - 8.0);
        self.put(pos2(self.x, self.y + (h - gk.size().y) / 2.0), &gk, self.m.on_surface_variant);
        self.put(pos2(self.x + self.w - gv.size().x, self.y + (h - gv.size().y) / 2.0), &gv, color.unwrap_or(self.m.on_surface));
        self.y += h;
    }

    /// Шапка: название, железо, крупное число с единицей, строка пояснения.
    pub fn hero(&mut self, title: &str, hw: Option<&str>, value: &str, unit: &str, sub: &str, sub_color: Option<Color32>) {
        let m = self.m;
        self.line(title, 15.0, 600, m.on_surface, 1.4);
        if let Some(hw) = hw {
            // справа — кнопка «закрепить», текст под неё не заходит
            let g = self.elided(&fmt::short_hw(hw), 12.0, 400, self.w - 70.0);
            self.put(pos2(self.x, self.y), &g, m.on_surface_variant);
            self.y += 12.0 * 1.4;
        }
        self.space(6.0);
        let gv = self.galley(value, 34.0, 400);
        let h = 34.0 * 1.1;
        self.put(pos2(self.x, self.y + (h - gv.size().y) / 2.0), &gv, m.on_surface);
        if !unit.is_empty() {
            // ширина числа зарезервирована по количеству знаков: «9» → «10» не двигает единицу
            let digits = value.chars().count().max(2) as f32;
            let vw = gv.size().x.max(digits * self.galley("0", 34.0, 400).size().x);
            let gu = self.galley(unit, 18.0, 400);
            self.put(pos2(self.x + vw + 4.0, self.y + h - gu.size().y - 5.0), &gu, m.on_surface_variant);
        }
        self.y += h;
        if !sub.is_empty() {
            self.line(sub, 12.5, 400, sub_color.unwrap_or(m.on_surface_variant), 1.4);
        }
        self.space(8.0);
    }

    pub fn area_points(&self, data: &[f32], max: f32, h: f32) -> Vec<Pos2> {
        let n = data.len().min(HISTORY);
        let data = &data[data.len() - n..];
        let step = self.w / (HISTORY - 1) as f32;
        let x0 = self.x + self.w - step * n.saturating_sub(1) as f32;
        data.iter().enumerate().map(|(i, v)| pos2(x0 + i as f32 * step, self.y + h - (v / max.max(1e-6)).clamp(0.0, 1.0) * (h - 1.5) - 0.75)).collect()
    }

    /// График с заливкой: последние замеры прижаты к правому краю, шкала времени неподвижна.
    pub fn area(&mut self, data: &[f32], color: Color32, h: f32, max: f32) {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        self.out.push(Shape::rect_filled(r, CornerRadius::same(4), alpha(self.m.on_surface, 0.05)));
        let pts = self.area_points(data, max, h);
        if pts.len() >= 2 {
            let mut mesh = Mesh::default();
            let fill = alpha(color, 0.18);
            for (i, p) in pts.iter().enumerate() {
                mesh.colored_vertex(*p, fill);
                mesh.colored_vertex(pos2(p.x, r.max.y), fill);
                if i > 0 {
                    let b = (i as u32 - 1) * 2;
                    mesh.add_triangle(b, b + 1, b + 2);
                    mesh.add_triangle(b + 1, b + 3, b + 2);
                }
            }
            self.out.push(Shape::mesh(mesh));
            self.out.push(Shape::Path(PathShape::line(pts, PathStroke::new(1.5, color))));
        }
        self.y += h;
    }

    /// Две линии на общей шкале (приём / отдача, чтение / запись).
    pub fn lines(&mut self, a: &[f32], b: &[f32], ca: Color32, cb: Color32, h: f32, max: f32) {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        self.out.push(Shape::rect_filled(r, CornerRadius::same(4), alpha(self.m.on_surface, 0.05)));
        for (data, color) in [(a, ca), (b, cb)] {
            let pts = self.area_points(data, max, h);
            if pts.len() >= 2 {
                self.out.push(Shape::Path(PathShape::line(pts, PathStroke::new(1.5, color))));
            }
        }
        self.y += h;
    }

    pub fn bar(&mut self, value: f32, color: Color32) {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, 6.0));
        self.out.push(Shape::rect_filled(r, CornerRadius::same(3), alpha(self.m.on_surface, 0.12)));
        let w = value.clamp(0.0, 100.0) / 100.0 * self.w;
        if w > 0.5 {
            self.out.push(Shape::rect_filled(Rect::from_min_size(r.min, vec2(w.max(6.0), 6.0)), CornerRadius::same(3), color));
        }
        self.y += 6.0;
    }

    /// Легенда сеткой в две колонки: название слева, значение прижато вправо — колонки не
    /// сдвигаются, когда меняются числа.
    pub fn legend(&mut self, items: &[(Color32, String, String)]) {
        self.space(6.0);
        let cols = if items.len() > 2 { 2 } else { items.len().max(1) };
        let gap = 16.0;
        let cw = (self.w - gap * (cols - 1) as f32) / cols as f32;
        let h = 18.0;
        for (i, (color, name, value)) in items.iter().enumerate() {
            let x = self.x + (i % cols) as f32 * (cw + gap);
            let y = self.y + (i / cols) as f32 * h;
            self.out.push(Shape::rect_filled(Rect::from_min_size(pos2(x, y + 5.0), vec2(8.0, 8.0)), CornerRadius::same(2), *color));
            let gv = self.galley(value, 11.5, 400);
            let gn = self.elided(name, 11.5, 400, cw - 14.0 - gv.size().x - 8.0);
            self.put(pos2(x + 14.0, y + (h - gn.size().y) / 2.0), &gn, self.m.on_surface_variant);
            self.put(pos2(x + cw - gv.size().x, y + (h - gv.size().y) / 2.0), &gv, self.m.on_surface);
        }
        self.y += items.len().div_ceil(cols) as f32 * h;
    }

    /// Два крупных значения рядом (приём / отдача).
    pub fn two_rates(&mut self, a: (Color32, String, String), b: (Color32, String, String)) {
        self.space(8.0);
        let half = self.w / 2.0;
        for (i, (color, name, value)) in [a, b].into_iter().enumerate() {
            let x = self.x + i as f32 * half;
            let gn = self.galley(&name, 12.0, 600);
            self.put(pos2(x, self.y), &gn, color);
            let gv = self.galley(&value, 24.0, 400);
            self.put(pos2(x, self.y + 18.0), &gv, self.m.on_surface);
        }
        self.y += 18.0 + 24.0 * 1.35;
        self.space(8.0);
    }

    /// Логические ядра тепловой картой: квадрат на ядро, цвет — загрузка. Читается с одного взгляда
    /// («одно ядро забито» или «занято всё»), в отличие от 32 строк крошечных полосок.
    pub fn core_heatmap(&mut self, cores: &Cores) {
        let n = cores.ema.len();
        if n == 0 {
            return;
        }
        let m = self.m;
        self.label(&format!("{} · {n}", t("Ядра")));
        let cols = n.min(8);
        let gap = 4.0;
        let cw = (self.w - gap * (cols - 1) as f32) / cols as f32;
        for (i, v) in cores.ema.iter().enumerate() {
            let r = Rect::from_min_size(pos2(self.x + (i % cols) as f32 * (cw + gap), self.y + (i / cols) as f32 * (18.0 + gap)), vec2(cw, 18.0));
            let color = if *v >= 85.0 { m.bad } else if *v >= 60.0 { m.warn } else { m.primary };
            self.out.push(Shape::rect_filled(r, CornerRadius::same(4), alpha(color, 0.12 + (v / 100.0).clamp(0.0, 1.0) * 0.88)));
            if i == cores.busiest && *v >= 5.0 {
                self.out.push(Shape::rect_stroke(r, CornerRadius::same(4), Stroke::new(1.5, m.on_surface), StrokeKind::Inside));
            }
        }
        self.y += n.div_ceil(cols) as f32 * (18.0 + gap) - gap;
        self.space(6.0);
        let avg = cores.ema.iter().sum::<f32>() / n as f32;
        let h = 12.0 * 1.4;
        let left = format!("{} {} — {:.0}%", t("Самое загруженное: ядро"), cores.busiest, cores.ema[cores.busiest]);
        let gr = self.galley(&format!("{} {:.0}%", t("в среднем"), avg), 12.0, 400);
        let gl = self.elided(&left, 12.0, 400, self.w - gr.size().x - 8.0);
        self.put(pos2(self.x, self.y), &gl, m.on_surface_variant);
        self.put(pos2(self.x + self.w - gr.size().x, self.y), &gr, m.on_surface_variant);
        self.y += h;
    }

    /// Полоса из сегментов (состав памяти) с зазорами 2 px.
    pub fn segmented(&mut self, segs: &[(u64, Color32)], total: u64, h: f32) {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        self.out.push(Shape::rect_filled(r, CornerRadius::same(5), alpha(self.m.on_surface, 0.08)));
        let mut x = self.x;
        for (i, (v, color)) in segs.iter().enumerate() {
            if *v == 0 {
                continue;
            }
            let w = ((*v as f64 / total.max(1) as f64) as f32 * self.w).max(2.0).min(self.x + self.w - x);
            if w <= 0.0 {
                break;
            }
            let last = x + w >= self.x + self.w - 1.0;
            let cr = CornerRadius { nw: if i == 0 { 5 } else { 1 }, sw: if i == 0 { 5 } else { 1 }, ne: if last { 5 } else { 1 }, se: if last { 5 } else { 1 } };
            self.out.push(Shape::rect_filled(Rect::from_min_size(pos2(x, self.y), vec2(w, h)), cr, *color));
            x += w + 2.0;
        }
        self.y += h;
    }

    /// График давления памяти: столбик на замер, цвет — уровень (как в macOS).
    pub fn pressure(&mut self, values: &[f32], levels: &[u8], h: f32) {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        self.out.push(Shape::rect_filled(r, CornerRadius::same(4), alpha(self.m.on_surface, 0.05)));
        let n = values.len().min(HISTORY);
        let step = self.w / HISTORY as f32;
        let x0 = self.x + self.w - step * n as f32;
        for (i, v) in values[values.len() - n..].iter().enumerate() {
            let lvl = levels.get(levels.len().wrapping_sub(n) + i).copied().unwrap_or(0);
            let color = match lvl {
                2 => self.m.bad,
                1 => self.m.warn,
                _ => self.m.good,
            };
            let bh = ((v / 100.0).clamp(0.0, 1.0) * h).max(1.0);
            self.out.push(Shape::rect_filled(Rect::from_min_size(pos2(x0 + i as f32 * step, self.y + h - bh), vec2((step - 0.6).max(1.0), bh)), CornerRadius::ZERO, color));
        }
        self.y += h;
    }

    /// «Кто нагружает…»: ровно `TOP_ROWS` строк, чтобы карточка не меняла высоту.
    pub fn top_procs(&mut self, title: &str, rows: &[Row], limit: usize, value: impl Fn(f64) -> String) -> Vec<(Rect, String)> {
        let m = self.m;
        self.label(title);
        let max = rows.iter().map(|r| r.value).fold(1e-9, f64::max);
        let h = 24.0;
        let mut hits = vec![];
        for i in 0..limit {
            if let Some(p) = rows.get(i) {
                let row = Rect::from_min_size(pos2(self.x - 6.0, self.y), vec2(self.w + 12.0, h));
                hits.push((row, p.name.clone()));
                let share = ((p.value / max) as f32).max(0.02);
                self.out.push(Shape::rect_filled(Rect::from_min_size(row.min, vec2(row.width() * share, h)), CornerRadius::same(6), alpha(m.primary, 0.16)));
                let gv = self.galley(&value(p.value), 12.5, 600);
                let count = if p.count > 1 { format!(" ×{}", p.count) } else { String::new() };
                let gc = self.galley(&count, 12.5, 400);
                let gn = self.elided(&p.name, 12.5, 400, self.w - gv.size().x.max(60.0) - gc.size().x - 8.0);
                let ty = self.y + (h - gn.size().y) / 2.0;
                self.put(pos2(self.x, ty), &gn, m.on_surface);
                self.put(pos2(self.x + gn.size().x, ty), &gc, m.on_surface_variant);
                self.put(pos2(self.x + self.w - gv.size().x, ty), &gv, m.on_surface);
            }
            self.y += h;
        }
        hits
    }

    /// Шапка раздела монитора: название и железо слева, крупное число с пояснением справа.
    pub fn header(&mut self, title: &str, hw: Option<&str>, value: &str, unit: &str, sub: &str, sub_color: Option<Color32>) {
        let m = self.m;
        let gv = self.galley(value, 40.0, 400);
        let gu = self.galley(unit, 18.0, 400);
        let gs = self.galley(sub, 13.0, 400);
        let right = (gv.size().x + if unit.is_empty() { 0.0 } else { gu.size().x + 4.0 }).max(gs.size().x);
        let h = 40.0 + if sub.is_empty() { 0.0 } else { 13.0 * 1.4 };
        let gt = self.elided(title, 24.0, 600, self.w - right - 16.0);
        let hw_h = if hw.is_some() { 13.0 * 1.4 } else { 0.0 };
        let ty = self.y + h - 24.0 * 1.2 - hw_h;
        self.put(pos2(self.x, ty), &gt, m.on_surface);
        if let Some(hw) = hw {
            let gh = self.elided(hw, 13.0, 400, self.w - right - 16.0);
            self.put(pos2(self.x, ty + 24.0 * 1.2 + (hw_h - gh.size().y) / 2.0), &gh, m.on_surface_variant);
        }
        let rx = self.x + self.w;
        let ux = if unit.is_empty() { rx } else { rx - gu.size().x };
        self.put(pos2(ux - if unit.is_empty() { 0.0 } else { 4.0 } - gv.size().x, self.y + (40.0 - gv.size().y) / 2.0), &gv, m.on_surface);
        if !unit.is_empty() {
            self.put(pos2(ux, self.y + 40.0 - gu.size().y - 5.0), &gu, m.on_surface_variant);
        }
        if !sub.is_empty() {
            self.put(pos2(rx - gs.size().x, self.y + 40.0 + (13.0 * 1.4 - gs.size().y) / 2.0), &gs, sub_color.unwrap_or(m.on_surface_variant));
        }
        self.y += h;
        self.space(16.0);
    }

    /// Заголовок панели монитора (тихий, обычным регистром).
    pub fn panel_title(&mut self, text: &str) {
        self.line(text, 13.0, 600, self.m.on_surface_variant, 1.4);
        self.space(10.0);
    }

    /// Сетка «подпись над значением» — вместо стены строк «ключ: значение».
    pub fn stats(&mut self, items: &[(String, String, Option<Color32>)]) {
        let gap = 16.0;
        let cols = (((self.w + gap) / (150.0 + gap)).floor() as usize).clamp(1, items.len().max(1));
        let cw = (self.w - gap * (cols - 1) as f32) / cols as f32;
        let h = 12.0 * 1.4 + 18.0 * 1.35;
        for (i, (label, value, color)) in items.iter().enumerate() {
            let x = self.x + (i % cols) as f32 * (cw + gap);
            let y = self.y + (i / cols) as f32 * (h + 12.0);
            let gl = self.elided(label, 12.0, 400, cw);
            // длинное значение («стоит (тихий режим)») сначала уменьшается и только потом обрезается
            let size = [18.0, 15.5, 13.5].into_iter().find(|sz| self.galley(value, *sz, 600).size().x <= cw).unwrap_or(13.5);
            let gv = self.elided(value, size, 600, cw);
            self.put(pos2(x, y), &gl, self.m.on_surface_variant);
            self.put(pos2(x, y + 12.0 * 1.4 + (18.0 * 1.35 - gv.size().y) / 2.0), &gv, color.unwrap_or(self.m.on_surface));
        }
        let rows = items.len().div_ceil(cols) as f32;
        self.y += rows * h + (rows - 1.0).max(0.0) * 12.0;
    }

    /// Подпись графика и его шкала справа: график никогда не остаётся безымянной кривой.
    pub fn caption(&mut self, caption: &str, scale: &str) {
        let gs = self.galley(scale, 12.0, 400);
        let gc = self.elided(caption, 12.0, 400, self.w - gs.size().x - 8.0);
        self.put(pos2(self.x, self.y), &gc, self.m.on_surface_variant);
        self.put(pos2(self.x + self.w - gs.size().x, self.y), &gs, self.m.on_surface_variant);
        self.y += 12.0 * 1.4 + 4.0;
    }

    /// Линия в диапазоне `min…max` с горизонтальными порогами (температура).
    pub fn range_line(&mut self, data: &[f32], color: Color32, h: f32, min: f32, max: f32, guides: &[(f32, Color32)]) {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        self.out.push(Shape::rect_filled(r, CornerRadius::same(4), alpha(self.m.on_surface, 0.05)));
        for (v, c) in guides {
            let y = self.y + h - ((v - min) / (max - min)).clamp(0.0, 1.0) * h;
            self.out.push(Shape::line_segment([pos2(self.x, y), pos2(self.x + self.w, y)], Stroke::new(1.0, alpha(*c, 0.45))));
        }
        let shifted: Vec<f32> = data.iter().map(|v| (v - min).max(0.0)).collect();
        // нулевые замеры (датчик ещё молчал) не рисуем
        let known: Vec<f32> = shifted.iter().copied().skip_while(|v| *v <= 0.0).collect();
        let pts = self.area_points(&known, max - min, h);
        if pts.len() >= 2 {
            self.out.push(Shape::Path(PathShape::line(pts, PathStroke::new(1.5, color))));
        }
        self.y += h;
    }

    /// Логические ядра полосками с раскладкой user / kernel / io / low, в несколько колонок.
    pub fn core_grid(&mut self, cores: &[crate::metrics::model::CoreLoad]) {
        let m = self.m;
        let cols = if cores.len() > 16 { 4 } else { 2 };
        let gap = 16.0;
        let cw = (self.w - gap * (cols - 1) as f32) / cols as f32;
        let rows = cores.len().div_ceil(cols);
        let h = 18.0;
        let num_w = self.galley("00", 11.5, 400).size().x;
        let pct_w = self.galley("100%", 11.5, 400).size().x;
        for (i, c) in cores.iter().enumerate() {
            // по столбцам сверху вниз, как в htop
            let (col, row) = (i / rows.max(1), i % rows.max(1));
            let x = self.x + col as f32 * (cw + gap);
            let y = self.y + row as f32 * h;
            let gn = self.galley(&i.to_string(), 11.5, 400);
            self.put(pos2(x + num_w - gn.size().x, y + (h - gn.size().y) / 2.0), &gn, m.on_surface_variant);
            let bar = Rect::from_min_size(pos2(x + num_w + 6.0, y + (h - 8.0) / 2.0), vec2(cw - num_w - pct_w - 12.0, 8.0));
            self.out.push(Shape::rect_filled(bar, CornerRadius::same(4), alpha(m.on_surface, 0.10)));
            let mut bx = bar.min.x;
            // У простаивающих ядер счётчик общей загрузки бывает ненулевым при нулевой раскладке:
            // остаток рисуется нейтральным, чтобы полоса не расходилась с числом справа.
            let rest = (c.total - c.user - c.kernel - c.io - c.low).max(0.0);
            for (v, color) in [(c.user, m.user), (c.kernel, m.kernel), (c.io, m.io), (c.low, m.low), (rest, alpha(m.on_surface, 0.32))] {
                let w = (v.clamp(0.0, 100.0) / 100.0 * bar.width()).min(bar.max.x - bx);
                if w > 0.3 {
                    self.out.push(Shape::rect_filled(Rect::from_min_size(pos2(bx, bar.min.y), vec2(w, 8.0)), CornerRadius::same(2), color));
                }
                bx += w;
            }
            let gp = self.galley(&format!("{:.0}%", c.total), 11.5, 400);
            self.put(pos2(x + cw - gp.size().x, y + (h - gp.size().y) / 2.0), &gp, m.on_surface);
        }
        self.y += rows as f32 * h;
    }

    /// Месяц сеткой: неделя с понедельника, сегодня — закрашенный кружок.
    pub fn month(&mut self, today: NaiveDate, busy: &dyn Fn(NaiveDate) -> bool) {
        let m = self.m;
        self.label(&fmt::month_title(today.year(), today.month0() as usize));
        let cw = self.w / 7.0;
        for (i, wd) in fmt::weekdays_short().iter().enumerate() {
            let g = self.galley(wd, 11.5, 400);
            self.put(pos2(self.x + i as f32 * cw + (cw - g.size().x) / 2.0, self.y), &g, m.on_surface_variant);
        }
        self.y += 20.0;
        let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        let start = first - chrono::Days::new(first.weekday().num_days_from_monday() as u64);
        let h = 28.0;
        // всегда шесть недель: высота карточки не зависит от месяца
        for i in 0..42u64 {
            let d = start + chrono::Days::new(i);
            let center = pos2(self.x + (i % 7) as f32 * cw + cw / 2.0, self.y + (i / 7) as f32 * h + h / 2.0);
            let g = self.galley(&d.day().to_string(), 12.5, if d == today { 600 } else { 400 });
            let color = if d == today {
                self.out.push(Shape::circle_filled(center, 12.5, m.primary));
                m.on_primary
            } else if d.month() == today.month() {
                m.on_surface
            } else {
                alpha(m.on_surface_variant, 0.5)
            };
            self.put(center - g.size() / 2.0, &g, color);
            // точка под числом — на этот день есть несделанные задачи
            if d != today && busy(d) {
                self.out.push(Shape::circle_filled(center + vec2(0.0, 10.5), 1.6, m.tertiary));
            }
        }
        self.y += 6.0 * h;
    }
}

pub fn temp_color(cfg: &AppConfig, m: &M3, c: Option<f32>) -> Option<Color32> {
    match c {
        Some(c) if c >= cfg.thresholds.temp_crit => Some(m.bad),
        Some(c) if c >= cfg.thresholds.temp_warn => Some(m.warn),
        _ => None,
    }
}

pub fn gb_text(bytes: u64, digits: usize) -> String {
    format!("{}\u{a0}{}", fmt::gb(bytes, digits), t("ГБ"))
}

/// Карточка Pomodoro: большое кольцо со временем, фаза, кнопки и итог за сегодня.
fn pomo_content(c: &mut Col, p: &PomoCard) {
    let m = c.m;
    let color = if p.is_break { m.tertiary } else { m.primary };
    c.line("Pomodoro", 15.0, 600, m.on_surface, 1.4);
    c.line(&p.profile, 12.0, 400, m.on_surface_variant, 1.4);
    c.space(10.0);
    let (r, center) = (58.0, pos2(c.x + c.w / 2.0, c.y + 66.0));
    c.out.push(Shape::circle_stroke(center, r, Stroke::new(8.0, if p.idle { alpha(m.on_surface, 0.12) } else { alpha(color, 0.22) })));
    if !p.idle && p.progress > 0.0 {
        let n = ((p.progress * 120.0).ceil() as usize).max(2);
        let pts: Vec<Pos2> = (0..=n).map(|k| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * p.progress * k as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * r
        }).collect();
        c.out.push(Shape::Path(PathShape::line(pts, PathStroke::new(8.0, if p.running { color } else { alpha(color, 0.55) }))));
    }
    let gt = c.galley(&p.text, 28.0, 400);
    c.put(center - gt.size() / 2.0 - vec2(0.0, 6.0), &gt, m.on_surface);
    let gp = c.elided(&p.phase, 11.5, 400, r * 1.7);
    c.put(pos2(center.x - gp.size().x / 2.0, center.y + 14.0), &gp, if p.idle { m.on_surface_variant } else { color });
    c.y += 132.0;
    c.space(14.0);
    // кнопки одной строкой, равной ширины: подписи разной длины не двигают соседей
    let labels = [(if p.idle { t("Старт") } else if p.running { t("Пауза") } else { t("Продолжить") }, Action::PomoToggle, true), (t("Пропустить"), Action::PomoSkip, !p.idle), (t("Сброс"), Action::PomoReset, !p.idle)];
    let (gap, h) = (8.0, 32.0);
    let bw = (c.w - gap * 2.0) / 3.0;
    for (k, (label, action, enabled)) in labels.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(c.x + k as f32 * (bw + gap), c.y), vec2(bw, h));
        let primary = action == Action::PomoToggle;
        if primary {
            c.out.push(Shape::rect_filled(r, CornerRadius::same(16), color));
        } else {
            c.out.push(Shape::rect_stroke(r, CornerRadius::same(16), Stroke::new(1.0, alpha(m.outline, if enabled { 1.0 } else { 0.4 })), StrokeKind::Inside));
        }
        let g = c.elided(&label, 12.5, 600, bw - 12.0);
        let fg = if primary { m.on_primary } else if enabled { m.on_surface } else { alpha(m.on_surface, 0.38) };
        c.put(r.center() - g.size() / 2.0, &g, fg);
        if enabled {
            c.actions.push((r, action));
        }
    }
    c.y += h;
    c.space(12.0);
    c.line(&p.today, 12.0, 400, m.on_surface_variant, 1.4);
}

fn content(c: &mut Col, i: &Input) {
    let (m3, cfg, h) = (i.m3, i.cfg, i.hist);
    if i.kind == SensorId::Time {
        let tb = &cfg.taskbar;
        let now = &i.zone.wall;
        c.line(&fmt::time_text(now, tb.hour12, false), 38.0, 300, m3.on_surface, 1.15);
        c.line(&fmt::long_date(now), 13.0, 400, m3.on_surface, 1.5);
        c.line(&format!("{} · {}", i.zone.code, i.zone.name), 12.0, 400, m3.on_surface_variant, 1.4);
        // остальные пояса: время и разница с главным («+3 ч · Завтра»)
        if !i.others.is_empty() {
            c.space(8.0);
            for (name, time, diff, day) in i.others {
                let note = if day.is_empty() { diff.clone() } else { format!("{diff} · {day}") };
                let h = 12.5 * 1.7;
                let gt = c.galley(time, 12.5, 600);
                let gd = c.galley(&note, 12.0, 400);
                let gn = c.elided(name, 12.5, 400, c.w - gt.size().x - gd.size().x - 20.0);
                c.put(pos2(c.x, c.y + (h - gn.size().y) / 2.0), &gn, m3.on_surface);
                c.put(pos2(c.x + c.w - gt.size().x, c.y + (h - gt.size().y) / 2.0), &gt, m3.on_surface);
                c.put(pos2(c.x + c.w - gt.size().x - 10.0 - gd.size().x, c.y + (h - gd.size().y) / 2.0), &gd, m3.on_surface_variant);
                c.y += h;
            }
        }
        c.month(now.date(), i.busy);
        c.label(&t("Сегодня"));
        if i.agenda.is_empty() {
            c.line(&t("Задач на сегодня нет"), 12.5, 400, m3.on_surface_variant, 1.7);
        }
        for (time, title) in i.agenda.iter().take(4) {
            let h = 12.5 * 1.7;
            let gt = c.galley(time, 12.5, 600);
            // время в колонке постоянной ширины: названия стоят ровно
            let tw = c.galley("00:00", 12.5, 600).size().x + 10.0;
            let gn = c.elided(title, 12.5, 400, c.w - tw);
            c.put(pos2(c.x, c.y + (h - gt.size().y) / 2.0), &gt, m3.primary);
            c.put(pos2(c.x + tw, c.y + (h - gn.size().y) / 2.0), &gn, m3.on_surface);
            c.y += h;
        }
        if i.agenda.len() > 4 {
            c.line(&format!("{} {}", t("и ещё"), i.agenda.len() - 4), 12.0, 400, m3.on_surface_variant, 1.6);
        }
        return;
    }
    if i.kind == SensorId::Pomodoro {
        pomo_content(c, i.pomo);
        return;
    }
    let Some(m) = i.metrics else {
        c.line(&t("Ждём данные датчиков…"), 12.5, 400, m3.on_surface, 1.6);
        return;
    };
    let w = format!("\u{a0}{}", t("Вт"));
    let g = m.gpu.as_ref();
    match i.kind {
        SensorId::Time | SensorId::Pomodoro => {}
        SensorId::Cpu => {
            let b = m.cpu.total_breakdown;
            let has = m.sensors.lhm;
            let mut sub = vec![];
            if m.cpu.temp_c.is_some() || has {
                sub.push(fmt::temp_c(m.cpu.temp_c));
            }
            sub.push(fmt::opt(m.cpu.freq_mhz.map(|f| f / 1000.0), 2, &format!("\u{a0}{}", t("ГГц"))));
            if m.cpu.power_w.is_some() || has {
                sub.push(fmt::opt(m.cpu.power_w, 0, &w));
            }
            c.hero(&t("Процессор"), Some(&m.cpu.name), &format!("{:.0}", m.cpu.usage), "%", &sub.join(" · "), temp_color(cfg, m3, m.cpu.temp_c));
            c.area(&h.cpu, m3.primary, 40.0, 100.0);
            c.core_heatmap(i.cores);
            c.legend(&[
                (m3.user, t("программы"), format!("{:.0}%", b.user)),
                (m3.kernel, t("ядро ОС"), format!("{:.0}%", b.kernel)),
                (m3.io, "IO / DPC".into(), format!("{:.0}%", b.io)),
                (m3.low, t("фоновые"), format!("{:.0}%", b.low)),
            ]);
            c.space(6.0);
            c.kv(&t("Процессы · потоки"), &format!("{} · {}", m.cpu.processes, m.cpu.threads), None);
            c.kv(&t("Средняя нагрузка 1 / 5 / 15 мин"), &m.cpu.load_avg.iter().map(|x| format!("{x:.1}")).collect::<Vec<_>>().join(" / "), None);
            c.top_procs(&t("Кто нагружает процессор"), i.procs, TOP_ROWS, |v| format!("{v:.1}%"));
        }
        SensorId::Gpu => {
            let Some(g) = g else {
                c.line(&t("Видеокарта не найдена"), 12.5, 400, m3.on_surface, 1.6);
                return;
            };
            let vr = if g.vram_total > 0 { g.vram_used as f32 / g.vram_total as f32 * 100.0 } else { 0.0 };
            // горячая точка есть только с AIDA64 / LibreHardwareMonitor: без показания не упоминаем
            let sub = match g.hotspot_c {
                Some(_) => format!("{} · {} {}", fmt::temp_c(g.temp_c), t("горячая точка"), fmt::temp_c(g.hotspot_c)),
                None => fmt::temp_c(g.temp_c),
            };
            c.hero(&t("Видеокарта"), Some(&g.name), &format!("{:.0}", g.usage), "%", &sub, temp_color(cfg, m3, g.temp_c));
            c.area(&h.gpu, m3.tertiary, 40.0, 100.0);
            if g.vram_total > 0 {
                c.label(&t("Видеопамять"));
                c.kv(&format!("{} / {}", fmt::gb(g.vram_used, 1), gb_text(g.vram_total, 1)), &format!("{vr:.0}%"), Some(m3.on_surface_variant));
                c.space(2.0);
                c.bar(vr, m3.tertiary);
            }
            c.label(&t("Подробно"));
            let mhz = format!("\u{a0}{}", t("МГц"));
            c.kv(&t("Частота ядра · памяти"), &format!("{} · {}", fmt::opt(g.core_clock_mhz, 0, &mhz), fmt::opt(g.mem_clock_mhz, 0, &mhz)), None);
            c.kv(&t("Мощность · лимит"), &format!("{} / {}", fmt::opt(g.power_w, 0, &w), fmt::opt(g.power_limit_w, 0, &w)), None);
            c.kv(&t("Вентилятор"), &fmt::fan_text(g.fan_rpm, g.fan_pct), None);
        }
        SensorId::Ram => {
            let mem = &m.memory;
            let (sub, col) = match mem.pressure_level {
                "critical" => (t("Давление высокое — системе не хватает памяти"), m3.bad),
                "warn" => (t("Давление растёт — память заканчивается"), m3.warn),
                _ => (t("Давление в норме — памяти достаточно"), m3.good),
            };
            c.hero(&t("Память"), None, &fmt::gb(mem.in_use, 1), &format!("/ {}", gb_text(mem.total, 0)), &sub, Some(col));
            let segs = [(mem.apps, m3.primary, t("Приложения")), (mem.compressed, m3.tertiary, t("Сжатая")), (mem.cached, m3.io, t("Кэш")), (mem.free, alpha(m3.on_surface, 0.18), t("Свободно"))];
            c.segmented(&segs.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), mem.total, 10.0);
            c.legend(&segs.iter().map(|s| (s.1, s.2.clone(), gb_text(s.0, 1))).collect::<Vec<_>>());
            c.label(&t("Давление памяти, 2 мин"));
            c.pressure(&h.pressure, &h.pressure_level, 28.0);
            c.space(6.0);
            c.kv(&t("Доступно"), &gb_text(mem.available, 1), None);
            c.kv(&t("Выделено (commit)"), &format!("{} / {}", fmt::gb(mem.commit_used, 1), gb_text(mem.commit_limit, 0)), None);
            c.kv(&t("Файл подкачки"), &format!("{} / {}", fmt::gb(mem.pagefile_used, 1), gb_text(mem.pagefile_total, 0)), None);
            c.top_procs(&t("Кто занимает память"), i.procs, TOP_ROWS, fmt::bytes);
        }
        SensorId::Net | SensorId::Disk => {
            let net = i.kind == SensorId::Net;
            let (a, b, va, vb) = if net { (&h.rx, &h.tx, m.net.rx_bps, m.net.tx_bps) } else { (&h.disk_r, &h.disk_w, m.disk.read_bps, m.disk.write_bps) };
            let max = a.iter().chain(b.iter()).copied().fold(1.0, f32::max);
            c.line(&if net { t("Сеть") } else { t("Диск") }, 15.0, 600, m3.on_surface, 1.4);
            let (na, nb) = if net { (format!("↓ {}", t("Загрузка")), format!("↑ {}", t("Отдача"))) } else { (t("Чтение"), t("Запись")) };
            c.two_rates((m3.primary, na, fmt::speed(va)), (m3.tertiary, nb, fmt::speed(vb)));
            c.lines(a, b, m3.primary, m3.tertiary, 48.0, max);
            c.space(2.0);
            c.line(&format!("{} {}", t("За 2 мин, пик"), fmt::speed(max as f64)), 11.5, 400, m3.on_surface_variant, 1.4);
            if let (false, Some(tc)) = (net, m.disk.temp_c) {
                c.space(6.0);
                c.kv(&t("Температура NVMe"), &fmt::temp_c(Some(tc)), temp_color(cfg, m3, Some(tc)));
            }
        }
        SensorId::Power => {
            let total = m.power.system_w.or(m.power.battery_w);
            let sub = if m.power.system_w.is_some() {
                t("Процессор + видеокарта")
            } else if m.power.battery_w.is_some() {
                t("Разряд батареи")
            } else {
                t("Датчики мощности недоступны")
            };
            c.hero(&t("Потребление"), None, &total.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into()), &t("Вт"), &sub, None);
            let peak = h.power.iter().copied().fold(1.0, f32::max);
            c.area(&h.power, m3.warn, 40.0, peak * 1.15);
            c.space(2.0);
            c.line(&format!("{} {:.0}{w}", t("За 2 мин, пик"), peak), 11.5, 400, m3.on_surface_variant, 1.4);
            c.space(8.0);
            let part = |c: &mut Col, label: String, v: Option<f32>, color: Color32| {
                c.kv(&label, &fmt::opt(v, 0, &w), None);
                c.bar(match (total, v) {
                    (Some(t), Some(v)) if t > 0.0 => v / t * 100.0,
                    _ => 0.0,
                }, color);
                c.space(6.0);
            };
            part(c, t("Процессор"), m.cpu.power_w, m3.primary);
            if let Some(g) = g {
                part(c, t("Видеокарта"), g.power_w, m3.tertiary);
            }
            if m.power.has_battery {
                let ac = if m.power.on_ac == Some(true) { format!(" · {}", t("от сети")) } else { String::new() };
                c.kv(&t("Батарея"), &format!("{}{ac}", fmt::opt(m.power.battery_pct, 0, "%")), None);
            }
            c.space(8.0);
            c.paragraph(&t("Учитываются процессор и видеокарта. У дисков, вентиляторов и материнской платы нет датчиков мощности, поэтому реальное потребление от розетки выше."), 11.5, m3.on_surface_variant);
        }
    }
}

pub fn build(ctx: &egui::Context, i: &Input) -> Scene {
    let m = i.m3;
    let w = width(i.kind);
    let mut col = Col::new(ctx, m, MARGIN + PAD, MARGIN + PAD, w - PAD * 2.0);
    content(&mut col, i);
    let height = (col.y + PAD - MARGIN).ceil();
    let card = Rect::from_min_size(pos2(MARGIN, MARGIN), vec2(w, height));

    let mut shapes = vec![
        Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(90) }.as_shape(card, CornerRadius::same(12)).into(),
        Shape::rect_filled(card, CornerRadius::same(12), m.surface_container),
        Shape::rect_stroke(card, CornerRadius::same(12), Stroke::new(1.0, alpha(m.outline_variant, 0.7)), StrokeKind::Inside),
    ];
    let actions = std::mem::take(&mut col.actions);
    shapes.extend(col.out);

    // кнопка «закрепить»: закреплённая карточка не закрывается, когда курсор уходит
    let pin = Rect::from_min_size(pos2(card.max.x - 8.0 - 28.0, card.min.y + 8.0), vec2(28.0, 28.0));
    let glyph = if i.pinned { '\u{E840}' } else { '\u{E718}' };
    let g = ctx.fonts_mut(|f| f.layout_no_wrap(glyph.to_string(), FontId::new(14.0, icons()), Color32::WHITE));
    shapes.push(Shape::galley_with_override_text_color(pin.center() - g.size() / 2.0, g, if i.pinned { m.primary } else { m.on_surface_variant }));

    let open = pin.translate(vec2(-30.0, 0.0));
    let g = ctx.fonts_mut(|f| f.layout_no_wrap('\u{E8A7}'.to_string(), FontId::new(14.0, icons()), Color32::WHITE));
    shapes.push(Shape::galley_with_override_text_color(open.center() - g.size() / 2.0, g, m.on_surface_variant));

    Scene { shapes, size: card.size() + Vec2::splat(MARGIN * 2.0), pin, open, actions }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::model::{CoreLoad, GpuMetrics};

    fn zone(day: u32) -> crate::zones::ZoneTime {
        crate::zones::ZoneTime {
            wall: NaiveDate::from_ymd_opt(2026, 2, day).unwrap().and_hms_opt(9, 43, 0).unwrap(),
            offset_min: 180,
            code: "МСК".into(),
            name: "Москва".into(),
        }
    }

    fn metrics(load: f32) -> Metrics {
        let mut m = Metrics::default();
        m.cpu.name = "AMD Ryzen 9 7950X 16-Core Processor".into();
        m.cpu.usage = load;
        m.cpu.temp_c = Some(40.0 + load / 2.0);
        m.cpu.freq_mhz = Some(4500.0);
        m.cpu.power_w = Some(load * 2.0);
        m.cpu.total_breakdown = CoreLoad { user: load * 0.6, kernel: load * 0.3, io: load * 0.05, low: load * 0.05, total: load };
        m.cpu.load_avg = [1.0, 2.0, 3.0];
        m.gpu = Some(GpuMetrics {
            name: "NVIDIA GeForce RTX 4090".into(),
            usage: load,
            temp_c: Some(50.0),
            hotspot_c: Some(60.0),
            fan_rpm: Some(0.0),
            power_w: Some(300.0),
            power_limit_w: Some(450.0),
            vram_used: 8 << 30,
            vram_total: 24 << 30,
            ..Default::default()
        });
        m.memory = crate::metrics::model::MemoryMetrics {
            total: 32 << 30,
            in_use: 16 << 30,
            apps: 12 << 30,
            compressed: 1 << 30,
            cached: 10 << 30,
            free: 6 << 30,
            pressure_level: "normal",
            ..Default::default()
        };
        m.net.rx_bps = load as f64 * 1e6;
        m.disk.read_bps = load as f64 * 1e7;
        m.disk.temp_c = Some(45.0);
        m.power.system_w = Some(350.0);
        m.sensors.lhm = true;
        m
    }

    fn history(n: usize) -> History {
        let v: Vec<f32> = (0..n).map(|i| (i * 13 % 100) as f32).collect();
        History {
            cpu: v.clone(),
            gpu: v.clone(),
            cpu_temp: v.clone(),
            gpu_temp: v.clone(),
            pressure: v.clone(),
            pressure_level: (0..n).map(|i| (i % 3) as u8).collect(),
            rx: v.clone(),
            tx: v.clone(),
            disk_r: v.clone(),
            disk_w: v.clone(),
            power: v,
            series: Default::default(),
        }
    }

    struct Fx {
        cfg: AppConfig,
        m3: M3,
        hist: History,
        cores: Cores,
        procs: Vec<Row>,
        zone: crate::zones::ZoneTime,
        others: Vec<(String, String, String, String)>,
        agenda: Vec<(String, String)>,
        pomo: PomoCard,
        pinned: bool,
    }

    impl Fx {
        fn new() -> Self {
            let mut cores = Cores::default();
            cores.update(&(0..16).map(|i| i as f32 * 6.0).collect::<Vec<_>>());
            Fx {
                cfg: AppConfig::default(),
                m3: M3::build("#3F51B5", true),
                hist: history(HISTORY),
                cores,
                procs: vec![],
                zone: zone(14),
                others: vec![],
                agenda: vec![],
                pomo: PomoCard { idle: true, text: "25:00".into(), phase: "Фокус".into(), today: "Сегодня: 0".into(), profile: "Классика".into(), ..Default::default() },
                pinned: false,
            }
        }

        fn scene(&self, ctx: &egui::Context, kind: SensorId, m: Option<&Metrics>) -> Scene {
            let busy = |d: NaiveDate| d.day() % 5 == 0;
            build(ctx, &Input { kind, cfg: &self.cfg, m3: &self.m3, metrics: m, hist: &self.hist, cores: &self.cores, procs: &self.procs, zone: &self.zone, others: &self.others, agenda: &self.agenda, busy: &busy, pomo: &self.pomo, pinned: self.pinned })
        }
    }

    const ALL: [SensorId; 8] = crate::config::SENSOR_IDS;

    #[test]
    fn every_card_fits_its_window() {
        let ctx = crate::fonts::test_context();
        for lang in ["ru", "en"] {
            let _l = crate::i18n::lock_lang(lang);
            let fx = Fx::new();
            let m = metrics(50.0);
            for kind in ALL {
                let s = fx.scene(&ctx, kind, Some(&m));
                assert_eq!(s.size.x, width(kind) + MARGIN * 2.0, "{kind:?}");
                let card = Rect::from_min_size(pos2(MARGIN, MARGIN), s.size - Vec2::splat(MARGIN * 2.0));
                assert!(card.contains_rect(s.pin) && card.contains_rect(s.open), "{kind:?}: кнопки внутри карточки");
                assert!(s.open.max.x <= s.pin.min.x, "{kind:?}: «подробнее» левее «закрепить»");
                // всё, кроме тени, — внутри окна
                let window = Rect::from_min_size(Pos2::ZERO, s.size);
                for sh in &s.shapes[1..] {
                    let r = sh.visual_bounding_rect();
                    assert!(!r.is_positive() || window.expand(1.0).contains_rect(r), "{kind:?}: фигура {r:?} за окном {window:?}");
                }
            }
        }
    }

    /// 4K с масштабом 300 %: над панелью задач 672 точки, ширина экрана 1280. Карточка с самыми длинными
    /// списками (пять поясов, задачи, все движки видеокарты) помещается целиком, на настоящих шрифтах Windows.
    #[test]
    fn every_card_fits_a_4k_screen_at_300_percent() {
        let ctx = crate::fonts::windows_context();
        for lang in ["ru", "en"] {
            let _l = crate::i18n::lock_lang(lang);
            let mut fx = Fx::new();
            fx.others = (0..5).map(|i| (format!("Город {i}"), "12:00".into(), "+3 ч".into(), "Завтра".into())).collect();
            fx.agenda = (0..12).map(|i| ("09:00".into(), format!("Задача номер {i} с длинным названием"))).collect();
            let m = metrics(50.0);
            for kind in ALL {
                let s = fx.scene(&ctx, kind, Some(&m));
                assert!(s.size.y <= 672.0 - 8.0 && s.size.x <= 1280.0, "{lang} {kind:?}: карточка {:?} не помещается на 1280 × 672", s.size);
            }
        }
    }

    /// Высота карточки не зависит от показаний и длины списков — окно не «прыгает».
    #[test]
    fn card_height_is_stable() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        for kind in [SensorId::Cpu, SensorId::Gpu, SensorId::Ram, SensorId::Net, SensorId::Disk, SensorId::Power] {
            fx.procs = vec![];
            fx.hist = history(3);
            let a = fx.scene(&ctx, kind, Some(&metrics(1.0)));
            fx.procs = (0..9).map(|i| Row { name: format!("очень длинное имя процесса номер {i}.exe"), value: 100.0 - i as f64, count: i + 1 }).collect();
            fx.hist = history(HISTORY + 30);
            let b = fx.scene(&ctx, kind, Some(&metrics(100.0)));
            assert_eq!(a.size, b.size, "{kind:?}");
        }
        // месяц всегда в шесть недель: февраль и август одной высоты
        let feb = fx.scene(&ctx, SensorId::Time, None);
        fx.zone.wall = NaiveDate::from_ymd_opt(2026, 8, 31).unwrap().and_hms_opt(23, 0, 0).unwrap();
        assert_eq!(feb.size, fx.scene(&ctx, SensorId::Time, None).size);
        // Pomodoro: кнопки и подписи не меняют высоту
        let idle = fx.scene(&ctx, SensorId::Pomodoro, None);
        fx.pomo = PomoCard { running: true, progress: 0.7, text: "7:30".into(), phase: "Перерыв".into(), ..fx.pomo.clone() };
        assert_eq!(idle.size, fx.scene(&ctx, SensorId::Pomodoro, None).size);
    }

    #[test]
    fn time_card_lists_zones_and_tasks() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        let bare = fx.scene(&ctx, SensorId::Time, None).size.y;
        fx.others = vec![("Нью-Йорк".into(), "01:43".into(), "−8 ч".into(), "".into()), ("Токио".into(), "15:43".into(), "+6 ч".into(), "Завтра".into())];
        let zones = fx.scene(&ctx, SensorId::Time, None).size.y;
        assert!(zones > bare);
        fx.agenda = (0..3).map(|i| (format!("1{i}:00"), format!("Задача {i}"))).collect();
        let three = fx.scene(&ctx, SensorId::Time, None).size.y;
        // «Задач на сегодня нет» сменилось тремя строками
        assert!(three > zones);
        // больше четырёх — четыре строки и «и ещё N»
        fx.agenda = (0..9).map(|i| (String::new(), format!("Задача {i}"))).collect();
        let many = fx.scene(&ctx, SensorId::Time, None).size.y;
        fx.agenda.truncate(4);
        let four = fx.scene(&ctx, SensorId::Time, None).size.y;
        assert!(many > four && four > three);
    }

    #[test]
    fn pomodoro_buttons_follow_state() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        let actions = |fx: &Fx| fx.scene(&ctx, SensorId::Pomodoro, None).actions.iter().map(|a| a.1).collect::<Vec<_>>();
        // в покое пропускать и сбрасывать нечего
        assert_eq!(actions(&fx), vec![Action::PomoToggle]);
        fx.pomo.idle = false;
        fx.pomo.running = true;
        fx.pomo.progress = 0.4;
        assert_eq!(actions(&fx), vec![Action::PomoToggle, Action::PomoSkip, Action::PomoReset]);
        fx.pomo.running = false;
        fx.pomo.is_break = true;
        let s = fx.scene(&ctx, SensorId::Pomodoro, None);
        assert_eq!(s.actions.len(), 3);
        // кнопки одной ширины, в одну строку, не накрывают друг друга
        let w = s.actions[0].0.width();
        assert!(s.actions.iter().all(|(r, _)| (r.width() - w).abs() < 0.01 && r.min.y == s.actions[0].0.min.y));
        assert!(s.actions.windows(2).all(|p| p[0].0.max.x < p[1].0.min.x));
    }

    #[test]
    fn cards_without_data() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        fx.cores = Cores::default();
        // до первого замера — короткая карточка «ждём данные»
        let waiting = fx.scene(&ctx, SensorId::Cpu, None).size.y;
        assert!(waiting < fx.scene(&ctx, SensorId::Cpu, Some(&metrics(10.0))).size.y);
        let mut m = metrics(10.0);
        m.gpu = None;
        assert!(fx.scene(&ctx, SensorId::Gpu, Some(&m)).size.y < fx.scene(&ctx, SensorId::Gpu, Some(&metrics(10.0))).size.y);
        // нет датчиков, батарея ноутбука, видеокарта без видеопамяти и горячей точки
        m.sensors.lhm = false;
        m.cpu.temp_c = None;
        m.cpu.power_w = None;
        m.power = crate::metrics::model::PowerMetrics { has_battery: true, battery_pct: Some(80.0), on_ac: Some(true), battery_w: Some(15.0), system_w: None };
        for kind in ALL {
            fx.scene(&ctx, kind, Some(&m));
        }
        m.power = Default::default();
        m.gpu = Some(GpuMetrics { vram_total: 0, ..Default::default() });
        m.memory.pressure_level = "critical";
        for kind in ALL {
            fx.scene(&ctx, kind, Some(&m));
        }
        m.memory.pressure_level = "warn";
        fx.scene(&ctx, SensorId::Ram, Some(&m));
    }

    #[test]
    fn pin_icon_shows_state() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let mut fx = Fx::new();
        let color = |s: &Scene| match &s.shapes[s.shapes.len() - 2] {
            Shape::Text(t) => t.override_text_color,
            other => panic!("ожидался значок, а не {other:?}"),
        };
        let off = color(&fx.scene(&ctx, SensorId::Cpu, None));
        fx.pinned = true;
        let on = color(&fx.scene(&ctx, SensorId::Cpu, None));
        assert_eq!(on, Some(fx.m3.primary));
        assert_ne!(on, off);
    }

    #[test]
    fn cores_are_smoothed_and_marker_is_sticky() {
        let mut c = Cores::default();
        c.update(&[10.0, 50.0, 20.0]);
        assert_eq!(c.busiest, 1);
        c.update(&[10.0, 50.0, 60.0]);
        assert!((c.ema[2] - 36.0).abs() < 1e-4, "сглаживание 0.6 / 0.4");
        // ядро 2 не стало загруженнее на 10 пунктов — маркер остаётся
        c.update(&[10.0, 50.0, 60.0]);
        assert_eq!(c.busiest, 1);
        for _ in 0..10 {
            c.update(&[10.0, 40.0, 90.0]);
        }
        assert_eq!(c.busiest, 2);
        // число ядер сменилось — без сглаживания
        c.update(&[5.0]);
        assert_eq!((c.ema.clone(), c.busiest), (vec![5.0], 0));
    }

    #[test]
    fn column_primitives() {
        let ctx = crate::fonts::test_context();
        let _l = crate::i18n::lock_lang("ru");
        let m3 = M3::build("#3F51B5", false);
        let mut c = Col::new(&ctx, &m3, 10.0, 0.0, 300.0);
        // последние замеры прижаты к правому краю
        let pts = c.area_points(&[0.0, 50.0, 100.0], 100.0, 40.0);
        assert_eq!(pts.last().unwrap().x, 310.0);
        assert!(pts[0].y > pts[2].y);
        assert!(c.area_points(&vec![1.0; HISTORY * 2], 1.0, 10.0).len() == HISTORY);

        let y0 = c.y;
        c.header("Процессор", Some("Ryzen 9"), "42", "%", "4.5 ГГц", None);
        c.header("Сеть", None, "—", "", "", Some(m3.bad));
        c.panel_title("Загрузка");
        c.caption("За 2 мин", "100%");
        c.stats(&[("Частота".into(), "4.50 ГГц".into(), None), ("Вентилятор".into(), "стоит (тихий режим) и ещё очень длинный текст".into(), Some(m3.warn))]);
        c.stats(&[]);
        c.range_line(&[0.0, 0.0, 45.0, 60.0, 95.0], m3.primary, 40.0, 30.0, 100.0, &[(75.0, m3.warn), (90.0, m3.bad)]);
        c.range_line(&[0.0, 0.0], m3.primary, 40.0, 30.0, 100.0, &[]);
        c.core_grid(&(0..20).map(|i| CoreLoad { user: i as f32, kernel: 5.0, io: 1.0, low: 1.0, total: i as f32 + 20.0 }).collect::<Vec<_>>());
        c.core_grid(&[CoreLoad { total: 3.0, ..Default::default() }]);
        c.segmented(&[(0, m3.primary), (5, m3.tertiary), (u64::MAX / 2, m3.io)], 10, 8.0);
        c.pressure(&[10.0, 50.0, 95.0], &[0, 1, 2], 20.0);
        c.pressure(&[10.0, 50.0], &[], 20.0);
        c.bar(0.0, m3.primary);
        c.bar(150.0, m3.primary);
        c.legend(&[(m3.user, "один".into(), "1%".into())]);
        c.lines(&[1.0], &[1.0, 2.0], m3.primary, m3.tertiary, 20.0, 2.0);
        c.area(&[1.0], m3.primary, 20.0, 2.0);
        c.core_heatmap(&Cores::default());
        assert!(c.y > y0 + 300.0, "каждый элемент сдвигает столбец вниз");
        assert!(!c.out.is_empty());
    }

    #[test]
    fn temp_color_and_gb_text() {
        let cfg = AppConfig::default();
        let m3 = M3::build("#3F51B5", true);
        assert_eq!(temp_color(&cfg, &m3, None), None);
        assert_eq!(temp_color(&cfg, &m3, Some(80.0)), Some(m3.warn));
        assert_eq!(temp_color(&cfg, &m3, Some(95.0)), Some(m3.bad));
        let _l = crate::i18n::lock_lang("en");
        assert_eq!(gb_text(3 << 30, 1), "3.0\u{a0}GB");
    }
}

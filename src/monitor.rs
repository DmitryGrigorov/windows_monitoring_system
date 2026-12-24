//! Окно «Системный монитор» — окно в том же процессе (immediate viewport внутри `App::ui`).
//! Как Диспетчер задач: слева рейка с живыми ресурсами, справа выбранный ресурс подробно,
//! отдельным разделом — менеджер процессов в духе htop. Карточка капсулы открывает *свой* раздел.
//!
//! Разделы ресурсов рисуются тем же столбцом `card::Col`, что и карточки; таблица процессов —
//! вручную по строкам (виртуальная прокрутка `show_rows`), данные даёт поток `procman`.
use crate::app::{App, History};
use crate::card::{gb_text, temp_color, Col};
use crate::config::AppConfig;
use crate::fonts::{icons, ui_bold};
use crate::format as fmt;
use crate::i18n::t;
use crate::metrics::model::Metrics;
use crate::procman::{self, Cmd, ProcList, ProcRow, Visible};
use crate::procs::{self, By, Row};
use crate::theme::{alpha, M3};
use egui::epaint::{Mesh, PathShape, PathStroke};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Key, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui};
use std::collections::HashSet;
use std::time::{Duration, Instant};

mod health;
pub const TABS: [&str; 8] = ["cpu", "gpu", "ram", "net", "disk", "power", "health", "processes"];
const GAP: f32 = 16.0;
const ROW_H: f32 = 26.0;
/// Строк в списках «кто нагружает» на страницах монитора.
const TOP_ROWS: usize = 8;
const PRIORITIES: [&str; 6] = ["realtime", "high", "aboveNormal", "normal", "belowNormal", "idle"];

/// Состояние окна, которое не хранится в конфиге.
#[derive(Default)]
pub struct MonitorUi {
    filter: String,
    focus_filter: bool,
    paused: bool,
    selected: HashSet<u32>,
    collapsed: HashSet<u32>,
    /// Снимок таблицы, с которым сейчас работает окно, и его проекция.
    list: ProcList,
    list_seq: u64,
    visible: Vec<Visible>,
    visible_key: String,
    /// Ждёт подтверждения: (PID-ы, режим, имена для текста).
    confirm: Option<(Vec<u32>, &'static str, String)>,
    status: Option<(String, Instant)>,
    errors_seq: u64,
    /// Что отправлено потоку `procman` (период опроса или «спать»).
    watching: Option<u64>,
    /// Список «кто нагружает» на страницах ресурсов.
    top_rows: Vec<Row>,
    top_order: Vec<String>,
    top_seq: u64,
    top_tick: u32,
    top_by: Option<By>,
    /// Значки программ в таблице процессов (поток `icons` живёт, пока открыто окно).
    icons: crate::icons::Icons,
}

impl MonitorUi {
    pub fn with_filter(filter: String) -> Self {
        Self { filter, ..Default::default() }
    }

    /// Окно закрыто: поток процессов засыпает, выбор сбрасывается.
    pub fn closed(&mut self, tx: &std::sync::mpsc::Sender<Cmd>) {
        if self.watching.take().is_some() {
            let _ = tx.send(Cmd::Watch(None));
        }
        self.selected.clear();
        self.confirm = None;
    }
}

/// Какой топ процессов нужен открытой странице монитора.
pub fn top_by(tab: &str) -> Option<By> {
    match tab {
        "cpu" => Some(By::Cpu),
        "ram" => Some(By::Memory),
        _ => None,
    }
}

fn priority_label(p: &str) -> String {
    match p {
        "realtime" => t("Реального времени"),
        "high" => t("Высокий"),
        "aboveNormal" => t("Выше обычного"),
        "belowNormal" => t("Ниже обычного"),
        "idle" => t("Низкий"),
        _ => t("Обычный"),
    }
}

/// Тексты ошибок бэкенда — английские; известные переводятся.
fn backend_text(s: &str) -> String {
    match s {
        "Refusing to terminate this process" => t("Этот процесс завершать нельзя"),
        "Process has no windows — use Terminate" => t("У процесса нет окон — используйте «Завершить»"),
        _ => s.to_string(),
    }
}

/* ───────────────────────────── общие блоки ───────────────────────────── */

struct Page<'a> {
    cfg: &'a AppConfig,
    m3: &'a M3,
    m: &'a Metrics,
    h: &'a History,
    top: &'a [Row],
}

/// Переход, который просит страница: в процессы с сортировкой или с фильтром по имени.
enum Nav {
    Sort(&'static str),
    Filter(String),
}

/// Панель раздела: поверхность с обводкой, содержимое рисует столбец `Col`.
fn panel(ui: &mut Ui, m3: &M3, width: f32, add: impl FnOnce(&mut Col)) -> Rect {
    let origin = ui.cursor().min;
    let ctx = ui.ctx().clone();
    let mut col = Col::new(&ctx, m3, origin.x + GAP, origin.y + GAP, width - GAP * 2.0);
    add(&mut col);
    let h = col.y - origin.y + GAP;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), m3.surface_container_low);
    p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, m3.outline_variant), StrokeKind::Inside);
    p.extend(col.out);
    rect
}

/// Окно узкое: части панели и панели ряда встают друг под другом, а не рядом.
const NARROW: f32 = 700.0;

/// Панели рядом (`fracs` — доли ширины) с **общей высотой**: короткая панель не оставляет под собой
/// дыру до следующего ряда (просил автор). В узком окне панели идут друг под другом во всю ширину.
fn row(ui: &mut Ui, m3: &M3, fracs: &[f32], mut add: impl FnMut(usize, &mut Col)) -> Vec<Rect> {
    let w = ui.available_width();
    if w < NARROW || fracs.len() < 2 {
        return (0..fracs.len()).map(|i| panel(ui, m3, w, |c| add(i, c))).collect();
    }
    let origin = ui.cursor().min;
    let ctx = ui.ctx().clone();
    let free = w - GAP * (fracs.len() - 1) as f32;
    let mut x = origin.x;
    let mut parts = vec![];
    for (i, f) in fracs.iter().enumerate() {
        let pw = if i + 1 == fracs.len() { origin.x + w - x } else { (free * f).floor() };
        let mut col = Col::new(&ctx, m3, x + GAP, origin.y + GAP, pw - GAP * 2.0);
        add(i, &mut col);
        parts.push((x, pw, col.y - origin.y + GAP, col.out));
        x += pw + GAP;
    }
    let h = parts.iter().map(|p| p.2).fold(0.0, f32::max);
    ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    let mut rects = vec![];
    for (x, pw, _, out) in parts {
        let rect = Rect::from_min_size(pos2(x, origin.y), vec2(pw, h));
        p.rect_filled(rect, CornerRadius::same(12), m3.surface_container_low);
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, m3.outline_variant), StrokeKind::Inside);
        p.extend(out);
        rects.push(rect);
    }
    rects
}

/// Шапка страницы ресурса: имя, модель, крупное значение.
fn page_header(ui: &mut Ui, m3: &M3, draw: impl FnOnce(&mut Col)) {
    let w = ui.available_width();
    let origin = ui.cursor().min;
    let ctx = ui.ctx().clone();
    let mut c = Col::new(&ctx, m3, origin.x, origin.y, w);
    draw(&mut c);
    ui.allocate_exact_size(vec2(w, c.y - origin.y), Sense::hover());
    ui.painter().extend(c.out);
}

/// Кнопка «Все процессы» в правом верхнем углу панели.
fn all_processes(ui: &mut Ui, panel: Rect) -> bool {
    corner_button(ui, panel, t("Все процессы"))
}

/// Кнопка в правом верхнем углу панели.
fn corner_button(ui: &mut Ui, panel: Rect, text: String) -> bool {
    let w = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(12.5), Color32::WHITE).size().x + 2.0 * ui.spacing().button_padding.x + 4.0;
    let r = Rect::from_min_size(pos2(panel.max.x - w - 10.0, panel.min.y + 7.0), vec2(w, 24.0));
    // Overlay the button without rewinding the layout cursor into this panel.
    ui.place(r, egui::Button::new(RichText::new(text).size(12.5)).wrap_mode(egui::TextWrapMode::Extend)).clicked()
}

/// «Да» / «Нет» для флагов («Системный диск», «Файл подкачки»).
fn yes_no(b: bool) -> String {
    match (crate::i18n::is_en(), b) {
        (true, true) => "Yes".into(),
        (true, false) => "No".into(),
        (false, true) => "Да".into(),
        (false, false) => "Нет".into(),
    }
}

/// Скорость канала: «1 Гбит/с», «866 Мбит/с».
fn link_speed(mbps: u64) -> String {
    if mbps >= 1000 {
        let g = mbps as f64 / 1000.0;
        let n = if (g - g.round()).abs() < 0.05 { format!("{g:.0}") } else { format!("{g:.1}") };
        format!("{n}{}", unit("Гбит/с"))
    } else {
        format!("{mbps}{}", unit("Мбит/с"))
    }
}

/// Делит столбец на две части по ширине (`frac` — доля левой); дальше столбец идёт под более
/// высокой из них.
fn split(c: &mut Col, frac: f32, left: impl FnOnce(&mut Col), right: impl FnOnce(&mut Col)) {
    let (x0, w0, y0) = (c.x, c.w, c.y);
    if w0 < NARROW - GAP * 2.0 {
        // узко: правая часть уходит под левую, иначе цифры встали бы в один столбец и вытянули панель
        left(c);
        c.space(GAP);
        right(c);
        return;
    }
    let lw = ((w0 - GAP * 1.5) * frac).floor();
    c.w = lw;
    left(c);
    let bottom = c.y;
    c.x = x0 + lw + GAP * 1.5;
    c.w = w0 - lw - GAP * 1.5;
    c.y = y0;
    right(c);
    let bottom = bottom.max(c.y);
    c.x = x0;
    c.w = w0;
    c.y = bottom;
}

/// Сетка маленьких графиков с подписью и текущим значением (движки видеокарты).
fn small_graphs(c: &mut Col, items: &[(String, String, &[f32])], color: Color32, cols: usize, h: f32) {
    let (x0, w0, y0) = (c.x, c.w, c.y);
    let cw = (w0 - GAP * (cols - 1) as f32) / cols as f32;
    let mut bottom = y0;
    for (i, (name, value, data)) in items.iter().enumerate() {
        c.x = x0 + (i % cols) as f32 * (cw + GAP);
        c.w = cw;
        c.y = y0 + (i / cols) as f32 * (h + 12.0 * 1.4 + 4.0 + 12.0);
        c.caption(name, value);
        c.area(data, color, h, 100.0);
        bottom = bottom.max(c.y);
    }
    c.x = x0;
    c.w = w0;
    c.y = bottom;
}

/// Заголовок устройства внутри панели: имя и строка пояснения.
fn device_title(c: &mut Col, m3: &M3, title: &str, sub: &str) {
    c.line(title, 15.0, 600, m3.on_surface, 1.4);
    if !sub.is_empty() {
        c.line(sub, 12.5, 400, m3.on_surface_variant, 1.4);
    }
    c.space(10.0);
}

fn two_min() -> String {
    t("за 2 минуты")
}

fn stat(label: &str, value: String) -> (String, String, Option<Color32>) {
    (t(label), value, None)
}

fn unit(key: &str) -> String {
    format!("\u{a0}{}", t(key))
}

/// Список «кто нагружает» внутри панели; возвращает строки для щелчков (`top_actions`).
fn top_list(c: &mut Col, p: &Page, title: &str, value: fn(f64) -> String) -> Vec<(Rect, String)> {
    c.y -= 14.0; // у заголовка списка свой верхний отступ
    c.top_procs(&t(title), p.top, TOP_ROWS, value)
}

/// Щелчок по строке списка — процесс в менеджере, «Все процессы» — менеджер с сортировкой.
fn top_actions(ui: &mut Ui, p: &Page, hits: Vec<(Rect, String)>, rect: Rect, sort: &'static str) -> Option<Nav> {
    let mut nav = None;
    for (i, (r, name)) in hits.into_iter().enumerate() {
        let resp = ui.interact(r, ui.scope_id().with(("top", sort, i)), Sense::click()).on_hover_text(t("Показать в диспетчере процессов"));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(6), alpha(p.m3.on_surface, 0.08));
        }
        if resp.clicked() {
            nav = Some(Nav::Filter(name));
        }
    }
    if all_processes(ui, rect) {
        nav = Some(Nav::Sort(sort));
    }
    nav
}

/* ───────────────────────────── страницы ресурсов ───────────────────────────── */

fn cpu_page(ui: &mut Ui, p: &Page) -> Option<Nav> {
    let (m, m3, h) = (p.m, p.m3, p.h);
    let has = m.cpu.temp_c.is_some() || m.sensors.lhm;
    let w = ui.available_width();
    ui.spacing_mut().item_spacing = vec2(0.0, GAP);
    page_header(ui, m3, |c| {
        c.header(&t("Процессор"), Some(&m.cpu.name), &format!("{:.0}", m.cpu.usage), "%", &if has { fmt::temp_c(m.cpu.temp_c) } else { String::new() }, temp_color(p.cfg, m3, m.cpu.temp_c));
        c.y -= GAP;
    });
    // графики слева, «Сейчас» справа — одна панель, как у дисков
    panel(ui, m3, w, |c| {
        split(
            c,
            0.6,
            |c| {
                c.caption(&format!("{}, {}", t("Нагрузка"), two_min()), "0–100%");
                c.area(&h.cpu, m3.primary, if has { 150.0 } else { 220.0 }, 100.0);
                if has {
                    c.space(GAP);
                    c.caption(&format!("{}, {}", t("Температура"), two_min()), "20–100°C");
                    c.range_line(&h.cpu_temp, m3.warn, 70.0, 20.0, 100.0, &[(p.cfg.thresholds.temp_warn, m3.warn), (p.cfg.thresholds.temp_crit, m3.bad)]);
                }
            },
            |c| {
                c.panel_title(&t("Сейчас"));
                let mut items = vec![stat("Частота", fmt::opt(m.cpu.freq_mhz.map(|f| f / 1000.0), 2, &unit("ГГц")))];
                if m.cpu.power_w.is_some() || m.sensors.lhm {
                    items.push(stat("Мощность", fmt::opt(m.cpu.power_w, 0, &unit("Вт"))));
                }
                items.push(stat("Процессы", m.cpu.processes.to_string()));
                items.push(stat("Потоки", m.cpu.threads.to_string()));
                if m.cpu.handles > 0 {
                    items.push(stat("Дескрипторы", m.cpu.handles.to_string()));
                }
                items.push(stat("Средняя нагрузка", m.cpu.load_avg.iter().map(|x| format!("{x:.1}")).collect::<Vec<_>>().join(" / ")));
                items.push(stat("Время работы", fmt::uptime(m.cpu.uptime_secs)));
                c.stats(&items);
                c.space(8.0);
                let b = m.cpu.total_breakdown;
                c.legend(&[(m3.user, t("программы"), format!("{:.0}%", b.user)), (m3.kernel, t("ядро ОС"), format!("{:.0}%", b.kernel)), (m3.io, "IO / DPC".into(), format!("{:.0}%", b.io)), (m3.low, t("фоновые"), format!("{:.0}%", b.low))]);
            },
        );
    });
    // ядра и «кто нагружает» — рядом, одной высоты
    let mut hits = vec![];
    let rects = row(ui, m3, &[0.6, 0.4], |i, c| {
        if i == 0 {
            c.panel_title(&format!("{} · {}", t("Логические ядра"), m.cpu.breakdown.len()));
            c.core_grid(&m.cpu.breakdown);
        } else {
            hits = top_list(c, p, "Кто нагружает процессор", |v| format!("{v:.1}%"));
        }
    });
    let info = &m.cpu.info;
    if info.cores > 0 {
        panel(ui, m3, w, |c| {
            c.panel_title(&t("Характеристики"));
            let mut items = vec![];
            if let Some(b) = info.base_mhz {
                items.push(stat("Базовая скорость", format!("{:.2}{}", b / 1000.0, unit("ГГц"))));
            }
            items.push(stat("Сокеты", info.sockets.to_string()));
            items.push(stat("Ядра", info.cores.to_string()));
            items.push(stat("Логические процессоры", info.logical.to_string()));
            if let Some(v) = info.virtualization {
                items.push(stat("Виртуализация", t(if v { "включена" } else { "выключена" })));
            }
            for (name, size) in [("Кэш L1", info.l1), ("Кэш L2", info.l2), ("Кэш L3", info.l3)] {
                if size > 0 {
                    items.push(stat(name, fmt::bytes(size as f64)));
                }
            }
            c.stats(&items);
        });
    }
    top_actions(ui, p, hits, rects[1], "cpu")
}

fn gpu_page(ui: &mut Ui, p: &Page) -> Option<Nav> {
    let (m3, h) = (p.m3, p.h);
    let w = ui.available_width();
    ui.spacing_mut().item_spacing = vec2(0.0, GAP);
    let Some(g) = p.m.gpu.as_ref() else {
        page_header(ui, m3, |c| c.header(&t("Видеокарта"), None, "—", "", &t("Видеокарта не найдена"), None));
        return None;
    };
    page_header(ui, m3, |c| {
        c.header(&t("Видеокарта"), Some(&g.name), &format!("{:.0}", g.usage), "%", &fmt::temp_c(g.temp_c), temp_color(p.cfg, m3, g.temp_c));
        c.y -= GAP;
    });
    let vr = if g.vram_total > 0 { g.vram_used as f32 / g.vram_total as f32 * 100.0 } else { 0.0 };
    panel(ui, m3, w, |c| {
        split(
            c,
            0.6,
            |c| {
                c.caption(&format!("{}, {}", t("Нагрузка"), two_min()), "0–100%");
                c.area(&h.gpu, m3.tertiary, 150.0, 100.0);
                c.space(GAP);
                c.caption(&format!("{}, {}", t("Температура"), two_min()), "20–100°C");
                c.range_line(&h.gpu_temp, m3.warn, 70.0, 20.0, 100.0, &[(p.cfg.thresholds.temp_warn, m3.warn), (p.cfg.thresholds.temp_crit, m3.bad)]);
            },
            |c| {
                c.panel_title(&t("Сейчас"));
                let mhz = unit("МГц");
                let mut items = vec![];
                // горячая точка есть только с AIDA64 / LibreHardwareMonitor: без показания не упоминаем
                if g.hotspot_c.is_some() {
                    items.push((t("Горячая точка"), fmt::temp_c(g.hotspot_c), temp_color(p.cfg, m3, g.hotspot_c)));
                }
                items.push(stat("Вентилятор", fmt::fan_text(g.fan_rpm, g.fan_pct)));
                items.push(stat("Мощность", format!("{} / {}", fmt::opt(g.power_w, 0, ""), fmt::opt(g.power_limit_w, 0, &unit("Вт")))));
                items.push(stat("Частота ядра", fmt::opt(g.core_clock_mhz, 0, &mhz)));
                items.push(stat("Частота памяти", fmt::opt(g.mem_clock_mhz, 0, &mhz)));
                c.stats(&items);
                if g.vram_total > 0 {
                    c.space(4.0);
                    c.kv(&format!("{} · {} / {}", t("Выделенная"), fmt::gb(g.vram_used, 1), gb_text(g.vram_total, 1)), &format!("{vr:.0}%"), Some(m3.on_surface_variant));
                    c.space(4.0);
                    c.bar(vr, m3.tertiary);
                }
                if g.shared_total > 0 {
                    let sr = g.shared_used as f32 / g.shared_total as f32 * 100.0;
                    c.space(8.0);
                    c.kv(&format!("{} · {} / {}", t("Общая"), fmt::gb(g.shared_used, 1), gb_text(g.shared_total, 1)), &format!("{sr:.0}%"), Some(m3.on_surface_variant));
                    c.space(4.0);
                    c.bar(sr, alpha(m3.tertiary, 0.6));
                }
            },
        );
    });
    // движки, как в Диспетчере задач (3D, копирование, кодирование и декодирование видео), и драйвер — в ряд
    let has_engines = !g.engines.is_empty();
    let has_driver = !g.driver_version.is_empty() || !g.driver_date.is_empty();
    let mut parts = vec![];
    if has_engines {
        parts.push((0.72, true));
    }
    if has_driver {
        parts.push((0.28, false));
    }
    let fracs: Vec<f32> = parts.iter().map(|p| p.0).collect();
    row(ui, m3, &fracs, |i, c| {
        if parts[i].1 {
            c.panel_title(&format!("{}, {}", t("Движки"), two_min()));
            let items: Vec<(String, String, &[f32])> = g.engines.iter().take(4).map(|(n, v)| (n.clone(), format!("{v:.0}%"), h.series(&format!("gpu:{n}")))).collect();
            let cols = if c.w > 520.0 { 4 } else { 2 };
            small_graphs(c, &items, m3.tertiary, cols, 64.0);
            let rest: Vec<(Color32, String, String)> = g.engines.iter().skip(4).map(|(n, v)| (alpha(m3.tertiary, 0.6), n.clone(), format!("{v:.0}%"))).collect();
            if !rest.is_empty() {
                c.space(4.0);
                c.legend(&rest);
            }
        } else {
            c.panel_title(&t("Драйвер"));
            let mut items = vec![];
            if !g.driver_version.is_empty() {
                items.push(stat("Версия драйвера", g.driver_version.clone()));
            }
            if !g.driver_date.is_empty() {
                items.push(stat("Дата драйвера", g.driver_date.clone()));
            }
            c.stats(&items);
        }
    });
    None
}

fn ram_page(ui: &mut Ui, p: &Page) -> Option<Nav> {
    let (m3, h) = (p.m3, p.h);
    let mem = &p.m.memory;
    let w = ui.available_width();
    ui.spacing_mut().item_spacing = vec2(0.0, GAP);
    page_header(ui, m3, |c| {
        let (sub, col) = match mem.pressure_level {
            "critical" => (t("Давление высокое — памяти не хватает"), m3.bad),
            "warn" => (t("Давление растёт"), m3.warn),
            _ => (t("Давление в норме"), m3.good),
        };
        let info = &mem.info;
        let hw = match (info.kind.is_empty(), info.speed_mts) {
            (false, Some(s)) => Some(format!("{} · {s}{}", info.kind, unit("МТ/с"))),
            (false, None) => Some(info.kind.clone()),
            _ => None,
        };
        c.header(&t("Память"), hw.as_deref(), &fmt::gb(mem.in_use, 1), &format!("/ {}", gb_text(mem.total, 0)), &sub, Some(col));
        c.y -= GAP;
    });
    panel(ui, m3, w, |c| {
        c.panel_title(&t("Из чего состоит"));
        let segs = [(mem.apps, m3.primary, t("Приложения")), (mem.compressed, m3.tertiary, t("Сжатая")), (mem.cached, m3.io, t("Кэш")), (mem.free, alpha(m3.on_surface, 0.18), t("Свободно"))];
        c.segmented(&segs.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), mem.total, 14.0);
        c.legend(&segs.iter().map(|s| (s.1, s.2.clone(), gb_text(s.0, 1))).collect::<Vec<_>>());
    });
    panel(ui, m3, w, |c| {
        split(
            c,
            0.6,
            |c| {
                c.caption(&format!("{}, {}", t("Давление памяти"), two_min()), "0–100%");
                c.pressure(&h.pressure, &h.pressure_level, 150.0);
                c.space(8.0);
                c.paragraph(&t("Давление — насколько системе тесно: растёт, когда мало доступной памяти, много сжатой или идёт обмен с диском. Занятая кэшем память давлением не считается."), 12.0, m3.on_surface_variant);
            },
            |c| {
                c.panel_title(&t("Сейчас"));
                c.stats(&[
                    stat("Доступно", gb_text(mem.available, 1)),
                    stat("Выделено", format!("{} / {}", fmt::gb(mem.commit_used, 1), gb_text(mem.commit_limit, 0))),
                    stat("Файл подкачки", format!("{} / {}", fmt::gb(mem.pagefile_used, 1), gb_text(mem.pagefile_total, 0))),
                    stat("Ошибки страниц", format!("{:.0}{}", mem.hard_faults_per_sec, t("/с"))),
                    stat("Резерв (standby)", gb_text(mem.standby, 1)),
                    stat("Изменённая", gb_text(mem.modified, 2)),
                    stat("Выгружаемый пул", fmt::bytes(mem.paged_pool as f64)),
                    stat("Невыгружаемый пул", fmt::bytes(mem.nonpaged_pool as f64)),
                ]);
            },
        );
    });
    // «кто занимает» и модули — рядом, одной высоты
    let info = &mem.info;
    let modules = info.installed > 0 || !info.kind.is_empty();
    let fracs: &[f32] = if modules { &[0.6, 0.4] } else { &[1.0] };
    let mut hits = vec![];
    let rects = row(ui, m3, fracs, |i, c| {
        if i == 0 {
            hits = top_list(c, p, "Кто занимает память", fmt::bytes);
            return;
        }
        c.panel_title(&t("Модули"));
        let mut items = vec![];
        if let Some(s) = info.speed_mts {
            items.push(stat("Скорость", format!("{s}{}", unit("МТ/с"))));
        }
        if info.slots_used > 0 {
            let slots = match info.slots_total {
                Some(n) => format!("{} {} {n}", info.slots_used, t("из")),
                None => info.slots_used.to_string(),
            };
            items.push(stat("Использовано гнёзд", slots));
        }
        if !info.form_factor.is_empty() {
            items.push(stat("Форм-фактор", info.form_factor.clone()));
        }
        if info.installed > 0 {
            items.push(stat("Установлено", gb_text(info.installed, 0)));
        }
        if info.reserved > 0 {
            items.push(stat("Резерв оборудования", fmt::bytes(info.reserved as f64)));
        }
        c.stats(&items);
    });
    top_actions(ui, p, hits, rects[0], "mem")
}

/// Сеть и диск: два значения в шапке и две линии на общей шкале.
fn rates_page(ui: &mut Ui, p: &Page, net: bool) -> Option<Nav> {
    let (m3, h, m) = (p.m3, p.h, p.m);
    let w = ui.available_width();
    ui.spacing_mut().item_spacing = vec2(0.0, GAP);
    let (title, na, nb, va, vb, ha, hb) = if net {
        (t("Сеть"), format!("↓ {}", t("Загрузка")), format!("↑ {}", t("Отдача")), m.net.rx_bps, m.net.tx_bps, &h.rx, &h.tx)
    } else {
        (t("Диск"), t("Чтение"), t("Запись"), m.disk.read_bps, m.disk.write_bps, &h.disk_r, &h.disk_w)
    };
    let max = ha.iter().chain(hb.iter()).copied().fold(1024.0, f32::max);
    {
        let origin = ui.cursor().min;
        let ctx = ui.ctx().clone();
        let mut c = Col::new(&ctx, m3, origin.x, origin.y, w);
        let gt = c.galley(&title, 24.0, 600);
        let hh = 13.0 * 1.4 + 28.0 * 1.2;
        c.put(pos2(c.x, c.y + hh - gt.size().y - 2.0), &gt, m3.on_surface);
        // ширина значений зарезервирована: «9 КБ/с» → «10.5 МБ/с» не двигает шапку
        let vw = c.galley("0000.0\u{a0}MB/s", 28.0, 400).size().x;
        for (i, (name, v, color)) in [(nb, vb, m3.tertiary), (na, va, m3.primary)].into_iter().enumerate() {
            let rx = c.x + c.w - i as f32 * (vw + 32.0);
            let gn = c.galley(&name, 13.0, 600);
            let gv = c.galley(&fmt::speed(v), 28.0, 400);
            c.put(pos2(rx - gn.size().x, c.y), &gn, color);
            c.put(pos2(rx - gv.size().x, c.y + 13.0 * 1.4), &gv, m3.on_surface);
        }
        c.y += hh;
        ui.allocate_exact_size(vec2(w, c.y - origin.y), Sense::hover());
        ui.painter().extend(c.out);
    }
    panel(ui, m3, w, |c| {
        c.caption(&two_min(), &format!("{} {}", t("пик"), fmt::speed(max as f64)));
        c.lines(ha, hb, m3.primary, m3.tertiary, 170.0, max);
    });
    if net {
        for a in &m.net.adapters {
            let rx = h.series(&format!("net:{}.rx", a.name));
            let tx = h.series(&format!("net:{}.tx", a.name));
            let peak = rx.iter().chain(tx.iter()).copied().fold(1024.0, f32::max);
            let rect = panel(ui, m3, w, |c| {
                device_title(c, m3, &a.name, &a.description);
                split(
                    c,
                    0.58,
                    |c| {
                        c.caption(&format!("{}, {}", t("Приём и отдача"), two_min()), &format!("{} {}", t("пик"), fmt::speed(peak as f64)));
                        c.lines(rx, tx, m3.primary, m3.tertiary, 110.0, peak);
                    },
                    |c| {
                        let mut items = vec![(format!("↓ {}", t("Загрузка")), fmt::speed(a.rx_bps), Some(m3.primary)), (format!("↑ {}", t("Отдача")), fmt::speed(a.tx_bps), Some(m3.tertiary))];
                        if !a.kind.is_empty() {
                            items.push(stat("Тип подключения", a.kind.clone()));
                        }
                        if let Some(l) = a.link_mbps {
                            items.push(stat("Скорость канала", link_speed(l)));
                        }
                        if let Some(ssid) = &a.ssid {
                            items.push(stat("Сеть (SSID)", ssid.clone()));
                        }
                        if let Some(s) = a.signal_pct {
                            items.push(stat("Сигнал", format!("{s}%")));
                        }
                        c.stats(&items);
                    },
                );
                c.space(8.0);
                if !a.ipv4.is_empty() {
                    c.kv(&t("Адрес IPv4"), &a.ipv4.join(", "), None);
                }
                for ip in &a.ipv6 {
                    c.kv(&t("Адрес IPv6"), ip, None);
                }
                if !a.dns_suffix.is_empty() {
                    c.kv(&t("DNS-суффикс"), &a.dns_suffix, None);
                }
                if a.location_needed {
                    c.space(8.0);
                    c.paragraph(&t("Имя сети Wi-Fi и уровень сигнала Windows отдаёт приложениям только с доступом к местоположению: «Параметры → Конфиденциальность и защита → Расположение»."), 12.0, m3.on_surface_variant);
                }
            });
            if a.location_needed && corner_button(ui, rect, t("Открыть параметры")) {
                crate::platform::open_location_settings();
            }
        }
        return None;
    }
    for d in &m.disk.disks {
        let act = h.series(&format!("disk{}.active", d.index));
        let rd = h.series(&format!("disk{}.r", d.index));
        let wr = h.series(&format!("disk{}.w", d.index));
        let peak = rd.iter().chain(wr.iter()).copied().fold(1024.0, f32::max);
        panel(ui, m3, w, |c| {
            let title = if d.letters.is_empty() { format!("{} {}", t("Диск"), d.index) } else { format!("{} {} ({})", t("Диск"), d.index, d.letters) };
            let sub = [d.model.as_str(), d.kind.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            device_title(c, m3, &title, &sub);
            split(
                c,
                0.58,
                |c| {
                    c.caption(&format!("{}, {}", t("Активное время"), two_min()), "0–100%");
                    c.area(act, m3.io, 80.0, 100.0);
                    c.space(12.0);
                    c.caption(&t("Чтение и запись"), &format!("{} {}", t("пик"), fmt::speed(peak as f64)));
                    c.lines(rd, wr, m3.primary, m3.tertiary, 70.0, peak);
                },
                |c| {
                    let mut items = vec![
                        stat("Активное время", format!("{:.0}%", d.active_pct)),
                        stat("Время отклика", format!("{:.1}{}", d.response_ms, unit("мс"))),
                        (t("Чтение"), fmt::speed(d.read_bps), Some(m3.primary)),
                        (t("Запись"), fmt::speed(d.write_bps), Some(m3.tertiary)),
                    ];
                    if d.capacity > 0 {
                        items.push(stat("Ёмкость", gb_text(d.capacity, 0)));
                    }
                    if d.formatted > 0 {
                        items.push(stat("Отформатировано", gb_text(d.formatted, 0)));
                    }
                    items.push(stat("Системный диск", yes_no(d.system)));
                    items.push(stat("Файл подкачки", yes_no(d.pagefile)));
                    c.stats(&items);
                },
            );
        });
    }
    let rect = panel(ui, m3, w, |c| {
        c.panel_title(&t("Сейчас"));
        let mut items = vec![];
        if m.disk.temp_c.is_some() {
            items.push((t("Температура NVMe"), fmt::temp_c(m.disk.temp_c), temp_color(p.cfg, m3, m.disk.temp_c)));
        }
        items.push(stat("Ошибки страниц (обмен с диском)", format!("{:.0}{}", m.memory.hard_faults_per_sec, t("/с"))));
        c.stats(&items);
    });
    all_processes(ui, rect).then_some(Nav::Sort("disk"))
}

fn power_page(ui: &mut Ui, p: &Page) -> Option<Nav> {
    let (m3, h, m) = (p.m3, p.h, p.m);
    let w = ui.available_width();
    ui.spacing_mut().item_spacing = vec2(0.0, GAP);
    let wt = unit("Вт");
    let total = m.power.system_w.or(m.power.battery_w);
    page_header(ui, m3, |c| {
        let sub = if m.power.system_w.is_some() {
            t("Процессор + видеокарта")
        } else if m.power.battery_w.is_some() {
            t("Разряд батареи")
        } else {
            t("Датчики мощности недоступны")
        };
        c.header(&t("Потребление"), None, &total.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into()), &t("Вт"), &sub, None);
        c.y -= GAP;
    });
    let peak = h.power.iter().copied().fold(1.0, f32::max);
    let known: Vec<f32> = h.power.iter().copied().filter(|v| *v > 0.0).collect();
    let avg = (!known.is_empty()).then(|| known.iter().sum::<f32>() / known.len() as f32);
    panel(ui, m3, w, |c| {
        split(
            c,
            0.6,
            |c| {
                c.caption(&two_min(), &format!("0–{:.0}{wt}", peak * 1.15));
                c.area(&h.power, m3.warn, 200.0, peak * 1.15);
            },
            |c| {
                c.panel_title(&t("Кто потребляет"));
                let part = |c: &mut Col, label: String, v: Option<f32>, color: Color32| {
                    c.kv(&label, &fmt::opt(v, 0, &wt), None);
                    c.bar(match (total, v) {
                        (Some(t), Some(v)) if t > 0.0 => v / t * 100.0,
                        _ => 0.0,
                    }, color);
                    c.space(8.0);
                };
                part(c, t("Процессор"), m.cpu.power_w, m3.primary);
                if let Some(g) = &m.gpu {
                    part(c, t("Видеокарта"), g.power_w, m3.tertiary);
                }
                c.space(8.0);
                let mut items = vec![stat("В среднем", fmt::opt(avg, 0, &wt)), stat("Пик", fmt::opt((!known.is_empty()).then_some(peak), 0, &wt))];
                if let Some(l) = m.gpu.as_ref().and_then(|g| g.power_limit_w) {
                    items.push(stat("Лимит видеокарты", fmt::opt(Some(l), 0, &wt)));
                }
                if m.power.has_battery {
                    let ac = if m.power.on_ac == Some(true) { format!(" · {}", t("от сети")) } else { String::new() };
                    items.push(stat("Батарея", format!("{}{ac}", fmt::opt(m.power.battery_pct, 0, "%"))));
                }
                c.stats(&items);
            },
        );
    });
    panel(ui, m3, w, |c| {
        c.paragraph(&t("Считаются процессор и видеокарта — у них есть датчики мощности. У дисков, вентиляторов, памяти и материнской платы таких датчиков нет, поэтому реальное потребление от розетки выше (обычно на 40–80 Вт у настольного ПК, плюс потери блока питания). Мощность процессора берётся из LibreHardwareMonitor, AIDA64 или встроенного источника (PawnIO)."), 13.0, m3.on_surface_variant);
    });
    None
}

/* ───────────────────────────── рейка ───────────────────────────── */

/// Мини-график в рейке: последние 60 замеров.
fn mini_area(painter: &egui::Painter, rect: Rect, data: &[f32], color: Color32, max: f32) {
    let n = data.len().min(60);
    if n < 2 {
        return;
    }
    let data = &data[data.len() - n..];
    let step = rect.width() / 59.0;
    let x0 = rect.max.x - step * (n - 1) as f32;
    let pts: Vec<egui::Pos2> = data.iter().enumerate().map(|(i, v)| pos2(x0 + i as f32 * step, rect.max.y - (v / max.max(1e-6)).clamp(0.0, 1.0) * (rect.height() - 1.5) - 0.75)).collect();
    let mut mesh = Mesh::default();
    let fill = alpha(color, 0.18);
    for (i, p) in pts.iter().enumerate() {
        mesh.colored_vertex(*p, fill);
        mesh.colored_vertex(pos2(p.x, rect.max.y), fill);
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::Path(PathShape::line(pts, PathStroke::new(1.3, color))));
}

fn rail_item(ui: &mut Ui, m3: &M3, active: bool, title: &str, value: &str, graph: Option<(&[f32], Color32, f32)>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::selected(egui::Role::Tab, true, active, title);
        info.current_text_value = Some(value.to_string());
        info
    });
    let p = ui.painter();
    let fg = if active {
        p.rect_filled(rect, CornerRadius::same(10), m3.secondary_container);
        m3.on_secondary_container
    } else {
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(10), alpha(m3.on_surface, 0.06));
        }
        m3.on_surface
    };
    let text_w = rect.width() - 24.0 - if graph.is_some() { 74.0 } else { 0.0 };
    let elide = |text: &str, font: FontId, color: Color32| {
        let mut job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: font, color, ..Default::default() });
        job.wrap = TextWrapping { max_width: text_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        ui.painter().layout_job(job)
    };
    p.galley(pos2(rect.min.x + 12.0, rect.min.y + 8.0), elide(title, FontId::new(14.0, ui_bold()), fg), fg);
    p.galley(pos2(rect.min.x + 12.0, rect.min.y + 28.0), elide(value, FontId::proportional(12.5), alpha(fg, 0.8)), fg);
    if let Some((data, color, max)) = graph {
        mini_area(p, Rect::from_min_size(pos2(rect.max.x - 76.0, rect.min.y + 12.0), vec2(64.0, 28.0)), data, color, max);
    }
    resp.clicked()
}

fn rail(ui: &mut Ui, m3: &M3, m: Option<&Metrics>, h: &History, tab: &mut String) {
    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
    let power_open = tab == "power";
    let mut go = |ui: &mut Ui, id: &str, title: &str, value: String, graph: Option<(&[f32], Color32, f32)>| {
        if rail_item(ui, m3, tab == id, &t(title), &value, graph) {
            *tab = id.to_string();
        }
    };
    let dash = || "—".to_string();
    let cpu = m.map(|m| if m.cpu.temp_c.is_some() || m.sensors.lhm { format!("{:.0}% · {}", m.cpu.usage, fmt::temp_c(m.cpu.temp_c)) } else { format!("{:.0}%", m.cpu.usage) });
    go(ui, "cpu", "Процессор", cpu.unwrap_or_else(dash), Some((&h.cpu, m3.primary, 100.0)));
    // видеокарты нет вовсе — пункта нет (до первого замера место занято)
    if m.is_none_or(|m| m.gpu.is_some()) {
        let v = m.and_then(|m| m.gpu.as_ref()).map(|g| format!("{:.0}% · {}", g.usage, fmt::temp_c(g.temp_c)));
        go(ui, "gpu", "Видеокарта", v.unwrap_or_else(dash), Some((&h.gpu, m3.tertiary, 100.0)));
    }
    go(ui, "ram", "Память", m.map(|m| format!("{} / {}", fmt::gb(m.memory.in_use, 1), gb_text(m.memory.total, 0))).unwrap_or_else(dash), Some((&h.pressure, m3.good, 100.0)));
    let net_max = h.rx.iter().chain(h.tx.iter()).copied().fold(1024.0, f32::max);
    go(ui, "net", "Сеть", m.map(|m| format!("↓ {}", fmt::speed(m.net.rx_bps))).unwrap_or_else(dash), Some((&h.rx, m3.primary, net_max)));
    let disk: Vec<f32> = h.disk_w.iter().zip(h.disk_r.iter()).map(|(a, b)| a + b).collect();
    let disk_max = disk.iter().copied().fold(1024.0, f32::max);
    go(ui, "disk", "Диск", m.map(|m| fmt::speed(m.disk.read_bps + m.disk.write_bps)).unwrap_or_else(dash), Some((&disk, m3.io, disk_max)));
    // Нет датчиков мощности (ни AIDA64 / LibreHardwareMonitor, ни батареи) — показывать нечего:
    // пункт скрыт, если раздел не открыт уже.
    let total = m.and_then(|m| m.power.system_w.or(m.power.battery_w));
    if total.is_some() || m.is_some_and(|m| m.sensors.lhm) || power_open {
        let peak = h.power.iter().copied().fold(1.0, f32::max) * 1.15;
        go(ui, "power", "Потребление", total.map(|v| format!("{v:.0}{}", unit("Вт"))).unwrap_or_else(dash), Some((&h.power, m3.warn, peak)));
    }
    ui.add_space(6.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line.shrink2(vec2(8.0, 0.0)), CornerRadius::ZERO, m3.outline_variant);
    ui.add_space(6.0);
    go(ui, "health", "Здоровье", m.map(health::summary).unwrap_or_else(dash), None);
    go(ui, "processes", "Процессы", m.map(|m| format!("{} {}", m.cpu.processes, t("процессов"))).unwrap_or_else(dash), None);
    if let Some(m) = m {
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(6.0);
            let hw = match &m.gpu {
                Some(g) => format!("{} · {}", fmt::short_hw(&m.cpu.name), fmt::short_hw(&g.name)),
                None => fmt::short_hw(&m.cpu.name),
            };
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(egui::Label::new(RichText::new(hw).size(11.5).color(m3.on_surface_variant)).truncate());
            });
        });
    }
}

/* ───────────────────────────── процессы ───────────────────────────── */

struct Column {
    key: &'static str,
    label: String,
    width: f32,
    right: bool,
}

/// Все столбцы таблицы в порядке показа.
fn all_columns() -> Vec<Column> {
    let c = |key, label: String, width, right| Column { key, label, width, right };
    vec![
        c("pid", "PID".into(), 68.0, true),
        c("name", t("Имя / командная строка"), 0.0, false),
        c("user", t("Пользователь"), 120.0, false),
        c("priority", t("Приоритет"), 118.0, false),
        c("cpu", "CPU %".into(), 76.0, true),
        c("mem", "RAM".into(), 92.0, true),
        c("vram", "VRAM".into(), 92.0, true),
        c("private", "Private".into(), 92.0, true),
        c("disk", t("Диск R / W"), 150.0, true),
        c("threads", t("Потоки"), 66.0, true),
        c("time", "TIME+".into(), 90.0, true),
    ]
}

/// Столбцы для ширины `avail`: без выключенных пользователем (`hidden`; имя выключить нельзя).
fn columns(avail: f32, hidden: &[String]) -> Vec<Column> {
    let mut cols = all_columns();
    cols.retain(|c| c.key == "name" || !hidden.iter().any(|h| h == c.key));
    // Узкое окно: сначала уходят второстепенные колонки, имя не сжимается меньше 180.
    // CPU, RAM и VRAM сами не уходят никогда (так просил автор) — только если их выключить.
    for drop in ["private", "threads", "user", "priority", "disk", "time", "pid"] {
        let fixed: f32 = cols.iter().map(|c| c.width).sum();
        if avail - fixed >= 180.0 {
            break;
        }
        cols.retain(|c| c.key != drop);
    }
    let fixed: f32 = cols.iter().map(|c| c.width).sum();
    if let Some(n) = cols.iter_mut().find(|c| c.key == "name") {
        n.width = (avail - fixed).max(160.0);
    }
    cols
}

fn owner_label(o: &str) -> String {
    match o {
        "mine" => t("Мои процессы"),
        "system" => t("Системные"),
        _ => t("Все процессы"),
    }
}

/// Условия отбора строк: слова поиска (должны совпасть все) и переключатели.
struct Filter {
    /// Слова в нижнем регистре.
    terms: Vec<String>,
    owner: String,
    active_only: bool,
    vram_only: bool,
}

impl Filter {
    /// Отбор включён — тогда дерево раскрывается целиком и показывает предков совпадений.
    fn active(&self) -> bool {
        !self.terms.is_empty() || self.owner != "all" || self.active_only || self.vram_only
    }

    fn matches(&self, r: &ProcRow) -> bool {
        let owner = match self.owner.as_str() {
            "mine" => r.is_mine,
            "system" => r.is_system,
            _ => true,
        };
        if !owner || (self.active_only && r.cpu < 0.05 && r.disk_read_bps + r.disk_write_bps < 1.0) || (self.vram_only && r.vram < 1024 * 1024) {
            return false;
        }
        if self.terms.is_empty() {
            return true;
        }
        let (name, user, cmd, pid) = (r.name.to_lowercase(), r.user.to_lowercase(), r.cmd.to_lowercase(), r.pid.to_string());
        // слово ищется в имени, пользователе и командной строке; число — ещё и как PID целиком
        self.terms.iter().all(|w| name.contains(w) || user.contains(w) || cmd.contains(w) || pid == *w)
    }
}

fn priority_rank(p: Option<&str>) -> usize {
    PRIORITIES.iter().rev().position(|x| Some(*x) == p).unwrap_or(2)
}

fn compare(key: &str, desc: bool) -> impl Fn(&ProcRow, &ProcRow) -> std::cmp::Ordering + '_ {
    move |a, b| {
        use std::cmp::Ordering::Equal;
        let f = |x: f64, y: f64| x.partial_cmp(&y).unwrap_or(Equal);
        let o = match key {
            "pid" => a.pid.cmp(&b.pid),
            "name" => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            "user" => a.user.to_lowercase().cmp(&b.user.to_lowercase()),
            "priority" => priority_rank(a.priority).cmp(&priority_rank(b.priority)),
            "mem" => a.working_set.cmp(&b.working_set),
            "private" => a.private_bytes.cmp(&b.private_bytes),
            "vram" => a.vram.cmp(&b.vram),
            "disk" => f(a.disk_read_bps + a.disk_write_bps, b.disk_read_bps + b.disk_write_bps),
            "threads" => a.threads.cmp(&b.threads),
            "time" => a.cpu_time_ms.cmp(&b.cpu_time_ms),
            _ => f(a.cpu as f64, b.cpu as f64),
        };
        // при равенстве порядок стабилен по PID — строки не скачут
        let o = if desc { o.reverse() } else { o };
        o.then(a.pid.cmp(&b.pid))
    }
}

/// Командная строка без первого слова, если это сама программа (путь к ней уже понятен из имени).
fn args_of<'a>(cmd: &'a str, name: &str) -> &'a str {
    let cmd = cmd.trim();
    let (first, rest) = match cmd.strip_prefix('"') {
        Some(q) => match q.find('"') {
            Some(i) => (&q[..i], &q[i + 1..]),
            None => (q, ""),
        },
        None => cmd.split_once(' ').unwrap_or((cmd, "")),
    };
    let stem = name.to_lowercase();
    let stem = stem.strip_suffix(".exe").unwrap_or(&stem);
    let file = first.rsplit(['\\', '/']).next().unwrap_or(first).to_lowercase();
    if !stem.is_empty() && file.strip_suffix(".exe").unwrap_or(&file) == stem {
        rest.trim()
    } else {
        cmd
    }
}

fn short_rate(bps: f64) -> String {
    if bps < 1.0 {
        "—".into()
    } else {
        fmt::speed(bps)
    }
}

/// htop TIME+: «m:ss.cc», с часами — «1h02:03».
fn time_plus(ms: u64) -> String {
    let total = ms as f64 / 1000.0;
    let (h, m, s) = ((total / 3600.0) as u64, ((total % 3600.0) / 60.0) as u64, total % 60.0);
    if h > 0 {
        format!("{h}h{m:02}:{:02.0}", s.floor())
    } else {
        format!("{m}:{s:05.2}")
    }
}

fn request(st: &mut MonitorUi, tx: &std::sync::mpsc::Sender<Cmd>, pids: Vec<u32>, mode: &'static str) {
    if pids.is_empty() {
        return;
    }
    if mode == "close" {
        let _ = tx.send(Cmd::Kill(pids, mode.into()));
        return;
    }
    let mut names: Vec<String> = pids.iter().filter_map(|p| st.list.rows.iter().find(|r| r.pid == *p)).map(|r| format!("{} ({})", r.name, r.pid)).collect();
    if names.len() > 6 {
        let more = names.len() - 5;
        names.truncate(5);
        names.push(format!("… +{more}"));
    }
    st.confirm = Some((pids, mode, names.join(", ")));
}

fn processes(ui: &mut Ui, app: &mut App, st: &mut MonitorUi, m: Option<&Metrics>) {
    let m3 = app.m3().clone();
    let tx = app.procman_tx().clone();
    // новый снимок таблицы и ошибки действий
    {
        let s = app.procman().lock().unwrap();
        if !st.paused && s.seq != st.list_seq {
            st.list_seq = s.seq;
            st.list = s.list.clone();
            st.visible_key.clear();
            let alive: HashSet<u32> = st.list.rows.iter().map(|r| r.pid).collect();
            st.selected.retain(|p| alive.contains(p));
        }
        if s.errors_seq != st.errors_seq {
            st.errors_seq = s.errors_seq;
            if let Some((pid, e)) = s.errors.first() {
                let more = if s.errors.len() > 1 { format!(" (+{})", s.errors.len() - 1) } else { String::new() };
                st.status = Some((format!("PID {pid}: {}{more}", backend_text(e)), Instant::now()));
            }
        }
    }
    let cfg = &mut app.cfg.monitor;

    // клавиши как в htop
    let (f3, f5, f9, esc) = ui.input(|i| (i.key_pressed(Key::F3) || (i.modifiers.command && i.key_pressed(Key::F)), i.key_pressed(Key::F5), i.key_pressed(Key::F9) || i.key_pressed(Key::Delete), i.key_pressed(Key::Escape)));
    if f3 {
        st.focus_filter = true;
    }
    if f5 {
        cfg.tree = !cfg.tree;
    }
    if esc && st.confirm.is_none() {
        if !st.selected.is_empty() {
            st.selected.clear();
        } else {
            st.filter.clear();
        }
    }

    // ширина области до любых виджетов: переполненная строка расширила бы её
    let full_width = ui.max_rect().width();
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    // сводка одной строкой: таблице достаётся вся высота (ядра — в разделе «Процессор»)
    if let Some(m) = m {
        ui.horizontal(|ui| {
            let item = |ui: &mut Ui, label: &str, value: String| {
                ui.label(RichText::new(t(label)).size(13.0).color(m3.on_surface_variant));
                ui.label(RichText::new(value).size(13.0).strong());
                ui.add_space(10.0);
            };
            item(ui, "ЦП", format!("{:>3.0}%", m.cpu.usage));
            item(ui, "Память", format!("{} / {}", fmt::gb(m.memory.in_use, 1), gb_text(m.memory.total, 0)));
            item(ui, "Задачи", format!("{} · {} {}", m.cpu.processes, m.cpu.threads, t("потоков")));
            item(ui, "Нагрузка", m.cpu.load_avg.iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>().join(" "));
            item(ui, "Работает", fmt::uptime(m.cpu.uptime_secs));
        });
    }
    // панель инструментов; в узком окне переносится на вторую строку, а не уезжает за край
    ui.horizontal_wrapped(|ui| {
        let edit = ui.add(egui::TextEdit::singleline(&mut st.filter).hint_text(t("Поиск процессов")).desired_width(240.0))
            .on_hover_text(format!("{}\n{}", t("Поиск: имя, PID, пользователь, команда"), t("Несколько слов через пробел — должны совпасть все. F3 или Ctrl+F")));
        edit.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, "", &st.filter, t("Поиск: имя, PID, пользователь, команда"));
            info.label = Some(t("Поиск"));
            info
        });
        if std::mem::take(&mut st.focus_filter) {
            edit.request_focus();
        }
        ui.checkbox(&mut cfg.tree, t("Дерево")).on_hover_text("F5");
        egui::ComboBox::from_id_salt("owner")
            .selected_text(owner_label(&cfg.owner))
            .show_ui(ui, |ui| {
                for o in ["all", "mine", "system"] {
                    ui.selectable_value(&mut cfg.owner, o.to_string(), owner_label(o));
                }
            })
            .response
            .on_hover_text(t("Чьи процессы показывать"))
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, owner_label(&cfg.owner)));
        ui.checkbox(&mut cfg.active_only, t("Активные")).on_hover_text(t("Только процессы, которые сейчас нагружают процессор или диск"));
        ui.checkbox(&mut cfg.vram_only, t("С видеопамятью"));
        // меню не закрывается после щелчка: обычно включают и выключают сразу несколько столбцов
        egui::containers::menu::MenuButton::new(t("Столбцы")).config(egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)).ui(ui, |ui| {
            for c in all_columns() {
                if c.key == "name" {
                    continue;
                }
                let mut on = !cfg.hidden_columns.iter().any(|h| h == c.key);
                if ui.checkbox(&mut on, c.label).changed() {
                    cfg.hidden_columns.retain(|h| h != c.key);
                    if !on {
                        cfg.hidden_columns.push(c.key.to_string());
                    }
                }
            }
        });
        ui.checkbox(&mut st.paused, t("Пауза"));
    });
    if f9 && st.confirm.is_none() && !st.selected.is_empty() {
        let pids = st.selected.iter().copied().collect();
        request(st, &tx, pids, "terminate");
    }

    // проекция: пересчитывается только при смене данных или условий
    let needle = st.filter.trim().to_lowercase();
    let key = format!("{}|{}|{}|{}|{}|{}|{}|{}|{:?}", st.list_seq, needle, cfg.tree, cfg.owner, cfg.active_only, cfg.vram_only, cfg.sort, cfg.sort_desc, st.collapsed.len());
    if key != st.visible_key {
        let filter = Filter { terms: needle.split_whitespace().map(str::to_string).collect(), owner: cfg.owner.clone(), active_only: cfg.active_only, vram_only: cfg.vram_only };
        let matches = |r: &ProcRow| filter.matches(r);
        let cmp = compare(&cfg.sort, cfg.sort_desc);
        st.visible = procman::project(&st.list.rows, cfg.tree, filter.active(), &matches, &cmp, &st.collapsed);
        st.visible_key = key;
    }

    // строка состояния внизу: ошибка действия или счётчик
    let status = st.status.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(8)).map(|(s, _)| s.clone());
    // Высота строки постоянная, а действия над выбранным живут здесь же, справа: выбор процесса
    // не сдвигает таблицу и ничего не выталкивает за край окна.
    egui::Panel::bottom("pm-status").show_separator_line(false).exact_size(40.0).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            match &status {
                Some(s) => {
                    ui.label(RichText::new(s).size(12.5).color(m3.bad));
                }
                None => {
                    let hint = if st.list.rows.is_empty() { t("Читаем список процессов…") } else { format!("{}: {} / {}", t("Показано"), st.visible.len(), st.list.rows.len()) };
                    ui.label(RichText::new(hint).size(12.5).color(m3.on_surface_variant));
                }
            }
            if st.selected.is_empty() {
                return;
            }
            let pids: Vec<u32> = st.selected.iter().copied().collect();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("prio")
                    .selected_text(t("Приоритет"))
                    .show_ui(ui, |ui| {
                        for p in PRIORITIES {
                            if ui.selectable_label(false, priority_label(p)).clicked() {
                                let _ = tx.send(Cmd::Priority(pids.clone(), p.to_string()));
                            }
                        }
                    })
                    .response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Приоритет")));
                if ui.button(t("Завершить дерево")).clicked() {
                    request(st, &tx, pids.clone(), "tree");
                }
                if ui.button(t("Завершить")).on_hover_text("F9 / Delete").clicked() {
                    request(st, &tx, pids.clone(), "terminate");
                }
                if ui.button(t("Закрыть окно")).on_hover_text(t("Попросить программу закрыться, как кнопкой ✕")).clicked() {
                    request(st, &tx, pids.clone(), "close");
                }
                ui.label(RichText::new(format!("{}: {}", t("Выбрано"), pids.len())).size(12.5).color(m3.on_surface_variant));
            });
        });
    });
    if status.is_some() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    // заголовок таблицы
    let avail = full_width - 14.0; // место под полосу прокрутки
    let cols = columns(avail, &cfg.hidden_columns);
    let (hrect, _) = ui.allocate_exact_size(vec2(avail, 28.0), Sense::hover());
    ui.painter().rect_filled(hrect, CornerRadius::same(8), m3.surface_container);
    let mut x = hrect.min.x;
    for c in &cols {
        let r = Rect::from_min_size(pos2(x, hrect.min.y), vec2(c.width, 28.0));
        let resp = ui.interact(r, ui.scope_id().with(("col", c.key)), Sense::click());
        let active = cfg.sort == c.key;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ColumnHeader, true, active, &c.label));
        let label = if active { format!("{} {}", c.label, if cfg.sort_desc { "▾" } else { "▴" }) } else { c.label.clone() };
        let color = if active { m3.primary } else if resp.hovered() { m3.on_surface } else { m3.on_surface_variant };
        let (pos, align) = if c.right { (pos2(r.max.x - 8.0, r.center().y), Align2::RIGHT_CENTER) } else { (pos2(r.min.x + 8.0, r.center().y), Align2::LEFT_CENTER) };
        ui.painter().text(pos, align, label, FontId::new(12.0, ui_bold()), color);
        if resp.clicked() {
            if active {
                cfg.sort_desc = !cfg.sort_desc;
            } else {
                cfg.sort = c.key.to_string();
                // числа — по убыванию, текст — по алфавиту
                cfg.sort_desc = !matches!(c.key, "name" | "user" | "pid");
            }
        }
        x += c.width;
    }

    // строки
    let font = FontId::proportional(12.5);
    let max_cpu = st.list.rows.iter().map(|r| r.cpu).fold(1.0, f32::max);
    let mut click: Option<(u32, bool)> = None;
    let mut toggle: Option<u32> = None;
    let mut action: Option<(Vec<u32>, &'static str)> = None;
    let mut prio: Option<(Vec<u32>, &'static str)> = None;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    st.icons.poll(ui.ctx());
    let prog_icons = &mut st.icons;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW_H, st.visible.len(), |ui, range| {
        for v in &st.visible[range] {
            let r = &st.list.rows[v.idx];
            let (rect, resp) = ui.allocate_exact_size(vec2(avail, ROW_H), Sense::click());
            let p = ui.painter();
            let selected = st.selected.contains(&r.pid);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, selected, format!("{} · PID {}", r.name, r.pid)));
            if selected {
                p.rect_filled(rect, CornerRadius::same(6), alpha(m3.primary, 0.22));
            } else if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(6), alpha(m3.on_surface, 0.06));
            }
            let base = if r.is_system { m3.on_surface_variant } else { m3.on_surface };
            let mut x = rect.min.x;
            let cy = rect.center().y;
            for c in &cols {
                let cell = Rect::from_min_size(pos2(x, rect.min.y), vec2(c.width, ROW_H));
                let right = |text: String, color: Color32| {
                    p.text(pos2(cell.max.x - 8.0, cy), Align2::RIGHT_CENTER, text, font.clone(), color);
                };
                match c.key {
                    "pid" => right(r.pid.to_string(), m3.on_surface_variant),
                    "name" => {
                        let mut nx = cell.min.x + 8.0 + v.depth as f32 * 16.0;
                        if cfg.tree {
                            if v.has_children {
                                let er = Rect::from_center_size(pos2(nx + 6.0, cy), vec2(18.0, ROW_H));
                                let glyph = if v.expanded { '\u{E70D}' } else { '\u{E76C}' };
                                p.text(er.center(), Align2::CENTER_CENTER, glyph, FontId::new(9.0, icons()), m3.on_surface_variant);
                                if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| er.contains(q)) {
                                    toggle = Some(r.pid);
                                }
                            }
                            nx += 16.0;
                        }
                        // значок программы; место под него есть всегда — имя не сдвигается, когда значок приходит
                        if let Some(tex) = prog_icons.get(r.exe.as_deref(), &r.name) {
                            let ir = Rect::from_center_size(pos2(nx + 8.0, cy), vec2(16.0, 16.0));
                            p.image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        nx += 22.0;
                        let mut job = LayoutJob::default();
                        job.append(&r.name, 0.0, TextFormat { font_id: font.clone(), color: base, ..Default::default() });
                        // командная строка тихим текстом: имя программы в ней уже названо
                        let args = args_of(&r.cmd, &r.name);
                        if !args.is_empty() {
                            job.append(args, 8.0, TextFormat { font_id: font.clone(), color: alpha(m3.on_surface_variant, 0.75), ..Default::default() });
                        }
                        job.wrap = TextWrapping { max_width: (cell.max.x - nx - 8.0).max(20.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                        let g = p.layout_job(job);
                        p.galley(pos2(nx, cy - g.size().y / 2.0), g, base);
                    }
                    "user" => {
                        p.text(pos2(cell.min.x + 8.0, cy), Align2::LEFT_CENTER, &r.user, font.clone(), m3.on_surface_variant);
                    }
                    "priority" => {
                        // обычный приоритет не подписываем — видно только отклонения
                        if let Some(pr) = r.priority.filter(|p| *p != "normal") {
                            let color = if matches!(pr, "high" | "realtime") { m3.warn } else { m3.on_surface_variant };
                            p.text(pos2(cell.min.x + 8.0, cy), Align2::LEFT_CENTER, priority_label(pr), font.clone(), color);
                        }
                    }
                    "cpu" => {
                        if r.cpu >= 0.05 {
                            let w = (r.cpu / max_cpu).clamp(0.0, 1.0) * (c.width - 8.0);
                            p.rect_filled(Rect::from_min_size(pos2(cell.max.x - 4.0 - w, rect.min.y + 4.0), vec2(w, ROW_H - 8.0)), CornerRadius::same(4), alpha(m3.primary, 0.18));
                            right(format!("{:.1}", r.cpu), base);
                        }
                    }
                    // защищённые процессы (dwm, csrss) без прав администратора память не отдают: прочерк честнее «0 КБ»
                    "mem" => right(if r.working_set > 0 { fmt::bytes(r.working_set as f64) } else { "—".into() }, base),
                    "vram" => {
                        // у большинства процессов видеопамяти нет — пустая ячейка читается легче нулей
                        if r.vram >= 1024 * 1024 {
                            right(fmt::bytes(r.vram as f64), base);
                        }
                    }
                    "private" => right(fmt::bytes(r.private_bytes as f64), m3.on_surface_variant),
                    "disk" => {
                        if r.disk_read_bps + r.disk_write_bps >= 1.0 {
                            right(format!("{} / {}", short_rate(r.disk_read_bps), short_rate(r.disk_write_bps)), base);
                        }
                    }
                    "threads" => right(r.threads.to_string(), m3.on_surface_variant),
                    _ => right(time_plus(r.cpu_time_ms), m3.on_surface_variant),
                }
                x += c.width;
            }
            if resp.clicked() && toggle != Some(r.pid) {
                click = Some((r.pid, ui.input(|i| i.modifiers.command)));
            }
            if resp.secondary_clicked() && !selected {
                click = Some((r.pid, false));
            }
            resp.context_menu(|ui| {
                let pids: Vec<u32> = if selected { st.selected.iter().copied().collect() } else { vec![r.pid] };
                ui.label(RichText::new(if pids.len() > 1 { format!("{}: {}", t("Выбрано"), pids.len()) } else { format!("{} · PID {}", r.name, r.pid) }).color(m3.on_surface_variant));
                ui.separator();
                for (label, mode) in [("Закрыть окно", "close"), ("Завершить", "terminate"), ("Завершить дерево", "tree")] {
                    if ui.button(t(label)).clicked() {
                        action = Some((pids.clone(), mode));
                        ui.close();
                    }
                }
                ui.menu_button(t("Приоритет"), |ui| {
                    for pr in PRIORITIES {
                        if ui.selectable_label(r.priority == Some(pr) && pids.len() == 1, priority_label(pr)).clicked() {
                            prio = Some((pids.clone(), pr));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.button(t("Копировать путь")).clicked() {
                    ui.ctx().copy_text(r.exe.clone().unwrap_or_else(|| r.name.clone()));
                    ui.close();
                }
                if ui.button(t("Копировать командную строку")).clicked() {
                    ui.ctx().copy_text(r.cmd.clone());
                    ui.close();
                }
            });
        }
    });
    if let Some(pid) = toggle {
        if !st.collapsed.remove(&pid) {
            st.collapsed.insert(pid);
        }
        // длина множества могла не измениться (один убран, другой добавлен раньше) — сбрасываем явно
        st.visible_key.clear();
    }
    if let Some((pid, add)) = click {
        if add {
            if !st.selected.remove(&pid) {
                st.selected.insert(pid);
            }
        } else {
            st.selected.clear();
            st.selected.insert(pid);
        }
    }
    if let Some((pids, mode)) = action {
        request(st, &tx, pids, mode);
    }
    if let Some((pids, pr)) = prio {
        let _ = tx.send(Cmd::Priority(pids, pr.to_string()));
    }

    // подтверждение завершения: действие необратимо, несохранённые данные программы пропадут
    if let Some((pids, mode, names)) = st.confirm.clone() {
        let mut decided = None;
        egui::Window::new(if mode == "tree" { t("Завершить дерево процессов?") } else { t("Завершить процесс?") })
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                ui.set_max_width(420.0);
                ui.label(names);
                ui.label(RichText::new(if mode == "tree" { t("Будут завершены процесс и все его дочерние процессы. Несохранённые данные пропадут.") } else { t("Несохранённые данные этой программы пропадут.") }).color(m3.on_surface_variant));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t("Отмена")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        decided = Some(false);
                    }
                    if ui.button(RichText::new(t("Завершить")).color(m3.bad)).clicked() {
                        decided = Some(true);
                    }
                });
            });
        match decided {
            Some(true) => {
                let _ = tx.send(Cmd::Kill(pids, mode.to_string()));
                st.selected.clear();
                st.confirm = None;
            }
            Some(false) => st.confirm = None,
            None => {}
        }
    }
}

/* ───────────────────────────── окно ───────────────────────────── */

pub fn body(ui: &mut egui::Ui, app: &mut App) {
    let mut st = app.take_monitor();
    let m3 = app.m3().clone();
    let (metrics, hist) = app.snapshot();
    let mut tab = app.cfg.monitor.tab.clone();
    if !TABS.contains(&tab.as_str()) {
        tab = "processes".into();
    }

    egui::Panel::left("rail").exact_size(232.0).resizable(false).frame(egui::Frame::new().fill(m3.surface_container_low).inner_margin(8)).show(ui, |ui| {
        rail(ui, &m3, metrics.as_ref(), &hist, &mut tab);
    });

    // поток процессов работает, только пока список на экране и не на паузе
    let want = (tab == "processes" && !st.paused).then_some(app.cfg.monitor.refresh_ms);
    if want != st.watching {
        st.watching = want;
        let _ = app.procman_tx().send(Cmd::Watch(want));
    }
    // спокойный порядок списка «кто нагружает» на страницах процессора и памяти
    let by = top_by(&tab);
    if by != st.top_by {
        st.top_by = by;
        st.top_rows.clear();
        st.top_order.clear();
        st.top_seq = 0;
    }
    if let Some(by) = by {
        let top = app.top().lock().unwrap();
        if top.seq != st.top_seq && top.by == Some(by) {
            st.top_seq = top.seq;
            st.top_tick += 1;
            if st.top_tick % 5 == 0 {
                st.top_order.clear();
            }
            let (gap, shown): (f64, fn(f64) -> i64) = match by {
                By::Cpu => (1.0, |v| (v * 10.0).round() as i64),
                By::Memory => (64.0 * 1024.0 * 1024.0, |v| (v / (1024.0 * 1024.0)).round() as i64),
            };
            st.top_rows = procs::stable_rank(&st.top_order, procs::group(&top.list, by), TOP_ROWS, gap, shown);
            st.top_order = st.top_rows.iter().map(|r| r.name.clone()).collect();
        }
    }

    let mut nav = None;
    egui::CentralPanel::default().frame(egui::Frame::new().fill(m3.surface).inner_margin(if tab == "processes" { 12 } else { 0 })).show(ui, |ui| {
        if tab == "processes" {
            processes(ui, app, &mut st, metrics.as_ref());
            return;
        }
        let Some(m) = metrics.as_ref() else {
            ui.add_space(24.0);
            ui.label(RichText::new(t("Ждём данные датчиков…")).color(m3.on_surface_variant));
            return;
        };
        egui::ScrollArea::vertical().id_salt(("resource", &tab)).auto_shrink([false, false]).show(ui, |ui| {
            // содержимое не шире 1100 и по центру, как страница
            let avail = ui.available_width();
            let w = (avail - 48.0).min(1100.0);
            ui.add_space(24.0);
            ui.horizontal_top(|ui| {
                ui.add_space(((avail - w) / 2.0).floor());
                ui.vertical(|ui| {
                    ui.set_width(w);
                    let page = Page { cfg: &app.cfg, m3: &m3, m, h: &hist, top: &st.top_rows };
                    nav = match tab.as_str() {
                        "cpu" => cpu_page(ui, &page),
                        "gpu" => gpu_page(ui, &page),
                        "ram" => ram_page(ui, &page),
                        "net" => rates_page(ui, &page, true),
                        "disk" => rates_page(ui, &page, false),
                        "health" => { health::show(ui, &page); None },
                        _ => power_page(ui, &page),
                    };
                });
            });
            ui.add_space(24.0);
        });
    });
    match nav {
        Some(Nav::Sort(key)) => {
            app.cfg.monitor.sort = key.to_string();
            app.cfg.monitor.sort_desc = true;
            tab = "processes".into();
        }
        Some(Nav::Filter(name)) => {
            st.filter = name;
            tab = "processes".into();
        }
        None => {}
    }
    app.cfg.monitor.tab = tab;
    app.put_monitor(st);
}

/// Окно на этом разделе — для тестов (в приложении раздел открывает `window::show`).
#[cfg(test)]
pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool) {
    app.section = "monitor".into();
    crate::window::show(ctx, app, open, false);
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::metrics::model::ProcessInfo;
    use crate::testkit::{self, click, has, has_text, harness};
    use egui::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn row(pid: u32, ppid: Option<u32>, name: &str, cpu: f32) -> ProcRow {
        ProcRow {
            pid,
            ppid,
            name: name.into(),
            exe: Some(format!("C:\\Apps\\{name}")),
            cmd: format!("\"C:\\Apps\\{name}\" --flag {pid}"),
            user: if pid < 100 { "SYSTEM".into() } else { "tester".into() },
            is_mine: pid >= 100,
            is_system: pid < 100,
            priority: Some(if pid == 300 { "high" } else if pid == 301 { "idle" } else { "normal" }),
            cpu,
            working_set: if pid == 4 { 0 } else { pid as u64 * 1_000_000 },
            private_bytes: pid as u64 * 500_000,
            vram: if pid == 300 { 512 << 20 } else { 0 },
            disk_read_bps: if pid == 301 { 2.0e6 } else { 0.0 },
            disk_write_bps: if pid == 301 { 0.5 } else { 0.0 },
            threads: 4,
            cpu_time_ms: pid as u64 * 61_000,
            start_time: 0,
        }
    }

    /// Вымышленные процессы: дерево из родителя с двумя потомками и пара отдельных.
    fn fill(app: &App) {
        let mut s = app.procman().lock().unwrap();
        s.seq += 1;
        s.list = ProcList { rows: vec![row(4, None, "System", 0.4), row(200, None, "shell.exe", 1.0), row(300, Some(200), "game.exe", 42.0), row(301, Some(200), "backup.exe", 0.0), row(400, None, "editor.exe", 0.0)] };
    }

    fn monitor<'a>(tab: &str, metrics: bool) -> egui_kittest::Harness<'a, App> {
        let mut app = testkit::app();
        app.cfg.monitor.tab = tab.into();
        if metrics {
            let m = testkit::metrics();
            app.set_metrics(Some(m.clone()), testkit::history(&m, 70));
        }
        fill(&app);
        let mut h = harness(app, |ui, app| {
            let mut open = true;
            show(ui.ctx(), app, &mut open);
        });
        h.run();
        h
    }

    #[test]
    fn corner_buttons_leave_room_for_the_next_adapter() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = harness(testkit::app(), |ui, app| {
            for width in [580., 1000.] {
                let first = panel(ui, app.m3(), width, |c| c.space(260.));
                let bottom = ui.cursor().min.y;
                corner_button(ui, first, t("Открыть параметры"));
                assert_eq!(bottom, ui.cursor().min.y);
                let next = panel(ui, app.m3(), width, |c| c.space(40.));
                assert!(next.top() >= first.bottom());
            }
        });
        h.run();
    }

    #[test]
    fn resource_pages_and_rail() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("nonsense", true);
        assert_eq!(h.state().cfg.monitor.tab, "processes");
        for (id, title) in [("cpu", "Процессор"), ("gpu", "Видеокарта"), ("ram", "Память"), ("net", "Сеть"), ("disk", "Диск"), ("power", "Потребление"), ("health","Здоровье"), ("processes", "Процессы")] {
            click(&mut h, Role::Tab, title);
            assert_eq!(h.state().cfg.monitor.tab, id);
        }
        // «Все процессы» на странице диска — к процессам с сортировкой по диску
        click(&mut h, Role::Tab, "Диск");
        click(&mut h, Role::Button, "Все процессы");
        assert_eq!((h.state().cfg.monitor.tab.as_str(), h.state().cfg.monitor.sort.as_str()), ("processes", "disk"));
    }

    /// Новые данные Диспетчера задач: панели устройств рисуются, кнопка «Открыть параметры» — только у
    /// Wi-Fi без доступа к местоположению, графики устройств копятся в истории.
    #[test]
    fn device_panels_and_location_hint() {
        let _l = crate::i18n::lock_lang("ru");
        let mut app = testkit::app();
        app.cfg.monitor.tab = "net".into();
        let mut m = testkit::metrics();
        let hist = testkit::history(&m, 5);
        assert_eq!(hist.series("disk0.active").len(), 5);
        assert_eq!(hist.series("net:Wi-Fi.rx").len(), 5);
        assert_eq!(hist.series("gpu:3D").len(), 5);
        assert!(hist.series("нет такого").is_empty());
        assert!(!has(&monitor("net", true), "Открыть параметры"));
        m.net.adapters[1].ssid = None;
        m.net.adapters[1].signal_pct = None;
        m.net.adapters[1].location_needed = true;
        app.set_metrics(Some(m.clone()), hist);
        let mut h = harness(app, |ui, app| {
            let mut open = true;
            show(ui.ctx(), app, &mut open);
        });
        h.run();
        crate::platform::SIDE_EFFECTS.lock().unwrap().clear();
        click(&mut h, Role::Button, "Открыть параметры");
        assert!(crate::platform::SIDE_EFFECTS.lock().unwrap().iter().any(|e| e == "open ms-settings:privacy-location"));
        // остальные страницы с новыми панелями рисуются без паники
        for title in ["Процессор", "Видеокарта", "Память", "Диск"] {
            click(&mut h, Role::Tab, title);
        }
        // устройство пропало — его график уходит из истории
        let mut gone = m.clone();
        gone.disk.disks.clear();
        let mut hist = testkit::history(&m, 3);
        hist.add_for_test(&gone);
        assert!(hist.series("disk0.active").is_empty());
    }

    #[test]
    fn flags_and_link_speed() {
        let _l = crate::i18n::lock_lang("ru");
        assert_eq!((yes_no(true).as_str(), yes_no(false).as_str()), ("Да", "Нет"));
        assert_eq!(link_speed(2500), "2.5\u{a0}Гбит/с");
        assert_eq!(link_speed(1000), "1\u{a0}Гбит/с");
        assert_eq!(link_speed(866), "866\u{a0}Мбит/с");
        drop(_l);
        let _l = crate::i18n::lock_lang("en");
        assert_eq!(yes_no(true), "Yes");
        assert_eq!(yes_no(false), "No");
        assert_eq!(link_speed(100), "100\u{a0}Mbps");
    }

    #[test]
    fn pages_without_data_or_sensors() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("cpu", false);
        assert!(has(&h, "Ждём данные датчиков…"));
        // без видеокарты и датчиков мощности пунктов нет
        let mut m = testkit::metrics();
        m.gpu = None;
        m.sensors = Default::default();
        m.cpu.temp_c = None;
        m.power = Default::default();
        h.state().set_metrics(Some(m.clone()), testkit::history(&m, 5));
        h.run();
        assert!(h.query_by_role_and_label(Role::Tab, "Видеокарта").is_none());
        assert!(h.query_by_role_and_label(Role::Tab, "Потребление").is_none());
        // ноутбук: батарея
        m.power = crate::metrics::model::PowerMetrics { has_battery: true, battery_pct: Some(55.0), on_ac: Some(false), battery_w: Some(11.0), system_w: None };
        h.state().set_metrics(Some(m.clone()), testkit::history(&m, 5));
        h.run();
        click(&mut h, Role::Tab, "Потребление");
        click(&mut h, Role::Tab, "Память");
        for level in ["warn", "critical"] {
            m.memory.pressure_level = level;
            h.state().set_metrics(Some(m.clone()), testkit::history(&m, 5));
            h.run();
        }
        click(&mut h, Role::Tab, "Сеть");
        click(&mut h, Role::Tab, "Процессор");
    }

    #[test]
    fn top_list_leads_to_the_process() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("cpu", true);
        {
            let mut top = h.state().top().lock().unwrap();
            top.seq = 1;
            top.by = Some(By::Cpu);
            top.list = vec![ProcessInfo { pid: 300, name: "game.exe".into(), cpu: 40.0, memory: 1 << 30 }, ProcessInfo { pid: 400, name: "editor.exe".into(), cpu: 2.0, memory: 1 << 28 }];
        }
        h.run();
        click(&mut h, Role::Button, "game");
        assert_eq!(h.state().cfg.monitor.tab, "processes");
        assert_eq!(h.get_by_role_and_label(Role::TextInput, "Поиск").accesskit_node().value().as_deref(), Some("game"));
        assert!(has_text(&h, "Показано: 2 / 5"), "game.exe и его родитель в дереве");
        click(&mut h, Role::Tab, "Память");
        {
            let mut top = h.state().top().lock().unwrap();
            top.seq = 2;
            top.by = Some(By::Memory);
        }
        h.run();
        click(&mut h, Role::Button, "Все процессы");
        assert_eq!(h.state().cfg.monitor.sort, "mem");
    }

    #[test]
    fn process_table_search_sort_and_select() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("processes", true);
        assert!(has_text(&h, "Показано: 5 / 5"));
        assert!(has(&h, "game.exe · PID 300"));
        // поиск: все слова должны совпасть; число — ещё и PID
        h.get_by_role_and_label(Role::TextInput, "Поиск").click();
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Поиск").type_text("editor");
        h.run();
        assert!(has_text(&h, "Показано: 1 / 5"));
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(has_text(&h, "Показано: 5 / 5"), "Esc очищает поиск");
        // сортировка по заголовку: числа — по убыванию, повторный щелчок — наоборот
        click(&mut h, Role::ColumnHeader, "TIME+");
        assert_eq!((h.state().cfg.monitor.sort.as_str(), h.state().cfg.monitor.sort_desc), ("time", true));
        click(&mut h, Role::ColumnHeader, "TIME+");
        assert!(!h.state().cfg.monitor.sort_desc);
        click(&mut h, Role::ColumnHeader, "Имя / командная строка");
        assert!(!h.state().cfg.monitor.sort_desc, "текст — по алфавиту");
        for key in ["PID", "Пользователь", "Приоритет", "RAM", "VRAM", "Диск R / W", "CPU %"] {
            click(&mut h, Role::ColumnHeader, key);
        }
        // выбор: щелчок, Ctrl+щелчок добавляет
        click(&mut h, Role::Row, "game.exe · PID 300");
        assert!(has(&h, "Выбрано: 1"));
        h.get_by_role_and_label(Role::Row, "editor.exe · PID 400").click_modifiers(egui::Modifiers::COMMAND);
        h.run();
        assert!(has(&h, "Выбрано: 2"));
        h.get_by_role_and_label(Role::Row, "editor.exe · PID 400").click_modifiers(egui::Modifiers::COMMAND);
        h.run();
        assert!(has(&h, "Выбрано: 1"));
        // завершение — только после подтверждения
        click(&mut h, Role::Button, "Завершить");
        assert!(has(&h, "Завершить процесс?") && has_text(&h, "game.exe (300)"));
        click(&mut h, Role::Button, "Отмена");
        assert!(!has(&h, "Завершить процесс?"));
        click(&mut h, Role::Button, "Завершить дерево");
        assert!(has(&h, "Завершить дерево процессов?"));
        h.get_all_by_role_and_label(Role::Button, "Завершить").last().unwrap().click();
        h.run();
        assert!(!has(&h, "Завершить дерево процессов?") && !has_text(&h, "Выбрано"), "подтверждено — выбор сброшен");
        // «закрыть окно» без подтверждения; F9 — завершить выбранное
        click(&mut h, Role::Row, "editor.exe · PID 400");
        click(&mut h, Role::Button, "Закрыть окно");
        assert!(!has(&h, "Завершить процесс?"));
        h.key_press(egui::Key::F9);
        h.run();
        assert!(has(&h, "Завершить процесс?"));
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(!has(&h, "Завершить процесс?"));
        // Esc снимает выбор
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(!has_text(&h, "Выбрано"));
    }

    #[test]
    fn toolbar_filters_columns_and_pause() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("processes", true);
        click(&mut h, Role::CheckBox, "Дерево");
        assert!(!h.state().cfg.monitor.tree);
        h.key_press(egui::Key::F5);
        h.run();
        assert!(h.state().cfg.monitor.tree, "F5 — дерево");
        click(&mut h, Role::CheckBox, "Активные");
        assert!(has_text(&h, "Показано: 4 / 5"), "backup.exe ничего не делает");
        click(&mut h, Role::CheckBox, "Активные");
        click(&mut h, Role::CheckBox, "С видеопамятью");
        assert!(has_text(&h, "Показано: 2 / 5"), "game.exe и его родитель");
        click(&mut h, Role::CheckBox, "С видеопамятью");
        // чьи процессы
        click(&mut h, Role::ComboBox, "Все процессы");
        click(&mut h, Role::Button, "Системные");
        assert_eq!(h.state().cfg.monitor.owner, "system");
        assert!(has_text(&h, "Показано: 1 / 5"));
        // столбцы: выключенный пропадает из таблицы
        click(&mut h, Role::Button, "Столбцы");
        click(&mut h, Role::CheckBox, "Пользователь");
        assert!(h.state().cfg.monitor.hidden_columns.contains(&"user".to_string()));
        assert!(h.query_by_role_and_label(Role::ColumnHeader, "Пользователь").is_none());
        click(&mut h, Role::CheckBox, "Private");
        assert!(!h.state().cfg.monitor.hidden_columns.contains(&"private".to_string()));
        // пауза: новые данные не приходят
        h.key_press(egui::Key::Escape);
        h.run();
        click(&mut h, Role::CheckBox, "Пауза");
        {
            let mut s = h.state().procman().lock().unwrap();
            s.seq += 1;
            s.list.rows.truncate(1);
        }
        h.run();
        assert!(has_text(&h, "/ 5"));
        click(&mut h, Role::CheckBox, "Пауза");
        assert!(has_text(&h, "/ 1"));
    }

    #[test]
    fn errors_and_context_menu() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("processes", true);
        {
            let mut s = h.state().procman().lock().unwrap();
            s.errors_seq += 1;
            s.errors = vec![(4, "Refusing to terminate this process".into()), (5, "x".into())];
        }
        h.run();
        assert!(has(&h, "PID 4: Этот процесс завершать нельзя (+1)"));
        h.get_by_role_and_label(Role::Row, "game.exe · PID 300").click_secondary();
        h.run();
        assert!(has(&h, "game.exe · PID 300") && has(&h, "Копировать путь"));
        click(&mut h, Role::Button, "Копировать путь");
        h.get_by_role_and_label(Role::Row, "game.exe · PID 300").click_secondary();
        h.run();
        click(&mut h, Role::Button, "Копировать командную строку");
        h.get_by_role_and_label(Role::Row, "game.exe · PID 300").click_secondary();
        h.run();
        // «Завершить» есть и в нижней строке (строка выбрана), и в меню — меню рисуется последним
        h.get_all_by_role_and_label(Role::Button, "Завершить").last().unwrap().click();
        h.run();
        assert!(has(&h, "Завершить процесс?"));
        click(&mut h, Role::Button, "Отмена");
        h.get_by_role_and_label(Role::Row, "game.exe · PID 300").click_secondary();
        h.run();
        click(&mut h, Role::Button, "Приоритет");
        click(&mut h, Role::Button, "Низкий");
        // приоритет из нижней строки для выбранного
        click(&mut h, Role::Row, "game.exe · PID 300");
        click(&mut h, Role::ComboBox, "Приоритет");
        click(&mut h, Role::Button, "Высокий");
    }

    #[test]
    fn tree_nodes_collapse() {
        let _l = crate::i18n::lock_lang("ru");
        let mut h = monitor("processes", true);
        assert!(has(&h, "game.exe · PID 300"));
        // стрелка раскрытия — слева от имени, после столбца PID
        let r = h.get_by_role_and_label(Role::Row, "shell.exe · PID 200").rect();
        let at = egui::pos2(r.min.x + 68.0 + 8.0 + 6.0, r.center().y);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.run();
        assert!(!has(&h, "game.exe · PID 300"), "ветка свёрнута");
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.run();
        assert!(has(&h, "game.exe · PID 300"));
    }

    #[test]
    fn edge_cases_of_pages_and_table() {
        let _l = crate::i18n::lock_lang("ru");
        // без видеокарты страница GPU говорит об этом; без датчиков мощности — тоже
        let mut h = monitor("gpu", true);
        let mut m = testkit::metrics();
        m.gpu = None;
        m.power = Default::default();
        h.state().set_metrics(Some(m.clone()), testkit::history(&m, 3));
        // (страницы ресурсов нарисованы фигурами — проверяется сам проход отрисовки)
        h.run();
        h.state_mut().cfg.monitor.tab = "power".into();
        h.run();
        // процессы без метрик: сводки нет, таблица есть
        h.state().set_metrics(None, Default::default());
        h.state_mut().cfg.monitor.tab = "processes".into();
        h.run();
        assert!(has_text(&h, "Показано: 5 / 5"));
        // F3 — к поиску; пустой список ошибок (действие удалось) — без строки ошибки
        h.key_press(egui::Key::F3);
        h.run();
        {
            let mut s = h.state().procman().lock().unwrap();
            s.errors_seq += 1;
            s.errors.clear();
        }
        h.run();
        assert!(!has_text(&h, "PID 4:"));
        // выбор семи процессов — в подтверждении пять имён и «+2»
        {
            let mut s = h.state().procman().lock().unwrap();
            s.seq += 1;
            s.list.rows = (1000..1007).map(|p| row(p, None, &format!("p{p}.exe"), 1.0)).collect();
        }
        h.run();
        for p in 1000..1007 {
            h.get_by_role_and_label(Role::Row, &format!("p{p}.exe · PID {p}")).click_modifiers(egui::Modifiers::COMMAND);
            h.run();
        }
        click(&mut h, Role::Button, "Завершить");
        assert!(has_text(&h, "… +2"));
        // закрытие окна крестиком: поток засыпает, выбор сброшен
        testkit::request_close(&mut h);
        h.run();
        // «кто нагружает»: каждое пятое обновление — полная пересортировка
        let mut h = monitor("cpu", true);
        for seq in 1..=6 {
            {
                let mut top = h.state().top().lock().unwrap();
                top.seq = seq;
                top.by = Some(By::Cpu);
                top.list = vec![ProcessInfo { pid: 1, name: "a.exe".into(), cpu: seq as f32, memory: 1 }];
            }
            h.run();
        }
        assert_eq!(backend_text("other"), "other");
        let raw = r#""C:\x\app.exe --y"#;
        assert_eq!(args_of(raw, "app.exe"), raw, "незакрытая кавычка: строка целиком");
        let (tx, rx) = std::sync::mpsc::channel();
        let mut st = MonitorUi::default();
        request(&mut st, &tx, vec![], "terminate");
        assert!(st.confirm.is_none() && rx.try_recv().is_err());
    }

    #[test]
    fn closing_puts_the_thread_to_sleep() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut st = MonitorUi::with_filter("x".into());
        st.closed(&tx);
        assert!(rx.try_recv().is_err(), "поток и так спал");
        st.watching = Some(1500);
        st.selected.insert(1);
        st.closed(&tx);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Watch(None))));
        assert!(st.selected.is_empty());
        assert_eq!(top_by("ram"), Some(By::Memory));
        assert_eq!(top_by("net"), None);
        assert_eq!(priority_label("aboveNormal"), t("Выше обычного"));
        assert_eq!(priority_label("realtime"), t("Реального времени"));
        assert_eq!(backend_text("Process has no windows — use Terminate"), t("У процесса нет окон — используйте «Завершить»"));
        assert_eq!(short_rate(0.5), "—");
        assert_eq!(owner_label("mine"), t("Мои процессы"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_without_the_program_itself() {
        assert_eq!(args_of(r#""C:\Program Files\App\app.exe" --flag value"#, "app.exe"), "--flag value");
        assert_eq!(args_of(r"C:\Windows\Explorer.EXE", "explorer.exe"), "");
        assert_eq!(args_of(r"C:\Windows\system32\svchost.exe -k netsvcs -p", "svchost.exe"), "-k netsvcs -p");
        // первое слово — не сама программа: строка остаётся как есть
        assert_eq!(args_of("node server.js", "claude.exe"), "node server.js");
    }

    #[test]
    fn time_plus_format() {
        assert_eq!(time_plus(35_200), "0:35.20");
        assert_eq!(time_plus(3_723_000), "1h02:03");
    }

    fn proc(pid: u32, name: &str, user: &str, cmd: &str) -> ProcRow {
        ProcRow { pid, ppid: None, name: name.into(), exe: None, cmd: cmd.into(), user: user.into(), is_mine: user == "me", is_system: user == "SYSTEM", priority: None, cpu: 0.0, working_set: 0, private_bytes: 0, vram: 0, disk_read_bps: 0.0, disk_write_bps: 0.0, threads: 1, cpu_time_ms: 0, start_time: 0 }
    }

    fn filter(text: &str) -> Filter {
        Filter { terms: text.split_whitespace().map(str::to_string).collect(), owner: "all".into(), active_only: false, vram_only: false }
    }

    #[test]
    fn search_needs_every_word_and_matches_pid_exactly() {
        let chrome = proc(1234, "chrome.exe", "me", "chrome.exe --type=renderer");
        assert!(filter("chrome").matches(&chrome));
        assert!(filter("chrome renderer").matches(&chrome));
        assert!(!filter("chrome gpu").matches(&chrome));
        assert!(filter("1234").matches(&chrome));
        // часть номера — не совпадение: иначе «12» находил бы десятки процессов
        assert!(!filter("123").matches(&chrome));
        assert!(filter("me").matches(&chrome));
    }

    #[test]
    fn toggles_filter_by_owner_activity_and_vram() {
        let mut mine = proc(1, "a.exe", "me", "");
        let sys = proc(2, "svc.exe", "SYSTEM", "");
        let mut f = filter("");
        assert!(!f.active() && f.matches(&mine) && f.matches(&sys));
        f.owner = "mine".into();
        assert!(f.active() && f.matches(&mine) && !f.matches(&sys));
        f.owner = "system".into();
        assert!(!f.matches(&mine) && f.matches(&sys));
        f.owner = "all".into();
        f.active_only = true;
        assert!(!f.matches(&mine));
        mine.cpu = 1.5;
        assert!(f.matches(&mine));
        f.vram_only = true;
        assert!(!f.matches(&mine));
        mine.vram = 64 * 1024 * 1024;
        assert!(f.matches(&mine));
    }

    #[test]
    fn hidden_columns_are_removed_but_the_name_stays() {
        let hidden = vec!["cpu".to_string(), "name".to_string(), "time".to_string()];
        let keys: Vec<&str> = columns(1400.0, &hidden).iter().map(|c| c.key).collect();
        assert!(keys.contains(&"name") && !keys.contains(&"cpu") && !keys.contains(&"time") && keys.contains(&"vram"));
    }

    #[test]
    fn narrow_window_drops_secondary_columns_first() {
        let wide: Vec<&str> = columns(1400.0, &[]).iter().map(|c| c.key).collect();
        assert_eq!(wide.len(), 11);
        let narrow: Vec<&str> = columns(700.0, &[]).iter().map(|c| c.key).collect();
        assert!(!narrow.contains(&"private") && !narrow.contains(&"threads"));
        // имя, CPU, RAM и VRAM не уходят даже в самом узком окне
        for width in [400.0, 700.0, 1000.0] {
            let keys: Vec<&str> = columns(width, &[]).iter().map(|c| c.key).collect();
            assert!(["name", "cpu", "mem", "vram"].iter().all(|k| keys.contains(k)), "{width}: {keys:?}");
        }
    }
}

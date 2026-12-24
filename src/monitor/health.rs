use super::*;
use crate::metrics::health::State;

pub(super) fn summary(m: &Metrics) -> String {
    let count = m
        .disk
        .disks
        .iter()
        .filter(|d| matches!(d.health.state(), State::Warning | State::Critical))
        .count();
    if count > 0 {
        format!("{} · {count}", t("Внимание"))
    } else {
        t("Диски и датчики")
    }
}

fn number(v: Option<u64>) -> String {
    v.map(|v| v.to_string()).unwrap_or_else(|| "—".into())
}
fn volume(v: Option<u64>) -> String {
    v.map(|v| format!("{:.2} {}", v as f64 / 1e12, t("ТБ")))
        .unwrap_or_else(|| "—".into())
}

pub(super) fn show(ui: &mut Ui, p: &Page) {
    let (m, pal) = (p.m, p.m3);
    let w = ui.available_width();
    ui.spacing_mut().item_spacing.y = GAP;
    page_header(ui, pal, |c| {
        c.line(&t("Здоровье компонентов"), 24., 600, pal.on_surface, 1.35);
        c.paragraph(
            &t("Данные накопителей обновляются раз в минуту. Прочерк означает, что показание недоступно."),
            12.5,
            pal.on_surface_variant,
        );
    });
    if m.disk.disks.is_empty() {
        ui.label(t("Диски не обнаружены"));
    }
    for d in &m.disk.disks {
        let h = &d.health;
        let n = h.nvme.as_ref();
        let (status, color) = match h.state() {
            State::Unknown => ("Нет данных", pal.on_surface_variant),
            State::WindowsOk => ("Исправен по данным Windows", pal.primary),
            State::Ok => ("В норме", pal.good),
            State::Warning => ("Внимание", pal.warn),
            State::Critical => ("Критическое предупреждение", pal.bad),
        };
        panel(ui, pal, w, |c| {
            let model = format!("{} {}  {}   ·   {}", t("Диск"), d.index, d.letters, d.model);
            let mut details = vec![d.kind.clone()];
            if d.capacity > 0 {
                details.push(gb_text(d.capacity, 0));
            }
            if !h.firmware.is_empty() {
                details.push(format!("{} {}", t("Прошивка"), h.firmware));
            }
            device_title(c, pal, &model, &details.join("   ·   "));
            split(
                c,
                0.32,
                |c| {
                    c.line(&t(status), 17., 600, color, 1.5);
                    c.space(6.);
                    if let Some(used) = h.used() {
                        let left = 100u8.saturating_sub(used);
                        c.kv(&t("Остаток ресурса"), &format!("{left}%"), Some(color));
                        c.space(4.);
                        c.bar(left as f32, color);
                        c.space(6.);
                        c.kv(&t("Износ"), &format!("{used}%"), None);
                    }
                    if let Some(n) = n {
                        if let Some(spare) = n.spare {
                            c.kv(&t("Резерв блоков"), &format!("{spare}%"), None);
                        }
                        c.kv("SMART / NVMe", &format!("0x{:02X}", n.warnings), Some(color));
                    } else {
                        c.paragraph(
                            &t("Доступны только данные Windows. Поддержка счётчиков зависит от диска, драйвера и прав доступа."),
                            12.,
                            pal.on_surface_variant,
                        );
                    }
                },
                |c| {
                    let temp = n.and_then(|v| v.temp_c).or(h.temp_c);
                    let mut stats = vec![
                        stat("Температура", temp.map(|v| format!("{v} °C")).unwrap_or_else(|| "—".into())),
                        stat("Наработка, ч", number(n.and_then(|v| v.hours).or(h.hours))),
                    ];
                    if let Some(n) = n {
                        stats.extend([
                            stat("Включения", number(n.cycles)),
                            stat("Прочитано", volume(n.read_bytes)),
                            stat("Записано", volume(n.written_bytes)),
                            stat("Аварийные отключения", number(n.unsafe_shutdowns)),
                            (
                                t("Ошибки носителя"),
                                number(n.media_errors),
                                n.media_errors.filter(|&v| v > 0).map(|_| pal.warn),
                            ),
                        ]);
                    }
                    if n.is_none() || h.read_errors.is_some() || h.write_errors.is_some() {
                        stats.extend([
                            stat("Ошибки чтения¹", number(h.read_errors)),
                            stat("Ошибки записи¹", number(h.write_errors)),
                        ]);
                    }
                    c.stats(&stats);
                    if n.is_none() || h.read_errors.is_some() || h.write_errors.is_some() {
                        c.space(6.);
                        c.line(&t("¹ Неисправленные ошибки"), 11.5, 400, pal.on_surface_variant, 1.4);
                    }
                },
            );
            if matches!(h.state(), State::Critical | State::Warning) {
                c.space(10.);
                let mut reasons = vec![];
                if h.windows == Some(2) || h.windows == Some(1) {
                    reasons.push(t("Предупреждение Windows"));
                }
                if h.used().is_some_and(|v| v >= 90) {
                    reasons.push(t("Износ достиг 90%"));
                }
                if h.read_errors.unwrap_or(0) > 0 || h.write_errors.unwrap_or(0) > 0 {
                    reasons.push(t("Неисправленные ошибки"));
                }
                if let Some(n) = n {
                    if n.media_errors.unwrap_or(0) > 0 {
                        reasons.push(t("Ошибки носителя"));
                    }
                    for (mask, key) in [
                        (1, "Мало резервных блоков"),
                        (2, "Температура вне нормы"),
                        (4, "Снижена надёжность"),
                        (8, "Только чтение"),
                        (16, "Сбой резервного питания"),
                        (32, "Проблема постоянной памяти"),
                    ] {
                        if n.warnings & mask != 0 {
                            reasons.push(t(key));
                        }
                    }
                    if n.warnings & 1 == 0 && n.spare.zip(n.threshold).is_some_and(|(s, t)| s < t) {
                        reasons.push(t("Мало резервных блоков"));
                    }
                }
                reasons.push(t("Проверьте резервную копию данных."));
                c.paragraph(&reasons.join(" · "), 13., color);
            }
        });
    }
    panel(ui, pal, w, |c| {
        c.panel_title(&t("Датчики и нагрузка"));
        let gpu = m.gpu.as_ref();
        let mut items = vec![];
        for (key, v) in [
            ("Процессор", m.cpu.temp_c),
            ("Видеокарта", gpu.and_then(|g| g.temp_c)),
            ("Hot Spot", gpu.and_then(|g| g.hotspot_c)),
        ] {
            items.push((t(key), fmt::temp_c(v), temp_color(p.cfg, pal, v)));
        }
        let pressure = match m.memory.pressure_level {
            "critical" => ("Высокое", pal.bad),
            "warn" => ("Растёт", pal.warn),
            "normal" => ("В норме", pal.good),
            _ => ("Нет данных", pal.on_surface_variant),
        };
        items.push((t("Давление памяти"), t(pressure.0), Some(pressure.1)));
        items.push(stat("Вентилятор GPU", fmt::opt(gpu.and_then(|g| g.fan_rpm), 0, &unit("об/мин"))));
        c.stats(&items);
        c.space(12.);
        c.paragraph(
            &format!(
                "{} {:.0} / {:.0} °C. {}",
                t("Пороги температуры"),
                p.cfg.thresholds.temp_warn,
                p.cfg.thresholds.temp_crit,
                t("Показания датчиков и нагрузка не определяют оставшийся срок службы компонентов.")
            ),
            12.5,
            pal.on_surface_variant,
        );
    });
}

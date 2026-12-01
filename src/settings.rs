//! Окно настроек — окно в том же процессе (immediate viewport внутри `App::ui`): боковое меню
//! разделов и содержимое справа. Раздел «Панель задач» начинается с Live Preview — той же сцены
//! капсулы (`view::build`), что рисует окно в панели задач, на полосе цвета панели.
//! Изменения применяются сразу и сами сохраняются в `config.json` (`App::sync_config`).
//!
//! Параметры окна задаются только через `ViewportBuilder`: любая `ViewportCommand`, отправленная
//! каждый кадр, будит следующий кадр и даёт бесконечную перерисовку.
use crate::app::App;
use crate::config::SensorId;
use crate::i18n::t;
use crate::theme::{self, alpha, M3};
use crate::update;
use egui::{pos2, vec2, CornerRadius, RichText, Sense, Ui, ViewportBuilder, ViewportId};

pub const TABS: [&str; 5] = ["taskbar", "sources", "look", "planner", "system"];

const SEEDS: [(&str, &str); 6] = [("Indigo", "#3F51B5"), ("Teal", "#009688"), ("Emerald", "#2E7D5B"), ("Deep Purple", "#673AB7"), ("Amber", "#FFB300"), ("Rose", "#C2185B")];

fn sensor_label(id: SensorId) -> String {
    match id {
        SensorId::Time => t("Время и дата"),
        SensorId::Pomodoro => t("Pomodoro: кольцо и время"),
        SensorId::Cpu => t("CPU: загрузка, °C, микро-график"),
        SensorId::Gpu => t("GPU: загрузка, °C, видеопамять"),
        SensorId::Ram => t("RAM: занято / всего + давление памяти"),
        SensorId::Power => t("Питание: общее потребление, Вт"),
        SensorId::Net => t("Сеть: приём / отдача"),
        SensorId::Disk => t("Диск: чтение / запись"),
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(t(title)).size(14.0).strong());
    ui.add_space(2.0);
}

fn hint(ui: &mut Ui, m3: &M3, text: &str) {
    ui.label(RichText::new(t(text)).size(12.0).color(m3.on_surface_variant));
}

/// Live Preview: сцена капсулы с живыми данными на полосе цвета панели задач.
fn preview(ui: &mut Ui, app: &App) {
    let tb = crate::taskbar::state();
    let scene = app.capsule_scene(ui.ctx(), &tb);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, scene.size.y + 20.0), Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(10), theme::taskbar_backdrop(tb.light, tb.accent));
    // капсула по центру; если она шире окна — прижата к левому краю, чтобы начало было видно
    let x = rect.min.x + ((w - scene.size.x) / 2.0).max(8.0);
    let offset = vec2(x, rect.min.y + 10.0);
    p.extend(scene.shapes.into_iter().map(|mut s| {
        s.translate(offset);
        s
    }));
}

fn taskbar_tab(ui: &mut Ui, app: &mut App, m3: &M3) {
    preview(ui, app);
    hint(ui, m3, "Так капсула выглядит в панели задач — с текущими данными.");
    let tb = &mut app.cfg.taskbar;
    section(ui, "Капсула");
    ui.checkbox(&mut tb.enabled, t("Показывать капсулу в панели задач"));
    ui.horizontal(|ui| {
        ui.label(t("Место"));
        for (id, label) in [("auto", "Авто"), ("left", "Слева"), ("tray", "У трея")] {
            ui.selectable_value(&mut tb.position, id.to_string(), t(label));
        }
    });
    hint(ui, m3, "Авто: у левого края, когда значки Windows 11 по центру, иначе перед треем.");
    ui.add(egui::Slider::new(&mut tb.offset, 0.0..=64.0).step_by(1.0).text(t("Отступ, px")));

    section(ui, "Плавающая капсула");
    let f = &mut app.cfg.floating;
    ui.checkbox(&mut f.enabled, t("Капсула поверх всех окон"));
    hint(ui, m3, "Отдельная капсула с теми же блоками поверх всех окон, кроме полноэкранных игр. Перетащите её мышью куда удобно; щелчок по блоку — карточка.");
    ui.add_enabled(f.enabled, egui::Slider::new(&mut f.opacity, 30.0..=100.0).step_by(1.0).text(t("Непрозрачность подложки, %")));
    if ui.add_enabled(f.enabled && f.x.is_some(), egui::Button::new(t("Вернуть в правый верхний угол"))).clicked() {
        f.x = None;
        f.y = None;
    }
    let tb = &mut app.cfg.taskbar;

    section(ui, "Блоки ленты");
    hint(ui, m3, "Порядок — стрелками. Блоки без данных (нет видеокарты, нет датчиков мощности) скрываются сами.");
    let n = tb.sensors.len();
    let mut swap = None;
    for i in 0..n {
        ui.horizontal(|ui| {
            if ui.add_enabled(i > 0, egui::Button::new("▲").small()).clicked() {
                swap = Some((i, i - 1));
            }
            if ui.add_enabled(i + 1 < n, egui::Button::new("▼").small()).clicked() {
                swap = Some((i, i + 1));
            }
            let id = tb.sensors[i].id;
            ui.checkbox(&mut tb.sensors[i].visible, sensor_label(id));
        });
    }
    if let Some((a, b)) = swap {
        tb.sensors.swap(a, b);
    }

    section(ui, "Время");
    ui.checkbox(&mut tb.show_date, t("Дата"));
    ui.checkbox(&mut tb.show_seconds, t("Секунды"));
    ui.checkbox(&mut tb.hour12, t("12-часовой формат"));
    hint(ui, m3, "Главный пояс и список поясов — в планировщике, вкладка «Часовые пояса».");

    section(ui, "Датчики");
    ui.checkbox(&mut tb.show_temps, t("Температуры"));
    ui.horizontal(|ui| {
        ui.label(t("Микро-график CPU"));
        for (id, label) in [("breakdown", "Раскладка"), ("spark", "График"), ("none", "Нет")] {
            ui.selectable_value(&mut tb.cpu_graph, id.to_string(), t(label));
        }
    });
    let th = &mut app.cfg.thresholds;
    ui.add(egui::Slider::new(&mut th.temp_warn, 50.0..=95.0).step_by(1.0).text(t("Жёлтый с, °C")));
    ui.add(egui::Slider::new(&mut th.temp_crit, 60.0..=110.0).step_by(1.0).text(t("Красный с, °C")));
    if th.temp_crit < th.temp_warn {
        th.temp_crit = th.temp_warn;
    }

    let tb = &mut app.cfg.taskbar;
    section(ui, "Разделители");
    ui.checkbox(&mut tb.dividers, t("Линии между блоками"));
    ui.add_enabled(tb.dividers, egui::Checkbox::new(&mut tb.edge_dividers, t("И по внешним краям капсулы")));
    ui.add_enabled(tb.dividers, egui::Slider::new(&mut tb.divider_opacity, 10.0..=60.0).step_by(1.0).text(t("Непрозрачность, %")));
    ui.add_enabled(tb.dividers, egui::Slider::new(&mut tb.divider_length, 30.0..=100.0).step_by(1.0).text(t("Длина, % высоты")));
}

/// Строка источника: слово состояния, одна строка о том, что это даёт, и что делать.
fn source_row(ui: &mut Ui, m3: &M3, title: &str, ok: Option<bool>, works: &str, missing: &str) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(t(title)).strong());
        let (word, color) = match ok {
            Some(true) => (t("работает"), m3.good),
            Some(false) => (t("нужно действие"), m3.warn),
            None => ("…".to_string(), m3.on_surface_variant),
        };
        ui.label(RichText::new(word).color(color));
    });
    hint(ui, m3, if ok == Some(false) { missing } else { works });
}

fn sources_tab(ui: &mut Ui, app: &App, m3: &M3) {
    let (m, _) = app.snapshot();
    let s = m.as_ref().map(|m| &m.sensors);
    hint(ui, m3, "Загрузка процессора и видеокарты, память, диск и сеть читаются из самой Windows и работают всегда. Ниже — источники, от которых зависят остальные показания.");
    // Основной источник — LibreHardwareMonitor (бесплатный, открытый); AIDA64 — запасной, для тех, у кого она уже есть.
    let works = match s {
        Some(s) if s.lhm_wmi && s.aida => "Температура и мощность процессора приходят из LibreHardwareMonitor; чего в нём нет, дополняет AIDA64.",
        Some(s) if s.aida && !s.lhm_wmi => "Температура и мощность процессора приходят из AIDA64. Бесплатная замена — LibreHardwareMonitor: если запустить его, данные будут браться из него.",
        _ => "Температура и мощность процессора приходят из LibreHardwareMonitor.",
    };
    source_row(ui, m3, "Датчики процессора", s.map(|s| s.lhm), works, "Температура и мощность процессора и блок питания скрыты: Windows их не отдаёт. Нужна программа с драйвером датчиков — LibreHardwareMonitor.");
    if s.is_some_and(|s| !s.lhm_wmi) {
        ui.horizontal(|ui| {
            if ui.button(t("Скачать LibreHardwareMonitor")).on_hover_text(crate::platform::LHM_URL).clicked() {
                crate::platform::open_url(crate::platform::LHM_URL);
            }
            ui.label(RichText::new(t("бесплатная программа с открытым кодом")).size(12.0).color(m3.on_surface_variant));
        });
        hint(ui, m3, "Как подключить: скачайте архив с официальной страницы, распакуйте в любую папку и запустите LibreHardwareMonitor.exe от имени администратора. Чтобы он стартовал сам: Options → Run On Windows Startup и Start Minimized. Material HUD подхватит датчики сам за несколько секунд.");
    }
    let gpu = m.as_ref().and_then(|m| m.gpu.as_ref());
    match gpu {
        Some(g) if g.vendor == "NVIDIA" => source_row(ui, m3, "Видеокарта NVIDIA", s.map(|s| s.nvml), "Загрузка, температура, мощность, вентилятор и видеопамять — из драйвера NVIDIA (NVML).", "Драйвер NVIDIA не отдаёт данные (NVML не найден): загрузка и видеопамять берутся из счётчиков Windows, температура и мощность — из AIDA64 / LibreHardwareMonitor."),
        Some(g) => source_row(ui, m3, &format!("{} {}", t("Видеокарта"), g.vendor), Some(g.temp_c.is_some()), "Загрузка и видеопамять — из счётчиков Windows, температура и мощность — из AIDA64 / LibreHardwareMonitor.", "Загрузка и видеопамять есть (счётчики Windows). Для температуры и мощности запустите LibreHardwareMonitor или AIDA64."),
        None if m.is_some() => hint(ui, m3, "Видеокарта не найдена — блок GPU скрыт."),
        None => {}
    }
    source_row(ui, m3, "Права администратора", s.map(|s| s.elevated), "Приложение запущено от администратора.", "Без прав администратора не видна память защищённых процессов (dwm, csrss) и нельзя завершать чужие процессы. Всё остальное работает.");
}

fn look_tab(ui: &mut Ui, app: &mut App, m3: &M3) {
    section(ui, "Цвет Material You");
    hint(ui, m3, "Из одного цвета строится вся палитра карточек, монитора и планировщика. Текст капсулы следует теме панели задач Windows.");
    ui.horizontal(|ui| {
        for (name, hex) in SEEDS {
            let color = egui::Color32::from_hex(hex).unwrap_or(m3.primary);
            let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
            ui.painter().circle_filled(r.center(), 13.0, color);
            if app.cfg.theme.seed.eq_ignore_ascii_case(hex) {
                ui.painter().circle_stroke(r.center(), 16.0, egui::Stroke::new(2.0, m3.on_surface));
            }
            if resp.on_hover_text(name).clicked() {
                app.cfg.theme.seed = hex.to_string();
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Свой цвет, #RRGGBB"));
        ui.add(egui::TextEdit::singleline(&mut app.cfg.theme.seed).desired_width(90.0));
    });
    // образцы ролей — видно, что получится
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for c in [m3.primary, m3.tertiary, m3.secondary_container, m3.surface_container_high, m3.good, m3.warn, m3.bad] {
            let (r, _) = ui.allocate_exact_size(vec2(46.0, 22.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(6), c);
        }
    });
    section(ui, "Шрифт капсулы");
    ui.add(egui::Slider::new(&mut app.cfg.taskbar.font_size, 10.0..=18.0).step_by(0.5).text(t("Размер, px")));
    ui.horizontal(|ui| {
        ui.label(t("Семейство"));
        ui.add(egui::TextEdit::singleline(&mut app.cfg.taskbar.font).desired_width(180.0));
    });
    hint(ui, m3, "Любой шрифт, установленный в Windows; если такого нет — Segoe UI.");
}

fn planner_tab(ui: &mut Ui, app: &mut App, m3: &M3) {
    section(ui, "Напоминания");
    let n = &mut app.cfg.notifications;
    ui.checkbox(&mut n.enabled, t("Напоминать о задачах со временем"));
    ui.add_enabled(n.enabled, egui::Slider::new(&mut n.minutes_before, 0..=60).text(t("За сколько минут")));
    section(ui, "Pomodoro");
    let p = &mut app.cfg.pomodoro;
    for prof in &crate::pomodoro::PROFILES {
        ui.radio_value(&mut p.profile_id, prof.id.to_string(), format!("{} — {} / {} / {} {}", t(prof.name), prof.work, prof.short, prof.long, t("мин")));
    }
    ui.checkbox(&mut p.auto_start_breaks, t("Перерыв начинается сам"));
    ui.checkbox(&mut p.auto_start_work, t("Фокус после перерыва начинается сам"));
    ui.checkbox(&mut p.sound, t("Звук в конце фазы"));
    ui.add_space(8.0);
    if ui.button(t("Открыть планировщик")).clicked() {
        app.open_planner(None);
    }
    hint(ui, m3, "Задачи, календарь и часовые пояса — в окне планировщика.");
}

fn system_tab(ui: &mut Ui, app: &mut App, m3: &M3) {
    section(ui, "Язык интерфейса");
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.cfg.system.language, "ru".to_string(), "Русский");
        ui.selectable_value(&mut app.cfg.system.language, "en".to_string(), "English");
    });
    section(ui, "Запуск и опрос");
    let mut auto = crate::platform::autostart_enabled();
    if ui.checkbox(&mut auto, t("Автозапуск с Windows")).changed() {
        let _ = crate::platform::set_autostart(auto);
        app.sync_tray_autostart();
    }
    ui.add(egui::Slider::new(&mut app.cfg.system.interval_ms, 250..=5000).step_by(250.0).text(t("Период опроса датчиков, мс")));
    hint(ui, m3, "Чем реже опрос, тем меньше нагрузка от самого монитора.");

    section(ui, "Обновления");
    ui.checkbox(&mut app.cfg.system.updates.check, t("Проверять новые версии"));
    let st = update::state();
    let status = if st.checking {
        t("Проверяем…")
    } else if let Some(e) = &st.error {
        format!("{}: {e}", t("Не удалось проверить"))
    } else {
        match &st.latest {
            Some(v) if st.newer => format!("{} {v}", t("Доступна версия")),
            Some(_) => t("Установлена последняя версия"),
            None => t("Проверка ещё не выполнялась"),
        }
    };
    ui.label(format!("{} {} — {status}", t("Версия"), st.current));
    ui.horizontal(|ui| {
        if ui.add_enabled(!st.checking, egui::Button::new(t("Проверить сейчас"))).clicked() {
            app.check_update_now();
        }
        if st.newer && ui.button(t("Открыть страницу версии")).clicked() {
            crate::platform::open_url(st.url.as_deref().unwrap_or_default());
        }
    });
    if !app.cfg.system.updates.skipped.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}: {}", t("Пропущена версия"), app.cfg.system.updates.skipped)).color(m3.on_surface_variant));
            if ui.small_button(t("Вернуть")).clicked() {
                app.cfg.system.updates.skipped.clear();
            }
        });
    }
    hint(ui, m3, "Только уведомление: ничего не скачивается и не устанавливается. Запрос идёт на api.github.com, данные о вас не передаются.");

    section(ui, "Файлы");
    if ui.button(t("Открыть папку настроек")).clicked() {
        let _ = std::process::Command::new("explorer").arg(crate::config::data_dir()).spawn();
    }
}

pub fn show(ctx: &egui::Context, app: &mut App, open: &mut bool) {
    let builder = ViewportBuilder::default().with_title(t("Настройки Material HUD")).with_inner_size([860.0, 640.0]).with_min_inner_size([720.0, 480.0]);
    ctx.show_viewport_immediate(ViewportId::from_hash_of("settings"), builder, |ui, _class| {
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            *open = false;
        }
        let m3 = app.m3().clone();
        let mut tab = app.settings_tab.clone();
        if !TABS.contains(&tab.as_str()) {
            tab = "taskbar".into();
        }
        egui::Panel::left("settings-menu").exact_size(210.0).resizable(false).frame(egui::Frame::new().fill(m3.surface_container_low).inner_margin(8)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            for (id, label) in [("taskbar", "Панель задач"), ("sources", "Источники данных"), ("look", "Внешний вид"), ("planner", "Планировщик и Pomodoro"), ("system", "Система и обновления")] {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                let active = tab == id;
                let fg = if active {
                    ui.painter().rect_filled(rect, CornerRadius::same(10), m3.secondary_container);
                    m3.on_secondary_container
                } else {
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(10), alpha(m3.on_surface, 0.06));
                    }
                    m3.on_surface
                };
                ui.painter().text(pos2(rect.min.x + 12.0, rect.center().y), egui::Align2::LEFT_CENTER, t(label), egui::FontId::proportional(13.5), fg);
                if resp.clicked() {
                    tab = id.to_string();
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(RichText::new(format!("Material HUD {}", update::current())).size(11.5).color(m3.on_surface_variant));
                });
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(m3.surface).inner_margin(egui::Margin::symmetric(20, 12))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                match tab.as_str() {
                    "sources" => sources_tab(ui, app, &m3),
                    "look" => look_tab(ui, app, &m3),
                    "planner" => planner_tab(ui, app, &m3),
                    "system" => system_tab(ui, app, &m3),
                    _ => taskbar_tab(ui, app, &m3),
                }
                ui.add_space(12.0);
            });
        });
        app.settings_tab = tab;
    });
}

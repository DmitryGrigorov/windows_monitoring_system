//! Проверка окон на 4K с масштабом 250 % и 300 %: рабочая область — 1536 × 816 и 1280 × 672 точек.
//! Каждое окно и каждый его раздел рисуется в том размере, который окно получит на таком экране
//! (`app::fitted_window`), и в своём наименьшем размере, на настоящих шрифтах Windows. Проверяется, что
//! подписи и элементы не наезжают друг на друга и не уходят за край окна (вниз — только внутри прокрутки).
//! `MHUD_HIDPI_SHOTS=<папка>` — ещё и снимки PNG каждого случая для просмотра глазами.
use crate::app::App;
use crate::testkit;
use egui::{Rect, Vec2};
use egui_kittest::kittest::NodeT;
use egui_kittest::Harness;

/// (масштаб, рабочая область экрана 3840 × 2160 без панели задач 48 точек)
const SCREENS: [(f32, Vec2); 2] = [(2.5, Vec2::new(1536.0, 816.0)), (3.0, Vec2::new(1280.0, 672.0))];

/// Размер клиентской области окна на таком экране — та же формула, что у `fitted_window`.
fn fitted(want: Vec2, area: Vec2) -> Vec2 {
    want.min((area - egui::vec2(16.0, 40.0)).max(egui::vec2(320.0, 240.0))).round()
}

#[derive(Debug)]
struct Item {
    label: String,
    rect: Rect,
    /// видимая часть: прямоугольник виджета после обрезки прокруткой и окном (`WidgetRect::interact_rect`)
    clip: Rect,
    path: Vec<String>,
}

/// Подписанные элементы кадра с видимой частью. Прокрутку egui диктору не показывает, поэтому видимая
/// часть берётся из прямоугольников виджетов прошлого прохода; у подписей внутри виджета — его.
fn items(h: &Harness<'_, App>, screen: Rect) -> Vec<Item> {
    let ppp = h.ctx.pixels_per_point();
    let mut visible: std::collections::HashMap<u64, Rect> = Default::default();
    h.ctx.viewport_for(egui::ViewportId::ROOT, |v| {
        for (_, list) in v.prev_pass.widgets.layers() {
            for w in list {
                visible.insert(w.id.accesskit_id().0, w.interact_rect);
            }
        }
    });
    fn walk(n: egui_kittest::Node<'_>, ppp: f32, clip: Rect, visible: &std::collections::HashMap<u64, Rect>, path: &mut Vec<String>, out: &mut Vec<Item>) {
        let a = n.accesskit_node();
        // края для изменения размера встроенного в тест окна — не часть раскладки
        if a.is_hidden() || a.role() == egui::accesskit::Role::Splitter {
            return;
        }
        let id = a.locate().0;
        let rect = a.bounding_box().map(|b| Rect::from_min_max(egui::pos2(b.x0 as f32 / ppp, b.y0 as f32 / ppp), egui::pos2(b.x1 as f32 / ppp, b.y1 as f32 / ppp)));
        let clip = visible.get(&id.0).map(|v| v.intersect(clip)).unwrap_or(clip);
        path.push(format!("{}", id.0));
        let label = a.label().or_else(|| a.value()).unwrap_or_default();
        if let Some(r) = rect {
            if !label.trim().is_empty() && r.width() > 0.5 && r.height() > 0.5 {
                out.push(Item { label: format!("{:?} «{}»", a.role(), label.chars().take(40).collect::<String>()), rect: r, clip, path: path.clone() });
            }
        }
        for k in n.children() {
            walk(k, ppp, clip, visible, path, out);
        }
        path.pop();
    }
    let mut out = Vec::new();
    walk(h.root(), ppp, screen, &visible, &mut Vec::new(), &mut out);
    out
}

/// Ошибки раскладки одного кадра: подпись, обрезанная по ширине (вбок ничего не прокручивается), и
/// видимые части разных элементов, наезжающие друг на друга.
fn problems(h: &Harness<'_, App>, screen: Vec2) -> Vec<String> {
    let all = items(h, Rect::from_min_size(egui::Pos2::ZERO, screen));
    let mut out = Vec::new();
    let vis: Vec<(&Item, Rect)> = all.iter().map(|i| (i, i.rect.intersect(i.clip))).filter(|(_, v)| v.width() > 1.0 && v.height() > 1.0).collect();
    for (i, v) in &vis {
        // подпись видна частично по ширине, а по высоте целиком — её обрезал край, а не прокрутка
        let cut_x = i.rect.max.x > v.max.x + 1.5 || i.rect.min.x < v.min.x - 1.5;
        if cut_x && (v.height() + 1.5 >= i.rect.height()) {
            out.push(format!("обрезан по ширине: {} {:?} (видно {:?})", i.label, i.rect, v));
        }
    }
    for (n, (a, va)) in vis.iter().enumerate() {
        for (b, vb) in vis.iter().skip(n + 1) {
            // предок и потомок (подпись внутри кнопки) — не наезд
            if a.path.starts_with(&b.path) || b.path.starts_with(&a.path) {
                continue;
            }
            let x = va.intersect(*vb);
            if x.width() > 2.0 && x.height() > 2.0 {
                out.push(format!("наезд: {} {:?} и {} {:?}", a.label, a.rect, b.label, b.rect));
            }
        }
    }
    out
}

fn harness<'a>(app: App, size: Vec2, ppp: f32, ui: impl FnMut(&mut egui::Ui, &mut App) + 'a) -> Harness<'a, App> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(ppp)
        .with_max_steps(12)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| ctx.set_fonts(crate::fonts::build("Segoe UI")))
        .build_ui_state(ui, app);
    h.run();
    h.run();
    h
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    let Ok(dir) = std::env::var("MHUD_HIDPI_SHOTS") else { return };
    match h.render() {
        Ok(img) => {
            let _ = std::fs::create_dir_all(&dir);
            img.save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
        Err(e) => eprintln!("снимок {name}: {e}"),
    }
}

#[test]
fn taskbar_setup_layout() {
    let _l = crate::i18n::lock_lang("ru");
    for (name, width, scale) in [("first", 1280., 1.), ("compact", 780., 2.5)] {
        let mut app = testkit::app();
        let m = testkit::metrics();
        app.set_metrics(Some(m.clone()), testkit::history(&m, 5));
        app.open_settings(Some("taskbar"));
        let size = egui::vec2(width, 720.);
        crate::app::TEST_WORK_AREA.with(|a| a.set(Some(Rect::from_min_size(egui::Pos2::ZERO, size))));
        let mut h = harness(app, size, scale, |ui, app| {
            crate::theme::apply_settings_style(ui.ctx(), app.m3());
            crate::window::show(ui.ctx(), app, &mut true, false);
        });
        for state in ["off", "choose", "selected"] {
            if state == "choose" {
                testkit::click(&mut h, egui::Role::Switch, "Показывать капсулу в панели задач");
            } else if state == "selected" {
                testkit::click(&mut h, egui::Role::CheckBox, "CPU");
                testkit::click(&mut h, egui::Role::CheckBox, "Сеть");
            }
            let issues = problems(&h, size);
            shot(&mut h, &format!("taskbar-{name}-{state}"));
            assert!(issues.is_empty(), "{name} {state}: {issues:?}");
        }
        crate::app::TEST_WORK_AREA.with(|a| a.set(None));
    }
}

#[test]
fn comparison_and_health_layout() {
    use crate::metrics::health::{DiskHealth, Nvme};
    use crate::config::ClockZone;
    let _l = crate::i18n::lock_lang("ru");
    for tab in ["zones", "health"] {
        let mut app = testkit::app();
        let mut m = testkit::metrics();
        m.disk.disks[0].health = DiskHealth {
            windows: Some(0), firmware: "DEMO".into(),
            nvme: Some(Nvme {
                temp_c: Some(41), spare: Some(100), threshold: Some(10), used: 6,
                read_bytes: Some(44_000_000_000_000), written_bytes: Some(21_000_000_000_000),
                cycles: Some(520), hours: Some(1650), unsafe_shutdowns: Some(2), media_errors: Some(0),
                ..Default::default()
            }), ..Default::default()
        };
        m.disk.disks[1].health.windows = Some(0);
        m.disk.disks[1].health.temp_c = Some(34);
        m.disk.disks[1].health.hours = Some(6500);
        app.set_metrics(Some(m.clone()), testkit::history(&m, 5));
        app.cfg.clocks.zones = ["Europe/Moscow","Europe/Helsinki","America/New_York"].iter().map(|tz| ClockZone {
            id: tz.to_string(), time_zone: tz.to_string(), label: String::new(),
        }).collect();
        app.cfg.clocks.active_id = "Europe/Moscow".into();
        app.cfg.work_day.zone = "Europe/Moscow".into();
        if tab == "zones" { app.open_planner(Some(tab)); } else { app.open_monitor(Some(tab)); }
        let size = egui::vec2(1310.,850.);
        let mut h = harness(app, size, 1., |ui, app| {
            crate::theme::apply_settings_style(ui.ctx(), app.m3());
            crate::window::show(ui.ctx(), app, &mut true, false);
        });
        let issues = problems(&h,size);
        shot(&mut h, tab);
        assert!(issues.is_empty(), "{tab}: {issues:?}");
    }
}

/// Все случаи: окно × раздел × экран (и наименьший размер окна). Возвращает найденные ошибки.
fn run_all(lang: &str) -> Vec<String> {
    let _l = crate::i18n::lock_lang(lang);
    let mut report = Vec::new();
    let m = testkit::metrics();
    type Show = fn(&egui::Context, &mut App, &mut bool);
    let windows: [(&str, Show, Vec2, Vec2, &[&str]); 3] = [
        ("settings", crate::settings::show, crate::window::SIZE, crate::window::MIN_SIZE, &crate::settings::TABS),
        ("monitor", crate::monitor::show, crate::window::SIZE, crate::window::MIN_SIZE, &crate::monitor::TABS),
        ("planner", crate::planner::show, crate::window::SIZE, crate::window::MIN_SIZE, &crate::planner::TABS),
    ];
    for (name, show, want, min, tabs) in windows {
        for (ppp, area) in SCREENS {
            // «fit» — окно, каким оно откроется; «min» — сжатое пользователем до своего наименьшего размера
            let sizes = [("fit", area), ("min", (min + egui::vec2(16.0, 40.0)).min(area))];
            for (kind, screen) in sizes {
                crate::app::TEST_WORK_AREA.with(|a| a.set(Some(Rect::from_min_size(egui::Pos2::ZERO, screen))));
                let size = fitted(want, screen);
                for tab in tabs {
                    let mut app = testkit::app();
                    app.cfg.system.language = lang.into();
                    match name {
                        "settings" => app.settings_tab = tab.to_string(),
                        "monitor" => app.cfg.monitor.tab = tab.to_string(),
                        _ => app.cfg.planner_tab = tab.to_string(),
                    }
                    app.set_metrics(Some(m.clone()), testkit::history(&m, 120));
                    {
                        let mut s = app.procman().lock().unwrap();
                        s.seq += 1;
                        s.list = crate::procman::demo_list(5);
                    }
                    let mut h = harness(app, area, ppp, move |ui, app| {
                        let mut open = true;
                        show(ui.ctx(), app, &mut open);
                    });
                    let case = format!("{lang} {name}/{tab} {:.0}% {kind} {}×{}", ppp * 100.0, size.x, size.y);
                    for p in problems(&h, area) {
                        report.push(format!("{case}: {p}"));
                    }
                    shot(&mut h, &format!("{lang}-{name}-{tab}-{:.0}-{kind}", ppp * 100.0));
                }
            }
        }
    }
    report
}

#[test]
fn windows_fit_4k_at_250_and_300_percent() {
    let mut report = run_all("ru");
    report.extend(run_all("en"));
    if !report.is_empty() {
        panic!("{} ошибок раскладки:\n{}", report.len(), report.join("\n"));
    }
}

#[test]
fn fitted_window_size_fits_the_screen() {
    for (_, area) in SCREENS {
        for want in [egui::vec2(960.0, 700.0), egui::vec2(1280.0, 800.0), egui::vec2(920.0, 660.0)] {
            let s = fitted(want, area);
            assert!(s.x + 16.0 <= area.x && s.y + 40.0 <= area.y, "{s:?} на {area:?}");
        }
    }
}

/// Плавающая капсула, сохранённая при 100 % у правого края 2560-точечного экрана, после перехода на
/// 4K 300 % (экран 1280 точек) остаётся на экране, а не «пропадает» за правым краем.
#[test]
fn floating_capsule_stays_on_a_smaller_screen() {
    let size = egui::vec2(420.0, 64.0);
    let m = 10.0;
    let screen = [Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 672.0))];
    for saved in [egui::pos2(2300.0, 16.0), egui::pos2(2300.0, 1300.0), egui::pos2(-900.0, -400.0), egui::pos2(5000.0, 5000.0)] {
        let p = crate::app::keep_on_screen(saved, size, m, &screen);
        let pill = Rect::from_min_size(p + egui::vec2(m, m), size - egui::vec2(m, m) * 2.0);
        assert!(screen[0].contains_rect(pill), "{saved:?} → {pill:?}");
    }
    // уже на экране — не двигается
    assert_eq!(crate::app::keep_on_screen(egui::pos2(300.0, 200.0), size, m, &screen), egui::pos2(300.0, 200.0));
    // второй монитор справа: капсула на нём остаётся там
    let two = [screen[0], Rect::from_min_size(egui::pos2(1280.0, 0.0), egui::vec2(1536.0, 816.0))];
    assert_eq!(crate::app::keep_on_screen(egui::pos2(2000.0, 300.0), size, m, &two), egui::pos2(2000.0, 300.0));
    // мониторов не знаем — место как есть
    assert_eq!(crate::app::keep_on_screen(egui::pos2(2300.0, 16.0), size, m, &[]), egui::pos2(2300.0, 16.0));
}

/// Темы оформления: каждая палитра в светлом и тёмном режиме (на светлой и тёмной панели задач) — без
/// наездов и обрезанных подписей. `MHUD_THEME_SHOTS=<папка>` — ещё и PNG окон.
#[test]
fn every_theme_lays_out() {
    // порядок как у остальных тестов: сначала панель задач, потом язык — иначе взаимоблокировка
    let _t = crate::taskbar::test_hooks::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _l = crate::i18n::lock_lang("ru");
    let m = testkit::metrics();
    let area = egui::vec2(1280.0, 800.0);
    let mut report = vec![];
    type Show = fn(&egui::Context, &mut App, &mut bool);
    let pages: [(&str, &str, Show); 5] = [
        ("settings", "look", crate::settings::show),
        ("settings", "floating", crate::settings::show),
        ("planner", "calendar", crate::planner::show),
        ("monitor", "cpu", crate::monitor::show),
        ("monitor", "ram", crate::monitor::show),
    ];
    for palette in ["material", "graphite", "contrast", "custom"] {
        for light in [true, false] {
            crate::taskbar::test_hooks::set_state(crate::taskbar::TaskbarState { light, thickness: 48.0, ..Default::default() });
            for (window, tab, show) in pages {
                // свою палитру хватит снять один раз — её режим задаёт фон
                if palette == "custom" && light {
                    continue;
                }
                let mut app = testkit::app();
                app.cfg.theme.palette = palette.into();
                app.cfg.theme.mode = if light { "light" } else { "dark" }.into();
                app.cfg.floating.enabled = true;
                app.cfg.floating.opacity = 60.0;
                match window {
                    "settings" => app.settings_tab = tab.into(),
                    "monitor" => app.cfg.monitor.tab = tab.into(),
                    _ => app.cfg.planner_tab = tab.into(),
                }
                app.m3 = crate::theme::M3::themed(&app.cfg.theme, crate::theme::dark_mode(&app.cfg.theme, light));
                app.set_metrics(Some(m.clone()), testkit::history(&m, 120));
                let mut h = harness(app, area, 1.0, move |ui, app| {
                    crate::theme::apply_settings_style(ui.ctx(), &app.m3);
                    let mut open = true;
                    show(ui.ctx(), app, &mut open);
                });
                let case = format!("{palette} {} {window}/{tab}", if light { "light" } else { "dark" });
                for p in problems(&h, area) {
                    report.push(format!("{case}: {p}"));
                }
                if let Ok(dir) = std::env::var("MHUD_THEME_SHOTS") {
                    if let Ok(img) = h.render() {
                        let _ = std::fs::create_dir_all(&dir);
                        img.save(std::path::Path::new(&dir).join(format!("{}.png", case.replace([' ', '/'], "-")))).unwrap();
                    }
                }
            }
        }
    }
    crate::taskbar::test_hooks::set_state(crate::taskbar::TaskbarState::default());
    assert!(report.is_empty(), "{} ошибок:\n{}", report.len(), report.join("\n"));
}

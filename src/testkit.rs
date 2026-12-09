//! Общий стенд для тестов окон: `App` без системы (`App::for_test`) в `egui_kittest::Harness`.
//! Виджеты ищутся по подписи, как их видит экранный диктор.
use crate::app::{App, History};
use crate::config::AppConfig;
use crate::metrics::model::{CoreLoad, GpuMetrics, Metrics};
use egui_kittest::kittest::Queryable;
use egui::Role;
use egui_kittest::Harness;


pub fn harness<'a>(app: App, ui: impl FnMut(&mut egui::Ui, &mut App) + 'a) -> Harness<'a, App> {
    Harness::builder()
        .with_size([1280.0, 1000.0])
        .with_max_steps(8)
        // значки Segoe Fluent во встроенном шрифте egui не нарисовать — это не ошибка теста
        .allow_missing_glyphs()
        .with_context_setup(|ctx| ctx.set_fonts(crate::fonts::test_definitions()))
        .build_ui_state(ui, app)
}

pub fn app() -> App {
    let mut cfg = AppConfig::default();
    cfg.system.language = "ru".into();
    App::for_test(cfg)
}

/// Машина «как у автора»: 16 ядер, NVIDIA, датчики есть.
pub fn metrics() -> Metrics {
    let mut m = Metrics::default();
    m.ts = 1;
    m.cpu.name = "AMD Ryzen 9 7950X 16-Core Processor".into();
    m.cpu.usage = 37.0;
    m.cpu.per_core = (0..16).map(|i| i as f32 * 5.0).collect();
    m.cpu.breakdown = m.cpu.per_core.iter().map(|v| CoreLoad { user: v * 0.6, kernel: v * 0.3, io: v * 0.05, low: v * 0.05, total: *v }).collect();
    m.cpu.total_breakdown = CoreLoad { user: 20.0, kernel: 10.0, io: 4.0, low: 3.0, total: 37.0 };
    m.cpu.temp_c = Some(61.0);
    m.cpu.freq_mhz = Some(4700.0);
    m.cpu.power_w = Some(88.0);
    m.cpu.processes = 312;
    m.cpu.threads = 4100;
    m.cpu.load_avg = [3.1, 2.5, 2.0];
    m.cpu.uptime_secs = 3 * 86400 + 5000;
    m.gpu = Some(GpuMetrics { name: "NVIDIA GeForce RTX 4090".into(), vendor: "NVIDIA".into(), usage: 12.0, temp_c: Some(45.0), hotspot_c: Some(55.0), fan_rpm: Some(0.0), fan_pct: Some(0.0), power_w: Some(60.0), power_limit_w: Some(450.0), vram_used: 3 << 30, vram_total: 24 << 30, core_clock_mhz: Some(2520.0), mem_clock_mhz: Some(10500.0), engines: vec![("3D".into(), 12.0), ("Copy".into(), 3.0), ("Video Encode".into(), 0.0), ("Video Decode".into(), 5.0)], shared_used: 200 << 20, shared_total: 32 << 30, driver_version: "32.0.16.1656".into(), driver_date: "2026-08-20".into() });
    m.cpu.handles = 165_000;
    m.cpu.info = crate::metrics::model::CpuInfo { base_mhz: Some(4500.0), sockets: 1, cores: 16, logical: 32, virtualization: Some(true), l1: 1 << 20, l2: 16 << 20, l3: 64 << 20 };
    m.memory.paged_pool = 1 << 30;
    m.memory.nonpaged_pool = 700 << 20;
    m.memory.info = crate::metrics::model::MemInfo { kind: "DDR5".into(), speed_mts: Some(6000), slots_used: 2, slots_total: Some(4), form_factor: "DIMM".into(), installed: 64 << 30, reserved: 90 << 20 };
    m.disk.disks = vec![
        crate::metrics::model::DiskDevice { index: 0, letters: "C:".into(), model: "Samsung SSD 990 PRO 2TB".into(), kind: "SSD (NVMe)".into(), capacity: 2_000_000_000_000, formatted: 1_999_000_000_000, system: true, pagefile: true, active_pct: 7.0, response_ms: 0.3, read_bps: 1.1e8, write_bps: 3.0e6 },
        crate::metrics::model::DiskDevice { index: 1, letters: "D:".into(), model: "WD Blue 4TB".into(), kind: "HDD (SATA)".into(), capacity: 4_000_000_000_000, formatted: 3_999_000_000_000, system: false, pagefile: false, active_pct: 1.0, response_ms: 6.5, read_bps: 1.0e7, write_bps: 1.0e6 },
    ];
    m.net.adapters = vec![
        crate::metrics::model::NetAdapter { name: "Ethernet".into(), description: "Intel(R) Ethernet Controller I226-V".into(), kind: "Ethernet".into(), rx_bps: 2.4e6, tx_bps: 2.9e5, ipv4: vec!["192.168.1.20".into()], ipv6: vec!["fe80::1%7".into()], dns_suffix: "lan".into(), ssid: None, signal_pct: None, link_mbps: Some(2500), location_needed: false },
        crate::metrics::model::NetAdapter { name: "Wi-Fi".into(), description: "Intel(R) Wi-Fi 7 BE200".into(), kind: "Wi-Fi".into(), rx_bps: 1.0e5, tx_bps: 1.0e4, ipv4: vec!["192.168.1.21".into()], ipv6: vec![], dns_suffix: "lan".into(), ssid: Some("Home".into()), signal_pct: Some(80), link_mbps: Some(2882), location_needed: false },
    ];
    m.memory.total = 64 << 30;
    m.memory.in_use = 21 << 30;
    m.memory.available = 43 << 30;
    m.memory.apps = 18 << 30;
    m.memory.compressed = 1 << 30;
    m.memory.cached = 30 << 30;
    m.memory.free = 13 << 30;
    m.memory.commit_used = 30 << 30;
    m.memory.commit_limit = 80 << 30;
    m.memory.pagefile_total = 16 << 30;
    m.memory.pagefile_used = 1 << 30;
    m.memory.pressure = 30.0;
    m.memory.pressure_level = "normal";
    m.net.rx_bps = 2.5e6;
    m.net.tx_bps = 3.0e5;
    m.disk.read_bps = 1.2e8;
    m.disk.write_bps = 4.0e6;
    m.disk.temp_c = Some(41.0);
    m.power.system_w = Some(148.0);
    m.sensors = crate::metrics::model::SensorStatus { lhm: true, lhm_wmi: false, aida: true, builtin: false, pawnio: "missing".into(), nvml: true, elevated: false };
    m
}

pub fn history(m: &Metrics, n: usize) -> History {
    let mut h = History::default();
    for i in 0..n {
        let mut x = m.clone();
        x.cpu.usage = (i * 7 % 100) as f32;
        x.memory.pressure_level = ["normal", "warn", "critical"][i % 3];
        h.add_for_test(&x);
    }
    h
}

/// Пользователь закрывает окно (крестик). Встроенные окна-спутники читают ввод корневого окна.
pub fn request_close(h: &mut Harness<'_, App>) {
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
}

/// Есть ли на экране элемент с такой подписью.
pub fn has(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

pub fn has_text(h: &Harness<'_, App>, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

/// Щелчок по первому элементу с такой подписью и роль (кнопка, переключатель, вкладка…).
/// Элемент сначала прокручивается в видимую часть окна: щелчок идёт по его середине.
pub fn click(h: &mut Harness<'_, App>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(role, label).click();
    h.run();
}

pub fn click_label(h: &mut Harness<'_, App>, label: &str) {
    h.get_all_by_label(label).next().unwrap_or_else(|| panic!("нет «{label}»")).scroll_to_me();
    h.run();
    h.get_all_by_label(label).next().unwrap_or_else(|| panic!("нет «{label}»")).click();
    h.run();
}

/// Щелчок по `n`-му элементу с такой ролью и подписью.
pub fn click_nth(h: &mut Harness<'_, App>, role: Role, label: &str, n: usize) {
    h.get_all_by_role_and_label(role, label).nth(n).unwrap_or_else(|| panic!("нет «{label}» №{n}")).scroll_to_me();
    h.run();
    h.get_all_by_role_and_label(role, label).nth(n).unwrap().click();
    h.run();
}

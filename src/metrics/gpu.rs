//! GPU metrics.
//!
//! * NVIDIA — NVML (`nvml.dll` ships with the driver, loaded at runtime):
//!   load, clocks, temperature, fan %, board power, VRAM.
//! * AMD / Intel / anything WDDM — DXGI for name + VRAM size and the PDH
//!   "GPU Engine" / "GPU Adapter Memory" counters (same source as Task
//!   Manager) for load and VRAM usage. Temperatures/power come from LHM.

use super::lhm::LhmReadings;
use super::model::GpuMetrics;
use super::pdh::Pdh;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;
use std::collections::HashMap;
use windows::Win32::Graphics::Dxgi::*;

struct DxgiAdapter {
    name: String,
    vendor: String,
    vram_total: u64,
    shared_total: u64,
    luid: String,
    driver_version: String,
    driver_date: String,
}

/// Версия и дата драйвера из раздела класса видеоадаптеров по названию устройства.
fn driver_of(name: &str) -> (String, String) {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let Ok(class) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}") else {
        return Default::default();
    };
    for sub in class.enum_keys().flatten() {
        let Ok(k) = class.open_subkey(&sub) else { continue };
        if k.get_value::<String, _>("DriverDesc").map(|d| d.trim() == name.trim()).unwrap_or(false) {
            return (k.get_value("DriverVersion").unwrap_or_default(), k.get_value::<String, _>("DriverDate").map(|d| driver_date(&d)).unwrap_or_default());
        }
    }
    Default::default()
}

/// «8-20-2026» (м-д-г в реестре) → «2026-08-20».
pub fn driver_date(s: &str) -> String {
    let p: Vec<&str> = s.trim().split(['-', '/']).collect();
    match p.as_slice() {
        [m, d, y] if y.len() == 4 => format!("{y}-{:0>2}-{:0>2}", m, d),
        _ => s.trim().to_string(),
    }
}

/// Название движка, как в Диспетчере задач: engtype_VideoDecode → «Video Decode».
pub fn engine_name(engtype: &str) -> String {
    match engtype.to_ascii_lowercase().as_str() {
        "3d" => "3D".into(),
        "copy" => "Copy".into(),
        "videoencode" => "Video Encode".into(),
        "videodecode" => "Video Decode".into(),
        "videoprocessing" => "Video Processing".into(),
        _ => engtype.replace('_', " "),
    }
}

/// Загрузка по типам движков: каждый движок — сумма по процессам, тип — самый занятый его движок.
/// Порядок — как у Диспетчера задач: 3D, Copy, Video Encode, Video Decode, остальные по имени.
pub fn engines(samples: &[(String, f64)], luid: &str) -> Vec<(String, f32)> {
    let mut per_engine: HashMap<String, (String, f64)> = HashMap::new();
    for (inst, v) in samples {
        let low = inst.to_ascii_lowercase();
        if !low.contains(luid) {
            continue;
        }
        let (Some(eng), Some(t)) = (low.find("_eng_"), inst.find("engtype_")) else { continue };
        let key = low[eng..].to_string();
        let e = per_engine.entry(key).or_insert_with(|| (inst[t + 8..].to_string(), 0.0));
        e.1 += v;
    }
    let mut per_type: HashMap<String, f64> = HashMap::new();
    for (t, v) in per_engine.into_values() {
        let e = per_type.entry(engine_name(&t)).or_default();
        *e = e.max(v);
    }
    let order = |n: &str| ["3D", "Copy", "Video Encode", "Video Decode"].iter().position(|x| *x == n).unwrap_or(9);
    let mut out: Vec<(String, f32)> = per_type.into_iter().map(|(k, v)| (k, v.min(100.0) as f32)).collect();
    out.sort_by(|a, b| (order(&a.0), a.0.clone()).cmp(&(order(&b.0), b.0.clone())));
    out
}

pub struct GpuCollector {
    nvml: Option<Nvml>,
    adapter: Option<DxgiAdapter>,
}

fn vendor_name(id: u32) -> &'static str {
    match id {
        0x10DE => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        _ => "GPU",
    }
}

/// Picks the discrete adapter with the most dedicated memory.
fn primary_adapter() -> Option<DxgiAdapter> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut best: Option<DxgiAdapter> = None;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
            let name = String::from_utf16_lossy(&desc.Description[..len]);
            let vram = desc.DedicatedVideoMemory as u64;
            let luid = format!("luid_0x{:08x}_0x{:08x}", desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart);
            if best.as_ref().map(|b| vram > b.vram_total).unwrap_or(true) {
                best = Some(DxgiAdapter { name, vendor: vendor_name(desc.VendorId).into(), vram_total: vram, shared_total: desc.SharedSystemMemory as u64, luid, driver_version: String::new(), driver_date: String::new() });
            }
        }
        best.map(|mut b| {
            (b.driver_version, b.driver_date) = driver_of(&b.name);
            b
        })
    }
}

impl GpuCollector {
    pub fn new(pdh: &mut Pdh) -> Self {
        let nvml = Nvml::init().ok().filter(|n| n.device_count().map(|c| c > 0).unwrap_or(false));
        pdh.add("gpu_engine", "\\GPU Engine(*)\\Utilization Percentage");
        pdh.add("gpu_mem", "\\GPU Adapter Memory(*)\\Dedicated Usage");
        pdh.add("gpu_shared", "\\GPU Adapter Memory(*)\\Shared Usage");
        Self { nvml, adapter: primary_adapter() }
    }

    pub fn has_nvml(&self) -> bool {
        self.nvml.is_some()
    }

    pub fn collect(&self, pdh: &Pdh, lhm: &LhmReadings) -> Option<GpuMetrics> {
        let mut m = if let Some(nvml) = &self.nvml {
            let d = nvml.device_by_index(0).ok()?;
            let mem = d.memory_info().ok();
            GpuMetrics {
                name: d.name().unwrap_or_else(|_| "NVIDIA GPU".into()),
                vendor: "NVIDIA".into(),
                usage: d.utilization_rates().map(|u| u.gpu as f32).unwrap_or(0.0),
                core_clock_mhz: d.clock_info(Clock::Graphics).ok().map(|v| v as f32),
                mem_clock_mhz: d.clock_info(Clock::Memory).ok().map(|v| v as f32),
                temp_c: d.temperature(TemperatureSensor::Gpu).ok().map(|v| v as f32),
                hotspot_c: None,
                fan_pct: d.fan_speed(0).ok().map(|v| v as f32),
                fan_rpm: None,
                power_w: d.power_usage().ok().map(|mw| mw as f32 / 1000.0),
                power_limit_w: d.enforced_power_limit().ok().map(|mw| mw as f32 / 1000.0),
                vram_used: mem.as_ref().map(|m| m.used).unwrap_or(0),
                vram_total: mem.as_ref().map(|m| m.total).unwrap_or(0),
                ..Default::default()
            }
        } else {
            let a = self.adapter.as_ref()?;
            let luid = a.luid.to_ascii_lowercase();
            // Task Manager semantics: sum each engine over all processes,
            // the adapter load is the busiest engine.
            let mut per_engine: HashMap<String, f64> = HashMap::new();
            for (inst, v) in pdh.get_array("gpu_engine") {
                let inst = inst.to_ascii_lowercase();
                if !inst.contains(&luid) {
                    continue;
                }
                if let Some(pos) = inst.find("_eng_") {
                    let key = inst[pos..].to_string();
                    *per_engine.entry(key).or_default() += v;
                }
            }
            let usage = per_engine.values().cloned().fold(0.0, f64::max).min(100.0) as f32;
            let vram_used = pdh
                .get_array("gpu_mem")
                .into_iter()
                .filter(|(n, _)| n.to_ascii_lowercase().contains(&luid))
                .map(|(_, v)| v as u64)
                .max()
                .unwrap_or(0);
            GpuMetrics {
                name: a.name.clone(),
                vendor: a.vendor.clone(),
                usage,
                vram_used,
                vram_total: a.vram_total,
                ..Default::default()
            }
        };
        // Движки, общая память и драйвер — у любого производителя, по LUID адаптера DXGI.
        if let Some(a) = &self.adapter {
            let luid = a.luid.to_ascii_lowercase();
            m.engines = engines(&pdh.get_array("gpu_engine"), &luid);
            m.shared_used = pdh.get_array("gpu_shared").into_iter().filter(|(n, _)| n.to_ascii_lowercase().contains(&luid)).map(|(_, v)| v as u64).max().unwrap_or(0);
            m.shared_total = a.shared_total;
            m.driver_version = a.driver_version.clone();
            m.driver_date = a.driver_date.clone();
        }
        // Fill gaps from LibreHardwareMonitor when available.
        m.temp_c = m.temp_c.or(lhm.gpu_temp);
        m.hotspot_c = lhm.gpu_hotspot;
        m.fan_rpm = lhm.gpu_fan_rpm;
        m.power_w = m.power_w.or(lhm.gpu_power);
        m.core_clock_mhz = m.core_clock_mhz.or(lhm.gpu_core_clock);
        Some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_and_driver_date() {
        let l = "luid_0x00000000_0x0000d1a2";
        let s = |p: u32, e: u32, t: &str, v: f64| (format!("pid_{p}_{l}_phys_0_eng_{e}_engtype_{t}"), v);
        let samples = vec![s(1, 0, "3D", 10.0), s(2, 0, "3D", 15.0), s(1, 1, "3D", 40.0), s(3, 5, "Copy", 2.0), s(3, 9, "VideoDecode", 7.0), s(4, 7, "Compute_0", 1.0), ("pid_9_luid_0x1_0x2_phys_0_eng_0_engtype_3D".into(), 99.0)];
        let e = engines(&samples, l);
        assert_eq!(e, vec![("3D".into(), 40.0), ("Copy".into(), 2.0), ("Video Decode".into(), 7.0), ("Compute 0".into(), 1.0)]);
        assert_eq!(driver_date("8-20-2026"), "2026-08-20");
        assert_eq!(driver_date("1-2-2025"), "2025-01-02");
        assert_eq!(driver_date("странно"), "странно");
    }

    #[test]
    fn vendors() {
        assert_eq!(vendor_name(0x10DE), "NVIDIA");
        assert_eq!(vendor_name(0x1002), "AMD");
        assert_eq!(vendor_name(0x1022), "AMD");
        assert_eq!(vendor_name(0x8086), "Intel");
        assert_eq!(vendor_name(0x1234), "GPU");
    }

    /// Путь без NVML (AMD / Intel): DXGI + счётчики PDH; на этой машине — на её же видеокарте.
    #[test]
    fn dxgi_path_without_nvml() {
        let mut pdh = Pdh::new().unwrap();
        let mut g = GpuCollector::new(&mut pdh);
        g.nvml = None;
        pdh.collect();
        std::thread::sleep(std::time::Duration::from_millis(200));
        pdh.collect();
        let lhm = LhmReadings { gpu_temp: Some(50.0), gpu_power: Some(70.0), ..Default::default() };
        if let Some(m) = g.collect(&pdh, &lhm) {
            assert!(!m.name.is_empty() && (0.0..=100.0).contains(&m.usage));
            assert_eq!(m.temp_c, Some(50.0));
        }
        g.adapter = None;
        assert!(g.collect(&pdh, &lhm).is_none(), "видеокарты нет");
    }
}

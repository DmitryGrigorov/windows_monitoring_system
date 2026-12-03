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
    luid: String,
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
                best = Some(DxgiAdapter { name, vendor: vendor_name(desc.VendorId).into(), vram_total: vram, luid });
            }
        }
        best
    }
}

impl GpuCollector {
    pub fn new(pdh: &mut Pdh) -> Self {
        let nvml = Nvml::init().ok().filter(|n| n.device_count().map(|c| c > 0).unwrap_or(false));
        pdh.add("gpu_engine", "\\GPU Engine(*)\\Utilization Percentage");
        pdh.add("gpu_mem", "\\GPU Adapter Memory(*)\\Dedicated Usage");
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

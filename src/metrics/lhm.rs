//! Optional ring-0 sensors (CPU temperature/power, GPU hot spot, fan RPM,
//! NVMe temperature, battery rate) via the WMI namespace published by a
//! running LibreHardwareMonitor (or legacy OpenHardwareMonitor).
//!
//! Reading MSR / SMBus registers needs a kernel driver. Instead of shipping
//! our own driver we reuse LHM's (WinRing0/PawnIO), which the user already
//! trusts. If LHM isn't running every value is simply `None`.

use serde::Deserialize;
use wmi::WMIConnection;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct Sensor {
    identifier: String,
    name: String,
    sensor_type: String,
    value: f32,
}

#[derive(Default, Debug, Clone)]
pub struct LhmReadings {
    pub cpu_temp: Option<f32>,
    pub cpu_power: Option<f32>,
    pub cpu_clock: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_hotspot: Option<f32>,
    pub gpu_power: Option<f32>,
    pub gpu_fan_rpm: Option<f32>,
    pub gpu_core_clock: Option<f32>,
    pub disk_temp: Option<f32>,
    pub battery_rate_w: Option<f32>,
}

pub struct Lhm {
    conn: Option<WMIConnection>,
    retry_at: std::time::Instant,
}

impl Lhm {
    pub fn new() -> Self {
        let mut s = Self { conn: None, retry_at: std::time::Instant::now() };
        s.connect();
        s
    }

    fn connect(&mut self) {
        for ns in ["root\\LibreHardwareMonitor", "root\\OpenHardwareMonitor"] {
            if let Ok(c) = WMIConnection::with_namespace_path(ns) {
                // The namespace may exist but be empty when LHM is closed.
                let probe: Result<Vec<Sensor>, _> =
                    c.raw_query("SELECT Identifier, Name, SensorType, Value FROM Sensor");
                if probe.map(|v| !v.is_empty()).unwrap_or(false) {
                    self.conn = Some(c);
                    return;
                }
            }
        }
        self.conn = None;
        self.retry_at = std::time::Instant::now() + std::time::Duration::from_secs(15);
    }

    pub fn available(&self) -> bool {
        self.conn.is_some()
    }

    pub fn read(&mut self) -> LhmReadings {
        if self.conn.is_none() {
            if std::time::Instant::now() >= self.retry_at {
                self.connect();
            }
            if self.conn.is_none() {
                return LhmReadings::default();
            }
        }
        let sensors: Vec<Sensor> = match self
            .conn
            .as_ref()
            .unwrap()
            .raw_query("SELECT Identifier, Name, SensorType, Value FROM Sensor")
        {
            Ok(v) if !v.is_empty() => v,
            _ => {
                self.conn = None;
                self.retry_at = std::time::Instant::now() + std::time::Duration::from_secs(15);
                return LhmReadings::default();
            }
        };
        parse(&sensors)
    }
}

fn pick(sensors: &[Sensor], prefix: &[&str], kind: &str, names: &[&str]) -> Option<f32> {
    let candidates: Vec<&Sensor> = sensors
        .iter()
        .filter(|s| s.sensor_type == kind && prefix.iter().any(|p| s.identifier.starts_with(p)))
        .collect();
    for n in names {
        if let Some(s) = candidates.iter().find(|s| s.name.eq_ignore_ascii_case(n)) {
            return Some(s.value);
        }
    }
    None
}

fn parse(s: &[Sensor]) -> LhmReadings {
    let cpu = ["/amdcpu", "/intelcpu", "/cpu"];
    let gpu = ["/gpu-nvidia", "/gpu-amd", "/gpu-intel", "/nvidiagpu", "/atigpu"];
    let disk = ["/nvme", "/ssd", "/hdd", "/storage"];

    let cpu_clock = {
        let clocks: Vec<f32> = s
            .iter()
            .filter(|x| x.sensor_type == "Clock" && cpu.iter().any(|p| x.identifier.starts_with(p)))
            .filter(|x| x.name.starts_with("Core #") || x.name.starts_with("CPU Core #"))
            .map(|x| x.value)
            .collect();
        (!clocks.is_empty()).then(|| clocks.iter().cloned().fold(0.0, f32::max))
    };

    LhmReadings {
        cpu_temp: pick(s, &cpu, "Temperature", &["CPU Package", "Core (Tctl/Tdie)", "Tctl/Tdie", "Core Average", "Core Max", "CPU Cores"]),
        cpu_power: pick(s, &cpu, "Power", &["CPU Package", "Package", "CPU Cores"]),
        cpu_clock,
        gpu_temp: pick(s, &gpu, "Temperature", &["GPU Core", "GPU Temperature"]),
        gpu_hotspot: pick(s, &gpu, "Temperature", &["GPU Hot Spot", "GPU Hotspot", "GPU Junction"]),
        gpu_power: pick(s, &gpu, "Power", &["GPU Package", "GPU Power", "GPU Board Power", "GPU Core"]),
        gpu_fan_rpm: pick(s, &gpu, "Fan", &["GPU Fan", "GPU Fan 1", "Fan 1"]),
        gpu_core_clock: pick(s, &gpu, "Clock", &["GPU Core"]),
        disk_temp: pick(s, &disk, "Temperature", &["Composite Temperature", "Temperature", "Temperature 1"]),
        battery_rate_w: pick(s, &["/battery"], "Power", &["Discharge Rate", "Charge/Discharge Rate", "Discharge/Charge Rate"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, name: &str, kind: &str, value: f32) -> Sensor {
        Sensor { identifier: id.into(), name: name.into(), sensor_type: kind.into(), value }
    }

    #[test]
    fn parses_lhm_sensors() {
        let list = vec![
            s("/amdcpu/0/temperature/2", "Core (Tctl/Tdie)", "Temperature", 61.5),
            s("/amdcpu/0/power/0", "Package", "Power", 88.0),
            s("/amdcpu/0/clock/1", "Core #1", "Clock", 4500.0),
            s("/amdcpu/0/clock/2", "Core #2", "Clock", 5100.0),
            s("/amdcpu/0/clock/9", "Bus Speed", "Clock", 100.0),
            s("/gpu-nvidia/0/temperature/0", "GPU Core", "Temperature", 45.0),
            s("/gpu-nvidia/0/temperature/2", "GPU Hot Spot", "Temperature", 55.0),
            s("/gpu-nvidia/0/power/0", "GPU Package", "Power", 60.0),
            s("/gpu-nvidia/0/fan/0", "GPU Fan 1", "Fan", 0.0),
            s("/gpu-nvidia/0/clock/0", "GPU Core", "Clock", 2520.0),
            s("/nvme/0/temperature/0", "Composite Temperature", "Temperature", 41.0),
            s("/battery/0/power/0", "Discharge Rate", "Power", 12.5),
        ];
        let r = parse(&list);
        assert_eq!((r.cpu_temp, r.cpu_power, r.cpu_clock), (Some(61.5), Some(88.0), Some(5100.0)));
        assert_eq!((r.gpu_temp, r.gpu_hotspot, r.gpu_power, r.gpu_fan_rpm, r.gpu_core_clock), (Some(45.0), Some(55.0), Some(60.0), Some(0.0), Some(2520.0)));
        assert_eq!((r.disk_temp, r.battery_rate_w), (Some(41.0), Some(12.5)));
        // ничего нет — пусто, а не нули
        let e = parse(&[]);
        assert!(e.cpu_temp.is_none() && e.cpu_clock.is_none());
    }

    /// WMI LibreHardwareMonitor на этой машине: есть он или нет, чтение не падает.
    #[test]
    fn live_wmi() {
        let mut l = Lhm::new();
        let _ = l.available();
        let _ = l.read();
        // повторная попытка подключения — не раньше чем через 15 с
        l.conn = None;
        l.retry_at = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let _ = l.read();
        let _ = l.read();
    }
}

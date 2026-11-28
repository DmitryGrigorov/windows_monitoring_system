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
    /// FPS reported by RivaTuner Statistics Server (relayed by AIDA64).
    pub rtss_fps: Option<f32>,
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
        rtss_fps: None,
    }
}

//! Serializable snapshot sent to the UI on every tick (`metrics` event).
//! Field names are camelCase to match `src/types.ts`.

use serde::Serialize;

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub ts: u64,
    pub interval_ms: u64,
    pub cpu: CpuMetrics,
    pub gpu: Option<GpuMetrics>,
    pub memory: MemoryMetrics,
    pub disk: DiskMetrics,
    pub net: NetMetrics,
    pub power: PowerMetrics,
    pub fps: FpsMetrics,
    pub sensors: SensorStatus,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CpuMetrics {
    pub name: String,
    pub usage: f32,
    pub per_core: Vec<f32>,
    pub freq_mhz: Option<f32>,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    /// htop-style split per logical CPU (same order as `per_core`).
    pub breakdown: Vec<CoreLoad>,
    pub total_breakdown: CoreLoad,
    pub processes: u32,
    pub threads: u32,
    /// Emulated 1/5/15-minute load average (runnable + running threads).
    pub load_avg: [f32; 3],
    pub uptime_secs: u64,
}

/// Percent of one logical CPU spent in each state.
#[derive(Serialize, Clone, Copy, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CoreLoad {
    /// Normal-priority user mode.
    pub user: f32,
    /// Privileged (kernel) time excluding DPC/ISR.
    pub kernel: f32,
    /// DPC + interrupt time (I/O completion work).
    pub io: f32,
    /// Threads in the idle / low priority classes.
    pub low: f32,
    pub total: f32,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GpuMetrics {
    pub name: String,
    pub vendor: String,
    pub usage: f32,
    pub core_clock_mhz: Option<f32>,
    pub mem_clock_mhz: Option<f32>,
    pub temp_c: Option<f32>,
    pub hotspot_c: Option<f32>,
    pub fan_pct: Option<f32>,
    pub fan_rpm: Option<f32>,
    pub power_w: Option<f32>,
    pub power_limit_w: Option<f32>,
    pub vram_used: u64,
    pub vram_total: u64,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMetrics {
    pub total: u64,
    /// "In use" as in Task Manager (total − available − modified).
    pub in_use: u64,
    pub available: u64,
    /// Private memory of processes (in use minus compressed store).
    pub apps: u64,
    pub compressed: u64,
    /// Standby + modified page lists ("Cached" in Task Manager).
    pub cached: u64,
    pub standby: u64,
    pub modified: u64,
    pub free: u64,
    pub commit_used: u64,
    pub commit_limit: u64,
    pub pagefile_total: u64,
    pub pagefile_used: u64,
    pub hard_faults_per_sec: f32,
    /// 0–100, value plotted in the macOS-style pressure graph.
    pub pressure: f32,
    /// "normal" | "warn" | "critical"
    pub pressure_level: &'static str,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DiskMetrics {
    pub read_bps: f64,
    pub write_bps: f64,
    pub temp_c: Option<f32>,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NetMetrics {
    pub rx_bps: f64,
    pub tx_bps: f64,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PowerMetrics {
    pub has_battery: bool,
    pub battery_pct: Option<f32>,
    pub on_ac: Option<bool>,
    /// Positive = discharging.
    pub battery_w: Option<f32>,
    /// CPU package + GPU board power when both are known.
    pub system_w: Option<f32>,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FpsMetrics {
    pub available: bool,
    pub status: String,
    pub pid: Option<u32>,
    pub process: Option<String>,
    pub fps: Option<f32>,
    pub avg_fps: Option<f32>,
    pub low1: Option<f32>,
    pub last_frametime_ms: Option<f32>,
    /// Frame times (ms) presented since the previous tick, oldest first.
    pub frametimes: Vec<f32>,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SensorStatus {
    /// LibreHardwareMonitor / OpenHardwareMonitor WMI provider detected.
    pub lhm: bool,
    pub nvml: bool,
    pub etw: bool,
    pub elevated: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
}

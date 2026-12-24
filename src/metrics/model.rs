//! Snapshot of all metrics, produced by the collector thread once per tick.
//! Same shape (camelCase JSON) as in the Tauri version; `--dump-metrics` prints it.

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
    /// Открытые дескрипторы всех процессов (как «Дескрипторы» в Диспетчере задач).
    pub handles: u32,
    pub info: CpuInfo,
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
    /// Загрузка движков по типам, как графики Диспетчера задач: 3D, Copy, Video Encode, Video Decode…
    pub engines: Vec<(String, f32)>,
    /// Общая (системная) память видеокарты: занято и сколько доступно.
    pub shared_used: u64,
    pub shared_total: u64,
    pub driver_version: String,
    pub driver_date: String,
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
    /// Выгружаемый и невыгружаемый пулы ядра.
    pub paged_pool: u64,
    pub nonpaged_pool: u64,
    pub info: MemInfo,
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
    /// Физические диски по отдельности, как в Диспетчере задач.
    pub disks: Vec<DiskDevice>,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NetMetrics {
    pub rx_bps: f64,
    pub tx_bps: f64,
    /// Подключённые сетевые адаптеры по отдельности.
    pub adapters: Vec<NetAdapter>,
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
pub struct SensorStatus {
    /// A sensor source for the processor is present: LibreHardwareMonitor or AIDA64.
    pub lhm: bool,
    /// LibreHardwareMonitor / OpenHardwareMonitor WMI provider answers (the preferred source).
    pub lhm_wmi: bool,
    /// AIDA64 shared memory is published (fills the gaps left by LibreHardwareMonitor).
    pub aida: bool,
    /// The built-in source (PawnIO driver) gives processor readings.
    pub builtin: bool,
    /// Built-in source state: `missing` (no PawnIO driver), `admin` (needs elevation), `cpu` (unsupported), `ok`.
    pub pawnio: String,
    pub nvml: bool,
    pub elevated: bool,
}

/// Процесс в топе карточки (CPU в процентах всей машины, память в байтах).
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
}

/// Неизменные сведения о процессоре (как правый столбец Диспетчера задач).
#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub base_mhz: Option<f32>,
    pub sockets: u32,
    pub cores: u32,
    pub logical: u32,
    /// Виртуализация включена в прошивке; `None` — неизвестно.
    pub virtualization: Option<bool>,
    pub l1: u64,
    pub l2: u64,
    pub l3: u64,
}

/// Модули памяти: тип, скорость, слоты.
#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemInfo {
    /// «DDR4», «DDR5»…; пусто — неизвестно.
    pub kind: String,
    /// Скорость, МТ/с.
    pub speed_mts: Option<u32>,
    pub slots_used: u32,
    pub slots_total: Option<u32>,
    /// «DIMM», «SODIMM»…
    pub form_factor: String,
    /// Установлено физически.
    pub installed: u64,
    /// Зарезервировано оборудованием (установлено минус видно системе).
    pub reserved: u64,
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskDevice {
    pub health: super::health::DiskHealth,
    /// Номер физического диска (Диск 0, Диск 1…).
    pub index: u32,
    /// Буквы томов: «C: E:».
    pub letters: String,
    pub model: String,
    /// «SSD (NVMe)», «HDD (SATA)», «USB»…
    pub kind: String,
    pub capacity: u64,
    /// Сумма размеров томов с буквами.
    pub formatted: u64,
    pub system: bool,
    pub pagefile: bool,
    /// Активное время, % (100 − простой).
    pub active_pct: f32,
    /// Среднее время отклика, мс.
    pub response_ms: f32,
    pub read_bps: f64,
    pub write_bps: f64,
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NetAdapter {
    /// Имя подключения: «Wi-Fi 2», «Ethernet».
    pub name: String,
    /// Устройство: «AIC8800D80 USB WiFi».
    pub description: String,
    /// «Wi-Fi», «Ethernet» или другое.
    pub kind: String,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub dns_suffix: String,
    pub ssid: Option<String>,
    /// Уровень сигнала Wi-Fi, 0–100.
    pub signal_pct: Option<u32>,
    pub link_mbps: Option<u64>,
    /// Wi-Fi подключён, но SSID и сигнал Windows не отдала: нужен доступ к местоположению.
    pub location_needed: bool,
}

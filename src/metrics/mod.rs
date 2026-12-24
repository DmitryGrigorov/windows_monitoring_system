//! Native metrics collector (ported from the Tauri version). Runs on its own thread
//! (`app::spawn_worker`); the UI reads the latest snapshot from `Arc<Mutex<Shared>>`.

pub mod gpu;
pub mod hw;
pub mod health;
pub mod net;
pub mod aida;
pub mod builtin;
pub mod lhm;
pub mod model;
pub mod pdh;

use model::*;
use std::time::{Duration, Instant};
use sysinfo::{CpuRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

pub struct Collector {
    sys: System,
    /// Прошлые счётчики байтов сетевых карт по LUID — `net::counters`.
    net_bytes: std::collections::HashMap<u64, (u64, u64)>,
    pdh: pdh::Pdh,
    gpu: gpu::GpuCollector,
    lhm: lhm::Lhm,
    lhm_cache: lhm::LhmReadings,
    lhm_at: Instant,
    aida_ok: bool,
    builtin: builtin::Builtin,
    builtin_ok: bool,
    /// Источник датчиков процессора: `auto`, `lhm`, `aida`, `builtin` (`system.sensorSource`).
    pub source: String,
    mem_compression_pid: Option<u32>,
    last_net: Instant,
    cpu_name: String,
    elevated: bool,
    load_avg: [f64; 3],
    load_t: Instant,
    /// Shown pressure level + a candidate that must hold for a few seconds
    /// before it replaces the shown one (stops amber/green flicker).
    mem_level: (&'static str, &'static str, Instant),
    /// Every PDH per-core instance seen so far: PDH sometimes omits a few
    /// instances in a sample, which must not shrink the core grid.
    core_names: Vec<(u32, u32, String)>,
    cpu_info: CpuInfo,
    mem_info: MemInfo,
    adapters: net::NetAdapters,
    /// Неизменное о дисках, файл подкачки и размеры томов — перечитываются раз в минуту.
    disks_static: std::collections::HashMap<u32, hw::DiskStatic>,
    pagefile: Vec<char>,
    volumes: std::collections::HashMap<char, u64>,
    disks_at: Instant,
}

/// Memory pressure from the share of available memory, compressed store, commit charge and hard faults.
fn pressure_level(avail_ratio: f64, comp_ratio: f64, commit_ratio: f64, hard_faults: f32) -> &'static str {
    let scarce = avail_ratio < 0.25;
    if avail_ratio < 0.08 || (scarce && (commit_ratio > 0.95 || hard_faults > 800.0)) {
        "critical"
    } else if avail_ratio < 0.2 || comp_ratio > 0.08 || commit_ratio > 0.97 || (scarce && hard_faults > 200.0) {
        "warn"
    } else {
        "normal"
    }
}

/// Hysteresis for the shown level `(shown, candidate, candidate since)`: escalate after 2 s, calm down only after 6 s.
fn settle(state: &mut (&'static str, &'static str, Instant), level: &'static str, now: Instant) -> &'static str {
    let (shown, cand, _) = *state;
    let rank = |l: &str| match l {
        "critical" => 2,
        "warn" => 1,
        _ => 0,
    };
    if level == shown {
        *state = (shown, shown, now);
        return shown;
    }
    if level != cand {
        *state = (shown, level, now);
    }
    let hold = if rank(level) > rank(shown) { 2.0 } else { 6.0 };
    if now.duration_since(state.2).as_secs_f32() >= hold {
        *state = (level, level, now);
        level
    } else {
        shown
    }
}

/// Windows has no load average; emulate the Unix one from
/// (busy CPUs + processor queue length) with 1/5/15-min exponential decay.
fn update_load(avg: &mut [f64; 3], sample: f64, dt: f64) {
    for (i, period) in [60.0, 300.0, 900.0].iter().enumerate() {
        let k = (-dt / period).exp();
        avg[i] = avg[i] * k + sample * (1.0 - k);
    }
}

/// Sort key for "G,N" Processor Information instances.
fn cpu_instance_key(name: &str) -> Option<(u32, u32)> {
    let (g, n) = name.split_once(',')?;
    Some((g.parse().ok()?, n.parse().ok()?))
}

pub fn is_elevated() -> bool {
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = Default::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut el = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut el as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && el.TokenIsElevated != 0
    }
}

/// Working set of the "Memory Compression" minimal process == compressed
/// store size (what Task Manager shows as "Compressed").
fn process_working_set(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        let ok = K32GetProcessMemoryInfo(h, &mut c, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).as_bool();
        let _ = CloseHandle(h);
        ok.then_some(c.WorkingSetSize as u64)
    }
}

impl Collector {
    pub fn new() -> Self {
        let mut sys = System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything())).expect("sysinfo");
        // One full process scan at start-up, only to locate MemCompression.
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        let mem_compression_pid = sys
            .processes()
            .values()
            .find(|p| p.name().eq_ignore_ascii_case("Memory Compression"))
            .map(|p| p.pid().as_u32());
        let cpu_name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
        // Free the process table; we don't need it on the hot path.
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[]), true, ProcessRefreshKind::nothing());

        let mut pdh = pdh::Pdh::new().expect("PDH unavailable");
        pdh.add("cpu_perf", "\\Processor Information(_Total)\\% Processor Performance");
        pdh.add("cpu_freq", "\\Processor Information(_Total)\\Processor Frequency");
        pdh.add("standby_res", "\\Memory\\Standby Cache Reserve Bytes");
        pdh.add("standby_norm", "\\Memory\\Standby Cache Normal Priority Bytes");
        pdh.add("standby_core", "\\Memory\\Standby Cache Core Bytes");
        pdh.add("modified", "\\Memory\\Modified Page List Bytes");
        pdh.add("free_zero", "\\Memory\\Free & Zero Page List Bytes");
        pdh.add("committed", "\\Memory\\Committed Bytes");
        pdh.add("commit_limit", "\\Memory\\Commit Limit");
        pdh.add("pages_input", "\\Memory\\Pages Input/sec");
        pdh.add("pagefile_pct", "\\Paging File(_Total)\\% Usage");
        for (k, c) in [
            ("core_time", "% Processor Time"),
            ("core_user", "% User Time"),
            ("core_priv", "% Privileged Time"),
            ("core_dpc", "% DPC Time"),
            ("core_irq", "% Interrupt Time"),
            ("core_prio", "% Priority Time"),
        ] {
            pdh.add(k, &format!("\\Processor Information(*)\\{c}"));
        }
        pdh.add("sys_procs", "\\System\\Processes");
        pdh.add("sys_threads", "\\System\\Threads");
        pdh.add("sys_queue", "\\System\\Processor Queue Length");
        pdh.add("disk_read", "\\PhysicalDisk(_Total)\\Disk Read Bytes/sec");
        pdh.add("disk_write", "\\PhysicalDisk(_Total)\\Disk Write Bytes/sec");
        pdh.add("disk_idle", "\\PhysicalDisk(*)\\% Idle Time");
        pdh.add("disk_resp", "\\PhysicalDisk(*)\\Avg. Disk sec/Transfer");
        pdh.add("disk_rd", "\\PhysicalDisk(*)\\Disk Read Bytes/sec");
        pdh.add("disk_wr", "\\PhysicalDisk(*)\\Disk Write Bytes/sec");
        if !pdh.add("thermal", "\\Thermal Zone Information(*)\\High Precision Temperature") {
            pdh.add("thermal_k", "\\Thermal Zone Information(*)\\Temperature");
        }
        let gpu = gpu::GpuCollector::new(&mut pdh);
        pdh.collect();
        let logical = sys.cpus().len() as u32;
        let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut ms) };

        Self {
            mem_level: ("normal", "normal", Instant::now()),
            core_names: Vec::new(),
            sys,
            net_bytes: net::counters(),
            pdh,
            gpu,
            lhm: lhm::Lhm::new(),
            lhm_cache: Default::default(),
            lhm_at: Instant::now() - Duration::from_secs(10),
            aida_ok: false,
            builtin: builtin::Builtin::new(&cpu_name),
            builtin_ok: false,
            source: "auto".into(),
            mem_compression_pid,
            last_net: Instant::now(),
            cpu_name,
            elevated: is_elevated(),
            load_avg: [0.0; 3],
            load_t: Instant::now(),
            cpu_info: hw::cpu_info(logical),
            mem_info: hw::mem_info(ms.ullTotalPhys),
            adapters: net::NetAdapters::new(),
            disks_static: Default::default(),
            pagefile: vec![],
            volumes: Default::default(),
            disks_at: Instant::now() - Duration::from_secs(3600),
        }
    }

    /// Физические диски по отдельности: счётчики PhysicalDisk(*) + неизменное из WMI.
    fn disks(&mut self) -> Vec<DiskDevice> {
        if self.disks_at.elapsed() >= Duration::from_secs(60) {
            self.disks_static = hw::disks_static();
            self.pagefile = hw::pagefile_letters();
            self.volumes.clear();
            self.disks_at = Instant::now();
        }
        let arr = |k: &str| -> std::collections::HashMap<String, f64> { self.pdh.get_array(k).into_iter().collect() };
        let (idle, resp, rd, wr) = (arr("disk_idle"), arr("disk_resp"), arr("disk_rd"), arr("disk_wr"));
        let system = hw::system_letter();
        let mut out = vec![];
        for (inst, idle_pct) in &idle {
            let Some((index, letters)) = hw::disk_instance(inst) else { continue };
            let chars: Vec<char> = letters.split_whitespace().filter_map(|l| l.chars().next()).map(|c| c.to_ascii_uppercase()).collect();
            let mut formatted = 0;
            for c in &chars {
                formatted += *self.volumes.entry(*c).or_insert_with(|| hw::volume_size(*c));
            }
            let st = self.disks_static.get(&index).cloned().unwrap_or_default();
            out.push(DiskDevice {
                index,
                letters,
                model: st.model,
                kind: st.kind,
                capacity: st.capacity,
                health: st.health,
                formatted,
                system: system.is_some_and(|s| chars.contains(&s)),
                pagefile: chars.iter().any(|c| self.pagefile.contains(c)),
                active_pct: (100.0 - *idle_pct as f32).clamp(0.0, 100.0),
                response_ms: (resp.get(inst).copied().unwrap_or(0.0) * 1000.0) as f32,
                read_bps: rd.get(inst).copied().unwrap_or(0.0),
                write_bps: wr.get(inst).copied().unwrap_or(0.0),
            });
        }
        out.sort_by_key(|d| d.index);
        out
    }

    /// Перечитать датчики на ближайшем замере (сменился источник).
    pub fn resample_sensors(&mut self) {
        self.lhm_at = Instant::now() - Duration::from_secs(10);
    }

    pub fn collect(&mut self, interval_ms: u64) -> Metrics {
        self.sys.refresh_cpu_usage();
        self.pdh.collect();
        // WMI is the slowest source (~2–5 ms); sample it at most once per second.
        if self.lhm_at.elapsed() >= Duration::from_millis(1000) {
            // все источники опрашиваются (настройки показывают, кто отвечает), в показания идёт выбранный
            let lhm = self.lhm.read();
            let aida = aida::read();
            // драйвер PawnIO открываем, только когда встроенный источник может понадобиться
            let own = if matches!(self.source.as_str(), "auto" | "builtin") { self.builtin.read() } else { None };
            self.aida_ok = aida.is_some();
            self.builtin_ok = own.as_ref().is_some_and(|r| r.cpu_temp.is_some() || r.cpu_power.is_some());
            self.lhm_cache = pick_source(&self.source, lhm, aida, own);
            self.lhm_at = Instant::now();
        }
        let lhm = self.lhm_cache.clone();

        // ---- CPU
        let freq = match (self.pdh.get("cpu_perf"), self.pdh.get("cpu_freq")) {
            (Some(p), Some(f)) if f > 0.0 => Some((p / 100.0 * f) as f32),
            _ => lhm.cpu_clock,
        };
        let thermal = {
            let hp: Vec<f64> = self.pdh.get_array("thermal").into_iter().map(|(_, v)| v / 10.0).collect();
            let k: Vec<f64> = self.pdh.get_array("thermal_k").into_iter().map(|(_, v)| v).collect();
            hp.into_iter().chain(k).map(|k| (k - 273.15) as f32).filter(|c| *c > 5.0 && *c < 125.0).reduce(f32::max)
        };
        let (breakdown, total_breakdown) = self.core_breakdown();
        let usage = self.sys.global_cpu_usage();
        let ncpu = self.sys.cpus().len().max(1) as f64;
        let queue = self.pdh.get("sys_queue").unwrap_or(0.0);
        let dt = self.load_t.elapsed().as_secs_f64();
        self.load_t = Instant::now();
        update_load(&mut self.load_avg, usage as f64 / 100.0 * ncpu + queue, dt);
        let cpu = CpuMetrics {
            name: self.cpu_name.clone(),
            usage,
            per_core: self.sys.cpus().iter().map(|c| c.usage()).collect(),
            freq_mhz: freq,
            temp_c: lhm.cpu_temp.or(thermal),
            power_w: lhm.cpu_power,
            breakdown,
            total_breakdown,
            processes: self.pdh.get("sys_procs").unwrap_or(0.0) as u32,
            threads: self.pdh.get("sys_threads").unwrap_or(0.0) as u32,
            load_avg: self.load_avg.map(|v| v as f32),
            uptime_secs: unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000,
            handles: hw::perf_info().0,
            info: self.cpu_info.clone(),
        };

        // ---- GPU
        let gpu = self.gpu.collect(&self.pdh, &lhm);

        // ---- Memory
        let memory = self.memory();

        // ---- Disk / network
        let disk = DiskMetrics {
            read_bps: self.pdh.get("disk_read").unwrap_or(0.0),
            write_bps: self.pdh.get("disk_write").unwrap_or(0.0),
            temp_c: lhm.disk_temp,
            disks: self.disks(),
        };
        let dt = self.last_net.elapsed().as_secs_f64().max(0.001);
        self.last_net = Instant::now();
        // Сумма только по настоящим адаптерам: фильтры (Npcap, WFP, QoS) и виртуальные коммутаторы
        // несут те же байты, и sysinfo, складывая их, показывал скорость вдвое больше настоящей.
        let now_bytes = net::counters();
        let (rx, tx) = net::delta(&self.net_bytes, &now_bytes);
        self.net_bytes = now_bytes;
        let net = NetMetrics { rx_bps: rx as f64 / dt, tx_bps: tx as f64 / dt, adapters: self.adapters.collect() };

        // ---- Power
        let mut power = PowerMetrics::default();
        let mut ps = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut ps) }.is_ok() {
            power.has_battery = ps.BatteryFlag & 128 == 0 && ps.BatteryFlag != 255;
            if power.has_battery {
                power.battery_pct = (ps.BatteryLifePercent != 255).then_some(ps.BatteryLifePercent as f32);
                power.on_ac = (ps.ACLineStatus != 255).then_some(ps.ACLineStatus == 1);
                power.battery_w = lhm.battery_rate_w;
            }
        }
        // Only a real CPU+GPU sum; one side alone would just duplicate the
        // GPU/CPU wattage shown next to it.
        power.system_w = match (cpu.power_w, gpu.as_ref().and_then(|g| g.power_w)) {
            (Some(c), Some(g)) => Some(c + g),
            (None, None) | (Some(_), None) if gpu.is_none() => cpu.power_w,
            _ => None,
        };

        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        Metrics {
            ts,
            interval_ms,
            cpu,
            gpu,
            memory,
            disk,
            net,
            power,
            sensors: SensorStatus {
                lhm: match self.source.as_str() {
                    "lhm" => self.lhm.available(),
                    "aida" => self.aida_ok,
                    "builtin" => self.builtin_ok,
                    _ => self.lhm.available() || self.aida_ok || self.builtin_ok,
                },
                lhm_wmi: self.lhm.available(),
                aida: self.aida_ok,
                builtin: self.builtin_ok,
                pawnio: self.builtin.state().id().to_string(),
                nvml: self.gpu.has_nvml(),
                elevated: self.elevated,
            },
        }
    }

    /// User / kernel / DPC+ISR / low-priority split for every logical CPU.
    /// `% Privileged Time` already contains DPC and interrupt time, and
    /// `% Priority Time` is busy time of *non*-low-priority threads, so
    /// low = busy − priority (attributed out of user time).
    fn core_breakdown(&mut self) -> (Vec<CoreLoad>, CoreLoad) {
        let map = |k: &str| -> std::collections::HashMap<String, f64> { self.pdh.get_array(k).into_iter().collect() };
        let (time, user, prv, dpc, irq, prio) =
            (map("core_time"), map("core_user"), map("core_priv"), map("core_dpc"), map("core_irq"), map("core_prio"));
        let calc = |inst: &str| -> CoreLoad {
            let g = |m: &std::collections::HashMap<String, f64>| m.get(inst).cloned().unwrap_or(0.0).clamp(0.0, 100.0) as f32;
            let total = g(&time);
            let io = (g(&dpc) + g(&irq)).min(total);
            let kernel = (g(&prv) - io).max(0.0);
            let low = if prio.is_empty() { 0.0 } else { (total - g(&prio)).max(0.0) };
            let user = (g(&user) - low).max(0.0);
            // Normalise so the stacked segments add up exactly to the total.
            let sum = user + kernel + io + low;
            let f = if sum > 0.0 { total / sum } else { 0.0 };
            CoreLoad { user: user * f, kernel: kernel * f, io: io * f, low: low * f, total }
        };
        for n in time.keys() {
            if let Some((g, c)) = cpu_instance_key(n) {
                if !self.core_names.iter().any(|x| x.2 == *n) {
                    self.core_names.push((g, c, n.clone()));
                    self.core_names.sort();
                }
            }
        }
        let fallback: Vec<f32> = self.sys.cpus().iter().map(|c| c.usage()).collect();
        let per: Vec<CoreLoad> = self
            .core_names
            .iter()
            .enumerate()
            .map(|(i, (_, _, n))| {
                if time.contains_key(n) {
                    calc(n)
                } else {
                    let u = fallback.get(i).copied().unwrap_or(0.0);
                    CoreLoad { user: u, kernel: 0.0, io: 0.0, low: 0.0, total: u }
                }
            })
            .collect();
        (per, calc("_Total"))
    }

    fn memory(&mut self) -> MemoryMetrics {
        let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut ms) };
        let total = ms.ullTotalPhys;
        let available = ms.ullAvailPhys;
        let g = |k: &str| self.pdh.get(k).unwrap_or(0.0).max(0.0) as u64;
        let standby = g("standby_res") + g("standby_norm") + g("standby_core");
        let modified = g("modified");
        let free = g("free_zero").min(available);
        let in_use = total.saturating_sub(available).saturating_sub(modified);
        let compressed = self.mem_compression_pid.and_then(process_working_set).unwrap_or(0).min(in_use);
        let apps = in_use.saturating_sub(compressed);
        let commit_used = if g("committed") > 0 { g("committed") } else { ms.ullTotalPageFile - ms.ullAvailPageFile };
        let commit_limit = if g("commit_limit") > 0 { g("commit_limit") } else { ms.ullTotalPageFile };
        let pagefile_total = commit_limit.saturating_sub(total);
        let pagefile_used = (pagefile_total as f64 * self.pdh.get("pagefile_pct").unwrap_or(0.0) / 100.0) as u64;
        let hard_faults = self.pdh.get("pages_input").unwrap_or(0.0) as f32;
        let (_, paged_pool, nonpaged_pool) = hw::perf_info();

        // macOS-like pressure: how hard the memory manager has to work.
        // Physical usage is the base; compression and hard faults (paging
        // from disk) push it towards the amber / red zones.
        let used_ratio = (total - available) as f64 / total.max(1) as f64;
        let commit_ratio = commit_used as f64 / commit_limit.max(1) as f64;
        let comp_ratio = compressed as f64 / total.max(1) as f64;
        let avail_ratio = available as f64 / total.max(1) as f64;
        // `Pages Input/sec` also counts ordinary memory-mapped file reads
        // (compilers, game asset streaming), so hard faults only signal
        // pressure when physical memory is actually scarce. Likewise a full
        // commit charge is harmless while the pagefile can still grow and
        // RAM is plentiful.
        let scarce = avail_ratio < 0.25;
        let level = settle(&mut self.mem_level, pressure_level(avail_ratio, comp_ratio, commit_ratio, hard_faults), Instant::now());
        let fault_term = if scarce { (hard_faults as f64 / 50.0).min(20.0) } else { 0.0 };
        let pressure = (used_ratio * 100.0 + comp_ratio * 100.0 + fault_term).clamp(0.0, 100.0) as f32;

        MemoryMetrics {
            total,
            in_use,
            available,
            apps,
            compressed,
            cached: standby + modified,
            standby,
            modified,
            free,
            commit_used,
            commit_limit,
            pagefile_total,
            pagefile_used,
            hard_faults_per_sec: hard_faults,
            paged_pool,
            nonpaged_pool,
            info: self.mem_info.clone(),
            pressure,
            pressure_level: level,
        }
    }
}

/// Показания выбранного источника. `auto` — LibreHardwareMonitor, пробелы дополняет AIDA64, затем встроенный.
pub fn pick_source(source: &str, lhm: lhm::LhmReadings, aida: Option<lhm::LhmReadings>, own: Option<lhm::LhmReadings>) -> lhm::LhmReadings {
    match source {
        "lhm" => lhm,
        "aida" => aida.unwrap_or_default(),
        "builtin" => own.unwrap_or_default(),
        _ => aida::merge(aida::merge(lhm, aida), own),
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    fn sensor_source_choice() {
        let r = |t: f32| lhm::LhmReadings { cpu_temp: Some(t), ..Default::default() };
        let power = lhm::LhmReadings { cpu_power: Some(30.0), ..Default::default() };
        assert_eq!(pick_source("lhm", r(1.0), Some(r(2.0)), Some(r(3.0))).cpu_temp, Some(1.0));
        assert_eq!(pick_source("aida", r(1.0), Some(r(2.0)), Some(r(3.0))).cpu_temp, Some(2.0));
        assert_eq!(pick_source("builtin", r(1.0), Some(r(2.0)), Some(r(3.0))).cpu_temp, Some(3.0));
        assert_eq!(pick_source("builtin", r(1.0), None, None).cpu_temp, None);
        // «Авто»: LHM, пробелы — AIDA64, затем встроенный
        assert_eq!(pick_source("auto", Default::default(), None, Some(r(3.0))).cpu_temp, Some(3.0));
        let a = pick_source("auto", r(1.0), Some(power), Some(r(3.0)));
        assert_eq!((a.cpu_temp, a.cpu_power), (Some(1.0), Some(30.0)));
    }

    #[test]
    fn memory_pressure_levels_and_hysteresis() {
        assert_eq!(pressure_level(0.5, 0.0, 0.5, 0.0), "normal");
        assert_eq!(pressure_level(0.05, 0.0, 0.5, 0.0), "critical");
        assert_eq!(pressure_level(0.2, 0.0, 0.99, 0.0), "critical");
        assert_eq!(pressure_level(0.15, 0.0, 0.5, 0.0), "warn");
        assert_eq!(pressure_level(0.5, 0.1, 0.5, 0.0), "warn");
        assert_eq!(pressure_level(0.22, 0.0, 0.5, 300.0), "warn");
        let t0 = Instant::now();
        let s = |x: f32| t0 + Duration::from_secs_f32(x);
        let mut st = ("normal", "normal", t0);
        assert_eq!(settle(&mut st, "warn", s(0.0)), "normal");
        assert_eq!(settle(&mut st, "warn", s(1.0)), "normal", "ещё рано");
        assert_eq!(settle(&mut st, "warn", s(2.1)), "warn", "через 2 с — выше");
        assert_eq!(settle(&mut st, "normal", s(3.0)), "warn");
        assert_eq!(settle(&mut st, "normal", s(8.0)), "warn", "успокаивается только через 6 с");
        assert_eq!(settle(&mut st, "normal", s(9.5)), "normal");
        assert_eq!(settle(&mut st, "normal", s(10.0)), "normal");
    }

    /// Два замера на этой машине: значения в разумных пределах (как `--dump-metrics`).
    #[test]
    fn collector_reads_this_machine() {
        let mut c = Collector::new();
        let _ = c.collect(1000);
        std::thread::sleep(Duration::from_millis(400));
        let m = c.collect(1000);
        assert!(!m.cpu.name.is_empty());
        assert!((0.0..=100.0).contains(&m.cpu.usage));
        assert!(!m.cpu.per_core.is_empty() && m.cpu.per_core.len() == m.cpu.breakdown.len());
        assert!(m.memory.total > m.memory.in_use && m.memory.in_use > 0);
        assert!(["normal", "warn", "critical"].contains(&m.memory.pressure_level));
        assert!(m.cpu.processes > 10 && m.cpu.threads > m.cpu.processes);
        assert!(m.net.rx_bps >= 0.0 && m.disk.read_bps >= 0.0);
        assert_eq!(m.sensors.elevated, is_elevated());
        if let Some(g) = &m.gpu {
            assert!(!g.name.is_empty() && g.vram_total >= g.vram_used);
        }
        assert!(serde_json::to_string(&m).unwrap().contains("\"cpu\""));
    }
}

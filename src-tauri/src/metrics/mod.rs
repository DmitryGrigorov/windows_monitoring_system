//! Native metrics collector. Runs on its own thread; the UI only receives a
//! compact JSON snapshot per tick, so the WebView never polls the OS.

pub mod fps;
pub mod gpu;
pub mod aida;
pub mod lhm;
pub mod model;
pub mod pdh;

use model::*;
use std::time::{Duration, Instant};
use sysinfo::{CpuRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

pub struct Collector {
    sys: System,
    nets: Networks,
    pdh: pdh::Pdh,
    gpu: gpu::GpuCollector,
    lhm: lhm::Lhm,
    lhm_cache: lhm::LhmReadings,
    lhm_at: Instant,
    aida_ok: bool,
    rtss_hist: std::collections::VecDeque<f32>,
    rtss_at: Instant,
    fps: fps::FpsCollector,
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
        if !pdh.add("thermal", "\\Thermal Zone Information(*)\\High Precision Temperature") {
            pdh.add("thermal_k", "\\Thermal Zone Information(*)\\Temperature");
        }
        let gpu = gpu::GpuCollector::new(&mut pdh);
        pdh.collect();

        Self {
            mem_level: ("normal", "normal", Instant::now()),
            core_names: Vec::new(),
            sys,
            nets: Networks::new_with_refreshed_list().expect("networks"),
            pdh,
            gpu,
            lhm: lhm::Lhm::new(),
            lhm_cache: Default::default(),
            lhm_at: Instant::now() - Duration::from_secs(10),
            aida_ok: false,
            rtss_hist: Default::default(),
            rtss_at: Instant::now(),
            fps: fps::FpsCollector::new(),
            mem_compression_pid,
            last_net: Instant::now(),
            cpu_name,
            elevated: is_elevated(),
            load_avg: [0.0; 3],
            load_t: Instant::now(),
        }
    }

    pub fn collect(&mut self, interval_ms: u64) -> Metrics {
        self.sys.refresh_cpu_usage();
        self.pdh.collect();
        // WMI is the slowest source (~2–5 ms); sample it at most once per second.
        if self.lhm_at.elapsed() >= Duration::from_millis(1000) {
            let aida = aida::read();
            self.aida_ok = aida.is_some();
            self.lhm_cache = aida::merge(self.lhm.read(), aida);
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
        };
        let dt = self.last_net.elapsed().as_secs_f64().max(0.001);
        self.last_net = Instant::now();
        self.nets.refresh(true);
        let (mut rx, mut tx) = (0u64, 0u64);
        for (name, data) in self.nets.iter() {
            if name.to_string_lossy().to_ascii_lowercase().contains("loopback") {
                continue;
            }
            rx += data.received();
            tx += data.transmitted();
        }
        let net = NetMetrics { rx_bps: rx as f64 / dt, tx_bps: tx as f64 / dt };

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

        // FPS: ETW (exact, per frame) first; otherwise RTSS via AIDA64 (one
        // averaged reading per AIDA64 update, works without admin rights).
        let mut fps = self.fps.snapshot();
        if fps.fps.is_none() {
            if let Some(r) = lhm.rtss_fps {
                // The AIDA64 block is re-read once per second; count each
                // reading once even when the collector ticks faster.
                let fresh = self.lhm_at != self.rtss_at;
                self.rtss_at = self.lhm_at;
                if fresh {
                    self.rtss_hist.push_back(r);
                }
                while self.rtss_hist.len() > 60 {
                    self.rtss_hist.pop_front();
                }
                let n = self.rtss_hist.len() as f32;
                let avg = self.rtss_hist.iter().sum::<f32>() / n;
                let min = self.rtss_hist.iter().cloned().fold(f32::MAX, f32::min);
                fps = model::FpsMetrics {
                    available: true,
                    status: "RTSS via AIDA64".into(),
                    pid: None,
                    process: Some("RTSS (AIDA64)".into()),
                    fps: Some(r),
                    avg_fps: Some(avg),
                    low1: Some(min),
                    last_frametime_ms: Some(1000.0 / r),
                    frametimes: if fresh { vec![1000.0 / r] } else { Vec::new() },
                };
            } else {
                self.rtss_hist.clear();
            }
        }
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
            fps,
            sensors: SensorStatus {
                lhm: self.lhm.available() || self.aida_ok,
                nvml: self.gpu.has_nvml(),
                etw: self.fps.available(),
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
        let level = if avail_ratio < 0.08 || (scarce && (commit_ratio > 0.95 || hard_faults > 800.0)) {
            "critical"
        } else if avail_ratio < 0.2 || comp_ratio > 0.08 || commit_ratio > 0.97 || (scarce && hard_faults > 200.0) {
            "warn"
        } else {
            "normal"
        };
        // Hysteresis: escalate after 2 s, calm down only after 6 s.
        let (shown, cand, since) = self.mem_level;
        let rank = |l: &str| match l { "critical" => 2, "warn" => 1, _ => 0 };
        let level = if level == shown {
            self.mem_level = (shown, shown, Instant::now());
            shown
        } else {
            if level != cand {
                self.mem_level = (shown, level, Instant::now());
            }
            let hold = if rank(level) > rank(shown) { 2.0 } else { 6.0 };
            if self.mem_level.2.elapsed().as_secs_f32() >= hold && cand == level {
                self.mem_level = (level, level, Instant::now());
                level
            } else {
                shown
            }
        };
        let _ = since;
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
            pressure,
            pressure_level: level,
        }
    }
}

/// On-demand process inspector (kept separate from the hot path: a full
/// process table refresh is the single most expensive call in sysinfo).
pub struct ProcessInspector {
    sys: System,
    primed: bool,
}

impl ProcessInspector {
    pub fn new() -> Self {
        Self { sys: System::new().expect("sysinfo"), primed: false }
    }

    pub fn top(&mut self, by: &str, limit: usize) -> Vec<ProcessInfo> {
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
        if !self.primed {
            self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
            std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(200)));
            self.primed = true;
        }
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f32;
        let mut list: Vec<ProcessInfo> = self
            .sys
            .processes()
            .values()
            .filter(|p| p.pid().as_u32() != 0)
            .map(|p| ProcessInfo {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                cpu: p.cpu_usage() / ncpu,
                memory: p.memory(),
            })
            .filter(|p| p.name != "System Idle Process")
            .collect();
        if by == "memory" {
            list.sort_by(|a, b| b.memory.cmp(&a.memory));
        } else {
            list.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
        }
        list.truncate(limit);
        list
    }

    pub fn kill(&mut self, pid: u32) -> Result<(), String> {
        self.sys.refresh_processes(ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true);
        match self.sys.process(sysinfo::Pid::from_u32(pid)) {
            Some(p) if p.kill() => Ok(()),
            Some(_) => Err("Access denied — try running as Administrator".into()),
            None => Err("Process not found".into()),
        }
    }
}

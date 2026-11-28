//! htop-style process manager backend.
//!
//! * `list()`      — full process table with tree info (ppid), user, priority,
//!                   CPU %, working set / private bytes, disk & network rates,
//!                   threads and CPU time (TIME+).
//! * actions       — priority class, CPU affinity, WM_CLOSE / TerminateProcess
//!                   / kill tree.
//! * `details()`   — deep inspector: sockets, open files, loaded modules,
//!                   command line and environment.
//!
//! Everything here runs only while the process manager window is open; the
//! overlay hot path never touches it.

pub mod net;
pub mod win;

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, Users};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcRow {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub name: String,
    pub exe: Option<String>,
    pub cmd: String,
    pub user: String,
    pub is_mine: bool,
    pub is_system: bool,
    pub priority: Option<&'static str>,
    pub cpu: f32,
    pub working_set: u64,
    pub private_bytes: u64,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub net_tx_bps: Option<f64>,
    pub net_rx_bps: Option<f64>,
    pub connections: u32,
    pub threads: u32,
    pub cpu_time_ms: u64,
    pub start_time: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcList {
    pub rows: Vec<ProcRow>,
    pub total_cpu: f32,
    pub logical_cpus: usize,
    pub net_tracking: bool,
    pub net_status: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcDetails {
    pub pid: u32,
    pub name: String,
    pub exe: Option<String>,
    pub cmd: Vec<String>,
    pub cwd: Option<String>,
    pub user: String,
    pub start_time: u64,
    pub environ: Vec<(String, String)>,
    pub modules: Vec<String>,
    pub files: Vec<String>,
    pub files_error: Option<String>,
    pub sockets: Vec<win::Socket>,
    pub affinity: Option<win::Affinity>,
}

pub struct ProcessManager {
    sys: System,
    users: Users,
    user_names: HashMap<String, String>,
    my_sid: Option<String>,
    last: Instant,
    pub net: net::NetTracker,
    primed: bool,
}

const SYSTEM_SIDS: [(&str, &str); 4] = [
    ("S-1-5-18", "SYSTEM"),
    ("S-1-5-19", "LOCAL SERVICE"),
    ("S-1-5-20", "NETWORK SERVICE"),
    ("S-1-5-90-0", "DWM"),
];

impl ProcessManager {
    pub fn new() -> Self {
        Self {
            sys: System::new().expect("sysinfo"),
            users: Users::new_with_refreshed_list().unwrap_or_else(|_| Users::new().expect("users")),
            user_names: HashMap::new(),
            my_sid: None,
            last: Instant::now(),
            net: net::NetTracker::new(),
            primed: false,
        }
    }

    fn user_name(&mut self, sid: &str) -> String {
        if let Some(n) = self.user_names.get(sid) {
            return n.clone();
        }
        let name = SYSTEM_SIDS
            .iter()
            .find(|(s, _)| sid == *s || (s.ends_with("-0") && sid.starts_with(&s[..s.len() - 1])))
            .map(|(_, n)| n.to_string())
            .or_else(|| {
                self.users
                    .iter()
                    .find(|u| u.id().to_string() == sid)
                    .map(|u| u.name().to_string())
            })
            .or_else(|| win::lookup_sid(sid))
            .unwrap_or_else(|| sid.to_string());
        self.user_names.insert(sid.to_string(), name.clone());
        name
    }

    fn refresh(&mut self) {
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_disk_usage()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_user(UpdateKind::OnlyIfNotSet);
        if !self.primed {
            self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
            std::thread::sleep(std::time::Duration::from_millis(250));
            self.primed = true;
            self.last = Instant::now();
        }
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    }

    pub fn list(&mut self) -> ProcList {
        let before = self.last;
        self.refresh();
        let dt = before.elapsed().as_secs_f64().max(0.05);
        self.last = Instant::now();

        if self.my_sid.is_none() {
            self.my_sid = self
                .sys
                .process(Pid::from_u32(std::process::id()))
                .and_then(|p| p.user_id())
                .map(|u| u.to_string());
        }
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let snapshot = win::toolhelp_snapshot();
        let conns = win::connection_counts();
        let net = self.net.rates();

        let procs: Vec<(u32, Option<String>, String, Option<String>, String, f32, u64, u64, u64, u64, u64, u64)> = self
            .sys
            .processes()
            .values()
            .map(|p| {
                let du = p.disk_usage();
                (
                    p.pid().as_u32(),
                    p.user_id().map(|u| u.to_string()),
                    p.name().to_string_lossy().into_owned(),
                    p.exe().map(|e| e.to_string_lossy().into_owned()),
                    p.cmd().iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join(" "),
                    p.cpu_usage() / ncpu as f32,
                    p.memory(),
                    p.virtual_memory(),
                    du.read_bytes,
                    du.written_bytes,
                    p.accumulated_cpu_time(),
                    p.start_time(),
                )
            })
            .collect();

        let mut rows = Vec::with_capacity(procs.len());
        let mut total_cpu = 0.0;
        for (pid, sid, name, exe, cmd, cpu, ws, private, rd, wr, cpu_ms, start) in procs {
            if pid == 0 {
                continue;
            }
            let th = snapshot.get(&pid);
            let user = match &sid {
                Some(s) => self.user_name(s),
                None if pid == 4 || name == "System" || name == "Registry" || name == "Memory Compression" => "SYSTEM".into(),
                None => "—".into(),
            };
            let is_system = SYSTEM_SIDS.iter().any(|(_, n)| *n == user) || pid == 4;
            let is_mine = sid.is_some() && sid == self.my_sid;
            total_cpu += cpu;
            let n = net.get(&pid);
            rows.push(ProcRow {
                pid,
                ppid: th.and_then(|t| (t.ppid != 0 && t.ppid != pid).then_some(t.ppid)),
                name: if name.is_empty() { th.map(|t| t.exe.clone()).unwrap_or_default() } else { name },
                exe,
                cmd,
                user,
                is_mine,
                is_system,
                priority: win::priority_class(pid),
                cpu,
                working_set: ws,
                private_bytes: private,
                disk_read_bps: rd as f64 / dt,
                disk_write_bps: wr as f64 / dt,
                net_tx_bps: self.net.active().then(|| n.map(|n| n.0).unwrap_or(0.0)),
                net_rx_bps: self.net.active().then(|| n.map(|n| n.1).unwrap_or(0.0)),
                connections: conns.get(&pid).cloned().unwrap_or(0),
                threads: th.map(|t| t.threads).unwrap_or(0),
                cpu_time_ms: cpu_ms,
                start_time: start,
            });
        }
        // Drop parent links to PIDs that no longer exist (Windows reuses PIDs
        // and never re-parents orphans), and to "parents" started after the child.
        let starts: HashMap<u32, u64> = rows.iter().map(|r| (r.pid, r.start_time)).collect();
        for r in rows.iter_mut() {
            if let Some(pp) = r.ppid {
                match starts.get(&pp) {
                    Some(ps) if *ps <= r.start_time || r.start_time == 0 => {}
                    _ => r.ppid = None,
                }
            }
        }
        ProcList {
            rows,
            total_cpu,
            logical_cpus: ncpu,
            net_tracking: self.net.active(),
            net_status: self.net.status().to_string(),
        }
    }

    /// All descendants of `pid` (children first, deepest first).
    fn descendants(&self, pid: u32) -> Vec<u32> {
        let snap = win::toolhelp_snapshot();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (p, t) in &snap {
            children.entry(t.ppid).or_default().push(*p);
        }
        let mut out = vec![];
        let mut seen = HashSet::new();
        fn walk(p: u32, ch: &HashMap<u32, Vec<u32>>, out: &mut Vec<u32>, seen: &mut HashSet<u32>) {
            if let Some(list) = ch.get(&p) {
                for c in list {
                    if *c != p && seen.insert(*c) {
                        walk(*c, ch, out, seen);
                        out.push(*c);
                    }
                }
            }
        }
        walk(pid, &children, &mut out, &mut seen);
        out
    }

    pub fn kill(&mut self, pids: &[u32], mode: &str) -> Vec<(u32, String)> {
        let mut errors = vec![];
        let own = std::process::id();
        for &pid in pids {
            if pid == own || pid <= 4 {
                errors.push((pid, "Refusing to terminate this process".into()));
                continue;
            }
            let r = match mode {
                "close" => win::close_windows(pid),
                "tree" => {
                    let mut res = Ok(());
                    for c in self.descendants(pid) {
                        if c != own {
                            if let Err(e) = win::terminate(c) {
                                res = Err(format!("child {c}: {e}"));
                            }
                        }
                    }
                    win::terminate(pid).and(res)
                }
                _ => win::terminate(pid),
            };
            if let Err(e) = r {
                errors.push((pid, e));
            }
        }
        errors
    }

    pub fn set_priority(&self, pids: &[u32], class: &str) -> Vec<(u32, String)> {
        pids.iter().filter_map(|&p| win::set_priority_class(p, class).err().map(|e| (p, e))).collect()
    }

    pub fn affinity(&self, pid: u32) -> Result<win::Affinity, String> {
        win::get_affinity(pid)
    }

    pub fn set_affinity(&self, pids: &[u32], mask: u64) -> Vec<(u32, String)> {
        pids.iter().filter_map(|&p| win::set_affinity(p, mask).err().map(|e| (p, e))).collect()
    }

    pub fn details(&mut self, pid: u32) -> Result<ProcDetails, String> {
        let spid = Pid::from_u32(pid);
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[spid]),
            false,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::Always)
                .with_cmd(UpdateKind::Always)
                .with_environ(UpdateKind::Always)
                .with_cwd(UpdateKind::Always)
                .with_user(UpdateKind::OnlyIfNotSet),
        );
        let p = self.sys.process(spid).ok_or("Process not found")?;
        let name = p.name().to_string_lossy().into_owned();
        let exe = p.exe().map(|e| e.to_string_lossy().into_owned());
        let cmd: Vec<String> = p.cmd().iter().map(|c| c.to_string_lossy().into_owned()).collect();
        let cwd = p.cwd().map(|c| c.to_string_lossy().into_owned());
        let start_time = p.start_time();
        let sid = p.user_id().map(|u| u.to_string());
        let mut environ: Vec<(String, String)> = p
            .environ()
            .iter()
            .filter_map(|e| {
                let s = e.to_string_lossy();
                // Skip the hidden "=C:=C:\dir" drive entries.
                let (k, v) = s[1..].split_once('=').map(|(k, v)| (format!("{}{}", &s[..1], k), v.to_string()))?;
                (!k.starts_with('=')).then_some((k, v))
            })
            .collect();
        environ.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
        let user = sid.map(|s| self.user_name(&s)).unwrap_or_else(|| "—".into());
        // Open files are resolved by the caller on a watchdog thread.
        let (files, files_error) = (vec![], None);
        let mut sockets = win::sockets(Some(pid));
        self.net.annotate(&mut sockets);
        Ok(ProcDetails {
            pid,
            name,
            exe,
            cmd,
            cwd,
            user,
            start_time,
            environ,
            modules: win::modules(pid).unwrap_or_default(),
            files,
            files_error,
            sockets,
            affinity: win::get_affinity(pid).ok(),
        })
    }
}

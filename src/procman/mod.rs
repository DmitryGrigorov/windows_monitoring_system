//! htop-style process manager backend.
//!
//! * `list()`      — full process table with tree info (ppid), user, priority,
//!                   CPU %, working set / private bytes, disk & network rates,
//!                   threads and CPU time (TIME+).
//! * actions       — priority class, WM_CLOSE / TerminateProcess / kill tree.
//!
//! Ported from the Tauri version. Not ported yet: per-process network traffic (ETW),
//! CPU affinity and the deep inspector (sockets, open files, modules, environment).
//!
//! Everything here runs only while the System monitor shows the process list
//! (thread `procman`, see `spawn`); the capsule hot path never touches it.

pub mod win;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, Users};

#[derive(Clone, Debug)]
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
    /// Выделенная видеопамять процесса (счётчик Windows «GPU Process Memory», как в Диспетчере задач).
    pub vram: u64,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub threads: u32,
    pub cpu_time_ms: u64,
    pub start_time: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ProcList {
    pub rows: Vec<ProcRow>,
}

pub struct ProcessManager {
    sys: System,
    users: Users,
    user_names: HashMap<String, String>,
    my_sid: Option<String>,
    last: Instant,
    primed: bool,
    /// Счётчики видеопамяти по процессам; `None`, если PDH недоступен.
    gpu: Option<crate::metrics::pdh::Pdh>,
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
            primed: false,
            gpu: crate::metrics::pdh::Pdh::new().map(|mut p| {
                p.add("vram", "\\GPU Process Memory(*)\\Dedicated Usage");
                p
            }),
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
        let vram = self.vram_by_pid();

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
                vram: vram.get(&pid).copied().unwrap_or(0),
                disk_read_bps: rd as f64 / dt,
                disk_write_bps: wr as f64 / dt,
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
        ProcList { rows }
    }

    /// Видеопамять по PID: экземпляры счётчика называются «pid_1234_luid_0x…_phys_0», у процесса
    /// их может быть несколько (по одному на адаптер) — складываем.
    fn vram_by_pid(&self) -> HashMap<u32, u64> {
        let mut out = HashMap::new();
        let Some(pdh) = &self.gpu else { return out };
        pdh.collect();
        for (name, value) in pdh.get_array("vram") {
            if let Some(pid) = vram_instance_pid(&name) {
                *out.entry(pid).or_insert(0) += value.max(0.0) as u64;
            }
        }
        out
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
}

/// PID из имени экземпляра счётчика «GPU Process Memory».
fn vram_instance_pid(instance: &str) -> Option<u32> {
    instance.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

// ---------------------------------------------------------------- thread

/// Что видит интерфейс: последняя таблица процессов и сообщения об ошибках действий.
#[derive(Default)]
pub struct Shared {
    /// Растёт с каждым обновлением таблицы.
    pub seq: u64,
    pub list: ProcList,
    /// Ошибки последнего действия (PID, текст на английском — переводится в интерфейсе).
    pub errors: Vec<(u32, String)>,
    pub errors_seq: u64,
}

pub enum Cmd {
    /// Список процессов показан (`Some(период, мс)`) или скрыт (`None` — поток спит,
    /// таблица процессов освобождается).
    Watch(Option<u64>),
    /// "close" | "terminate" | "tree"
    Kill(Vec<u32>, String),
    Priority(Vec<u32>, String),
}

/// Поток `procman`: обновляет таблицу, пока список процессов на экране, и выполняет действия.
pub fn spawn(ctx: egui::Context, shared: Arc<Mutex<Shared>>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    std::thread::Builder::new()
        .name("procman".into())
        .spawn(move || {
            let mut pm: Option<ProcessManager> = None;
            let mut period: Option<u64> = None;
            let mut next = Instant::now();
            loop {
                let cmd = match period {
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some(_) => rx.recv_timeout(next.saturating_duration_since(Instant::now())),
                };
                match cmd {
                    Ok(Cmd::Watch(p)) => {
                        if p.is_some() && period.is_none() {
                            next = Instant::now();
                        }
                        period = p;
                        if period.is_none() {
                            pm = None;
                        }
                        continue;
                    }
                    Ok(Cmd::Kill(pids, mode)) => {
                        let errors = pm.get_or_insert_with(ProcessManager::new).kill(&pids, &mode);
                        report(&shared, errors);
                        // результат действия должен появиться в таблице сразу
                        next = Instant::now() + Duration::from_millis(250);
                        ctx.request_repaint();
                        continue;
                    }
                    Ok(Cmd::Priority(pids, class)) => {
                        let errors = pm.get_or_insert_with(ProcessManager::new).set_priority(&pids, &class);
                        report(&shared, errors);
                        next = Instant::now() + Duration::from_millis(100);
                        ctx.request_repaint();
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let Some(ms) = period else { continue };
                // Debug: MHUD_DEMO_PROCS=1 — вымышленная таблица вместо настоящей (снимки для README без
                // процессов, имени пользователя и путей автора)
                let list = if cfg!(debug_assertions) && std::env::var_os("MHUD_DEMO_PROCS").is_some() {
                    demo_list(shared.lock().unwrap().seq)
                } else {
                    pm.get_or_insert_with(ProcessManager::new).list()
                };
                {
                    let mut s = shared.lock().unwrap();
                    s.seq += 1;
                    s.list = list;
                }
                ctx.request_repaint();
                next = Instant::now() + Duration::from_millis(ms.max(500));
            }
        })
        .expect("spawn procman thread");
    tx
}

/// Вымышленная машина для снимков: обычный набор программ деревом, пользователь `demo`, нагрузка
/// немного меняется от такта к такту (`tick`), чтобы таблица выглядела живой.
pub fn demo_list(tick: u64) -> ProcList {
    const MB: u64 = 1 << 20;
    // (pid, родитель, имя, пользователь, приоритет, CPU %, рабочий набор МБ, VRAM МБ, чтение / запись МБ/с, потоки, CPU-время с)
    #[rustfmt::skip]
    let table: [(u32, Option<u32>, &str, &str, &'static str, f32, u64, u64, f64, f64, u32, u64); 24] = [
        (4, None, "System", "SYSTEM", "normal", 0.3, 1, 0, 0.0, 0.2, 248, 9120),
        (612, None, "services.exe", "SYSTEM", "normal", 0.0, 9, 0, 0.0, 0.0, 9, 41),
        (1840, Some(612), "svchost.exe", "SYSTEM", "normal", 0.2, 31, 0, 0.0, 0.0, 22, 380),
        (1876, Some(612), "svchost.exe", "LOCAL SERVICE", "normal", 0.0, 12, 0, 0.0, 0.0, 7, 52),
        (2204, Some(612), "svchost.exe", "NETWORK SERVICE", "normal", 0.1, 18, 0, 0.0, 0.0, 11, 96),
        (3120, Some(612), "MsMpEng.exe", "SYSTEM", "normal", 1.4, 212, 0, 2.1, 0.0, 41, 2210),
        (1204, None, "dwm.exe", "DWM", "high", 2.1, 142, 186, 0.0, 0.0, 19, 3480),
        (5520, None, "explorer.exe", "demo", "normal", 0.4, 168, 24, 0.0, 0.0, 96, 1530),
        (8840, Some(5520), "chrome.exe", "demo", "normal", 1.8, 310, 0, 0.0, 0.4, 38, 2870),
        (8852, Some(8840), "chrome.exe", "demo", "normal", 2.6, 220, 412, 0.0, 0.0, 17, 1940),
        (8861, Some(8840), "chrome.exe", "demo", "normal", 0.9, 184, 0, 0.0, 0.0, 21, 760),
        (8874, Some(8840), "chrome.exe", "demo", "belowNormal", 0.2, 96, 0, 0.0, 0.0, 14, 120),
        (9312, Some(5520), "Code.exe", "demo", "normal", 1.1, 260, 38, 0.0, 0.1, 31, 1650),
        (9340, Some(9312), "Code.exe", "demo", "normal", 0.6, 410, 0, 0.0, 0.0, 24, 980),
        (9361, Some(9312), "rust-analyzer.exe", "demo", "normal", 3.4, 1240, 0, 0.6, 0.3, 28, 4410),
        (10120, Some(5520), "Spotify.exe", "demo", "normal", 0.5, 190, 64, 0.0, 0.0, 33, 610),
        (11008, Some(5520), "steam.exe", "demo", "normal", 0.3, 120, 28, 0.0, 0.0, 61, 450),
        (11540, Some(11008), "game.exe", "demo", "high", 31.0, 6200, 5900, 14.0, 0.8, 74, 15800),
        (12210, Some(5520), "WindowsTerminal.exe", "demo", "normal", 0.2, 88, 30, 0.0, 0.0, 26, 140),
        (12230, Some(12210), "pwsh.exe", "demo", "normal", 0.0, 74, 0, 0.0, 0.0, 18, 33),
        (12290, Some(12230), "cargo.exe", "demo", "normal", 12.5, 340, 0, 3.2, 6.4, 20, 210),
        (7300, Some(5520), "OneDrive.exe", "demo", "belowNormal", 0.3, 96, 0, 0.0, 1.8, 29, 380),
        (14020, Some(5520), "material-hud-native.exe", "demo", "normal", 0.6, 124, 12, 0.0, 0.0, 22, 95),
        (6110, None, "SearchIndexer.exe", "SYSTEM", "idle", 0.4, 48, 0, 0.9, 0.3, 16, 520),
    ];
    // спокойное «дыхание» нагрузки: у каждого процесса своя фаза
    let wobble = |pid: u32| 1.0 + 0.25 * ((tick as f32) * 0.9 + pid as f32 * 0.37).sin();
    let rows = table
        .iter()
        .map(|&(pid, ppid, name, user, priority, cpu, ws, vram, rd, wr, threads, secs)| {
            let w = wobble(pid);
            ProcRow {
                pid,
                ppid,
                name: name.into(),
                exe: None,
                cmd: String::new(),
                user: user.into(),
                is_mine: user == "demo",
                is_system: user != "demo",
                priority: Some(priority),
                cpu: cpu * w,
                working_set: ws * MB,
                private_bytes: ws * MB * 9 / 10,
                vram: vram * MB,
                disk_read_bps: rd * w as f64 * MB as f64,
                disk_write_bps: wr * w as f64 * MB as f64,
                threads,
                cpu_time_ms: secs * 1000 + tick * (cpu * 10.0) as u64,
                start_time: 0,
            }
        })
        .collect();
    ProcList { rows }
}

fn report(shared: &Arc<Mutex<Shared>>, errors: Vec<(u32, String)>) {
    let mut s = shared.lock().unwrap();
    s.errors = errors;
    s.errors_seq += 1;
}

// ---------------------------------------------------------------- projection

/// Строка таблицы на экране: процесс и его место в дереве.
#[derive(Clone, Debug, PartialEq)]
pub struct Visible {
    /// Индекс в `ProcList::rows`.
    pub idx: usize,
    pub depth: usize,
    pub has_children: bool,
    pub expanded: bool,
}

/// Плоская или древовидная (как F5 в htop) проекция таблицы процессов. В дереве фильтр оставляет
/// совпадения *и их предков*, чтобы ветка читалась; братья сортируются тем же сравнением.
pub fn project(rows: &[ProcRow], tree: bool, filtering: bool, matches: &dyn Fn(&ProcRow) -> bool, cmp: &dyn Fn(&ProcRow, &ProcRow) -> std::cmp::Ordering, collapsed: &HashSet<u32>) -> Vec<Visible> {
    if !tree {
        let mut idx: Vec<usize> = (0..rows.len()).filter(|&i| !filtering || matches(&rows[i])).collect();
        idx.sort_by(|&a, &b| cmp(&rows[a], &rows[b]));
        return idx.into_iter().map(|idx| Visible { idx, depth: 0, has_children: false, expanded: false }).collect();
    }
    let by_pid: HashMap<u32, usize> = rows.iter().enumerate().map(|(i, r)| (r.pid, i)).collect();
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut roots = vec![];
    for (i, r) in rows.iter().enumerate() {
        match r.ppid.and_then(|pp| by_pid.get(&pp)).filter(|&&p| p != i) {
            Some(&p) => children.entry(p).or_default().push(i),
            None => roots.push(i),
        }
    }
    // Какие узлы переживают фильтр: совпал сам или есть совпавший потомок.
    fn visit(i: usize, rows: &[ProcRow], ch: &HashMap<usize, Vec<usize>>, keep: &mut Vec<Option<bool>>, filtering: bool, matches: &dyn Fn(&ProcRow) -> bool) -> bool {
        if let Some(k) = keep[i] {
            return k;
        }
        keep[i] = Some(false); // защита от циклов
        let mut k = !filtering || matches(&rows[i]);
        if let Some(list) = ch.get(&i) {
            for &c in list {
                if visit(c, rows, ch, keep, filtering, matches) {
                    k = true;
                }
            }
        }
        keep[i] = Some(k);
        k
    }
    let mut keep = vec![None; rows.len()];
    for &r in &roots {
        visit(r, rows, &children, &mut keep, filtering, matches);
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(list: &[usize], depth: usize, rows: &[ProcRow], ch: &HashMap<usize, Vec<usize>>, keep: &[Option<bool>], filtering: bool, collapsed: &HashSet<u32>, cmp: &dyn Fn(&ProcRow, &ProcRow) -> std::cmp::Ordering, out: &mut Vec<Visible>) {
        let mut vis: Vec<usize> = list.iter().copied().filter(|&i| keep[i] == Some(true)).collect();
        vis.sort_by(|&a, &b| cmp(&rows[a], &rows[b]));
        for i in vis {
            let kids: Vec<usize> = ch.get(&i).map(|l| l.iter().copied().filter(|&c| keep[c] == Some(true)).collect()).unwrap_or_default();
            // при фильтре ветки всегда раскрыты, чтобы совпадения были видны
            let expanded = filtering || !collapsed.contains(&rows[i].pid);
            out.push(Visible { idx: i, depth, has_children: !kids.is_empty(), expanded });
            if !kids.is_empty() && expanded {
                walk(&kids, depth + 1, rows, ch, keep, filtering, collapsed, cmp, out);
            }
        }
    }
    let mut out = Vec::with_capacity(rows.len());
    walk(&roots, 0, rows, &children, &keep, filtering, collapsed, cmp, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pid: u32, ppid: Option<u32>, name: &str, cpu: f32) -> ProcRow {
        ProcRow { pid, ppid, name: name.into(), exe: None, cmd: String::new(), user: String::new(), is_mine: true, is_system: false, priority: None, cpu, working_set: 0, private_bytes: 0, vram: 0, disk_read_bps: 0.0, disk_write_bps: 0.0, threads: 1, cpu_time_ms: 0, start_time: 0 }
    }

    fn by_cpu(a: &ProcRow, b: &ProcRow) -> std::cmp::Ordering {
        b.cpu.partial_cmp(&a.cpu).unwrap()
    }

    #[test]
    fn tree_keeps_ancestors_of_matches_and_sorts_siblings() {
        let rows = vec![row(10, None, "shell", 1.0), row(11, Some(10), "child-a", 2.0), row(12, Some(10), "child-b", 5.0), row(20, None, "other", 9.0), row(13, Some(12), "grand", 0.0)];
        let none = HashSet::new();
        let all = project(&rows, true, false, &|_| true, &by_cpu, &none);
        assert_eq!(all.iter().map(|v| (rows[v.idx].pid, v.depth)).collect::<Vec<_>>(), [(20, 0), (10, 0), (12, 1), (13, 2), (11, 1)]);
        // фильтр по «grand»: остаётся ветка shell → child-b → grand
        let f = project(&rows, true, true, &|r| r.name == "grand", &by_cpu, &none);
        assert_eq!(f.iter().map(|v| rows[v.idx].pid).collect::<Vec<_>>(), [10, 12, 13]);
        // свёрнутый узел прячет потомков
        let collapsed: HashSet<u32> = [10].into();
        let c = project(&rows, true, false, &|_| true, &by_cpu, &collapsed);
        assert_eq!(c.iter().map(|v| rows[v.idx].pid).collect::<Vec<_>>(), [20, 10]);
        assert!(c[1].has_children && !c[1].expanded);
    }

    /// Долгоживущий дочерний процесс без окна — подопытный для действий.
    fn dummy() -> std::process::Child {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).creation_flags(0x0800_0000).spawn().expect("spawn ping")
    }

    #[test]
    fn lists_changes_priority_and_terminates_a_child() {
        let mut child = dummy();
        let pid = child.id();
        let mut pm = ProcessManager::new();
        let list = pm.list();
        let row = list.rows.iter().find(|r| r.pid == pid).expect("child is in the list");
        assert_eq!(row.ppid, Some(std::process::id()));
        assert!(row.name.to_lowercase().starts_with("ping") && row.is_mine && row.threads > 0);
        assert_eq!(row.priority, Some("normal"));

        assert!(pm.set_priority(&[pid], "belowNormal").is_empty());
        assert_eq!(win::priority_class(pid), Some("belowNormal"));
        assert_eq!(pm.set_priority(&[pid], "nonsense").len(), 1);

        // свой процесс и системные PID завершать нельзя
        assert_eq!(pm.kill(&[std::process::id(), 4], "terminate").len(), 2);
        // у ping нет окон: «закрыть окно» честно сообщает об этом
        assert_eq!(pm.kill(&[pid], "close").len(), 1);
        assert!(child.try_wait().unwrap().is_none());

        assert!(pm.kill(&[pid], "terminate").is_empty());
        assert!(child.wait().is_ok());
    }

    #[test]
    fn kill_tree_takes_the_descendants() {
        use std::os::windows::process::CommandExt;
        // cmd запускает ping и ждёт его: дерево из двух процессов
        let mut parent = std::process::Command::new("cmd").args(["/c", "ping -n 60 127.0.0.1 > nul"]).creation_flags(0x0800_0000).spawn().expect("spawn cmd");
        let mut pm = ProcessManager::new();
        // ждём, пока cmd запустит ping: при параллельных тестах это бывает дольше 700 мс
        let until = std::time::Instant::now() + Duration::from_secs(10);
        let mut kids = pm.descendants(parent.id());
        while kids.is_empty() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
            kids = pm.descendants(parent.id());
        }
        if kids.is_empty() {
            let _ = parent.kill();
            panic!("cmd should have a child");
        }
        assert!(pm.kill(&[parent.id()], "tree").is_empty());
        assert!(parent.wait().is_ok());
        // завершение асинхронное: процесс может ещё мгновение оставаться в снимке
        let until = std::time::Instant::now() + Duration::from_secs(5);
        let gone = || { let alive = win::toolhelp_snapshot(); kids.iter().all(|k| !alive.contains_key(k)) };
        while !gone() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(gone(), "descendants are gone");
    }

    /// Поток выполняет команды интерфейса и обновляет таблицу, пока список на экране.
    #[test]
    fn thread_lists_and_acts_on_a_child() {
        let mut child = dummy();
        let pid = child.id();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let tx = spawn(egui::Context::default(), shared.clone());
        let wait = |what: &str, ok: &dyn Fn(&Shared) -> bool| {
            let t = Instant::now();
            while !ok(&shared.lock().unwrap()) {
                assert!(t.elapsed() < Duration::from_secs(15), "не дождались: {what}");
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        // действие до показа списка тоже работает (таблица создаётся по требованию)
        tx.send(Cmd::Priority(vec![pid], "high".into())).unwrap();
        wait("приоритет", &|s| s.errors_seq == 1);
        assert!(shared.lock().unwrap().errors.is_empty());
        tx.send(Cmd::Watch(Some(500))).unwrap();
        wait("таблица", &|s| s.list.rows.iter().any(|r| r.pid == pid && r.priority == Some("high")));
        tx.send(Cmd::Priority(vec![pid], "nonsense".into())).unwrap();
        wait("ошибка", &|s| s.errors_seq == 2 && s.errors.len() == 1);
        tx.send(Cmd::Kill(vec![pid], "terminate".into())).unwrap();
        wait("завершение", &|s| s.errors_seq == 3);
        assert!(child.wait().is_ok());
        wait("процесс ушёл", &|s| !s.list.rows.iter().any(|r| r.pid == pid));
        tx.send(Cmd::Watch(None)).unwrap();
        drop(tx);
    }

    #[test]
    fn vram_instance_names() {
        assert_eq!(vram_instance_pid("pid_12345_luid_0x00000000_0x0000E6F4_phys_0"), Some(12345));
        assert_eq!(vram_instance_pid("_Total"), None);
    }

    #[test]
    fn flat_list_filters_and_sorts() {
        let rows = vec![row(1, None, "a", 1.0), row(2, Some(1), "b", 3.0), row(3, None, "ab", 2.0)];
        let f = project(&rows, false, true, &|r| r.name.contains('b'), &by_cpu, &HashSet::new());
        assert_eq!(f.iter().map(|v| rows[v.idx].pid).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn demo_list_is_a_consistent_tree_without_real_users() {
        let a = demo_list(0);
        let b = demo_list(7);
        let pids: HashSet<u32> = a.rows.iter().map(|r| r.pid).collect();
        assert_eq!(pids.len(), a.rows.len(), "PID не повторяются");
        assert!(a.rows.iter().all(|r| r.ppid.is_none_or(|p| pids.contains(&p))), "у каждого родителя есть строка");
        assert!(a.rows.iter().all(|r| r.exe.is_none() && r.cmd.is_empty()), "никаких путей");
        assert!(a.rows.iter().filter(|r| r.is_mine).all(|r| r.user == "demo"));
        assert_ne!(a.rows[17].cpu, b.rows[17].cpu, "нагрузка меняется от такта к такту");
    }

}

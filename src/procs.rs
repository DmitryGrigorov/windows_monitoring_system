//! Топ процессов для карточек (поток `procs`). Работает только пока открыта карточка CPU или
//! памяти: полный обход таблицы процессов — самый дорогой вызов sysinfo, на горячем пути
//! сборщика метрик ему не место. Карточка закрылась — таблица процессов освобождается.
use crate::metrics::model::ProcessInfo;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    Cpu,
    Memory,
}

/// Последний снимок топа; `seq` растёт с каждым обновлением.
#[derive(Default)]
pub struct Top {
    pub seq: u64,
    pub by: Option<By>,
    pub list: Vec<ProcessInfo>,
}

struct Inspector {
    sys: System,
}

impl Inspector {
    fn new() -> Option<Self> {
        let mut sys = System::new().ok()?;
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        // загрузке CPU по процессам нужны два замера
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(200)));
        Some(Self { sys })
    }

    fn top(&mut self, by: By, limit: usize) -> Vec<ProcessInfo> {
        // Debug: MHUD_DEMO_PROCS=1 — та же вымышленная таблица, что у менеджера процессов (снимки для README)
        #[cfg(debug_assertions)]
        if std::env::var_os("MHUD_DEMO_PROCS").is_some() {
            static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let tick = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut list: Vec<ProcessInfo> = crate::procman::demo_list(tick).rows.into_iter().map(|r| ProcessInfo { pid: r.pid, name: r.name, cpu: r.cpu, memory: r.working_set }).collect();
            match by {
                By::Memory => list.sort_by(|a, b| b.memory.cmp(&a.memory)),
                By::Cpu => list.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
            }
            list.truncate(limit);
            return list;
        }
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f32;
        let mut list: Vec<ProcessInfo> = self
            .sys
            .processes()
            .values()
            .filter(|p| p.pid().as_u32() != 0)
            .map(|p| ProcessInfo { pid: p.pid().as_u32(), name: p.name().to_string_lossy().into_owned(), cpu: p.cpu_usage() / ncpu, memory: p.memory() })
            .filter(|p| p.name != "System Idle Process")
            .collect();
        match by {
            By::Memory => list.sort_by(|a, b| b.memory.cmp(&a.memory)),
            By::Cpu => list.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
        }
        list.truncate(limit);
        list
    }
}

/// Команда потоку: какой топ нужен (`None` — карточка закрыта, поток спит).
pub fn spawn(ctx: egui::Context, shared: Arc<Mutex<Top>>) -> Sender<Option<By>> {
    let (tx, rx) = channel::<Option<By>>();
    std::thread::Builder::new()
        .name("procs".into())
        .spawn(move || {
            let mut want: Option<By> = None;
            let mut inspector: Option<Inspector> = None;
            loop {
                let cmd = match want {
                    // спим, пока карточка закрыта
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some(_) => rx.recv_timeout(Duration::from_secs(2)),
                };
                match cmd {
                    Ok(w) => {
                        if w == want {
                            continue;
                        }
                        want = w;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let Some(by) = want else {
                    inspector = None;
                    continue;
                };
                if inspector.is_none() {
                    inspector = Inspector::new();
                }
                let Some(ins) = inspector.as_mut() else { continue };
                let list = ins.top(by, 40);
                {
                    let mut s = shared.lock().unwrap();
                    s.seq += 1;
                    s.by = Some(by);
                    s.list = list;
                }
                ctx.request_repaint();
            }
        })
        .expect("spawn procs thread");
    tx
}

/// Строка списка «кто нагружает»: процессы с одним именем сложены (svchost × 12 — одна строка).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub value: f64,
    pub count: usize,
}

/// Складывает процессы по имени (без «.exe») и убирает нулевые.
pub fn group(list: &[ProcessInfo], by: By) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for p in list {
        let name = p.name.strip_suffix(".exe").or_else(|| p.name.strip_suffix(".EXE")).unwrap_or(&p.name);
        let value = match by {
            By::Cpu => p.cpu as f64,
            By::Memory => p.memory as f64,
        };
        match rows.iter_mut().find(|r| r.name == name) {
            Some(r) => {
                r.value += value;
                r.count += 1;
            }
            None => rows.push(Row { name: name.to_string(), value, count: 1 }),
        }
    }
    rows.retain(|r| r.value > 0.0);
    rows
}

/// Спокойный порядок: строка поднимается, только когда обгоняет соседа сверху на 25 % (и на
/// `min_gap` по абсолютной величине), поэтому два процесса с почти равной нагрузкой не меняются
/// местами каждое обновление. Новые строки входят снизу. Затем явные перевёртыши среди значений,
/// как они показаны на экране (`shown`), исправляются — список читается как рейтинг.
pub fn stable_rank(prev: &[String], rows: Vec<Row>, limit: usize, min_gap: f64, shown: impl Fn(f64) -> i64) -> Vec<Row> {
    let mut list: Vec<Row> = prev.iter().filter_map(|k| rows.iter().find(|r| &r.name == k).cloned()).collect();
    let mut fresh: Vec<Row> = rows.into_iter().filter(|r| !prev.contains(&r.name)).collect();
    fresh.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
    list.extend(fresh);
    for i in 1..list.len() {
        let mut j = i;
        while j > 0 && list[j].value > list[j - 1].value * 1.25 && list[j].value - list[j - 1].value > min_gap {
            list.swap(j, j - 1);
            j -= 1;
        }
    }
    // «0.0%» в рейтинге — шум: строки, которые на экране показали бы ноль, не выводятся
    list.retain(|r| shown(r.value) > 0);
    list.truncate(limit);
    for _ in 0..list.len() {
        let mut swapped = false;
        for i in 0..list.len().saturating_sub(1) {
            if shown(list[i].value) < shown(list[i + 1].value) {
                list.swap(i, i + 1);
                swapped = true;
            }
        }
        if !swapped {
            break;
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, value: f64) -> Row {
        Row { name: name.into(), value, count: 1 }
    }

    #[test]
    fn groups_by_name() {
        let p = |name: &str, cpu: f32| ProcessInfo { pid: 1, name: name.into(), cpu, memory: 0 };
        let rows = group(&[p("svchost.exe", 1.0), p("svchost.exe", 2.0), p("idle.exe", 0.0), p("code.exe", 4.0)], By::Cpu);
        assert_eq!(rows, vec![Row { name: "svchost".into(), value: 3.0, count: 2 }, Row { name: "code".into(), value: 4.0, count: 1 }]);
    }

    #[test]
    fn near_equal_rows_do_not_swap() {
        let prev = vec!["a".to_string(), "b".to_string()];
        let shown = |v: f64| (v * 10.0).round() as i64;
        // b чуть больше a, но показанные значения равны — порядок прежний
        let r = stable_rank(&prev, vec![row("a", 5.00), row("b", 5.04)], 5, 1.0, shown);
        assert_eq!(r.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        // явный обгон — меняются
        let r = stable_rank(&prev, vec![row("a", 5.0), row("b", 9.0)], 5, 1.0, shown);
        assert_eq!(r.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        // новая строка входит снизу и поднимается только при явной разнице
        let r = stable_rank(&prev, vec![row("a", 5.0), row("b", 4.0), row("c", 30.0)], 2, 1.0, shown);
        assert_eq!(r.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["c", "a"]);
        // показанные значения перевёрнуты (b обогнал, но не на 25 %) — исправляется по экрану
        let r = stable_rank(&prev, vec![row("a", 5.0), row("b", 6.0)], 5, 0.0, |v| v as i64);
        assert_eq!(r.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        // нули на экране не выводятся
        assert!(stable_rank(&[], vec![row("z", 0.01)], 5, 0.0, |v| v as i64).is_empty());
        let mem = group(&[ProcessInfo { pid: 1, name: "A.EXE".into(), cpu: 0.0, memory: 10 }], By::Memory);
        assert_eq!(mem, vec![Row { name: "A".into(), value: 10.0, count: 1 }]);
    }

    /// Поток просыпается по просьбе карточки, отдаёт топ и засыпает, когда карточку закрыли.
    #[test]
    fn thread_serves_top_while_wanted() {
        let shared = Arc::new(Mutex::new(Top::default()));
        let tx = spawn(egui::Context::default(), shared.clone());
        let wait = |by: By, seq: u64| {
            let t = std::time::Instant::now();
            loop {
                {
                    let s = shared.lock().unwrap();
                    if s.seq > seq && s.by == Some(by) {
                        assert!(!s.list.is_empty() && s.list.len() <= 40);
                        assert!(s.list.iter().all(|p| p.pid != 0 && p.name != "System Idle Process"));
                        return s.seq;
                    }
                }
                assert!(t.elapsed() < Duration::from_secs(15), "нет обновления");
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        tx.send(Some(By::Memory)).unwrap();
        let seq = wait(By::Memory, 0);
        {
            let s = shared.lock().unwrap();
            assert!(s.list.windows(2).all(|w| w[0].memory >= w[1].memory), "по памяти");
        }
        // повтор того же — без лишнего обхода
        tx.send(Some(By::Memory)).unwrap();
        tx.send(Some(By::Cpu)).unwrap();
        wait(By::Cpu, seq);
        tx.send(None).unwrap();
        drop(tx);
    }
}

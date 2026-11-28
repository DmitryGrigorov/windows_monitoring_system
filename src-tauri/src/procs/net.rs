//! Per-process and per-connection network throughput via ETW
//! (Microsoft-Windows-Kernel-Network). Windows has no unprivileged API for
//! per-process traffic; this works when the app runs elevated.

use super::win::Socket;
use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::trace::{stop_trace_by_name, UserTrace};
use ferrisetw::{EventRecord, SchemaLocator};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

const SESSION: &str = "MaterialHUD-NetTrace";
const KERNEL_NETWORK: &str = "7DD42A49-5329-4832-8DFD-43D979153A88";

/// (pid, local port, remote addr, remote port)
type ConnKey = (u32, u16, IpAddr, u16);

#[derive(Default)]
struct Counters {
    per_pid: HashMap<u32, (u64, u64)>,
    per_conn: HashMap<ConnKey, (u64, u64)>,
}

pub struct NetTracker {
    shared: Arc<Mutex<Counters>>,
    trace: Option<UserTrace>,
    status: String,
    prev_pid: HashMap<u32, (u64, u64)>,
    prev_conn: HashMap<ConnKey, (u64, u64)>,
    prev_t: Instant,
    prev_conn_t: Instant,
}

impl NetTracker {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(Counters::default()));
        let _ = stop_trace_by_name(SESSION);
        let s2 = shared.clone();
        let provider = Provider::by_guid(KERNEL_NETWORK)
            .any(0x30) // IPv4 | IPv6 keywords
            .add_callback(move |record: &EventRecord, locator: &SchemaLocator| {
                let (send, _v6) = match record.event_id() {
                    10 | 42 => (true, false),
                    11 | 43 => (false, false),
                    26 | 58 => (true, true),
                    27 | 59 => (false, true),
                    _ => return,
                };
                let Ok(schema) = locator.event_schema(record) else { return };
                let p = Parser::create(record, &schema);
                let pid: u32 = p.try_parse("PID").unwrap_or(0);
                let size: u32 = p.try_parse("size").unwrap_or(0);
                if pid == 0 || size == 0 {
                    return;
                }
                let raddr: Option<IpAddr> = p.try_parse("daddr").ok();
                let rport: Option<u16> = p.try_parse::<u16>("dport").ok().map(u16::from_be);
                let lport: Option<u16> = p.try_parse::<u16>("sport").ok().map(u16::from_be);
                let mut g = s2.lock();
                let e = g.per_pid.entry(pid).or_default();
                if send { e.0 += size as u64 } else { e.1 += size as u64 }
                if let (Some(a), Some(rp), Some(lp)) = (raddr, rport, lport) {
                    let c = g.per_conn.entry((pid, lp, a, rp)).or_default();
                    if send { c.0 += size as u64 } else { c.1 += size as u64 }
                }
            })
            .build();
        let (trace, status) = match UserTrace::new().named(SESSION.to_string()).enable(provider).start_and_process() {
            Ok(t) => (Some(t), "ok".to_string()),
            Err(e) => (None, format!("Per-process network needs Administrator ({e:?})")),
        };
        Self {
            shared,
            trace,
            status,
            prev_pid: HashMap::new(),
            prev_conn: HashMap::new(),
            prev_t: Instant::now(),
            prev_conn_t: Instant::now(),
        }
    }

    pub fn active(&self) -> bool {
        self.trace.is_some()
    }
    pub fn status(&self) -> &str {
        &self.status
    }

    /// (tx B/s, rx B/s) per PID since the previous call.
    pub fn rates(&mut self) -> HashMap<u32, (f64, f64)> {
        let dt = self.prev_t.elapsed().as_secs_f64().max(0.05);
        self.prev_t = Instant::now();
        let cur = self.shared.lock().per_pid.clone();
        let out = cur
            .iter()
            .map(|(pid, (tx, rx))| {
                let (ptx, prx) = self.prev_pid.get(pid).cloned().unwrap_or((*tx, *rx));
                (*pid, ((tx - ptx) as f64 / dt, (rx - prx) as f64 / dt))
            })
            .collect();
        self.prev_pid = cur;
        out
    }

    /// Fill byte totals / rates on TCP sockets from the ETW counters.
    pub fn annotate(&mut self, sockets: &mut [Socket]) {
        if !self.active() {
            return;
        }
        let dt = self.prev_conn_t.elapsed().as_secs_f64().max(0.05);
        self.prev_conn_t = Instant::now();
        let cur = self.shared.lock().per_conn.clone();
        for s in sockets.iter_mut() {
            let (Some(ra), Some(rp)) = (s.remote_addr.as_ref().and_then(|a| a.parse::<IpAddr>().ok()), s.remote_port) else {
                continue;
            };
            let key = (s.pid, s.local_port, ra, rp);
            if let Some((tx, rx)) = cur.get(&key) {
                s.tx_bytes = Some(*tx);
                s.rx_bytes = Some(*rx);
                if let Some((ptx, prx)) = self.prev_conn.get(&key) {
                    s.tx_bps = Some((tx - ptx) as f64 / dt);
                    s.rx_bps = Some((rx - prx) as f64 / dt);
                }
            } else {
                s.tx_bytes = Some(0);
                s.rx_bytes = Some(0);
            }
        }
        self.prev_conn = cur;
    }
}

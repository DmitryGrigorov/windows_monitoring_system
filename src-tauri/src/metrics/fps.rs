//! FPS / frame-time capture via ETW — the same mechanism PresentMon uses,
//! with zero injection into the game process (anti-cheat safe).
//!
//! We subscribe to the `Present_Start` events of the DXGI (D3D10/11/12, and
//! Vulkan/OpenGL titles presenting through the DXGI layer) and D3D9
//! providers. Each event carries the PID and a high-resolution timestamp, so
//! the delta between consecutive presents of one process is its frame time.
//!
//! Real-time ETW sessions require Administrator rights (or membership in the
//! "Performance Log Users" group). Without them `available` is false and the
//! UI shows a hint.

use super::model::FpsMetrics;
use ferrisetw::provider::Provider;
use ferrisetw::trace::{stop_trace_by_name, UserTrace};
use ferrisetw::parser::Parser;
use ferrisetw::{EventRecord, SchemaLocator};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const SESSION: &str = "MaterialHUD-PresentTrace";
const DXGI: &str = "CA11C036-0102-4A2D-A6AD-F03CFED5D3C9";
const D3D9: &str = "783ACA0A-790E-4D7F-8451-AA850511C6B9";
const DXGI_PRESENT_START: u16 = 42;
const DXGI_PRESENT_MPO_START: u16 = 55;
const D3D9_PRESENT_START: u16 = 1;
/// 100 ns ticks per second (ETW timestamps are FILETIME).
const TICKS: i64 = 10_000_000;
const WINDOW_TICKS: i64 = 30 * TICKS;

#[derive(Default)]
struct ProcFrames {
    last_ts: i64,
    frames: VecDeque<(i64, f32)>,
}

/// Frames are tracked per (PID, swap chain): a process with several windows /
/// swap chains (browsers, launchers, games with a second view) would otherwise
/// interleave two streams and show bogus near-zero frame times.
type Key = (u32, u64);

#[derive(Default)]
struct Shared {
    procs: HashMap<Key, ProcFrames>,
}

fn swapchain(record: &EventRecord, locator: &SchemaLocator) -> u64 {
    let Ok(schema) = locator.event_schema(record) else { return 0 };
    let parser = Parser::create(record, &schema);
    for name in ["pIDXGISwapChain", "pSwapchain", "pSwapChain", "SwapChain"] {
        if let Ok(v) = parser.try_parse::<u64>(name) {
            return v;
        }
        if let Ok(v) = parser.try_parse::<u32>(name) {
            return v as u64;
        }
    }
    0
}

pub struct FpsCollector {
    shared: Arc<Mutex<Shared>>,
    _trace: Option<UserTrace>,
    status: String,
    own_pid: u32,
    last_pid: Option<Key>,
    last_emitted_ts: i64,
    names: HashMap<u32, String>,
}

fn now_ticks() -> i64 {
    let ft: FILETIME = unsafe { GetSystemTimePreciseAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(path.rsplit('\\').next().unwrap_or(&path).to_string())
    }
}

fn foreground_pid() -> Option<u32> {
    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

impl FpsCollector {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut s = Self {
            shared: shared.clone(),
            _trace: None,
            status: String::new(),
            own_pid: std::process::id(),
            last_pid: None,
            last_emitted_ts: 0,
            names: HashMap::new(),
        };
        // A previous crashed instance may have left the session running.
        let _ = stop_trace_by_name(SESSION);

        let make_cb = |accept: &'static [u16]| {
            let shared = shared.clone();
            move |record: &EventRecord, locator: &SchemaLocator| {
                if !accept.contains(&record.event_id()) {
                    return;
                }
                let pid = record.process_id();
                let ts = record.raw_timestamp();
                let sc = swapchain(record, locator);
                let mut g = shared.lock();
                let p = g.procs.entry((pid, sc)).or_default();
                if p.last_ts != 0 && ts > p.last_ts {
                    let dt = ts - p.last_ts;
                    if dt < TICKS {
                        p.frames.push_back((ts, dt as f32 / 10_000.0));
                    }
                }
                p.last_ts = ts;
                while p.frames.front().map(|f| ts - f.0 > WINDOW_TICKS).unwrap_or(false) {
                    p.frames.pop_front();
                }
            }
        };

        let dxgi = Provider::by_guid(DXGI)
            .add_callback(make_cb(&[DXGI_PRESENT_START, DXGI_PRESENT_MPO_START]))
            .build();
        let d3d9 = Provider::by_guid(D3D9).add_callback(make_cb(&[D3D9_PRESENT_START])).build();

        match UserTrace::new().named(SESSION.to_string()).enable(dxgi).enable(d3d9).start_and_process() {
            Ok(t) => {
                s._trace = Some(t);
                s.status = "ok".into();
            }
            Err(e) => {
                s.status = format!("ETW unavailable ({e:?}). Run as Administrator to capture FPS.");
            }
        }
        s
    }

    pub fn available(&self) -> bool {
        self._trace.is_some()
    }

    fn name_of(&mut self, pid: u32) -> String {
        self.names
            .entry(pid)
            .or_insert_with(|| process_name(pid).unwrap_or_else(|| format!("PID {pid}")))
            .clone()
    }

    pub fn snapshot(&mut self) -> FpsMetrics {
        if !self.available() {
            return FpsMetrics { available: false, status: self.status.clone(), ..Default::default() };
        }
        let now = now_ticks();
        // Choose target: the foreground process if it presents, otherwise the
        // busiest presenter (ignoring ourselves and WebView2 / DWM helpers).
        // Per PID keep only its busiest swap chain.
        let candidates: Vec<(Key, usize)> = {
            let mut g = self.shared.lock();
            g.procs.retain(|_, p| now - p.last_ts < 10 * TICKS);
            let mut best: HashMap<u32, (Key, usize)> = HashMap::new();
            for (key, p) in g.procs.iter().filter(|(_, p)| now - p.last_ts < 3 * TICKS) {
                let n = p.frames.iter().filter(|f| now - f.0 < 3 * TICKS).count();
                let e = best.entry(key.0).or_insert((*key, n));
                if n > e.1 {
                    *e = (*key, n);
                }
            }
            best.into_values().collect()
        };
        let fg = foreground_pid();
        let mut eligible: Vec<(Key, usize)> = Vec::new();
        for (key, n) in candidates {
            let pid = key.0;
            if pid == self.own_pid || n < 5 {
                continue;
            }
            let name = self.name_of(pid).to_ascii_lowercase();
            if name.contains("msedgewebview2") || name == "dwm.exe" || name == "material-hud.exe" {
                continue;
            }
            eligible.push((key, n));
        }
        let target = fg
            .and_then(|f| eligible.iter().find(|(k, _)| k.0 == f).map(|(k, _)| *k))
            .or_else(|| eligible.iter().max_by_key(|(_, n)| *n).map(|(k, _)| *k));

        let Some(key) = target else {
            self.last_pid = None;
            return FpsMetrics { available: true, status: "Waiting for a 3D application…".into(), ..Default::default() };
        };
        let pid = key.0;
        if self.last_pid != Some(key) {
            self.last_pid = Some(key);
            self.last_emitted_ts = 0;
        }
        let process = Some(self.name_of(pid));
        let g = self.shared.lock();
        let Some(p) = g.procs.get(&key) else { return FpsMetrics::default() };
        let latest = p.last_ts;

        // ETW delivers in ~1 s batches, so windows are anchored on the latest
        // event rather than on wall clock time.
        let in_window = |ticks: i64| p.frames.iter().filter(move |f| latest - f.0 <= ticks);
        let cur: Vec<f32> = in_window(TICKS).map(|f| f.1).collect();
        let fps = (!cur.is_empty()).then(|| 1000.0 * cur.len() as f32 / cur.iter().sum::<f32>());
        let all: Vec<f32> = p.frames.iter().map(|f| f.1).collect();
        let avg_fps = (!all.is_empty()).then(|| 1000.0 * all.len() as f32 / all.iter().sum::<f32>());
        let low1 = if all.len() >= 20 {
            let mut sorted = all.clone();
            sorted.sort_by(|a, b| b.partial_cmp(a).unwrap());
            let n = (sorted.len() / 100).max(1);
            let worst = sorted[..n].iter().sum::<f32>() / n as f32;
            Some(1000.0 / worst)
        } else {
            None
        };
        let new: Vec<f32> = p
            .frames
            .iter()
            .filter(|f| f.0 > self.last_emitted_ts)
            .map(|f| f.1)
            .collect();
        let new = if new.len() > 600 { new[new.len() - 600..].to_vec() } else { new };
        let last_frametime_ms = p.frames.back().map(|f| f.1);
        drop(g);
        self.last_emitted_ts = latest;

        FpsMetrics {
            available: true,
            status: "ok".into(),
            pid: Some(pid),
            process,
            fps,
            avg_fps,
            low1,
            last_frametime_ms,
            frametimes: new,
        }
    }
}

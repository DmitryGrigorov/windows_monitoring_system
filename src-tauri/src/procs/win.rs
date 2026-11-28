//! Raw Win32 helpers for the process manager.

use serde::Serialize;
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{LookupAccountSidW, PSID, SID_NAME_USE};
use windows::Win32::Storage::FileSystem::{GetFileType, GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, FILE_TYPE_DISK};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::{K32EnumProcessModulesEx, K32GetModuleFileNameExW, LIST_MODULES_ALL};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, GW_OWNER, WM_CLOSE,
};

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<Handle, String> {
    unsafe { OpenProcess(access, false, pid) }.map(Handle).map_err(|e| e.message().to_string())
}

// ---------------------------------------------------------------- tree

pub struct ThInfo {
    pub ppid: u32,
    pub threads: u32,
    pub exe: String,
}

/// One cheap kernel snapshot gives parent PIDs and thread counts for all
/// processes (sysinfo's parent() is also from here, threads are not).
pub fn toolhelp_snapshot() -> HashMap<u32, ThInfo> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let snap = Handle(snap);
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap.0, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.insert(
                    e.th32ProcessID,
                    ThInfo { ppid: e.th32ParentProcessID, threads: e.cntThreads, exe: String::from_utf16_lossy(&e.szExeFile[..len]) },
                );
                if Process32NextW(snap.0, &mut e).is_err() {
                    break;
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- priority / affinity

pub fn priority_class(pid: u32) -> Option<&'static str> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let c = unsafe { GetPriorityClass(h.0) };
    Some(match PROCESS_CREATION_FLAGS(c) {
        REALTIME_PRIORITY_CLASS => "realtime",
        HIGH_PRIORITY_CLASS => "high",
        ABOVE_NORMAL_PRIORITY_CLASS => "aboveNormal",
        NORMAL_PRIORITY_CLASS => "normal",
        BELOW_NORMAL_PRIORITY_CLASS => "belowNormal",
        IDLE_PRIORITY_CLASS => "idle",
        _ => return None,
    })
}

pub fn set_priority_class(pid: u32, class: &str) -> Result<(), String> {
    let flag = match class {
        "realtime" => REALTIME_PRIORITY_CLASS,
        "high" => HIGH_PRIORITY_CLASS,
        "aboveNormal" => ABOVE_NORMAL_PRIORITY_CLASS,
        "normal" => NORMAL_PRIORITY_CLASS,
        "belowNormal" => BELOW_NORMAL_PRIORITY_CLASS,
        "idle" => IDLE_PRIORITY_CLASS,
        _ => return Err(format!("unknown priority {class}")),
    };
    let h = open(pid, PROCESS_SET_INFORMATION)?;
    unsafe { SetPriorityClass(h.0, flag) }.map_err(|e| e.message().to_string())
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Affinity {
    pub process_mask: u64,
    pub system_mask: u64,
}

pub fn get_affinity(pid: u32) -> Result<Affinity, String> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let (mut p, mut s) = (0usize, 0usize);
    unsafe { GetProcessAffinityMask(h.0, &mut p, &mut s) }.map_err(|e| e.message().to_string())?;
    Ok(Affinity { process_mask: p as u64, system_mask: s as u64 })
}

pub fn set_affinity(pid: u32, mask: u64) -> Result<(), String> {
    if mask == 0 {
        return Err("At least one CPU must be selected".into());
    }
    let h = open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)?;
    unsafe { SetProcessAffinityMask(h.0, mask as usize) }.map_err(|e| e.message().to_string())
}

// ---------------------------------------------------------------- termination

pub fn terminate(pid: u32) -> Result<(), String> {
    let h = open(pid, PROCESS_TERMINATE)?;
    unsafe { TerminateProcess(h.0, 1) }.map_err(|e| e.message().to_string())
}

/// Graceful close: post WM_CLOSE to every visible top-level window of the
/// process (what clicking the ✕ button does).
pub fn close_windows(pid: u32) -> Result<(), String> {
    struct Ctx {
        pid: u32,
        hwnds: Vec<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        let mut p = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut p));
        if p == ctx.pid && IsWindowVisible(hwnd).as_bool() && GetWindow(hwnd, GW_OWNER).map(|o| o.0.is_null()).unwrap_or(true) {
            ctx.hwnds.push(hwnd);
        }
        TRUE
    }
    let mut ctx = Ctx { pid, hwnds: vec![] };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    if ctx.hwnds.is_empty() {
        return Err("Process has no windows — use Terminate".into());
    }
    for h in ctx.hwnds {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- users

pub fn lookup_sid(sid: &str) -> Option<String> {
    unsafe {
        let mut psid = PSID::default();
        ConvertStringSidToSidW(&HSTRING::from(sid), &mut psid).ok()?;
        let mut name = [0u16; 256];
        let mut domain = [0u16; 256];
        let (mut nl, mut dl) = (256u32, 256u32);
        let mut use_ = SID_NAME_USE::default();
        let r = LookupAccountSidW(None, psid, Some(PWSTR(name.as_mut_ptr())), &mut nl, Some(PWSTR(domain.as_mut_ptr())), &mut dl, &mut use_);
        let _ = LocalFree(Some(HLOCAL(psid.0)));
        r.ok()?;
        Some(String::from_utf16_lossy(&name[..nl as usize]))
    }
}

// ---------------------------------------------------------------- sockets

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Socket {
    pub proto: &'static str,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: Option<String>,
    pub remote_port: Option<u16>,
    pub state: &'static str,
    pub pid: u32,
    pub tx_bytes: Option<u64>,
    pub rx_bytes: Option<u64>,
    pub tx_bps: Option<f64>,
    pub rx_bps: Option<f64>,
}

fn tcp_state(s: u32) -> &'static str {
    match s {
        1 => "CLOSED",
        2 => "LISTENING",
        3 => "SYN_SENT",
        4 => "SYN_RECEIVED",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT_1",
        7 => "FIN_WAIT_2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => "UNKNOWN",
    }
}

fn port(p: u32) -> u16 {
    u16::from_be(p as u16)
}

unsafe fn table<F>(f: F) -> Vec<u8>
where
    F: Fn(Option<*mut core::ffi::c_void>, *mut u32) -> u32,
{
    let mut size = 0u32;
    f(None, &mut size);
    for _ in 0..4 {
        let mut buf = vec![0u8; size as usize + 4096];
        size = buf.len() as u32;
        if f(Some(buf.as_mut_ptr() as _), &mut size) == 0 {
            return buf;
        }
    }
    vec![]
}

/// All TCP/UDP endpoints (IPv4 + IPv6), optionally for one PID.
pub fn sockets(only: Option<u32>) -> Vec<Socket> {
    let mut out = vec![];
    let keep = |pid: u32| only.map(|o| o == pid).unwrap_or(true);
    unsafe {
        let b = table(|p, s| GetExtendedTcpTable(p, s, false, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0));
        if !b.is_empty() {
            let t = &*(b.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
            for r in std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize) {
                if !keep(r.dwOwningPid) {
                    continue;
                }
                let st = tcp_state(r.dwState);
                out.push(Socket {
                    proto: "TCP",
                    local_addr: Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).to_string(),
                    local_port: port(r.dwLocalPort),
                    remote_addr: (st != "LISTENING").then(|| Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes()).to_string()),
                    remote_port: (st != "LISTENING").then(|| port(r.dwRemotePort)),
                    state: st,
                    pid: r.dwOwningPid,
                    tx_bytes: None,
                    rx_bytes: None,
                    tx_bps: None,
                    rx_bps: None,
                });
            }
        }
        let b = table(|p, s| GetExtendedTcpTable(p, s, false, AF_INET6, TCP_TABLE_OWNER_PID_ALL, 0));
        if !b.is_empty() {
            let t = &*(b.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
            for r in std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize) {
                if !keep(r.dwOwningPid) {
                    continue;
                }
                let st = tcp_state(r.dwState);
                out.push(Socket {
                    proto: "TCP6",
                    local_addr: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                    local_port: port(r.dwLocalPort),
                    remote_addr: (st != "LISTENING").then(|| Ipv6Addr::from(r.ucRemoteAddr).to_string()),
                    remote_port: (st != "LISTENING").then(|| port(r.dwRemotePort)),
                    state: st,
                    pid: r.dwOwningPid,
                    tx_bytes: None,
                    rx_bytes: None,
                    tx_bps: None,
                    rx_bps: None,
                });
            }
        }
        let b = table(|p, s| GetExtendedUdpTable(p, s, false, AF_INET, UDP_TABLE_OWNER_PID, 0));
        if !b.is_empty() {
            let t = &*(b.as_ptr() as *const MIB_UDPTABLE_OWNER_PID);
            for r in std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize) {
                if !keep(r.dwOwningPid) {
                    continue;
                }
                out.push(Socket {
                    proto: "UDP",
                    local_addr: Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).to_string(),
                    local_port: port(r.dwLocalPort),
                    remote_addr: None,
                    remote_port: None,
                    state: "—",
                    pid: r.dwOwningPid,
                    tx_bytes: None,
                    rx_bytes: None,
                    tx_bps: None,
                    rx_bps: None,
                });
            }
        }
        let b = table(|p, s| GetExtendedUdpTable(p, s, false, AF_INET6, UDP_TABLE_OWNER_PID, 0));
        if !b.is_empty() {
            let t = &*(b.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID);
            for r in std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize) {
                if !keep(r.dwOwningPid) {
                    continue;
                }
                out.push(Socket {
                    proto: "UDP6",
                    local_addr: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                    local_port: port(r.dwLocalPort),
                    remote_addr: None,
                    remote_port: None,
                    state: "—",
                    pid: r.dwOwningPid,
                    tx_bytes: None,
                    rx_bytes: None,
                    tx_bps: None,
                    rx_bps: None,
                });
            }
        }
    }
    out
}

/// Number of ESTABLISHED TCP connections per PID (for the "Active network" chip).
pub fn connection_counts() -> HashMap<u32, u32> {
    let mut m = HashMap::new();
    for s in sockets(None) {
        if s.state == "ESTABLISHED" {
            *m.entry(s.pid).or_insert(0) += 1;
        }
    }
    m
}

// ---------------------------------------------------------------- modules / files

pub fn modules(pid: u32) -> Result<Vec<String>, String> {
    let h = open(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)?;
    let mut mods = vec![HMODULE::default(); 2048];
    let mut needed = 0u32;
    unsafe {
        if !K32EnumProcessModulesEx(h.0, mods.as_mut_ptr(), (mods.len() * std::mem::size_of::<HMODULE>()) as u32, &mut needed, LIST_MODULES_ALL.0).as_bool() {
            return Err(windows::core::Error::from_thread().message().to_string());
        }
        let n = (needed as usize / std::mem::size_of::<HMODULE>()).min(mods.len());
        let mut out = Vec::with_capacity(n);
        let mut buf = [0u16; 1024];
        for m in &mods[..n] {
            let len = K32GetModuleFileNameExW(Some(h.0), Some(*m), &mut buf);
            if len > 0 {
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
        }
        Ok(out)
    }
}

#[repr(C)]
struct HandleEntry {
    handle_value: HANDLE,
    handle_count: usize,
    pointer_count: usize,
    granted_access: u32,
    object_type_index: u32,
    handle_attributes: u32,
    reserved: u32,
}
#[repr(C)]
struct HandleSnapshot {
    number_of_handles: usize,
    reserved: usize,
    handles: [HandleEntry; 1],
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(h: HANDLE, class: u32, info: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32;
}
const PROCESS_HANDLE_INFORMATION: u32 = 51;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC0000004u32 as i32;

/// Open file handles of a process: snapshot its handle table
/// (ProcessHandleInformation, Win8+), duplicate each handle into our process
/// and resolve disk files with GetFinalPathNameByHandle. Pipes and other
/// non-disk objects are skipped, which avoids the classic NtQueryObject hang.
pub fn open_files(pid: u32) -> Result<Vec<String>, String> {
    let h = open(pid, PROCESS_DUP_HANDLE | PROCESS_QUERY_INFORMATION)
        .map_err(|e| format!("{e} (run as Administrator to inspect other users' processes)"))?;
    let mut size = 64 * 1024u32;
    let buf = loop {
        let mut buf: Vec<u64> = vec![0; size as usize / 8];
        let mut ret = 0u32;
        let st = unsafe { NtQueryInformationProcess(h.0, PROCESS_HANDLE_INFORMATION, buf.as_mut_ptr() as _, size, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH {
            size = ret.max(size * 2);
            if size > 64 * 1024 * 1024 {
                return Err("Handle table too large".into());
            }
            continue;
        }
        if st < 0 {
            return Err(format!("NtQueryInformationProcess failed: 0x{:08X}", st as u32));
        }
        break buf;
    };
    let snap = unsafe { &*(buf.as_ptr() as *const HandleSnapshot) };
    let entries = unsafe { std::slice::from_raw_parts(snap.handles.as_ptr(), snap.number_of_handles) };
    let me = unsafe { GetCurrentProcess() };
    let mut out = vec![];
    let mut path = vec![0u16; 1024];
    for e in entries {
        // Access masks typical of synchronous pipes — skip defensively.
        if matches!(e.granted_access, 0x0012019F | 0x001A019F | 0x00120189 | 0x00100000) {
            continue;
        }
        let mut dup = HANDLE::default();
        let ok = unsafe { DuplicateHandle(h.0, e.handle_value, me, &mut dup, 0, false, DUPLICATE_SAME_ACCESS) };
        if ok.is_err() {
            continue;
        }
        let dup = Handle(dup);
        if unsafe { GetFileType(dup.0) } != FILE_TYPE_DISK {
            continue;
        }
        let n = unsafe { GetFinalPathNameByHandleW(dup.0, &mut path, FILE_NAME_NORMALIZED) } as usize;
        if n > 0 && n < path.len() {
            let s = String::from_utf16_lossy(&path[..n]);
            out.push(s.strip_prefix("\\\\?\\").map(str::to_string).unwrap_or(s));
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

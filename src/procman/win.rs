//! Raw Win32 helpers for the process manager (ported from the Tauri version; the inspector
//! parts — sockets, modules, open files, affinity — are not ported yet).

use std::collections::HashMap;
use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{LookupAccountSidW, PSID, SID_NAME_USE};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, GW_OWNER, WM_CLOSE};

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

// ---------------------------------------------------------------- priority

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

#[cfg(test)]
mod tests {
    #[test]
    fn well_known_sids_and_missing_processes() {
        // «Локальная система» — имя зависит от языка Windows, но оно есть
        assert!(super::lookup_sid("S-1-5-18").is_some_and(|n| !n.is_empty()));
        assert_eq!(super::lookup_sid("не SID"), None);
        assert!(super::terminate(u32::MAX - 1).is_err());
        // у этого тестового процесса видимых окон нет
        assert!(super::close_windows(std::process::id()).is_err());
    }
}

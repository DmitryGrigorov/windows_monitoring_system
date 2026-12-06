//! Where the Windows 11 taskbar is busy (thread `taskbar-layout`, every 1.5 s).
//!
//! The band must not cover Start, Search, Task View, the Widgets (weather) button, Copilot,
//! the app buttons or the tray — and their positions depend on the alignment (centered /
//! left), on Widgets being on, on how many apps are pinned or running. The legacy Win32
//! child windows (`Start`, `MSTaskSwWClass`) are stale compatibility stubs on Windows 11
//! (e.g. MSTaskSwWClass said 950–1434 while the app buttons were at 1039–1655), so the real
//! rectangles come from UI Automation of the XAML taskbar: `Shell_TrayWnd` →
//! `Windows.UI.Composition.DesktopWindowContentBridge` → descendants (~40 elements, ~35 ms).
//!
//! UIA calls go to explorer.exe synchronously; they run here, never on the `taskbar` thread,
//! so a busy explorer can only delay this thread (UIA does not attach input queues).
//! The result is a list of busy spans along the taskbar (x for a horizontal taskbar).

use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW};

/// Busy spans `(from, to)` in physical px along the taskbar's long axis; empty until the first scan.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Layout {
    pub busy: Vec<(i32, i32)>,
    /// The span of the notification area (tray), if found.
    pub tray: Option<(i32, i32)>,
    /// Where the Start button begins (the registry value `TaskbarAl` proved unreliable on new builds).
    pub start: Option<i32>,
    /// The scan succeeded (XAML taskbar with UI Automation); otherwise callers keep the old placement.
    pub ok: bool,
}

static LAYOUT: Mutex<Option<Layout>> = Mutex::new(None);

pub fn current() -> Layout {
    LAYOUT.lock().unwrap().clone().unwrap_or_default()
}

/// Elements that occupy taskbar space (AutomationId or ClassName).
fn is_item(id: &str, class: &str) -> bool {
    matches!(id, "StartButton" | "SearchButton" | "SearchBox" | "TaskViewButton" | "WidgetsButton" | "CopilotButton" | "ChatButton")
        || class == "Taskbar.TaskListButtonAutomationPeer"
        || class.starts_with("SystemTray.")
}

fn scan(uia: &IUIAutomation) -> Option<Layout> {
    unsafe {
        let tb = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok().filter(|h| !h.0.is_null())?;
        let bridge = FindWindowExW(Some(tb), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), PCWSTR::null()).ok().filter(|h: &HWND| !h.0.is_null())?;
        let root = uia.ElementFromHandle(bridge).ok()?;
        let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition().ok()?).ok()?;
        let n = all.Length().ok()?;
        let mut tb_rect = RECT::default();
        windows::Win32::UI::WindowsAndMessaging::GetWindowRect(tb, &mut tb_rect).ok()?;
        let horizontal = (tb_rect.right - tb_rect.left) >= (tb_rect.bottom - tb_rect.top);
        let mut busy: Vec<(i32, i32)> = Vec::new();
        let mut tray: Option<(i32, i32)> = None;
        let mut start: Option<i32> = None;
        for i in 0..n {
            let Ok(e) = all.GetElement(i) else { continue };
            let id = e.CurrentAutomationId().map(|s| s.to_string()).unwrap_or_default();
            let class = e.CurrentClassName().map(|s| s.to_string()).unwrap_or_default();
            if !is_item(&id, &class) {
                continue;
            }
            let Ok(r) = e.CurrentBoundingRectangle() else { continue };
            if r.right <= r.left || r.bottom <= r.top {
                continue;
            }
            let span = if horizontal { (r.left, r.right) } else { (r.top, r.bottom) };
            if id == "StartButton" {
                start = Some(span.0);
            }
            if class.starts_with("SystemTray.") {
                tray = Some(tray.map_or(span, |(a, b)| (a.min(span.0), b.max(span.1))));
            }
            busy.push(span);
        }
        if busy.is_empty() {
            return None;
        }
        // Merge touching spans (buttons sit edge to edge).
        busy.sort();
        let mut merged: Vec<(i32, i32)> = Vec::new();
        for (a, b) in busy {
            match merged.last_mut() {
                Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        Some(Layout { busy: merged, tray, start, ok: true })
    }
}

pub fn spawn() {
    std::thread::Builder::new()
        .name("taskbar-layout".into())
        .spawn(|| {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let uia: Option<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
            let Some(uia) = uia else {
                eprintln!("UI Automation unavailable: the band keeps the default placement");
                return;
            };
            loop {
                let l = scan(&uia).unwrap_or_default();
                *LAYOUT.lock().unwrap() = Some(l);
                std::thread::sleep(Duration::from_millis(1500));
            }
        })
        .expect("spawn taskbar-layout thread");
}

/// Free spans of `[lo, hi)` between the busy ones.
fn gaps(l: &Layout, lo: i32, hi: i32) -> Vec<(i32, i32)> {
    let mut gaps: Vec<(i32, i32)> = Vec::new();
    let mut cur = lo;
    for &(a, b) in &l.busy {
        if a > cur {
            gaps.push((cur, a.min(hi)));
        }
        cur = cur.max(b);
    }
    if cur < hi {
        gaps.push((cur, hi));
    }
    gaps
}

/// Ширина самого широкого свободного участка (физические пиксели); `None` — раскладка неизвестна.
pub fn widest(l: &Layout, lo: i32, hi: i32) -> Option<i32> {
    if !l.ok {
        return None;
    }
    gaps(l, lo, hi).iter().map(|g| g.1 - g.0).max().or(Some(0))
}

/// Pick the band's start (physical px along the axis) in a free span of `[lo, hi)`.
/// `prefer_left`: the first gap from the start that fits (centered taskbar: left of Start,
/// right of Widgets); otherwise the last gap before the tray, aligned to its end (left-aligned
/// taskbar). `None` — no gap fits (the caller keeps its old placement).
pub fn place(l: &Layout, lo: i32, hi: i32, len: i32, margin: i32, prefer_left: bool) -> Option<i32> {
    if !l.ok {
        return None;
    }
    let gaps = gaps(l, lo, hi);
    let fits = |g: &&(i32, i32)| g.1 - g.0 >= len + 2 * margin;
    if prefer_left {
        // The first gap that fits. If it is the one that ends at the tray, Start and the apps run from
        // the edge (left-aligned taskbar): sitting right after the last app button would make the band
        // jump every time an app opens or closes — keep to the tray side instead.
        let tray_start = l.tray.map(|t| t.0).unwrap_or(hi);
        gaps.iter().find(fits).map(|g| if g.1 >= tray_start { g.1 - margin - len } else { g.0 + margin })
    } else {
        gaps.iter().rev().find(fits).map(|g| g.1 - margin - len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_and_live_scan() {
        assert!(is_item("StartButton", ""));
        assert!(is_item("", "Taskbar.TaskListButtonAutomationPeer"));
        assert!(is_item("", "SystemTray.NormalButton"));
        assert!(!is_item("Clock", "TextBlock"));
        // UI Automation панели задач этой машины — только чтение
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Ok(uia) = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
            if let Some(l) = scan(&uia) {
                assert!(l.ok && !l.busy.is_empty());
                assert!(l.busy.windows(2).all(|w| w[0].1 < w[1].0), "участки слиты и упорядочены");
            }
        }
        let _ = current();
    }

    fn layout(busy: &[(i32, i32)]) -> Layout {
        Layout { busy: busy.to_vec(), tray: busy.last().copied(), start: None, ok: true }
    }

    // 2560 px taskbar, band 557 px, margin 8.
    #[test]
    fn centered_goes_to_the_left_edge() {
        let l = layout(&[(928, 1633), (2124, 2560)]);
        assert_eq!(place(&l, 0, 2560, 557, 8, true), Some(8));
    }

    #[test]
    fn centered_with_widgets_starts_after_the_weather_button() {
        // Widgets button occupies the left corner of a centered taskbar.
        let l = layout(&[(0, 190), (928, 1633), (2124, 2560)]);
        assert_eq!(place(&l, 0, 2560, 557, 8, true), Some(198));
    }

    #[test]
    fn start_on_the_left_goes_before_the_tray() {
        // Start, Search, Task View and apps from the left edge; Widgets (if on) sits next to the tray.
        let l = layout(&[(0, 705), (2124, 2560)]);
        assert_eq!(place(&l, 0, 2560, 557, 8, false), Some(2124 - 8 - 557));
        let with_widgets = layout(&[(0, 705), (1934, 2560)]);
        assert_eq!(place(&with_widgets, 0, 2560, 557, 8, false), Some(1934 - 8 - 557));
    }

    #[test]
    fn start_on_the_left_with_position_left_still_goes_to_the_tray() {
        // What the user's taskbar looked like: Start at 0, apps up to 847, tray from 2124.
        let l = layout(&[(0, 847), (2124, 2560)]);
        assert_eq!(place(&l, 0, 2560, 557, 8, true), Some(2124 - 8 - 557));
    }

    #[test]
    fn no_room_means_fallback() {
        let l = layout(&[(0, 1900), (2124, 2560)]);
        assert_eq!(place(&l, 0, 2560, 557, 8, false), None);
        assert_eq!(place(&Layout::default(), 0, 2560, 557, 8, true), None);
    }
}

#[cfg(test)]
mod live {
    /// Вручную: свободные участки настоящей панели задач этой машины (только чтение UI Automation).
    #[test]
    #[ignore]
    fn live_gaps() {
        use super::*;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let l = scan(&uia).unwrap();
        let tb = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.unwrap();
        let mut r = RECT::default();
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(tb, &mut r) }.unwrap();
        println!("taskbar {:?}..{:?} busy {:?} start {:?} tray {:?}", r.left, r.right, l.busy, l.start, l.tray);
        println!("gaps {:?} widest {:?}", gaps(&l, r.left, r.right), widest(&l, r.left, r.right));
    }
}

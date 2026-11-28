//! AIDA64 as a sensor source. AIDA64 ships its own kernel driver, so it can
//! read AMD/Intel CPU temperature and package power, which Windows does not
//! expose through any public API.
//!
//! AIDA64 publishes its readings to other programs through the shared memory
//! block "AIDA64_SensorValues" when this is enabled in
//! File → Preferences → Hardware Monitoring → External Applications →
//! "Enable shared memory". The block is a flat XML-like string:
//! `<temp><id>TCPUPKG</id><label>CPU Package</label><value>66</value></temp>…`

use super::lhm::LhmReadings;
use windows::core::w;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS};

struct Item {
    kind: String,
    id: String,
    label: String,
    value: f32,
}

fn read_block() -> Option<String> {
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ.0, false, w!("AIDA64_SensorValues"))
            .or_else(|_| OpenFileMappingW(FILE_MAP_READ.0, false, w!("Global\\AIDA64_SensorValues")))
            .ok()?;
        let view: MEMORY_MAPPED_VIEW_ADDRESS = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
        let out = if view.Value.is_null() {
            None
        } else {
            let p = view.Value as *const u8;
            // The block is NUL-terminated; cap the scan defensively.
            let mut len = 0usize;
            while len < 1 << 20 && *p.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf8_lossy(std::slice::from_raw_parts(p, len)).into_owned();
            let _ = UnmapViewOfFile(view);
            Some(s)
        };
        let _ = CloseHandle(h);
        out
    }
}

fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let a = s.find(&open)? + open.len();
    let b = s[a..].find(&close)? + a;
    Some(&s[a..b])
}

fn parse_items(s: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else { break };
        let kind = &after[..end];
        let close = format!("</{kind}>");
        let body_start = start + 1 + end + 1;
        let Some(body_len) = rest[body_start..].find(&close) else { break };
        let body = &rest[body_start..body_start + body_len];
        if let (Some(id), Some(label), Some(value)) = (tag(body, "id"), tag(body, "label"), tag(body, "value")) {
            if let Ok(v) = value.trim().replace(',', ".").parse::<f32>() {
                out.push(Item { kind: kind.to_string(), id: id.to_string(), label: label.to_string(), value: v });
            }
        }
        rest = &rest[body_start + body_len + close.len()..];
    }
    out
}

fn pick(items: &[Item], kind: &str, ids: &[&str], labels: &[&str]) -> Option<f32> {
    let of_kind = || items.iter().filter(move |i| i.kind == kind);
    for id in ids {
        if let Some(i) = of_kind().find(|i| i.id.eq_ignore_ascii_case(id)) {
            return Some(i.value);
        }
    }
    for l in labels {
        if let Some(i) = of_kind().find(|i| i.label.eq_ignore_ascii_case(l)) {
            return Some(i.value);
        }
    }
    None
}

/// `None` when AIDA64 is not running or shared memory is disabled.
pub fn read() -> Option<LhmReadings> {
    let block = read_block()?;
    let items = parse_items(&block);
    if items.is_empty() {
        return None;
    }
    let disk_temp = items
        .iter()
        .filter(|i| i.kind == "temp" && (i.label.contains("SSD") || i.label.contains("NVMe") || i.id.starts_with("THDD")))
        .map(|i| i.value)
        .fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))));
    Some(LhmReadings {
        cpu_temp: pick(&items, "temp", &["TCPUPKG", "TCPUDIO", "TCPU"], &["CPU Package", "CPU Diode", "CPU"]),
        cpu_power: pick(&items, "pwr", &["PCPUPKG", "PCPU"], &["CPU Package", "CPU"]),
        cpu_clock: pick(&items, "sys", &["SCPUCLK"], &["CPU Clock"]),
        gpu_temp: pick(&items, "temp", &["TGPU1DIO", "TGPU1"], &["GPU Diode", "GPU"]),
        gpu_hotspot: pick(&items, "temp", &["TGPU1HOT"], &["GPU Hotspot"]),
        gpu_power: pick(&items, "pwr", &["PGPU1"], &["GPU"]),
        gpu_fan_rpm: pick(&items, "fan", &["FGPU1"], &["GPU"]),
        gpu_core_clock: pick(&items, "sys", &["SGPU1CLK"], &["GPU Clock"]),
        disk_temp,
        battery_rate_w: None,
        rtss_fps: pick(&items, "sys", &["SRTSSFPS"], &["RTSS FPS"]).filter(|f| *f > 0.0),
    })
}

/// AIDA64 is running: its shared memory is published or `aida64.exe` exists.
pub fn running() -> bool {
    read_block().is_some()
        || crate::procs::win::toolhelp_snapshot().values().any(|p| p.exe.eq_ignore_ascii_case("aida64.exe"))
}

/// Where AIDA64 is: the configured path, or else the `aida` folder next to
/// material-hud.exe (see docs/AIDA64.md). The folder is git-ignored and kept
/// by scripts/collect-release.mjs.
pub fn resolve(path: &str) -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(path.trim().trim_matches('"'));
    if !path.trim().is_empty() {
        return p.is_file().then_some(p);
    }
    let dir = std::env::current_exe().ok()?.parent()?.join("aida");
    ["ExtremePortable.exe", "aida64.exe", "App/AIDA64/aida64.exe", "AIDA64/ExtremePortable.exe", "AIDA64/aida64.exe"]
        .iter()
        .map(|c| dir.join(c))
        .find(|c| c.is_file())
}

/// Start AIDA64 (portable launcher or aida64.exe).
/// ShellExecute, not CreateProcess: AIDA's manifest asks for elevation and
/// CreateProcess would fail with ERROR_ELEVATION_REQUIRED instead of showing UAC.
pub fn launch(path: &str) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE;
    let Some(exe) = resolve(path) else {
        return Err(if path.trim().is_empty() { "AIDA64 not found: put it into the aida folder next to Material HUD or set the path".into() } else { format!("AIDA64 not found: {}", path.trim()) });
    };
    let dir = exe.parent().map(|d| HSTRING::from(d.as_os_str())).unwrap_or_default();
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(exe.as_os_str()), None, &dir, SW_SHOWMINNOACTIVE) };
    if r.0 as isize <= 32 {
        return Err(format!("AIDA64 failed to start (code {})", r.0 as isize));
    }
    Ok(())
}

/// Fill every gap in `a` from `b`.
pub fn merge(a: LhmReadings, b: Option<LhmReadings>) -> LhmReadings {
    let Some(b) = b else { return a };
    LhmReadings {
        cpu_temp: a.cpu_temp.or(b.cpu_temp),
        cpu_power: a.cpu_power.or(b.cpu_power),
        cpu_clock: a.cpu_clock.or(b.cpu_clock),
        gpu_temp: a.gpu_temp.or(b.gpu_temp),
        gpu_hotspot: a.gpu_hotspot.or(b.gpu_hotspot),
        gpu_power: a.gpu_power.or(b.gpu_power),
        gpu_fan_rpm: a.gpu_fan_rpm.or(b.gpu_fan_rpm),
        gpu_core_clock: a.gpu_core_clock.or(b.gpu_core_clock),
        disk_temp: a.disk_temp.or(b.disk_temp),
        battery_rate_w: a.battery_rate_w.or(b.battery_rate_w),
        rtss_fps: a.rtss_fps.or(b.rtss_fps),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_aida_block() {
        let s = "<sys><id>SCPUCLK</id><label>CPU Clock</label><value>4591</value></sys><temp><id>TCPU</id><label>CPU</label><value>55</value></temp><temp><id>TCPUPKG</id><label>CPU Package</label><value>66</value></temp><pwr><id>PCPUPKG</id><label>CPU Package</label><value>90.09</value></pwr>";
        let items = super::parse_items(s);
        assert_eq!(items.len(), 4);
        assert_eq!(super::pick(&items, "temp", &["TCPUPKG"], &[]), Some(66.0));
        assert_eq!(super::pick(&items, "pwr", &["PCPUPKG"], &[]), Some(90.09));
    }
}

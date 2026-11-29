//! Persistent configuration (`%APPDATA%\dev.materialhud.app\config.json`).
//!
//! The UI owns the full schema (see `src/config.ts`) and deep-merges its
//! defaults, so the backend stores the document as untyped JSON and only
//! reads the handful of fields it acts on.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn load(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({ "version": 1 }))
}

pub fn save(path: &Path, cfg: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Write-then-rename so a crash never leaves a truncated config.
    let tmp: PathBuf = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
    std::fs::rename(tmp, path)
}

/// Typed view of the fields the backend needs.
#[allow(dead_code)]
pub struct Core {
    pub level: u64,
    pub interval_ms: u64,
    pub adaptive_interval: bool,
    pub click_through: bool,
    pub locked: bool,
    pub layer_desktop: bool,
    pub autostart: bool,
    pub tray_metric: String,
    pub hotkeys: Vec<(String, String)>,
    /// UI language is English (otherwise Russian).
    pub en: bool,
    /// "off" | "ghost" (fade under the cursor) | "fade" (fade + clicks pass through).
    pub hover_mode: String,
    /// Switch the overlay level by the foreground window.
    pub auto_switch: bool,
    /// "any" — any app in the foreground; "covered" — only when it overlaps the overlay.
    pub auto_trigger: String,
    pub auto_desktop_level: u64,
    pub auto_app_level: u64,
    /// Start AIDA64 (sensor source) with Material HUD when it isn't running.
    pub aida_autostart: bool,
    pub aida_path: String,
    /// The floating overlay is shown: level > 0 and either the taskbar band is off
    /// or the user detached the widget ("Open as a floating widget").
    pub overlay_on: bool,
    pub taskbar_on: bool,
    pub floating: bool,
}

fn s<'a>(v: &'a Value, p: &str, d: &'a str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or(d)
}
fn b(v: &Value, p: &str, d: bool) -> bool {
    v.pointer(p).and_then(Value::as_bool).unwrap_or(d)
}
fn n(v: &Value, p: &str, d: u64) -> u64 {
    v.pointer(p).and_then(Value::as_u64).unwrap_or(d)
}

pub fn core(v: &Value) -> Core {
    let mut hotkeys = vec![];
    for (action, default) in [
        ("cycleLevel", "Ctrl+Shift+O"),
        ("toggleClickThrough", "Ctrl+Shift+L"),
        ("openSettings", "Ctrl+Shift+F10"),
        ("openProcesses", "Ctrl+Shift+H"),
    ] {
        let key = s(v, &format!("/system/hotkeys/{action}"), default).trim().to_string();
        if !key.is_empty() {
            hotkeys.push((action.to_string(), key));
        }
    }
    Core {
        level: n(v, "/profile/level", 2).min(4),
        interval_ms: n(v, "/system/intervalMs", 1000).clamp(250, 5000),
        adaptive_interval: b(v, "/system/adaptiveInterval", true),
        click_through: b(v, "/window/clickThrough", true),
        locked: b(v, "/window/locked", false),
        layer_desktop: s(v, "/window/layer", "top") == "desktop",
        autostart: b(v, "/system/autostart", false),
        tray_metric: s(v, "/system/trayMetric", "cpuTemp").to_string(),
        hotkeys,
        en: s(v, "/system/language", "ru") == "en",
        hover_mode: s(v, "/window/hoverMode", "off").to_string(),
        auto_switch: b(v, "/profile/auto/enabled", true),
        auto_trigger: s(v, "/profile/auto/trigger", "covered").to_string(),
        auto_desktop_level: n(v, "/profile/auto/desktopLevel", 4).clamp(1, 4),
        auto_app_level: n(v, "/profile/auto/appLevel", 2).clamp(1, 4),
        aida_autostart: b(v, "/system/aida/autostart", false),
        aida_path: s(v, "/system/aida/path", "").to_string(),
        overlay_on: n(v, "/profile/level", 2) > 0 && (b(v, "/taskbar/floating", false) || !b(v, "/taskbar/enabled", true)),
        taskbar_on: b(v, "/taskbar/enabled", true),
        floating: b(v, "/taskbar/floating", false),
    }
}

pub fn set(v: &mut Value, pointer: &str, value: Value) {
    let mut cur = v;
    let parts: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    for (i, p) in parts.iter().enumerate() {
        if !cur.is_object() {
            *cur = json!({});
        }
        let obj = cur.as_object_mut().unwrap();
        if i == parts.len() - 1 {
            obj.insert(p.to_string(), value);
            return;
        }
        cur = obj.entry(p.to_string()).or_insert_with(|| json!({}));
    }
}

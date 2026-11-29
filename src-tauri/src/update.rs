//! New-version check (notify only: nothing is downloaded or installed).
//!
//! Thread `update`: one minute after start, then every 6 hours, asks the GitHub API for the
//! latest published release (`releases/latest`, drafts and pre-releases are not returned) and
//! compares its tag with the app version. The result is kept here and sent to every window as
//! `update-state`; the reminder window shows a card, the tray menu gets a "Version … available"
//! item. `system.updates.check = false` stops the automatic checks ("Check now" still works),
//! `system.updates.skipped` hides the card and the tray item for that one version.
//! Only api.github.com is contacted; no data about the user or the PC is sent.

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

const API: &str = "https://api.github.com/repos/DmitryGrigorov/windows_monitoring_system/releases/latest";
const FIRST_DELAY: Duration = Duration::from_secs(60);
const PERIOD: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub current: String,
    /// Latest published version ("0.2.4"), once a check succeeded.
    pub latest: Option<String>,
    /// The latest release is newer than the running version.
    pub newer: bool,
    /// Release page.
    pub url: Option<String>,
    /// Release notes (plain text, without the downloads section), at most ~600 chars.
    pub notes: Option<String>,
    pub checking: bool,
    /// Unix ms of the last finished check (success or error).
    pub checked_at: Option<u64>,
    pub error: Option<String>,
    /// "Later" on the card: hidden until the next start or a newer version.
    pub dismissed: bool,
}

static STATE: Mutex<Option<UpdateState>> = Mutex::new(None);

/// The running version; dev builds can pretend to be older with `MHUD_FAKE_VERSION=0.1.0` to test the card.
fn current(app: &AppHandle) -> String {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("MHUD_FAKE_VERSION") {
        return v;
    }
    app.package_info().version.to_string()
}

pub fn state(app: &AppHandle) -> UpdateState {
    let mut g = STATE.lock();
    g.get_or_insert_with(|| UpdateState { current: current(app), ..Default::default() }).clone()
}

fn modify(app: &AppHandle, f: impl FnOnce(&mut UpdateState)) {
    {
        let mut g = STATE.lock();
        let s = g.get_or_insert_with(|| UpdateState { current: current(app), ..Default::default() });
        f(s);
    }
    let st = state(app);
    // Tray menu calls block until the main thread runs them, and they are made under the `tray`
    // lock, which the main thread also takes (apply_config): post them to the main thread instead.
    let (a, s) = (app.clone(), st.clone());
    let _ = app.run_on_main_thread(move || sync_tray(&a, &s));
    let _ = app.emit("update-state", &st);
}

/// "v0.2.10" → [0, 2, 10]; a pre-release suffix ("-beta") is ignored.
fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse(latest), parse(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Markdown body → short plain text: no downloads section, no markup.
fn plain_notes(body: &str) -> String {
    let mut out = Vec::new();
    for line in body.lines() {
        let l = line.trim();
        if l.starts_with('#') && l.to_lowercase().contains("download") {
            break;
        }
        let l = l.trim_start_matches('#').trim().replace("**", "").replace('`', "");
        if !l.is_empty() {
            out.push(l);
        }
    }
    let s = out.join("\n");
    if s.chars().count() > 600 {
        s.chars().take(600).collect::<String>() + "…"
    } else {
        s
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn fetch() -> Result<(String, String, String), String> {
    let resp = ureq::get(API)
        .set("User-Agent", "material-hud-update-check")
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404, _) => "no published releases".to_string(),
            ureq::Error::Status(code, _) => format!("GitHub HTTP {code}"),
            other => other.to_string(),
        })?;
    let v: Value = serde_json::from_reader(std::io::Read::take(resp.into_reader(), 2 * 1024 * 1024)).map_err(|e| e.to_string())?;
    let tag = v.get("tag_name").and_then(Value::as_str).ok_or("no tag_name")?.to_string();
    let url = v.get("html_url").and_then(Value::as_str).unwrap_or("https://github.com/DmitryGrigorov/windows_monitoring_system/releases").to_string();
    let body = v.get("body").and_then(Value::as_str).unwrap_or("").to_string();
    Ok((tag, url, body))
}

/// Blocking: run on a background thread.
pub fn check(app: &AppHandle) {
    {
        let g = STATE.lock();
        if g.as_ref().is_some_and(|s| s.checking) {
            return;
        }
    }
    modify(app, |s| s.checking = true);
    let res = fetch();
    modify(app, |s| {
        s.checking = false;
        s.checked_at = Some(now_ms());
        match res {
            Ok((tag, url, body)) => {
                let latest = tag.trim_start_matches(['v', 'V']).to_string();
                if s.latest.as_deref() != Some(latest.as_str()) {
                    s.dismissed = false;
                }
                s.newer = is_newer(&latest, &s.current);
                s.latest = Some(latest);
                s.url = Some(url);
                s.notes = Some(plain_notes(&body));
                s.error = None;
            }
            Err(e) => {
                log::info!("update check: {e}");
                s.error = Some(e);
            }
        }
    });
}

pub fn dismiss(app: &AppHandle) {
    modify(app, |s| s.dismissed = true);
}

fn skipped(app: &AppHandle) -> String {
    app.state::<crate::AppState>().config.read().pointer("/system/updates/skipped").and_then(Value::as_str).unwrap_or("").to_string()
}

/// Version to offer in the tray (newer and not skipped), if any.
pub fn offered(app: &AppHandle, st: &UpdateState) -> Option<String> {
    let latest = st.latest.clone()?;
    (st.newer && latest != skipped(app)).then_some(latest)
}

/// Show / relabel / remove the tray item.
pub fn sync_tray(app: &AppHandle, st: &UpdateState) {
    let offer = offered(app, st);
    if let Some(h) = app.state::<crate::AppState>().tray.lock().as_mut() {
        crate::tray::set_update(h, offer.as_deref());
    }
}

pub fn open_release(app: &AppHandle) {
    let url = state(app).url.unwrap_or_else(|| "https://github.com/DmitryGrigorov/windows_monitoring_system/releases/latest".into());
    let _ = crate::open_url(url);
}

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("update".into())
        .spawn(move || {
            let start = Instant::now();
            let mut last: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let enabled = app.state::<crate::AppState>().config.read().pointer("/system/updates/check").and_then(Value::as_bool).unwrap_or(true);
                let due = match last {
                    None => start.elapsed() >= FIRST_DELAY,
                    Some(t) => t.elapsed() >= PERIOD,
                };
                if enabled && due {
                    check(&app);
                    last = Some(Instant::now());
                }
            }
        })
        .expect("spawn update thread");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(is_newer("v0.2.4", "0.2.3"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.2.3", "0.2.3"));
        assert!(!is_newer("0.2.2", "0.2.3"));
        assert!(!is_newer("0.2.3-beta", "0.2.3"));
    }

    /// Talks to GitHub: `cargo test --lib live_github -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_github() {
        let (tag, url, body) = fetch().expect("fetch");
        println!("tag={tag}\nurl={url}\n---\n{}", plain_notes(&body));
        assert!(!parse(&tag).is_empty());
    }
}

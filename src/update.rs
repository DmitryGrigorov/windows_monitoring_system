//! Проверка новой версии (только уведомление: ничего не скачивается и не устанавливается).
//!
//! Поток `update`: через минуту после старта, затем каждые 6 часов спрашивает у GitHub API
//! последний опубликованный релиз (`releases/latest`; черновики и пре-релизы не отдаются) и
//! сравнивает его тег с версией приложения. `system.updates.check = false` останавливает
//! автоматические проверки («Проверить сейчас» работает всегда), `system.updates.skipped`
//! прячет карточку и пункт трея для одной версии.
//! Запрос идёт только на api.github.com; данные о пользователе и компьютере не передаются.
//!
//! Релизы пока общие с версией на Tauri (тот же репозиторий): нативная версия выпускается оттуда же.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const API: &str = "https://api.github.com/repos/DmitryGrigorov/windows_monitoring_system/releases/latest";
const RELEASES: &str = "https://github.com/DmitryGrigorov/windows_monitoring_system/releases";
const FIRST_DELAY: Duration = Duration::from_secs(60);
const PERIOD: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Default, Debug, PartialEq)]
pub struct UpdateState {
    pub current: String,
    /// Последняя опубликованная версия («0.3.1»), когда проверка удалась.
    pub latest: Option<String>,
    /// Последний релиз новее запущенной версии.
    pub newer: bool,
    /// Страница релиза.
    pub url: Option<String>,
    /// Заметки о релизе простым текстом, не длиннее ~300 знаков.
    pub notes: Option<String>,
    pub checking: bool,
    /// Когда закончилась последняя проверка (удачная или нет).
    pub checked_at: Option<Instant>,
    /// Текст ошибки (на английском, как пришёл).
    pub error: Option<String>,
}

static STATE: Mutex<Option<UpdateState>> = Mutex::new(None);

/// Запущенная версия; debug-сборка может притвориться старой: `MHUD_FAKE_VERSION=0.1.0`.
pub fn current() -> String {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("MHUD_FAKE_VERSION") {
        return v;
    }
    env!("CARGO_PKG_VERSION").to_string()
}

pub fn state() -> UpdateState {
    STATE.lock().unwrap().get_or_insert_with(|| UpdateState { current: current(), ..Default::default() }).clone()
}

fn modify(f: impl FnOnce(&mut UpdateState)) {
    let mut g = STATE.lock().unwrap();
    f(g.get_or_insert_with(|| UpdateState { current: current(), ..Default::default() }));
}

/// «v0.2.10» → [0, 2, 10]; суффикс пре-релиза («-beta») отбрасывается.
fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse(latest), parse(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Markdown релиза → короткий простой текст: без раздела загрузок и без разметки.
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
    let s = out.join(" · ");
    if s.chars().count() > 300 {
        s.chars().take(300).collect::<String>() + "…"
    } else {
        s
    }
}

/// Страница релиза открывается, только если это действительно GitHub этого проекта.
fn safe_url(url: &str) -> String {
    if url.starts_with(RELEASES) {
        url.to_string()
    } else {
        RELEASES.to_string()
    }
}

fn fetch() -> Result<(String, String, String), String> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("material-hud-update-check")
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into();
    let mut resp = agent.get(API).header("Accept", "application/vnd.github+json").call().map_err(|e| e.to_string())?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Err("no published releases".into()),
        code => return Err(format!("GitHub HTTP {code}")),
    }
    let text = resp.body_mut().with_config().limit(2 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let tag = v.get("tag_name").and_then(|x| x.as_str()).ok_or("no tag_name")?.to_string();
    let url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or(RELEASES).to_string();
    let body = v.get("body").and_then(|x| x.as_str()).unwrap_or("").to_string();
    Ok((tag, url, body))
}

/// Блокирующая проверка — только с фонового потока.
fn check() {
    if state().checking {
        return;
    }
    modify(|s| s.checking = true);
    let res = fetch();
    modify(|s| {
        s.checking = false;
        s.checked_at = Some(Instant::now());
        match res {
            Ok((tag, url, body)) => {
                let latest = tag.trim_start_matches(['v', 'V']).to_string();
                s.newer = is_newer(&latest, &s.current);
                s.latest = Some(latest);
                s.url = Some(safe_url(&url));
                s.notes = Some(plain_notes(&body));
                s.error = None;
            }
            Err(e) => s.error = Some(e),
        }
    });
}

/// Поток проверки. `enabled` — настройка `system.updates.check`; сообщение в канал — «проверить сейчас».
pub fn spawn(ctx: egui::Context, enabled: Arc<AtomicBool>) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    std::thread::Builder::new()
        .name("update".into())
        .spawn(move || {
            // с подставной версией (проверка карточки в debug-сборке) минуту не ждём
            let mut wait = if cfg!(debug_assertions) && std::env::var_os("MHUD_FAKE_VERSION").is_some() { Duration::from_secs(3) } else { FIRST_DELAY };
            loop {
                let forced = match rx.recv_timeout(wait) {
                    Ok(()) => true,
                    Err(RecvTimeoutError::Timeout) => false,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if forced || enabled.load(Ordering::Relaxed) {
                    check();
                    ctx.request_repaint();
                }
                wait = PERIOD;
            }
        })
        .expect("spawn update thread");
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.2.10", "0.2.9"));
        assert!(is_newer("0.3.0", "0.2.99"));
        assert!(!is_newer("0.2.9", "0.2.9"));
        assert!(!is_newer("0.2.9", "0.3.0-alpha.1"));
        assert!(is_newer("1.0", "0.9.9"));
        // пре-релиз считается той же версией, что и релиз: «0.3.0» не новее «0.3.0-alpha.1»
        assert!(!is_newer("0.3.0", "0.3.0-alpha.1"));
    }

    #[test]
    fn notes_and_url() {
        assert_eq!(plain_notes("## What's new\n- **Fast** `mode`\n\n## Downloads\n- setup.exe"), "What's new · - Fast mode");
        assert_eq!(safe_url("https://github.com/DmitryGrigorov/windows_monitoring_system/releases/tag/v1"), "https://github.com/DmitryGrigorov/windows_monitoring_system/releases/tag/v1");
        assert_eq!(safe_url("https://evil.example/x"), RELEASES);
    }

    /// Настоящий запрос к GitHub: `cargo test live_github -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_github() {
        let (tag, url, _) = fetch().expect("GitHub answers");
        println!("latest release: {tag} {url}");
        assert!(!tag.is_empty() && url.starts_with(RELEASES));
    }
}

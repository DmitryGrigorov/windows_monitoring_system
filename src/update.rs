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

/// Тесты, которые меняют глобальное состояние проверки, идут по одному.
#[cfg(test)]
pub static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub fn set_for_test(f: impl FnOnce(&mut UpdateState)) {
    modify(f);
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

fn fetch(api: &str) -> Result<(String, String, String), String> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("material-hud-update-check")
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into();
    let mut resp = agent.get(api).header("Accept", "application/vnd.github+json").call().map_err(|e| e.to_string())?;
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
fn check(api: &str) {
    if state().checking {
        return;
    }
    modify(|s| s.checking = true);
    let res = fetch(api);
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
    let first = if cfg!(debug_assertions) && std::env::var_os("MHUD_FAKE_VERSION").is_some() { Duration::from_secs(3) } else { FIRST_DELAY };
    spawn_with(ctx, enabled, API, first)
}

fn spawn_with(ctx: egui::Context, enabled: Arc<AtomicBool>, api: &'static str, first: Duration) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    std::thread::Builder::new()
        .name("update".into())
        .spawn(move || {
            // с подставной версией (проверка карточки в debug-сборке) минуту не ждём
            let mut wait = first;
            loop {
                let forced = match rx.recv_timeout(wait) {
                    Ok(()) => true,
                    Err(RecvTimeoutError::Timeout) => false,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if forced || enabled.load(Ordering::Relaxed) {
                    check(api);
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
        let long = "слово ".repeat(100);
        let n = plain_notes(&long);
        assert!(n.ends_with('…') && n.chars().count() == 301);
    }

    /// Локальный «GitHub»: отвечает на `n` запросов по очереди заданными ответами.
    fn server(answers: Vec<(u16, String)>) -> &'static str {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases/latest", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for (code, body) in answers {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        Box::leak(url.into_boxed_str())
    }

    fn release(tag: &str) -> String {
        serde_json::json!({"tag_name": tag, "html_url": format!("{RELEASES}/tag/{tag}"), "body": "## New\n- fix"}).to_string()
    }

    #[test]
    fn fetch_answers() {
        let api = server(vec![(200, release("v9.0.0")), (404, String::new()), (500, String::new()), (200, "{}".into()), (200, "[".into())]);
        assert_eq!(fetch(api).unwrap().0, "v9.0.0");
        assert_eq!(fetch(api).unwrap_err(), "no published releases");
        assert_eq!(fetch(api).unwrap_err(), "GitHub HTTP 500");
        assert_eq!(fetch(api).unwrap_err(), "no tag_name");
        assert!(fetch(api).is_err());
        // сервер больше не отвечает
        assert!(fetch(api).is_err());
    }

    #[test]
    fn public_spawn_stops_with_its_channel() {
        // первая проверка — через минуту; канал закрыт сразу — поток выходит, в сеть не идёт
        let tx = spawn(egui::Context::default(), Arc::new(AtomicBool::new(true)));
        drop(tx);
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("MHUD_FAKE_VERSION", "0.1.0");
        assert_eq!(current(), "0.1.0");
        drop(spawn(egui::Context::default(), Arc::new(AtomicBool::new(false))));
        std::env::remove_var("MHUD_FAKE_VERSION");
        assert_eq!(current(), env!("CARGO_PKG_VERSION"));
    }

    /// Состояние проверки глобальное: всё, что его меняет, — в одном тесте.
    #[test]
    fn thread_checks_on_demand_and_on_timer() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(state().current, current());
        let api = server(vec![(200, release("v99.0.0")), (500, String::new()), (200, release("v99.0.1"))]);
        let ctx = egui::Context::default();
        let enabled = Arc::new(AtomicBool::new(false));
        let wait_for = |pred: &dyn Fn(&UpdateState) -> bool| {
            let t = Instant::now();
            while !pred(&state()) {
                assert!(t.elapsed() < Duration::from_secs(10), "проверка не закончилась: {:?}", state());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // проверки выключены и первая пауза длинная: только «Проверить сейчас»
        let tx = spawn_with(ctx.clone(), enabled.clone(), api, Duration::from_secs(3600));
        tx.send(()).unwrap();
        wait_for(&|s| s.latest.is_some());
        let s = state();
        assert!(s.newer && !s.checking && s.error.is_none());
        assert_eq!(s.latest.as_deref(), Some("99.0.0"));
        assert_eq!(s.notes.as_deref(), Some("New · - fix"));
        tx.send(()).unwrap();
        wait_for(&|s| s.error.is_some());
        assert_eq!(state().error.as_deref(), Some("GitHub HTTP 500"));
        drop(tx);
        // по таймеру — только когда проверки включены
        enabled.store(true, Ordering::Relaxed);
        let tx = spawn_with(ctx, enabled, api, Duration::from_millis(10));
        wait_for(&|s| s.latest.as_deref() == Some("99.0.1"));
        // уже идёт проверка — вторая не начинается
        modify(|s| s.checking = true);
        check(api);
        modify(|s| s.checking = false);
        drop(tx);
        // следующим тестам — чистое состояние
        modify(|s| *s = UpdateState { current: s.current.clone(), ..Default::default() });
    }

    /// Настоящий запрос к GitHub: `cargo test live_github -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_github() {
        let (tag, url, _) = fetch(API).expect("GitHub answers");
        println!("latest release: {tag} {url}");
        assert!(!tag.is_empty() && url.starts_with(RELEASES));
    }
}

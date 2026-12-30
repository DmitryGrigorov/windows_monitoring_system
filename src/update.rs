//! Подписанный канал portable-сборок. Сеть работает только в фоновом потоке.
//! Перед перезапуском и при старте заново проверяем подпись, версию и содержимое локального пакета.
use crate::config::Updates;
use ring::{digest, signature};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Старый канал остаётся на переходной 0.3.30, подписанной ключом 0.3.29.
const BASE: &str = "https://5.35.125.244/wms-updates/v2";
const MAX_MANIFEST: u64 = 16 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;
const KEY: &str = include_str!("update-key-v2.hex");
type Policy = Arc<Mutex<Updates>>;
const FIRST_DELAY: Duration = Duration::from_secs(60);
const PERIOD: Duration = Duration::from_secs(5 * 60);
const RESTART_DELAY: Duration = Duration::from_secs(30);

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
    pub downloading: bool,
    pub ready: bool,
    /// Когда закончилась последняя проверка (удачная или нет).
    pub checked_at: Option<Instant>,
    /// Текст ошибки (на английском, как пришёл).
    pub error: Option<String>,
}

impl UpdateState {
    /// Даём время нажать «Пропустить». Новая проверка и ошибка отменяют отсчёт.
    pub fn restart_due(&self, policy: &Updates) -> Option<&str> {
        let version = self.latest.as_deref()?;
        (self.ready && self.newer && !self.checking && !self.downloading && self.error.is_none()
            && policy.allows(version) && self.checked_at?.elapsed() >= RESTART_DELAY).then_some(version)
    }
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

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(serde::Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Release {
    app: String,
    version: String,
    size: u64,
    sha256: String,
    notes: String,
}

fn decode<const N: usize>(hex: &str) -> Result<[u8; N], String> {
    if hex.len() != 2 * N || !hex.is_ascii() {
        return Err("invalid hex length".into());
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn verify_manifest(bytes: &[u8], key: &[u8]) -> Result<Release, String> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(envelope.payload.as_bytes(), &decode::<64>(&envelope.signature)?)
        .map_err(|_| "invalid update signature")?;
    let release: Release = serde_json::from_str(&envelope.payload).map_err(|e| e.to_string())?;
    let mut parts = release.version.split('.');
    if release.app != "windows-monitoring-system/stable/windows-x64"
        || !(1..=MAX_FILE).contains(&release.size)
        || !(0..3).all(|_| parts.next().is_some_and(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == s)))
        || parts.next().is_some()
    {
        return Err("invalid update metadata".into());
    }
    decode::<32>(&release.sha256)?;
    Ok(release)
}

fn filename(version: &str) -> String {
    format!("WindowsMonitoringSystem-{version}-portable.exe")
}

impl Release {
    fn verify_file(&self, bytes: &[u8]) -> Result<(), String> {
        if self.size != bytes.len() as u64 || digest::digest(&digest::SHA256, bytes).as_ref() != decode::<32>(&self.sha256)? {
            return Err("update size or SHA-256 mismatch".into());
        }
        Ok(())
    }
}

fn get(url: &str, limit: u64, seconds: u64) -> Result<Vec<u8>, String> {
    let tls =
        ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("WindowsMonitoringSystem")
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .max_redirects(0)
        .tls_config(tls)
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    if resp.status().as_u16() != 200 {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())
}

fn pending_path() -> Option<PathBuf> {
    if cfg!(any(test, debug_assertions)) || std::env::var_os("MHUD_INSTANCE").is_some() || crate::metrics::is_elevated() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if !exe.file_name()?.eq_ignore_ascii_case(filename(env!("CARGO_PKG_VERSION")).as_str()) {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    dir.is_absolute().then(|| dir.join("WindowsMonitoringSystem/Updates/pending-v2.bin"))
}

fn io_err(e: std::io::Error) -> String {
    e.to_string()
}

// Один атомарный файл. При обрыве связи или нехватке места остаётся предыдущий пакет.
fn stage(path: &Path, manifest: &[u8], exe: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("no update directory")?;
    std::fs::create_dir_all(dir).map_err(io_err)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(io_err)?;
    tmp.write_all(&(manifest.len() as u32).to_le_bytes()).map_err(io_err)?;
    tmp.write_all(manifest).map_err(io_err)?;
    tmp.write_all(exe).map_err(io_err)?;
    tmp.as_file().sync_all().map_err(io_err)?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_exact_size(reader: impl Read, size: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader.take(size + 1).read_to_end(&mut bytes).map_err(io_err)?;
    if bytes.len() as u64 != size {
        return Err("invalid update length".into());
    }
    Ok(bytes)
}

fn unpack(path: &Path, key: &[u8], current: &str, policy: &Updates) -> Result<Option<(Release, Vec<u8>)>, String> {
    let mut f = std::fs::File::open(path).map_err(io_err)?;
    let mut len = [0; 4];
    f.read_exact(&mut len).map_err(io_err)?;
    let len = u32::from_le_bytes(len) as u64;
    if len > MAX_MANIFEST {
        return Err("manifest too large".into());
    }
    let raw = read_exact_size((&mut f).take(len), len)?;
    let release = verify_manifest(&raw, key)?;
    if !is_newer(&release.version, current) || !policy.allows(&release.version) {
        return Ok(None);
    }
    let exe = read_exact_size(f, release.size)?;
    release.verify_file(&exe)?;
    Ok(Some((release, exe)))
}

// Не заменяем чужие файлы. На время проверки и CreateProcess запрещаем запись и удаление.
fn prepare(dir: &Path, release: &Release, exe: &[u8]) -> Result<(PathBuf, std::fs::File), String> {
    use std::os::windows::fs::OpenOptionsExt;
    release.verify_file(exe)?;
    let path = dir.join(filename(&release.version));
    if !path.exists() {
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(io_err)?;
        tmp.write_all(exe).map_err(io_err)?;
        tmp.as_file().sync_all().map_err(io_err)?;
        tmp.persist_noclobber(&path).map_err(|e| e.to_string())?;
    }
    let file = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).map_err(io_err)?;
    release.verify_file(&read_exact_size(&file, release.size)?)?;
    Ok((path, file))
}

pub struct LiveUpdate<'a> {
    pub version: &'a str,
    pub cfg: &'a crate::config::AppConfig,
    pub tasks: &'a crate::tasks::Store,
    pub window: Option<(&'a str, &'a str)>,
}

fn apply(path: &Path, live: Option<&LiveUpdate<'_>>) -> Result<bool, String> {
    let raw = std::fs::read_to_string(crate::config::config_path()).map_err(io_err)?;
    let cfg = crate::config::AppConfig::from_json(raw.trim_start_matches('\u{feff}'))?;
    // Не затираем изменённые извне данные и не выходим, если атомарная запись не удалась.
    if let Some(app) = live {
        if &cfg != app.cfg || !app.tasks.matches_disk() {
            return Err("settings or tasks differ from disk".into());
        }
    }
    let Some((release, exe)) = unpack(path, &decode::<65>(KEY.trim())?, env!("CARGO_PKG_VERSION"), &cfg.system.updates)? else {
        return Ok(false);
    };
    if live.is_some_and(|app| app.version != release.version) {
        return Err("pending version changed".into());
    }
    let old = std::env::current_exe().map_err(io_err)?;
    let (new, _lock) = prepare(old.parent().ok_or("missing app directory")?, &release, &exe)?;
    let mut cmd = std::process::Command::new(&new);
    if let Some(app) = live {
        cmd.arg("--autostart");
        if let Some((flag, tab)) = app.window {
            cmd.args([flag, tab]);
        }
    } else {
        cmd.args(std::env::args_os().skip(1));
    }
    cmd.env_remove("MHUD_RESTARTS").env("MHUD_WAIT_PID", std::process::id().to_string()).spawn().map_err(io_err)?;
    crate::journal::write(&format!("update launched: {}", release.version));
    Ok(true)
}

pub fn apply_pending(live: Option<LiveUpdate<'_>>) -> bool {
    let Some(path) = pending_path().filter(|p| p.is_file()) else {
        if live.is_some() {
            modify(|s| s.ready = false);
        }
        return false;
    };
    match apply(&path, live.as_ref()) {
        Ok(started) => {
            if started || live.is_none() {
                let _ = std::fs::remove_file(path);
            } else {
                modify(|s| s.ready = false);
            }
            started
        }
        Err(e) => {
            crate::journal::write(&format!("update not applied: {e}"));
            modify(|s| {
                s.ready = false;
                s.error = Some(e);
            });
            false
        }
    }
}

struct Channel {
    base: String,
    key: [u8; 65],
    pending: Option<PathBuf>,
}

impl Channel {
    fn stable() -> Self {
        Self { base: BASE.into(), key: decode(KEY.trim()).expect("update public key"), pending: pending_path() }
    }

    fn fetch(&self, policy: &Policy) -> Result<(), String> {
        let raw = get(&format!("{}/stable.json", self.base), MAX_MANIFEST, 20)?;
        let release = verify_manifest(&raw, &self.key)?;
        let v = &release.version;
        let newer = is_newer(v, &current());
        modify(|s| {
            s.newer = newer;
            s.latest = Some(v.clone());
            s.url = Some(format!("{}/notes-{v}.html", self.base));
            s.notes = Some(plain_notes(&release.notes));
            s.ready = false;
        });
        let Some(path) = &self.pending else { return Ok(()) };
        let snapshot = policy.lock().unwrap().clone();
        if !newer || !snapshot.allows(v) {
            return Ok(());
        }
        let cached = unpack(path, &self.key, &current(), &snapshot).ok().flatten();
        if !cached.is_some_and(|(r, _)| r.version == *v && r.sha256 == release.sha256) {
            modify(|s| s.downloading = true);
            let exe = get(&format!("{}/{}", self.base, filename(v)), release.size, 180)?;
            release.verify_file(&exe)?;
            if !policy.lock().unwrap().allows(v) {
                return Ok(());
            }
            stage(path, &raw, &exe)?;
        }
        modify(|s| s.ready = true);
        Ok(())
    }

    fn check(&self, policy: &Policy) {
        if state().checking {
            return;
        }
        modify(|s| s.checking = true);
        let res = self.fetch(policy);
        modify(|s| {
            s.checking = false;
            s.downloading = false;
            s.checked_at = Some(Instant::now());
            s.error = res.err();
        });
    }
}

/// Ручная проверка работает и при выключенном таймере, установка учитывает оба переключателя.
pub fn spawn(ctx: egui::Context, policy: Policy) -> Sender<()> {
    let first = if cfg!(debug_assertions) && std::env::var_os("MHUD_FAKE_VERSION").is_some() { Duration::from_secs(3) } else { FIRST_DELAY };
    spawn_with(ctx, policy, Channel::stable(), first)
}

fn spawn_with(ctx: egui::Context, policy: Policy, feed: Channel, first: Duration) -> Sender<()> {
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
                if forced || policy.lock().unwrap().check {
                    feed.check(&policy);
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
    fn notes() {
        assert_eq!(plain_notes("## What's new\n- **Fast** `mode`\n\n## Downloads\n- setup.exe"), "What's new · - Fast mode");
        let long = "слово ".repeat(100);
        let n = plain_notes(&long);
        assert!(n.ends_with('…') && n.chars().count() == 301);
    }

    /// Локальный сервер: отвечает на `n` запросов по очереди заданными ответами.
    fn server(answers: Vec<(u16, String)>) -> &'static str {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for (code, body) in answers {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = write!(
                    s,
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Box::leak(url.into_boxed_str())
    }

    use ring::signature::KeyPair;

    fn signer() -> signature::EcdsaKeyPair {
        let alg = &signature::ECDSA_P256_SHA256_FIXED_SIGNING;
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = signature::EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        signature::EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap()
    }

    fn release(signer: &signature::EcdsaKeyPair, version: &str) -> String {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let payload = serde_json::json!({"app":"windows-monitoring-system/stable/windows-x64", "version": version,
            "size": 3, "sha256":hex(digest::digest(&digest::SHA256,b"exe").as_ref()), "notes": "## New\n- fix"})
        .to_string();
        let sig = signer.sign(&ring::rand::SystemRandom::new(), payload.as_bytes()).unwrap();
        serde_json::json!({"payload":payload, "signature":hex(sig.as_ref())}).to_string()
    }

    #[test]
    fn restart_requires_verified_ready_state_consent_and_grace_period() {
        let mut st = UpdateState { newer: true, ready: true, latest: Some("99.0.0".into()), ..Default::default() };
        let mut p = Updates::default();
        assert_eq!(st.restart_due(&p), None);
        st.checked_at = Some(Instant::now());
        assert_eq!(st.restart_due(&p), None);
        st.checked_at = Some(Instant::now() - RESTART_DELAY);
        assert_eq!(st.restart_due(&p), Some("99.0.0"));
        for invalid in [
            UpdateState { checking: true, ..st.clone() },
            UpdateState { downloading: true, ..st.clone() },
            UpdateState { error: Some("failed".into()), ..st.clone() },
            UpdateState { ready: false, ..st.clone() },
            UpdateState { newer: false, ..st.clone() },
        ] {
            assert_eq!(invalid.restart_due(&p), None);
        }
        p.check = false;
        assert_eq!(st.restart_due(&p), None);
        p.check = true;
        p.install = false;
        assert_eq!(st.restart_due(&p), None);
        p.install = true;
        p.skipped = "99.0.0".into();
        assert_eq!(st.restart_due(&p), None);
    }

    #[test]
    fn live_install_refuses_unsaved_data_and_wrong_signature() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("pending");
        stage(&path, release(&signer(), "99.0.0").as_bytes(), b"exe").unwrap();
        let cfg = crate::config::AppConfig::default();
        crate::config::save(&cfg);
        let mut tasks = crate::tasks::Store::default();
        tasks.save();
        let attempt = |cfg: &crate::config::AppConfig, tasks: &crate::tasks::Store| {
            let live = LiveUpdate { cfg, tasks, version: "99.0.0", window: None };
            apply(&path, Some(&live)).unwrap_err()
        };
        let mut changed = cfg.clone();
        changed.taskbar.enabled = !cfg.taskbar.enabled;
        assert!(attempt(&changed, &tasks).contains("differ"));
        tasks.add(chrono::Local::now().date_naive(), "Draft");
        assert!(attempt(&cfg, &tasks).contains("differ"));
        tasks.save();
        assert!(attempt(&cfg, &tasks).contains("signature"));
        assert_eq!(crate::config::load(), cfg);
        assert_eq!(crate::tasks::Store::load(), tasks);
    }

    #[test]
    fn rejects_tampering_downgrade_and_skip() {
        let signer = signer();
        let key = signer.public_key().as_ref();
        for bad in ["../evil", "2.0.01", "v2.0.0", "2.0.0-beta", "2.0", "1.2.3.4"] {
            assert!(verify_manifest(release(&signer, bad).as_bytes(), key).is_err());
        }
        let raw = release(&signer, "2.0.0");
        assert!(verify_manifest(raw.replace("2.0.0", "9.0.0").as_bytes(), key).is_err());
        assert!(verify_manifest(raw.as_bytes(), &Channel::stable().key).is_err());
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("pending");
        let mut policy = Updates::default();
        for bad in [b"bad".as_slice(), b"ex", b"exe!"] {
            stage(&path, raw.as_bytes(), bad).unwrap();
            assert!(unpack(&path, key, "1.0.0", &policy).is_err());
        }
        stage(&path, raw.as_bytes(), b"exe").unwrap();
        for v in ["2.0.0", "3.0.0"] {
            assert!(unpack(&path, key, v, &policy).unwrap().is_none());
        }
        policy.install = false;
        assert!(unpack(&path, key, "1.0.0", &policy).unwrap().is_none());
        policy.install = true;
        policy.skipped = "2.0.0".into();
        assert!(unpack(&path, key, "1.0.0", &policy).unwrap().is_none());
        policy.skipped.clear();
        let (r, bytes) = unpack(&path, key, "1.0.0", &policy).unwrap().unwrap();
        let dest = tmp.path().join(filename(&r.version));
        std::fs::write(&dest, b"old").unwrap();
        assert!(prepare(tmp.path(), &r, &bytes).is_err());
        assert_eq!(std::fs::read(dest).unwrap(), b"old");
    }

    #[test]
    fn thread_checks_on_demand_and_on_timer() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let signer = signer();
        let key = signer.public_key().as_ref().try_into().unwrap();
        let base = server(vec![(200, release(&signer, "99.0.0")), (500, String::new()), (200, release(&signer, "99.0.1")), (200, "exe".into())]);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("pending");
        let feed = || Channel { base: base.into(), key, pending: Some(path.clone()) };
        let ctx = egui::Context::default();
        let policy = Arc::new(Mutex::new(Updates { check: false, ..Default::default() }));
        let wait_for = |pred: &dyn Fn(&UpdateState) -> bool| {
            let t = Instant::now();
            while !pred(&state()) {
                assert!(t.elapsed() < Duration::from_secs(10), "проверка не закончилась: {:?}", state());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // проверки выключены и первая пауза длинная: только «Проверить сейчас»
        let tx = spawn_with(ctx.clone(), policy.clone(), feed(), Duration::from_secs(3600));
        tx.send(()).unwrap();
        wait_for(&|s| s.latest.is_some() && !s.checking);
        let s = state();
        assert!(s.newer && !s.checking && s.error.is_none());
        assert_eq!(s.latest.as_deref(), Some("99.0.0"));
        assert_eq!(s.notes.as_deref(), Some("New · - fix"));
        tx.send(()).unwrap();
        wait_for(&|s| s.error.is_some());
        assert!(state().error.unwrap().contains("500"));
        drop(tx);
        // по таймеру — только когда проверки включены
        assert!(!path.exists());
        policy.lock().unwrap().check = true;
        let tx = spawn_with(ctx, policy.clone(), feed(), Duration::from_millis(10));
        wait_for(&|s| s.ready && !s.checking);
        // уже идёт проверка — вторая не начинается
        modify(|s| s.checking = true);
        feed().check(&policy);
        assert!(path.exists());
        modify(|s| s.checking = false);
        drop(tx);
        // следующим тестам — чистое состояние
        modify(|s| *s = UpdateState { current: s.current.clone(), ..Default::default() });
    }

    #[test]
    #[ignore]
    fn live_signed_channel() {
        let feed = Channel::stable();
        let raw = get(&format!("{BASE}/stable.json"), MAX_MANIFEST, 20).unwrap();
        let r = verify_manifest(&raw, &feed.key).unwrap();
        let bytes = get(&format!("{BASE}/{}", filename(&r.version)), r.size, 180).unwrap();
        r.verify_file(&bytes).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("pending");
        stage(&path, &raw, &bytes).unwrap();
        let (r, exe) = unpack(&path, &feed.key, "0.3.29", &Updates::default()).unwrap().unwrap();
        let (file, _guard) = prepare(tmp.path(), &r, &exe).unwrap();
        let dest = tmp.path().join("metrics.json");
        assert!(std::process::Command::new(file).arg("--dump-metrics").arg(&dest).status().unwrap().success());
        assert!(dest.is_file());
    }
}

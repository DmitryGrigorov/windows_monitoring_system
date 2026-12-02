//! Журнал запусков и выходов: `%APPDATA%\com.materialhud.native\log.txt`.
//! У exe нет консоли, а при панике приложение сразу завершается (хук ниже), поэтому причину «вылета»
//! иначе не узнать. Пишется только запуск, причина выхода, паника и ошибки eframe / egui / winit —
//! несколько строк за сеанс; файл не растёт больше ~64 КБ (старая половина отбрасывается).
use std::io::Write;

const LIMIT: u64 = 64 * 1024;

fn path() -> std::path::PathBuf {
    crate::config::data_dir().join("log.txt")
}

/// Дописать строку с отметкой времени.
pub fn write(line: &str) {
    let p = path();
    if std::fs::metadata(&p).map(|m| m.len() > LIMIT).unwrap_or(false) {
        if let Ok(text) = std::fs::read_to_string(&p) {
            let keep = text.len() / 2;
            let cut = text[keep..].find('\n').map(|i| keep + i + 1).unwrap_or(keep);
            let _ = std::fs::write(&p, &text[cut..]);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Как `write`, но одна и та же строка — не чаще раза в минуту (ошибки, которые повторяются каждый кадр).
pub fn write_limited(line: &str) {
    static SEEN: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut seen) = SEEN.lock() else { return };
    seen.retain(|(_, at)| at.elapsed().as_secs() < 60);
    if seen.iter().any(|(l, _)| l == line) {
        return;
    }
    seen.push((line.to_string(), std::time::Instant::now()));
    drop(seen);
    write(line);
}

/// Паника egui «окно-спутник пропустило кадр»: eframe не смог создать окно (OpenGL-контекст во время
/// игры, сброс видеодрайвера) и не вызвал его `ui`. Её ловит `app::show_child`.
pub const SKIPPED_VIEWPORT: &str = "the user callback was never called";

pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default()
}

/// Запись о запуске и перехват паник: сообщение и место попадают в журнал, `on_fatal` запускает
/// приложение заново, и процесс завершается (как с `panic = "abort"`: не остаётся жить с умершим
/// потоком). Исключение — пропущенный кадр окна-спутника (`SKIPPED_VIEWPORT`): его ловит `app::show_child`.
pub fn start(on_fatal: fn()) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    write(&format!("start {} pid {} args {:?}", env!("CARGO_PKG_VERSION"), std::process::id(), args));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let msg = panic_message(info.payload());
        if msg.contains(SKIPPED_VIEWPORT) {
            return;
        }
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        write(&format!("PANIC in thread '{thread}' at {at}: {msg}"));
        default(info);
        on_fatal();
        std::process::abort();
    }));
}

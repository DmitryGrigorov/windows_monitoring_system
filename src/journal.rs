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
            // Середина может попасть внутрь многобайтного символа (в том числе в panic hook).
            let keep = text.ceil_char_boundary(text.len() / 2);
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
        fatal_exit();
    }));
}

/// Процесс не остаётся жить с умершим потоком. В тестах вместо завершения — отметка.
#[cfg(not(test))]
fn fatal_exit() {
    std::process::abort();
}

#[cfg(test)]
pub static ABORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
fn fatal_exit() {
    ABORTED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Тесты, которые паникуют нарочно, ставят хук паники или читают / переписывают журнал, идут по одному.
#[cfg(test)]
pub static PANIC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> String {
        std::fs::read_to_string(path()).unwrap_or_default()
    }

    #[test]
    fn writes_trims_and_limits() {
        let _g = PANIC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        write("первая строка");
        assert!(text().contains("первая строка"));
        // повтор за минуту не пишется
        write_limited("окно не создано");
        write_limited("окно не создано");
        assert_eq!(text().matches("окно не создано").count(), 1);
        // файл больше лимита — старая половина отбрасывается
        std::fs::write(path(), "x\n".repeat(LIMIT as usize)).unwrap();
        write("после обрезки");
        let t = text();
        assert!(t.ends_with("после обрезки\n"));
        // было 2 × LIMIT — осталась половина, обрезанная по границе строки
        assert!(t.starts_with("x\n") && (t.len() as u64) <= LIMIT + 64);
        std::fs::write(path(), "я".repeat(LIMIT as usize + 1)).unwrap();
        write("журнал продолжен");
        assert!(text().ends_with("журнал продолжен\n"));
    }

    #[test]
    fn panic_hook_logs_and_restarts() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static RESTARTED: AtomicBool = AtomicBool::new(false);
        fn restart() {
            RESTARTED.store(true, Ordering::Relaxed);
        }
        let _g = PANIC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = std::panic::take_hook();
        start(restart);
        assert!(text().contains("start "));
        // пропущенный кадр окна-спутника — не авария
        let _ = std::panic::catch_unwind(|| std::panic::panic_any(format!("x {SKIPPED_VIEWPORT}")));
        assert!(!ABORTED.load(Ordering::Relaxed));
        // любая другая паника: запись, перезапуск, завершение
        let _ = std::panic::catch_unwind(|| panic!("unit-test panic"));
        let _ = std::panic::take_hook();
        std::panic::set_hook(prev);
        assert!(text().contains("PANIC in thread") && text().contains("unit-test panic"));
        assert!(RESTARTED.load(Ordering::Relaxed) && ABORTED.swap(false, Ordering::Relaxed));
    }

    #[test]
    fn panic_payloads() {
        let s: Box<dyn std::any::Any + Send> = Box::new("str");
        assert_eq!(panic_message(&*s), "str");
        let s: Box<dyn std::any::Any + Send> = Box::new(String::from("string"));
        assert_eq!(panic_message(&*s), "string");
        let s: Box<dyn std::any::Any + Send> = Box::new(42);
        assert_eq!(panic_message(&*s), "");
    }
}

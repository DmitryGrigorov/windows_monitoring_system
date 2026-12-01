//! Журнал запусков и выходов: `%APPDATA%\com.materialhud.native\log.txt`.
//! У exe нет консоли, а release-сборка при панике сразу завершается (`panic = "abort"`), поэтому
//! причину «вылета» иначе не узнать. Пишется только запуск, причина выхода, паника и ошибка eframe —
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

/// Запись о запуске и перехват паник: сообщение и место попадают в журнал до аварийного завершения.
pub fn start() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    write(&format!("start {} pid {} args {:?}", env!("CARGO_PKG_VERSION"), std::process::id(), args));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        write(&format!("PANIC in thread '{thread}' at {at}: {msg}"));
        default(info);
    }));
}

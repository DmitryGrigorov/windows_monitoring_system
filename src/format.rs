//! Форматирование значений капсулы: скорости, гигабайты, время, дата, код часового пояса.
use crate::i18n::{is_en, t};
use chrono::{DateTime, Datelike, Local, Offset, Timelike};

pub const GB: f64 = 1024.0 * 1024.0 * 1024.0;
pub const MB: f64 = 1024.0 * 1024.0;

/// Неразрывный пробел между числом и единицей: строка не переносится и не «прыгает».
const NBSP: char = '\u{00A0}';

pub fn gb(bytes: u64, digits: usize) -> String {
    format!("{:.*}", digits, bytes as f64 / GB)
}

/// Полные единицы («25 КБ/с»): одиночные буквы («25К») читались плохо.
pub fn speed(bps: f64) -> String {
    let (n, unit) = speed_parts(bps);
    format!("{n}{NBSP}{unit}")
}

/// Число и единица отдельно (узкий столбик плавающей капсулы ставит их друг под другом).
/// От 1000 МБ/с — гигабайты: NVMe на 3 ГБ/с иначе давал «3072.0 МБ/с» и раздвигал блок.
pub fn speed_parts(bps: f64) -> (String, String) {
    if bps >= 1000.0 * MB {
        (format!("{:.1}", bps / GB), t("ГБ/с"))
    } else if bps >= MB {
        (format!("{:.1}", bps / MB), t("МБ/с"))
    } else if bps >= 1024.0 {
        (format!("{:.0}", bps / 1024.0), t("КБ/с"))
    } else {
        (format!("{:.0}", bps.max(0.0)), t("Б/с"))
    }
}

/// Скорость для капсулы: не больше трёх значащих цифр («795 Б/с», «12.3 МБ/с», «123 МБ/с»), поэтому и
/// резерв ширины меньше, чем под «999.9 МБ/с» (автор просил убрать пустоту в блоке сети).
pub fn speed_short(bps: f64) -> String {
    let bps = bps.max(0.0);
    let (n, unit) = if bps >= 999.5 * MB {
        (format!("{:.1}", bps / GB), t("ГБ/с"))
    } else if bps >= 999.5 * 1024.0 {
        let v = bps / MB;
        (if v < 99.95 { format!("{v:.1}") } else { format!("{v:.0}") }, t("МБ/с"))
    } else if bps >= 999.5 {
        (format!("{:.0}", bps / 1024.0), t("КБ/с"))
    } else {
        (format!("{bps:.0}"), t("Б/с"))
    };
    format!("{n}{NBSP}{unit}")
}

/// Самые широкие значения `speed_short` — по ним капсула резервирует место.
pub fn speed_short_widest() -> [String; 3] {
    [format!("99.9{NBSP}{}", t("МБ/с")), format!("999{NBSP}{}", t("МБ/с")), format!("999{NBSP}{}", t("КБ/с"))]
}

/// «55°»; без показания — «—°».
pub fn temp(c: Option<f32>) -> String {
    match c {
        Some(c) if c > 1.0 => format!("{:.0}°", c),
        _ => "—°".into(),
    }
}

pub fn time_text(now: &(impl Timelike + ?Sized), hour12: bool, seconds: bool) -> String {
    let (h, m, s) = (now.hour(), now.minute(), now.second());
    let sec = if seconds { format!(":{s:02}") } else { String::new() };
    if hour12 {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02}{sec}{NBSP}{}", if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}:{m:02}{sec}")
    }
}

const WD_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
const WD_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MON_RU: [&str; 12] = ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."];
const MON_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// «вс, 29 нояб.» / «Sun, Nov 29»; `short` — «вс, 29» (когда в строке даты ещё и код пояса).
pub fn date_text(now: &impl Datelike, short: bool) -> String {
    let wd = now.weekday().num_days_from_monday() as usize;
    let mon = now.month0() as usize;
    let day = now.day();
    match (is_en(), short) {
        (true, true) => format!("{}, {day}", WD_EN[wd]),
        (true, false) => format!("{}, {} {day}", WD_EN[wd], MON_EN[mon]),
        (false, true) => format!("{}, {day}", WD_RU[wd]),
        (false, false) => format!("{}, {day}{NBSP}{}", WD_RU[wd], MON_RU[mon]),
    }
}

/// Коды для поясов Windows, которые однозначно называют один город (RU / EN). Сборные пояса
/// («FLE Standard Time» — Хельсинки, Киев, Рига, София…) кода не получают: честного кода
/// для них нет, показывается смещение от UTC.
const CODES: &[(&str, &str, &str)] = &[
    ("Russian Standard Time", "МСК", "MSK"),
    ("Belarus Standard Time", "МИН", "MSQ"),
    ("Turkey Standard Time", "СТМ", "IST"),
    ("Ekaterinburg Standard Time", "ЕКБ", "YEK"),
    ("Novosibirsk Standard Time", "НСК", "NSK"),
    ("Vladivostok Standard Time", "ВЛД", "VVO"),
    ("Tokyo Standard Time", "ТОК", "TYO"),
    ("UTC", "UTC", "UTC"),
];

/// «UTC+2», «UTC−3:30» — честный код для пояса без известного города.
pub fn utc_offset_code(offset_min: i32) -> String {
    let a = offset_min.abs();
    let frac = if a % 60 != 0 { format!(":{:02}", a % 60) } else { String::new() };
    format!("UTC{}{}{frac}", if offset_min >= 0 { '+' } else { '−' }, a / 60)
}

/// Короткий код часового пояса Windows для капсулы: «МСК», «NYC», иначе смещение от UTC.
/// Тихий текст рядом со временем — без названий городов и без плашек.
pub fn zone_code(now: &DateTime<Local>) -> String {
    let key = crate::platform::time_zone_key();
    match CODES.iter().find(|(k, _, _)| k.eq_ignore_ascii_case(&key)) {
        Some((_, ru, en)) => (if is_en() { en } else { ru }).to_string(),
        None => utc_offset_code(now.offset().fix().local_minus_utc() / 60),
    }
}

/// Размер: «1.25 ГБ», «340 МБ».
pub fn bytes(b: f64) -> String {
    if b >= GB {
        format!("{:.2}{NBSP}{}", b / GB, t("ГБ"))
    } else if b >= MB {
        format!("{:.*}{NBSP}{}", if b >= 100.0 * MB { 0 } else { 1 }, b / MB, t("МБ"))
    } else {
        format!("{:.0}{NBSP}{}", b / 1024.0, t("КБ"))
    }
}

/// Число с единицей или прочерк, когда показания нет.
pub fn opt(v: Option<f32>, digits: usize, unit: &str) -> String {
    match v {
        Some(v) if !v.is_nan() => format!("{:.*}{unit}", digits, v),
        _ => "—".into(),
    }
}

/// «55°C» для карточек; без показания — прочерк.
pub fn temp_c(c: Option<f32>) -> String {
    match c {
        Some(c) if c > 1.0 => format!("{:.0}°C", c),
        _ => "—".into(),
    }
}

/// Скорость вентилятора: «1350 об/мин»; 0 — тихий режим современных карт, а не поломка.
pub fn fan_text(rpm: Option<f32>, pct: Option<f32>) -> String {
    match (rpm, pct) {
        (Some(r), _) if r > 0.0 => format!("{:.0}{NBSP}{}", r, t("об/мин")),
        (Some(_), _) => t("стоит (тихий режим)"),
        (None, Some(p)) => format!("{:.0}%", p),
        _ => "—".into(),
    }
}

/// Время работы: «3 д 04:05:06».
pub fn uptime(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60, secs % 60);
    if d > 0 {
        format!("{d}{NBSP}{} {h:02}:{m:02}:{s:02}", t("д"))
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

/// Короткое имя железа: без «AMD», «(R)», «16-Core Processor» и подобного.
pub fn short_hw(name: &str) -> String {
    let mut s = name.to_string();
    for junk in ["(R)", "(TM)", "(r)", "(tm)", "®", "™", "with Radeon Graphics", "Processor", "CPU"] {
        s = s.replace(junk, " ");
    }
    if let Some(at) = s.find('@') {
        s.truncate(at);
    }
    let words: Vec<&str> = s
        .split_whitespace()
        .filter(|w| !["AMD", "Intel", "NVIDIA", "GeForce"].iter().any(|j| j.eq_ignore_ascii_case(w)))
        .filter(|w| !(w.ends_with("-Core") && w[..w.len() - 5].chars().all(|c| c.is_ascii_digit())))
        .collect();
    words.join(" ")
}

const WD_LONG_RU: [&str; 7] = ["Понедельник", "Вторник", "Среда", "Четверг", "Пятница", "Суббота", "Воскресенье"];
const WD_LONG_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MON_GEN_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MON_NOM_RU: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const MON_LONG_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// «Воскресенье, 29 ноября» / «Sunday, November 29».
pub fn long_date(now: &impl Datelike) -> String {
    let wd = now.weekday().num_days_from_monday() as usize;
    let mon = now.month0() as usize;
    if is_en() {
        format!("{}, {} {}", WD_LONG_EN[wd], MON_LONG_EN[mon], now.day())
    } else {
        format!("{}, {} {}", WD_LONG_RU[wd], now.day(), MON_GEN_RU[mon])
    }
}

/// «Ноябрь 2026» / «November 2026».
pub fn month_title(year: i32, month0: usize) -> String {
    format!("{} {year}", if is_en() { MON_LONG_EN[month0] } else { MON_NOM_RU[month0] })
}

/// «Декабрь» / «December».
pub fn month_name(month0: usize) -> &'static str {
    if is_en() {
        MON_LONG_EN[month0]
    } else {
        MON_NOM_RU[month0]
    }
}

const MON_SHORT_RU: [&str; 12] = ["Янв", "Фев", "Мар", "Апр", "Май", "Июн", "Июл", "Авг", "Сен", "Окт", "Ноя", "Дек"];

/// Короткое название месяца для сетки выбора: «Янв» / «Jan».
pub fn month_short(month0: usize) -> &'static str {
    if is_en() {
        MON_EN[month0]
    } else {
        MON_SHORT_RU[month0]
    }
}

/// «1 задача», «3 задачи», «12 задач» / «1 task», «3 tasks».
pub fn tasks_count(n: usize) -> String {
    if is_en() {
        return format!("{n} {}", if n == 1 { "task" } else { "tasks" });
    }
    let word = match (n % 10, n % 100) {
        (_, 11..=14) => "задач",
        (1, _) => "задача",
        (2..=4, _) => "задачи",
        _ => "задач",
    };
    format!("{n} {word}")
}

/// Короткие дни недели с понедельника.
pub fn weekdays_short() -> [&'static str; 7] {
    if is_en() {
        WD_EN
    } else {
        WD_RU
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn hardware_names() {
        assert_eq!(short_hw("AMD Ryzen 9 7950X 16-Core Processor"), "Ryzen 9 7950X");
        assert_eq!(short_hw("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz"), "Core i7-9700K");
        assert_eq!(short_hw("NVIDIA GeForce RTX 4090"), "RTX 4090");
    }

    #[test]
    fn speeds() {
        let _lang = crate::i18n::lock_lang("en");
        assert_eq!(speed(0.0), "0\u{a0}B/s");
        assert_eq!(speed(25.0 * 1024.0), "25\u{a0}KB/s");
        assert_eq!(speed(3.25 * MB), "3.2\u{a0}MB/s");
    }

    #[test]
    fn offsets() {
        assert_eq!(utc_offset_code(120), "UTC+2");
        assert_eq!(utc_offset_code(-210), "UTC−3:30");
        assert_eq!(utc_offset_code(0), "UTC+0");
    }

    #[test]
    fn clock() {
        let d = Local.with_ymd_and_hms(2026, 11, 29, 0, 5, 9).unwrap();
        assert_eq!(time_text(&d, false, false), "00:05");
        assert_eq!(time_text(&d, false, true), "00:05:09");
        assert_eq!(time_text(&d, true, false), "12:05\u{a0}AM");
    }

    #[test]
    fn temps_and_gb() {
        assert_eq!(temp(Some(54.6)), "55°");
        assert_eq!(temp(None), "—°");
        assert_eq!(gb(14_066_253_824, 1), "13.1");
    }

    #[test]
    fn speed_unit_boundaries() {
        let _lang = crate::i18n::lock_lang("ru");
        assert_eq!(speed_parts(1023.0), ("1023".into(), "Б/с".into()));
        assert_eq!(speed_parts(1024.0), ("1".into(), "КБ/с".into()));
        assert_eq!(speed_parts(MB), ("1.0".into(), "МБ/с".into()));
        assert_eq!(speed_parts(999.9 * MB), ("999.9".into(), "МБ/с".into()));
        assert_eq!(speed_parts(1000.0 * MB), ("1.0".into(), "ГБ/с".into()));
        assert_eq!(speed_parts(3.5 * GB), ("3.5".into(), "ГБ/с".into()));
        // отрицательное (сбой счётчика) — ноль, а не «-3»
        assert_eq!(speed_parts(-3.0).0, "0");
    }

    #[test]
    fn short_speed_keeps_three_digits() {
        let _l = crate::i18n::lock_lang("ru");
        assert_eq!(speed_short(795.0), "795\u{a0}Б/с");
        assert_eq!(speed_short(999.4), "999\u{a0}Б/с");
        assert_eq!(speed_short(1000.0), "1\u{a0}КБ/с");
        assert_eq!(speed_short(999.0 * 1024.0), "999\u{a0}КБ/с");
        assert_eq!(speed_short(999.9 * 1024.0), "1.0\u{a0}МБ/с");
        assert_eq!(speed_short(12.34 * MB), "12.3\u{a0}МБ/с");
        assert_eq!(speed_short(123.4 * MB), "123\u{a0}МБ/с");
        assert_eq!(speed_short(3.5 * GB), "3.5\u{a0}ГБ/с");
        assert_eq!(speed_short(-3.0), "0\u{a0}Б/с");
    }

    #[test]
    fn clock_pm_with_seconds() {
        let d = Local.with_ymd_and_hms(2026, 11, 29, 13, 4, 5).unwrap();
        assert_eq!(time_text(&d, true, true), "1:04:05\u{a0}PM");
        let noon = Local.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap();
        assert_eq!(time_text(&noon, true, false), "12:00\u{a0}PM");
    }

    #[test]
    fn dates_in_both_languages() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        {
            let _lang = crate::i18n::lock_lang("ru");
            assert_eq!(date_text(&d, false), "вс, 29\u{a0}нояб.");
            assert_eq!(date_text(&d, true), "вс, 29");
            assert_eq!(long_date(&d), "Воскресенье, 29 ноября");
            assert_eq!(month_title(2026, 4), "Май 2026");
            assert_eq!(weekdays_short()[0], "пн");
        }
        let _lang = crate::i18n::lock_lang("en");
        assert_eq!(date_text(&d, false), "Sun, Nov 29");
        assert_eq!(date_text(&d, true), "Sun, 29");
        assert_eq!(long_date(&d), "Sunday, November 29");
        assert_eq!(month_title(2026, 4), "May 2026");
        assert_eq!(weekdays_short()[6], "Sun");
    }

    #[test]
    fn sizes_and_optional_values() {
        let _lang = crate::i18n::lock_lang("en");
        assert_eq!(bytes(1.25 * GB), "1.25\u{a0}GB");
        assert_eq!(bytes(340.0 * MB), "340\u{a0}MB");
        assert_eq!(bytes(12.34 * MB), "12.3\u{a0}MB");
        assert_eq!(bytes(2048.0), "2\u{a0}KB");
        assert_eq!(opt(Some(3.14159), 2, " GHz"), "3.14 GHz");
        assert_eq!(opt(Some(f32::NAN), 0, "W"), "—");
        assert_eq!(opt(None, 0, "W"), "—");
        assert_eq!(temp_c(Some(54.6)), "55°C");
        // 0 и 1 — датчик молчит, а не мороз
        assert_eq!(temp_c(Some(0.0)), "—");
        assert_eq!(temp(Some(1.0)), "—°");
    }

    #[test]
    fn fans_and_uptime() {
        let _lang = crate::i18n::lock_lang("ru");
        assert_eq!(fan_text(Some(1350.0), Some(40.0)), "1350\u{a0}об/мин");
        assert_eq!(fan_text(Some(0.0), None), "стоит (тихий режим)");
        assert_eq!(fan_text(None, Some(40.4)), "40%");
        assert_eq!(fan_text(None, None), "—");
        assert_eq!(uptime(3 * 86400 + 4 * 3600 + 5 * 60 + 6), "3\u{a0}д 04:05:06");
        assert_eq!(uptime(59), "00:00:59");
    }
}

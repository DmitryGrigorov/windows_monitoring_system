//! Часовые пояса капсулы и планировщика: зона «local» — пояс Windows, остальные — IANA через chrono-tz.
//! Главный пояс виджета — активная зона (`clocks.activeId`); он не зависит от пояса Windows.
//! В капсуле рядом со временем — только короткий *код* пояса тихим текстом, без названий городов.
use crate::config::{ClockZone, Clocks};
use crate::format as fmt;
use crate::i18n::{is_en, t};
use chrono::{DateTime, Datelike, Local, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;

#[path = "zones_ru.rs"]
mod ru;

/// Известные коды городов (RU / EN); у остальных — первые три буквы названия города.
const CODES: &[(&str, &str, &str)] = &[
    ("Europe/Moscow", "МСК", "MSK"),
    ("Europe/London", "ЛОН", "LON"),
    ("Europe/Berlin", "БЕР", "BER"),
    ("Europe/Paris", "ПАР", "PAR"),
    ("Europe/Kyiv", "КИЕ", "KYV"),
    ("Europe/Minsk", "МИН", "MSQ"),
    ("Europe/Istanbul", "СТМ", "IST"),
    ("Asia/Dubai", "ДУБ", "DXB"),
    ("Asia/Tokyo", "ТОК", "TYO"),
    ("Asia/Shanghai", "ШАН", "SHA"),
    ("Asia/Singapore", "СИН", "SIN"),
    ("Asia/Kolkata", "ДЕЛ", "DEL"),
    ("Asia/Almaty", "АЛА", "ALA"),
    ("Asia/Tashkent", "ТАШ", "TAS"),
    ("Asia/Yekaterinburg", "ЕКБ", "YEK"),
    ("Asia/Novosibirsk", "НСК", "NSK"),
    ("Asia/Vladivostok", "ВЛД", "VVO"),
    ("America/New_York", "НЙ", "NYC"),
    ("America/Chicago", "ЧИК", "CHI"),
    ("America/Denver", "ДЕН", "DEN"),
    ("America/Los_Angeles", "ЛА", "LA"),
    ("America/Sao_Paulo", "САН", "SAO"),
    ("Australia/Sydney", "СИД", "SYD"),
    ("UTC", "UTC", "UTC"),
];

/// Момент «сейчас» в поясе: местное время на циферблате и всё, что о поясе показывается.
#[derive(Clone, Debug)]
pub struct ZoneTime {
    /// Время на часах в этом поясе.
    pub wall: NaiveDateTime,
    /// Смещение от UTC в минутах.
    pub offset_min: i32,
    /// Короткий код для капсулы («МСК», «NYC», «UTC+2»).
    pub code: String,
    /// Название для списков («Москва», «Время Windows»).
    pub name: String,
}

pub fn is_local(z: &ClockZone) -> bool {
    z.time_zone == "local"
}

/// Consistent day/night cue in the widget and the comparison view.
pub fn daylight(wall: &NaiveDateTime) -> bool {
    (7..19).contains(&chrono::Timelike::hour(wall))
}

fn parse(tz: &str) -> Option<Tz> {
    tz.parse::<Tz>().ok()
}

/// Зона по русскому названию города («берлин» → Europe/Berlin), без учёта регистра.
pub fn ru_city(name: &str) -> Option<&'static str> {
    ru::RU_CITIES.iter().find(|(_, n)| n.to_lowercase() == name).map(|(z, _)| *z)
}

/// Название города зоны IANA: русское из таблицы или последняя часть идентификатора.
pub fn city_name(tz: &str) -> String {
    if !is_en() {
        if let Some((_, name)) = ru::RU_CITIES.iter().find(|(z, _)| *z == tz) {
            return name.to_string();
        }
    }
    tz.rsplit('/').next().unwrap_or(tz).replace('_', " ")
}

fn zone_name(z: &ClockZone) -> String {
    let label = z.label.trim();
    if !label.is_empty() {
        label.to_string()
    } else if is_local(z) {
        t("Время Windows")
    } else {
        city_name(&z.time_zone)
    }
}

fn zone_code(z: &ClockZone, offset_min: i32, now_local: &DateTime<Local>) -> String {
    let label = z.label.trim();
    // короткая своя подпись и есть код
    if !label.is_empty() && label.chars().count() <= 4 {
        return label.to_uppercase();
    }
    if is_local(z) {
        return fmt::zone_code(now_local);
    }
    if let Some((_, ru, en)) = CODES.iter().find(|(tz, _, _)| *tz == z.time_zone) {
        return (if is_en() { en } else { ru }).to_string();
    }
    // у зон без города (Etc/GMT-2) честного кода нет — смещение
    if z.time_zone.starts_with("Etc/") || !z.time_zone.contains('/') {
        return fmt::utc_offset_code(offset_min);
    }
    let name = if label.is_empty() { city_name(&z.time_zone) } else { label.to_string() };
    name.chars().filter(|c| c.is_alphabetic()).take(3).collect::<String>().to_uppercase()
}

/// Время в зоне на момент `now`.
pub fn at(z: &ClockZone, now: DateTime<Utc>) -> ZoneTime {
    let local = now.with_timezone(&Local);
    let (wall, offset_min) = match (is_local(z), parse(&z.time_zone)) {
        (false, Some(tz)) => {
            let dt = tz.from_utc_datetime(&now.naive_utc());
            (dt.naive_local(), dt.offset().fix().local_minus_utc() / 60)
        }
        // «local» и нераспознанные зоны — пояс Windows
        _ => (local.naive_local(), local.offset().fix().local_minus_utc() / 60),
    };
    ZoneTime { wall, offset_min, code: zone_code(z, offset_min, &local), name: zone_name(z) }
}

/// Активная зона — главный пояс виджета.
pub fn active(c: &Clocks) -> ClockZone {
    c.zones.iter().find(|z| z.id == c.active_id).or(c.zones.first()).cloned().unwrap_or_else(ClockZone::local)
}

/// Идентификатор следующей (или предыдущей) зоны по кругу.
pub fn next_id(c: &Clocks, step: i32) -> String {
    let n = c.zones.len() as i32;
    if n == 0 {
        return c.active_id.clone();
    }
    let i = c.zones.iter().position(|z| z.id == c.active_id).unwrap_or(0) as i32;
    c.zones[((i + step).rem_euclid(n)) as usize].id.clone()
}

/// Смещение от UTC для мини-тега у времени в капсуле: «+3», «−5», «+5:30», «+0».
pub fn offset_tag(minutes: i32) -> String {
    let (sign, a) = (if minutes >= 0 { '+' } else { '−' }, minutes.abs());
    if a % 60 == 0 {
        format!("{sign}{}", a / 60)
    } else {
        format!("{sign}{}:{:02}", a / 60, a % 60)
    }
}

/// «+3 ч», «−7 ч», «+5:30 ч», «0 ч» — разница с главным поясом.
pub fn diff_text(minutes: i32) -> String {
    let h = t("ч");
    if minutes == 0 {
        return format!("0\u{a0}{h}");
    }
    let (sign, a) = (if minutes > 0 { '+' } else { '−' }, minutes.abs());
    if a % 60 == 0 {
        format!("{sign}{}\u{a0}{h}", a / 60)
    } else {
        format!("{sign}{}:{:02}\u{a0}{h}", a / 60, a % 60)
    }
}

/// «Завтра» / «Вчера» относительно главного пояса; тот же день — пусто.
pub fn day_text(zone: &ZoneTime, base: &ZoneTime) -> String {
    match zone.wall.date().num_days_from_ce() - base.wall.date().num_days_from_ce() {
        0 => String::new(),
        1 => t("Завтра"),
        -1 => t("Вчера"),
        n => format!("{n:+}\u{a0}{}", t("дн.")),
    }
}

/// Поиск зоны для добавления: по названию города (на текущем языке) или идентификатору IANA.
/// Возвращает (идентификатор, название, смещение в минутах), не больше `limit` строк.
pub fn search(query: &str, now: DateTime<Utc>, limit: usize) -> Vec<(String, String, i32)> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<(String, String, i32)> = chrono_tz::TZ_VARIANTS
        .iter()
        .filter(|tz| {
            let id = tz.name();
            // служебные и устаревшие группы в списке только мешают
            id.contains('/') && !id.starts_with("Etc/") && !id.starts_with("posix") && !id.starts_with("right") && !id.starts_with("SystemV") && !id.starts_with("US/")
        })
        .map(|tz| (tz.name().to_string(), city_name(tz.name()), tz.from_utc_datetime(&now.naive_utc()).offset().fix().local_minus_utc() / 60))
        .filter(|(id, name, _)| q.is_empty() || name.to_lowercase().contains(&q) || id.to_lowercase().contains(&q))
        .collect();
    // сначала города с русскими названиями и точные начала слова, затем по алфавиту
    out.sort_by(|a, b| {
        let rank = |x: &(String, String, i32)| (!x.1.to_lowercase().starts_with(&q), x.1.to_lowercase());
        rank(a).cmp(&rank(b))
    });
    out.dedup_by(|a, b| a.1 == b.1 && a.2 == b.2);
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(tz: &str) -> ClockZone {
        ClockZone { id: tz.into(), time_zone: tz.into(), label: String::new() }
    }

    #[test]
    fn iana_zone_time_and_code() {
        let _lang = crate::i18n::lock_lang("ru");
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 22, 30, 0).unwrap();
        let msk = at(&zone("Europe/Moscow"), now);
        assert_eq!((msk.wall.to_string().as_str(), msk.offset_min, msk.code.as_str(), msk.name.as_str()), ("2026-12-02 01:30:00", 180, "МСК", "Москва"));
        let ny = at(&zone("America/New_York"), now);
        assert_eq!((ny.offset_min, ny.code.as_str()), (-300, "НЙ"));
        assert_eq!(day_text(&msk, &ny), "Завтра");
        assert_eq!(day_text(&ny, &msk), "Вчера");
        // город без известного кода — первые три буквы названия
        assert_eq!(at(&zone("Europe/Helsinki"), now).code, "ХЕЛ");
        // короткая своя подпись становится кодом
        let mut custom = zone("Asia/Tokyo");
        custom.label = "офис".into();
        assert_eq!(at(&custom, now).code, "ОФИС");
    }

    #[test]
    fn offset_tags() {
        assert_eq!(offset_tag(180), "+3");
        assert_eq!(offset_tag(-300), "−5");
        assert_eq!(offset_tag(330), "+5:30");
        assert_eq!(offset_tag(0), "+0");
    }

    #[test]
    fn differences() {
        let _lang = crate::i18n::lock_lang("ru");
        assert_eq!(diff_text(180), "+3\u{a0}ч");
        assert_eq!(diff_text(-330), "−5:30\u{a0}ч");
        assert_eq!(diff_text(0), "0\u{a0}ч");
    }

    #[test]
    fn next_zone_wraps() {
        let c = Clocks { zones: vec![zone("a"), zone("b"), zone("c")], active_id: "c".into() };
        assert_eq!(next_id(&c, 1), "a");
        assert_eq!(next_id(&c, -1), "b");
    }

    #[test]
    fn search_finds_cities_in_russian() {
        let _lang = crate::i18n::lock_lang("ru");
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        let r = search("токи", now, 5);
        assert_eq!(r.first().map(|x| (x.0.as_str(), x.2)), Some(("Asia/Tokyo", 540)));
        assert!(search("", now, 8).len() == 8);
    }

    #[test]
    fn local_and_unknown_zones() {
        let _lang = crate::i18n::lock_lang("ru");
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        let local = at(&ClockZone::local(), now);
        assert_eq!(local.name, "Время Windows");
        assert_eq!(local.wall, now.with_timezone(&Local).naive_local());
        assert!(!local.code.is_empty());
        // нераспознанный идентификатор — как пояс Windows, код — смещение
        let bad = at(&zone("Mars/Olympus"), now);
        assert_eq!(bad.offset_min, local.offset_min);
        assert_eq!(at(&zone("UTC"), now).code, "UTC");
        assert_eq!(at(&zone("Etc/GMT-2"), now).code, "UTC+2");
        // своя длинная подпись — название, код из её букв
        let mut z = zone("Europe/Helsinki");
        z.label = "Бангалор офис".into();
        let k = at(&z, now);
        assert_eq!((k.name.as_str(), k.code.as_str(), k.offset_min), ("Бангалор офис", "БАН", 120));
        // в английском — последняя часть идентификатора
        drop(_lang);
        let _en = crate::i18n::lock_lang("en");
        assert_eq!(city_name("America/Los_Angeles"), "Los Angeles");
        assert_eq!(at(&ClockZone::local(), now).name, "Windows time");
    }

    #[test]
    fn active_zone_and_days() {
        let _lang = crate::i18n::lock_lang("ru");
        let mut c = Clocks { zones: vec![zone("a"), zone("b")], active_id: "b".into() };
        assert_eq!(active(&c).id, "b");
        c.active_id = "нет".into();
        assert_eq!(active(&c).id, "a");
        c.zones.clear();
        assert_eq!(active(&c), ClockZone::local());
        assert_eq!(next_id(&c, 1), "нет");
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        let base = at(&zone("Europe/Moscow"), now);
        assert_eq!(day_text(&base, &base), "");
        let mut far = base.clone();
        far.wall += chrono::Duration::days(2);
        assert_eq!(day_text(&far, &base), "+2\u{a0}дн.");
    }
}

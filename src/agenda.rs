//! Разбор строки ввода планировщика и правила рабочего дня (как Scheduling Assistant в Outlook).
//!
//! Строка вроде «Созвон с @Петей завтра 15:00 45 мин по Берлину !high — релиз; план на Q1» даёт
//! намерение `Intent::Add` с черновиком: тип (встреча / задача), дата, время, длительность, пояс,
//! приоритет, участники, место и повестка. Кроме добавления понимаются отмена («отмени созвон»),
//! перенос («перенеси созвон на 16:00»), смена рабочего пояса («пояс Берлин») и сводка («что завтра»).
//!
//! Проверка слота — в рабочем поясе: рабочие часы, обед, буфер между встречами, пересечения; при
//! конфликте предлагаются свободные окна. Здесь же — текст приглашения по шаблону Outlook и `.ics`.
//! Разбор — правилами, без нейросети: всё, что не распознано, остаётся названием.
use crate::config::WorkDay;
use crate::i18n::{is_en, t};
use crate::tasks::{Kind, Priority, Store, Task};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Timelike, Weekday};
use chrono_tz::Tz;

/* ───────────────────────────── намерение ───────────────────────────── */

/// Когда: всё необязательно, нераспознанное остаётся пустым.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct When {
    pub date: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub end: Option<NaiveTime>,
    pub minutes: Option<u32>,
    /// Пояс IANA, в котором названо время («по Берлину», «EST», «UTC+5»).
    pub zone: Option<String>,
}

impl When {
    fn is_empty(&self) -> bool {
        *self == When::default()
    }

    /// Длительность: названная, иначе от начала до конца.
    pub fn duration(&self) -> Option<u32> {
        self.minutes.or_else(|| {
            let (a, b) = (self.time?, self.end?);
            let m = (b - a).num_minutes();
            (m > 0).then_some(m as u32)
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub title: String,
    pub kind: Kind,
    pub when: When,
    pub priority: Priority,
    /// Обязательные и необязательные (`@Петя?`) участники.
    pub people: Vec<String>,
    pub optional: Vec<String>,
    pub place: String,
    pub agenda: String,
    pub tentative: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Add(Draft),
    /// Отменить дело, чьё название содержит эти слова.
    Cancel(String),
    Move { what: String, when: When },
    /// Сменить рабочий пояс (IANA или "local").
    Zone(String),
    /// Сводка дня (нет даты — выбранный день).
    Status(Option<NaiveDate>),
}

const MEETING_WORDS: &[&str] = &[
    "встреча", "встречу", "встречи", "созвон", "созвониться", "звонок", "совещание", "митинг", "планёрка", "планерка", "стендап", "синк", "интервью",
    "собеседование", "демо", "ретро", "1:1", "meeting", "call", "sync", "standup", "interview", "demo", "retro", "1-on-1",
];

const CANCEL_WORDS: &[&str] = &["отмени", "отменить", "удали", "удалить", "cancel", "delete", "remove"];
const MOVE_WORDS: &[&str] = &["перенеси", "перенести", "сдвинь", "сдвинуть", "move", "reschedule"];

/// Строчные буквы без знаков по краям (запятые, скобки, кавычки, точка в конце).
fn norm(w: &str) -> String {
    w.trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '(' | ')' | '«' | '»' | '"' | '\'' | '?')).trim_end_matches('.').to_lowercase()
}

/// Разбор строки. `today` — от него считаются «завтра», «в пятницу» и год у «12.12».
pub fn parse(raw: &str, today: NaiveDate) -> Intent {
    let raw = raw.trim();
    let words: Vec<&str> = raw.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| norm(w)).collect();
    let first = low.first().map(String::as_str).unwrap_or("");
    let rest = || words[1..].join(" ");
    if words.len() > 1 && CANCEL_WORDS.contains(&first) {
        return Intent::Cancel(clean_title(&rest()));
    }
    if words.len() > 1 && MOVE_WORDS.contains(&first) {
        let body = rest();
        // «перенеси созвон на завтра 16:00»: до последнего «на» / «to» — что, после — когда
        let lw: Vec<String> = body.split_whitespace().map(norm).collect();
        let bw: Vec<&str> = body.split_whitespace().collect();
        if let Some(k) = lw.iter().rposition(|w| w == "на" || w == "to") {
            let when = scan(&bw[k + 1..], today).when;
            if !when.is_empty() {
                return Intent::Move { what: clean_title(&bw[..k].join(" ")), when };
            }
        }
        let s = scan(&bw, today);
        return Intent::Move { what: s.title, when: s.when };
    }
    let joined = low.join(" ");
    if let Some(z) = ["часовой пояс ", "рабочий пояс ", "пояс ", "работаю по ", "timezone ", "time zone ", "tz "].iter().find_map(|p| joined.strip_prefix(p)) {
        if let Some(id) = resolve_zone(z.trim()) {
            return Intent::Zone(id);
        }
    }
    if ["статус", "status", "agenda", "сводка"].contains(&joined.as_str()) {
        return Intent::Status(None);
    }
    if let Some(r) = ["что у меня ", "что ", "план на ", "what's on ", "whats on ", "status "].iter().find_map(|p| joined.strip_prefix(p)) {
        let s = scan(&r.split_whitespace().collect::<Vec<_>>(), today);
        if s.title.is_empty() && s.when.date.is_some() {
            return Intent::Status(s.when.date);
        }
    }
    Intent::Add(draft(raw, today))
}

fn draft(raw: &str, today: NaiveDate) -> Draft {
    // повестка — после « — » или « - »
    // « - » перед цифрой — это промежуток времени («10:00 - 10:45»), а не повестка
    let dash = raw.match_indices(" - ").map(|(i, _)| i).find(|i| !raw[i + 3..].starts_with(|c: char| c.is_ascii_digit()));
    let split = raw.split_once(" — ").or_else(|| dash.map(|i| (&raw[..i], &raw[i + 3..])));
    let (head, agenda) = match split {
        Some((h, a)) => (h, a.trim().to_string()),
        None => (raw, String::new()),
    };
    let words: Vec<&str> = head.split_whitespace().collect();
    let s = scan(&words, today);
    let mut title = s.title;
    let mut when = s.when;
    if title.is_empty() {
        // одно только время («14:30») — это название, а не дело без текста
        title = head.trim().to_string();
        when = When::default();
    }
    let lt = title.to_lowercase();
    let keyword = lt.split_whitespace().any(|w| MEETING_WORDS.contains(&norm(w).as_str()));
    let kind = s.kind.unwrap_or(if keyword || !s.people.is_empty() || !s.optional.is_empty() { Kind::Meeting } else { Kind::Task });
    Draft { title, kind, when, priority: s.priority, people: s.people, optional: s.optional, place: s.place, agenda, tentative: s.tentative }
}

/// Распознанное в словах и остаток — название.
struct Scan {
    title: String,
    when: When,
    kind: Option<Kind>,
    priority: Priority,
    people: Vec<String>,
    optional: Vec<String>,
    place: String,
    tentative: bool,
}

fn clean_title(s: &str) -> String {
    const DANGLING: &[&str] = &["в", "во", "на", "с", "со", "по", "к", "до", "at", "on", "for", "from", "to", "in"];
    let mut w: Vec<&str> = s.split_whitespace().collect();
    while w.last().is_some_and(|x| DANGLING.contains(&norm(x).as_str())) {
        w.pop();
    }
    while w.first().is_some_and(|x| DANGLING.contains(&norm(x).as_str())) {
        w.remove(0);
    }
    w.join(" ").trim_matches(|c: char| c == ',' || c == ':' || c == ';').trim().to_string()
}

fn scan(words: &[&str], today: NaiveDate) -> Scan {
    let n = words.len();
    let low: Vec<String> = words.iter().map(|w| norm(w)).collect();
    let mut used = vec![false; n];
    let mut out: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    let mut s = Scan { title: String::new(), when: When::default(), kind: None, priority: Priority::Medium, people: vec![], optional: vec![], place: String::new(), tentative: false };
    let preps = |used: &mut Vec<bool>, i: usize, list: &[&str]| {
        if i > 0 && !used[i - 1] && list.contains(&low[i - 1].as_str()) {
            used[i - 1] = true;
        }
    };
    let mut i = 0;
    while i < n {
        if used[i] {
            i += 1;
            continue;
        }
        let w = low[i].as_str();
        let raw = words[i];
        let next = low.get(i + 1).map(String::as_str).unwrap_or("");
        // приоритет, тип, «под вопросом»
        let p = match w {
            "!high" | "!h" | "!!!" | "!1" | "срочно" | "срочная" | "срочный" | "важно" | "важная" | "#high" => Some(Priority::High),
            "!medium" | "!m" | "!2" | "#medium" => Some(Priority::Medium),
            "!low" | "!l" | "!3" | "неважно" | "#low" => Some(Priority::Low),
            _ => None,
        };
        if let Some(p) = p {
            s.priority = p;
            used[i] = true;
        } else if matches!(w, "#встреча" | "#meeting") {
            s.kind = Some(Kind::Meeting);
            used[i] = true;
        } else if matches!(w, "#задача" | "#task") {
            s.kind = Some(Kind::Task);
            used[i] = true;
        } else if raw == "?" || matches!(w, "предварительно" | "tentative" | "#tentative" | "#под-вопросом") {
            s.tentative = true;
            used[i] = true;
        } else if raw.starts_with('@') && raw.len() > 1 {
            // участник остаётся и в названии: «Созвон с Петей»
            let name = raw.trim_start_matches('@').trim_end_matches([',', ';', '.']);
            match name.strip_suffix('?') {
                Some(opt) => s.optional.push(opt.to_string()),
                None => s.people.push(name.to_string()),
            }
            out[i] = name.trim_end_matches('?').to_string();
        } else if w.starts_with("http://") || w.starts_with("https://") || w.contains("zoom.us/") || w.contains("meet.google.com") || w.contains("teams.microsoft.com") {
            s.place = raw.trim_matches(|c: char| c == ',' || c == '(' || c == ')').to_string();
            used[i] = true;
            preps(&mut used, i, &["в", "по", "at", "via"]);
        } else if let Some((a, b)) = range_of(w) {
            s.when.time = Some(a);
            s.when.end = Some(b);
            used[i] = true;
            preps(&mut used, i, &["с", "в", "at", "from"]);
        } else if let Some(t0) = time_of(w) {
            s.when.time = Some(t0);
            used[i] = true;
            preps(&mut used, i, &["в", "во", "с", "к", "at", "from"]);
            // «с 15:00 до 16:30», «15:00 - 16:30»
            if matches!(next, "до" | "to" | "-" | "–" | "—" | "till" | "until") {
                if let Some(t1) = low.get(i + 2).and_then(|x| time_of(x).or_else(|| hour_of(x))) {
                    s.when.end = Some(t1);
                    used[i + 1] = true;
                    used[i + 2] = true;
                }
            }
        } else if i > 0 && !used[i - 1] && matches!(low[i - 1].as_str(), "в" | "во" | "с" | "at" | "from") && hour_of(w).is_some() && !is_duration_unit(next) && !is_month(next) {
            // «в 15», «с 10 до 12»
            s.when.time = hour_of(w);
            used[i] = true;
            used[i - 1] = true;
            if matches!(next, "до" | "to" | "-" | "–") {
                if let Some(t1) = low.get(i + 2).and_then(|x| time_of(x).or_else(|| hour_of(x))) {
                    s.when.end = Some(t1);
                    used[i + 1] = true;
                    used[i + 2] = true;
                }
            }
        } else if let Some(m) = duration_of(w) {
            s.when.minutes = Some(m);
            used[i] = true;
            preps(&mut used, i, &["на", "for"]);
        } else if let (Some(num), true) = (number_of(w), is_duration_unit(next)) {
            s.when.minutes = Some((num * unit_minutes(next)).round() as u32);
            used[i] = true;
            used[i + 1] = true;
            preps(&mut used, i, &["на", "for"]);
        } else if matches!(w, "полчаса" | "half-hour") || (w == "час" && i > 0 && matches!(low[i - 1].as_str(), "на")) || (w == "полтора" && matches!(next, "часа" | "час")) {
            s.when.minutes = Some(match w {
                "полчаса" | "half-hour" => 30,
                "полтора" => 90,
                _ => 60,
            });
            used[i] = true;
            if w == "полтора" {
                used[i + 1] = true;
            }
            preps(&mut used, i, &["на", "for"]);
        } else if let Some(d) = rel_day(w, today) {
            s.when.date = Some(d);
            used[i] = true;
            preps(&mut used, i, &["на", "on"]);
        } else if let Some(wd) = weekday_of(w) {
            let ahead = (wd.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7);
            s.when.date = Some(today + Duration::days(ahead));
            used[i] = true;
            preps(&mut used, i, &["в", "во", "на", "on", "next"]);
        } else if let Some(d) = dotted_date(w, today) {
            s.when.date = Some(d);
            used[i] = true;
            preps(&mut used, i, &["на", "к", "до", "on"]);
        } else if let (Some(day), Some(mon)) = (number_of(w).filter(|x| x.fract() == 0.0 && (1.0..=31.0).contains(x)), month_of(next)) {
            // «12 декабря»
            if let Some(d) = date_in_year(today, mon, day as u32) {
                s.when.date = Some(d);
                used[i] = true;
                used[i + 1] = true;
                preps(&mut used, i, &["на", "к", "до", "on"]);
            }
        } else if let (Some(mon), Some(day)) = (month_of(w), number_of(next).filter(|x| x.fract() == 0.0 && (1.0..=31.0).contains(x))) {
            // «dec 12»
            if let Some(d) = date_in_year(today, mon, day as u32) {
                s.when.date = Some(d);
                used[i] = true;
                used[i + 1] = true;
                preps(&mut used, i, &["on"]);
            }
        } else if matches!(w, "через" | "in") && number_of(next).is_some() && low.get(i + 2).is_some_and(|u| u.starts_with("дн") || u.starts_with("ден") || u.starts_with("day") || u.starts_with("недел") || u.starts_with("week")) {
            let k = number_of(next).unwrap_or(0.0) as i64;
            let unit = low[i + 2].as_str();
            let days = if unit.starts_with("недел") || unit.starts_with("week") { k * 7 } else { k };
            s.when.date = Some(today + Duration::days(days));
            used[i] = true;
            used[i + 1] = true;
            used[i + 2] = true;
        } else if w == "по" && i + 1 < n {
            if let Some(z) = resolve_zone(next) {
                s.when.zone = Some(z);
                used[i] = true;
                used[i + 1] = true;
            }
        } else if let Some(z) = zone_code(w) {
            s.when.zone = Some(z);
            used[i] = true;
            preps(&mut used, i, &["по", "in"]);
        }
        i += 1;
    }
    s.title = clean_title(&out.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| w.as_str()).collect::<Vec<_>>().join(" "));
    s
}

/* ───────────────────────────── слова ───────────────────────────── */

/// «15:00», «9:05», «3pm», «3:30pm».
fn time_of(w: &str) -> Option<NaiveTime> {
    let (body, pm) = if let Some(b) = w.strip_suffix("pm") {
        (b, Some(true))
    } else if let Some(b) = w.strip_suffix("am") {
        (b, Some(false))
    } else {
        (w, None)
    };
    let (h, m): (u32, u32) = match body.split_once(':') {
        Some((h, m)) if h.len() <= 2 && m.len() == 2 && !h.is_empty() => (h.parse().ok()?, m.parse().ok()?),
        None if pm.is_some() && (1..=2).contains(&body.len()) => (body.parse().ok()?, 0),
        _ => return None,
    };
    let h = match pm {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        Some(_) if h > 12 => return None,
        _ => h,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// Целый час «15» (после «в» / «с»).
fn hour_of(w: &str) -> Option<NaiveTime> {
    let w = w.trim_end_matches('ч');
    (w.len() <= 2 && !w.is_empty() && w.chars().all(|c| c.is_ascii_digit())).then(|| NaiveTime::from_hms_opt(w.parse().ok()?, 0, 0)).flatten()
}

/// «15:00-16:30», «15:00–16:30».
fn range_of(w: &str) -> Option<(NaiveTime, NaiveTime)> {
    let (a, b) = w.split_once(['-', '–', '—'])?;
    Some((time_of(a)?, time_of(b).or_else(|| hour_of(b))?))
}

fn number_of(w: &str) -> Option<f64> {
    if w.is_empty() || !w.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') {
        return None;
    }
    w.replace(',', ".").parse().ok()
}

fn unit_minutes(u: &str) -> f64 {
    if u.starts_with('ч') || u.starts_with('h') {
        60.0
    } else {
        1.0
    }
}

fn is_duration_unit(u: &str) -> bool {
    matches!(u, "мин" | "минут" | "минуты" | "минуту" | "м" | "min" | "mins" | "minute" | "minutes" | "m" | "ч" | "час" | "часа" | "часов" | "h" | "hr" | "hrs" | "hour" | "hours")
}

/// «45м», «45мин», «1ч», «1.5ч», «1ч30», «1h30m», «90min».
fn duration_of(w: &str) -> Option<u32> {
    let split = w.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))?;
    if split == 0 {
        return None;
    }
    let num: f64 = w[..split].replace(',', ".").parse().ok()?;
    let rest = &w[split..];
    let unit_end = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
    let unit = &rest[..unit_end];
    if !is_duration_unit(unit) {
        return None;
    }
    let mut m = num * unit_minutes(unit);
    let tail = &rest[unit_end..];
    if !tail.is_empty() {
        // «1ч30», «1h30m»
        let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        let after = &tail[digits.len()..];
        if unit_minutes(unit) != 60.0 || digits.is_empty() || !(after.is_empty() || is_duration_unit(after)) {
            return None;
        }
        m += digits.parse::<f64>().ok()?;
    }
    (m > 0.0 && m <= 24.0 * 60.0).then_some(m.round() as u32)
}

fn rel_day(w: &str, today: NaiveDate) -> Option<NaiveDate> {
    let k = match w {
        "сегодня" | "today" => 0,
        "завтра" | "tomorrow" => 1,
        "послезавтра" => 2,
        _ => return None,
    };
    Some(today + Duration::days(k))
}

fn weekday_of(w: &str) -> Option<Weekday> {
    Some(match w {
        "понедельник" | "пн" | "monday" | "mon" => Weekday::Mon,
        "вторник" | "вт" | "tuesday" | "tue" => Weekday::Tue,
        "среду" | "среда" | "ср" | "wednesday" | "wed" => Weekday::Wed,
        "четверг" | "чт" | "thursday" | "thu" => Weekday::Thu,
        "пятницу" | "пятница" | "пт" | "friday" | "fri" => Weekday::Fri,
        "субботу" | "суббота" | "сб" | "saturday" | "sat" => Weekday::Sat,
        "воскресенье" | "вс" | "sunday" | "sun" => Weekday::Sun,
        _ => return None,
    })
}

/// Месяц — только точные формы («декабря», «дек», «dec», «december»): «3 марки» — не 3 марта.
fn month_of(w: &str) -> Option<u32> {
    const M: [&[&str]; 12] = [
        &["января", "январь", "янв", "january", "jan"],
        &["февраля", "февраль", "фев", "february", "feb"],
        &["марта", "март", "мар", "march", "mar"],
        &["апреля", "апрель", "апр", "april", "apr"],
        &["мая", "май", "may"],
        &["июня", "июнь", "июн", "june", "jun"],
        &["июля", "июль", "июл", "july", "jul"],
        &["августа", "август", "авг", "august", "aug"],
        &["сентября", "сентябрь", "сен", "сент", "september", "sep", "sept"],
        &["октября", "октябрь", "окт", "october", "oct"],
        &["ноября", "ноябрь", "ноя", "нояб", "november", "nov"],
        &["декабря", "декабрь", "дек", "december", "dec"],
    ];
    M.iter().position(|forms| forms.contains(&w)).map(|i| i as u32 + 1)
}

fn is_month(w: &str) -> bool {
    month_of(w).is_some()
}

/// Дата без года — ближайшая впереди (сегодняшняя тоже).
fn date_in_year(today: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    let d = NaiveDate::from_ymd_opt(today.year(), month, day)?;
    if d < today {
        NaiveDate::from_ymd_opt(today.year() + 1, month, day)
    } else {
        Some(d)
    }
}

/// «12.12», «05.01», «5.1.2027», «12.12.26». Без года — только две цифры в дне и месяце,
/// чтобы «версия 2.10» осталась названием.
fn dotted_date(w: &str, today: NaiveDate) -> Option<NaiveDate> {
    let parts: Vec<&str> = w.split('.').collect();
    if !parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    match parts.as_slice() {
        [d, m] if d.len() == 2 && m.len() == 2 => date_in_year(today, m.parse().ok()?, d.parse().ok()?),
        [d, m, y] if d.len() <= 2 && m.len() <= 2 && (y.len() == 2 || y.len() == 4) => {
            let y: i32 = y.parse().ok()?;
            NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y }, m.parse().ok()?, d.parse().ok()?)
        }
        _ => None,
    }
}

/* ───────────────────────────── пояса ───────────────────────────── */

/// Общеупотребительные сокращения поясов.
fn zone_code(w: &str) -> Option<String> {
    let id = match w {
        "msk" | "мск" => "Europe/Moscow",
        "est" | "edt" | "et" => "America/New_York",
        "cst" | "cdt" => "America/Chicago",
        "mst" | "mdt" => "America/Denver",
        "pst" | "pdt" | "pt" => "America/Los_Angeles",
        "cet" | "cest" => "CET",
        "eet" | "eest" => "EET",
        "bst" => "Europe/London",
        "utc" | "gmt" => "UTC",
        "yekt" | "екб" => "Asia/Yekaterinburg",
        "ist" => "Asia/Kolkata",
        "jst" => "Asia/Tokyo",
        _ => return offset_zone(w),
    };
    Some(id.into())
}

/// «UTC+5», «GMT-3» → Etc/GMT∓N (у Etc знак наоборот). Дробные смещения — нет.
fn offset_zone(w: &str) -> Option<String> {
    let rest = w.strip_prefix("utc").or_else(|| w.strip_prefix("gmt"))?;
    let rest = rest.replace('−', "-");
    let (sign, num) = if let Some(n) = rest.strip_prefix('+') {
        (1, n)
    } else if let Some(n) = rest.strip_prefix('-') {
        (-1, n)
    } else {
        return None;
    };
    let h: i32 = num.parse().ok()?;
    if h == 0 {
        return Some("UTC".into());
    }
    (1..=14).contains(&h).then(|| format!("Etc/GMT{}{}", if sign > 0 { '-' } else { '+' }, h))
}

/// Город или сокращение → пояс IANA: «Берлину», «москве», «Нью-Йорку», «Tokyo», «EST», «UTC+5».
pub fn resolve_zone(word: &str) -> Option<String> {
    let w = norm(word);
    if w.is_empty() {
        return None;
    }
    if matches!(w.as_str(), "windows" | "local" | "локальному" | "местному" | "местное") {
        return Some("local".into());
    }
    if let Some(z) = zone_code(&w) {
        return Some(z);
    }
    let chars: Vec<char> = w.chars().collect();
    let cut = |k: usize| chars[..chars.len().saturating_sub(k)].iter().collect::<String>();
    // падежи: «Берлину» → «Берлин», «Москве» → «Москва», «Казани» → «Казань»
    let mut cand = vec![w.clone()];
    if chars.len() > 3 {
        cand.extend([cut(1), format!("{}а", cut(1)), format!("{}ь", cut(1)), format!("{}я", cut(1)), format!("{}й", cut(1))]);
    }
    let city = |tz: &str| tz.rsplit('/').next().unwrap_or(tz).replace('_', " ").to_lowercase();
    for c in &cand {
        let c2 = c.replace('-', " ");
        if let Some(tz) = crate::zones::ru_city(c) {
            return Some(tz.into());
        }
        if let Some(tz) = chrono_tz::TZ_VARIANTS.iter().find(|tz| tz.name().contains('/') && !tz.name().starts_with("Etc/") && (city(tz.name()) == *c || city(tz.name()) == c2)) {
            return Some(tz.name().into());
        }
    }
    None
}

fn tz(zone: &str) -> Option<Tz> {
    if zone.is_empty() || zone == "local" {
        None
    } else {
        zone.parse().ok()
    }
}

/// Время на часах пояса → время Windows.
pub fn to_local(wall: NaiveDateTime, zone: &str) -> NaiveDateTime {
    match tz(zone) {
        Some(z) => z.from_local_datetime(&wall).earliest().map(|d| d.with_timezone(&Local).naive_local()).unwrap_or(wall),
        None => wall,
    }
}

/// Время Windows → время на часах пояса.
pub fn to_wall(local: NaiveDateTime, zone: &str) -> NaiveDateTime {
    match tz(zone) {
        Some(z) => Local.from_local_datetime(&local).earliest().map(|d| d.with_timezone(&z).naive_local()).unwrap_or(local),
        None => local,
    }
}

/// Смещение пояса от UTC в минутах в момент `local` (время Windows).
pub fn offset_min(zone: &str, local: NaiveDateTime) -> i32 {
    let utc = Local.from_local_datetime(&local).earliest().map(|d| d.naive_utc()).unwrap_or(local);
    match tz(zone) {
        Some(z) => z.from_utc_datetime(&utc).offset().fix().local_minus_utc() / 60,
        None => Local.from_utc_datetime(&utc).offset().fix().local_minus_utc() / 60,
    }
}

/// Подпись пояса: «Москва / UTC+3», «Время Windows / UTC+3».
pub fn zone_label(zone: &str, local: NaiveDateTime) -> String {
    let name = if tz(zone).is_none() { t("Время Windows") } else { crate::zones::city_name(zone) };
    let off = crate::format::utc_offset_code(offset_min(zone, local));
    if name == off || zone == "UTC" {
        off
    } else {
        format!("{name} / {off}")
    }
}

/// Пояса для выбора: время Windows, пояса из часов, затем общеупотребительные.
pub fn zone_choices(clocks: &[crate::config::ClockZone]) -> Vec<String> {
    let mut v = vec!["local".to_string()];
    for z in clocks {
        if !v.contains(&z.time_zone) {
            v.push(z.time_zone.clone());
        }
    }
    for z in ["Europe/Moscow", "EET", "CET", "Europe/London", "UTC", "America/New_York", "America/Los_Angeles", "Asia/Yekaterinburg", "Asia/Tokyo"] {
        if !v.iter().any(|x| x == z) {
            v.push(z.into());
        }
    }
    v
}

/// Рабочий пояс из конфига ("" — ещё не выбран, считаем по Windows).
pub fn work_zone(w: &WorkDay) -> &str {
    if w.zone.is_empty() {
        "local"
    } else {
        &w.zone
    }
}

/* ───────────────────────────── правила ───────────────────────────── */

/// Слот в рабочем поясе (время на часах).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Issue {
    /// Пересекается с делами (Busy).
    Conflict(Vec<u64>),
    /// Ближе буфера к делам.
    Buffer(Vec<u64>),
    OutsideHours,
    /// Попадает на регулярно занятое время (обед и др.): подпись и промежуток.
    Blocked(String, u32, u32),
    Weekend,
    Past,
}

fn minute_of(t: NaiveDateTime) -> u32 {
    t.hour() * 60 + t.minute()
}

/// Занятые слоты (дела со временем, не сделанные) в рабочем поясе.
pub fn busy(store: &Store, zone: &str, exclude: Option<u64>) -> Vec<(u64, Slot)> {
    store
        .tasks
        .iter()
        .filter(|t| !t.done && Some(t.id) != exclude)
        .filter_map(|t| t.span().map(|(a, b)| (t.id, Slot { start: to_wall(a, zone), end: to_wall(b, zone) })))
        .collect()
}

/// Что не так со слотом: пересечения, буфер, рабочие часы, обед, выходной, прошлое.
pub fn check(store: &Store, w: &WorkDay, zone: &str, slot: Slot, exclude: Option<u64>, now_wall: NaiveDateTime) -> Vec<Issue> {
    let mut out = vec![];
    let buf = Duration::minutes(w.buffer as i64);
    let b = busy(store, zone, exclude);
    let hard: Vec<u64> = b.iter().filter(|(_, s)| slot.start < s.end && s.start < slot.end).map(|(id, _)| *id).collect();
    let near: Vec<u64> = b.iter().filter(|(id, s)| !hard.contains(id) && slot.start < s.end + buf && s.start < slot.end + buf).map(|(id, _)| *id).collect();
    if !hard.is_empty() {
        out.push(Issue::Conflict(hard));
    }
    if !near.is_empty() {
        out.push(Issue::Buffer(near));
    }
    let (a, z) = (minute_of(slot.start), minute_of(slot.end));
    let crosses = slot.end.date() != slot.start.date() && !(z == 0 && slot.end.date() == slot.start.date() + Duration::days(1));
    let z = if z == 0 && !crosses && slot.end > slot.start { 24 * 60 } else { z };
    if crosses || a < w.start || z > w.end {
        out.push(Issue::OutsideHours);
    }
    for b in w.blocks.iter().filter(|b| b.on(slot.start.date())) {
        if a < b.end && b.start < z {
            out.push(Issue::Blocked(b.title.clone(), b.start, b.end));
        }
    }
    if matches!(slot.start.weekday(), Weekday::Sat | Weekday::Sun) {
        out.push(Issue::Weekend);
    }
    if slot.start < now_wall {
        out.push(Issue::Past);
    }
    out
}

/// Свободные окна длиной `minutes` с дня `from`: в рабочие часы, не на обеде, с буфером, в будни,
/// не в прошлом; начало — кратно 15 минутам. Окна не пересекаются друг с другом.
pub fn free_slots(store: &Store, w: &WorkDay, zone: &str, from: NaiveDate, minutes: u32, exclude: Option<u64>, now_wall: NaiveDateTime, count: usize) -> Vec<Slot> {
    let mut out: Vec<Slot> = vec![];
    let len = Duration::minutes(minutes as i64);
    for day in 0..21 {
        let d = from + Duration::days(day);
        if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            continue;
        }
        let mut m = w.start.div_ceil(15) * 15;
        while m + minutes <= w.end && out.len() < count {
            let start = d.and_hms_opt(m / 60, m % 60, 0).unwrap_or_default();
            let slot = Slot { start, end: start + len };
            let ok = check(store, w, zone, slot, exclude, now_wall).is_empty() && out.iter().all(|o| slot.start >= o.end || slot.end <= o.start);
            if ok {
                out.push(slot);
                m += minutes.div_ceil(15) * 15;
            } else {
                m += 15;
            }
        }
        if out.len() >= count {
            break;
        }
    }
    out
}

/// Свободное рабочее время дня (минуты) без обеда и занятых слотов.
pub fn free_minutes(store: &Store, w: &WorkDay, zone: &str, date: NaiveDate) -> u32 {
    let mut free = 0;
    let b = busy(store, zone, None);
    for m in (w.start..w.end).step_by(5) {
        if w.blocks.iter().any(|b| b.on(date) && m >= b.start && m < b.end) {
            continue;
        }
        let at = date.and_hms_opt(m / 60, m % 60, 0).unwrap_or_default();
        if !b.iter().any(|(_, s)| s.start <= at && at < s.end) {
            free += 5;
        }
    }
    free
}

/* ───────────────────────────── текст ───────────────────────────── */

/// «2 встречи», «5 задач».
pub fn plural(n: usize, one: &str, few: &str, many: &str) -> String {
    let w = if is_en() {
        if n == 1 {
            one
        } else {
            few
        }
    } else {
        match (n % 10, n % 100) {
            (1, x) if x != 11 => one,
            (2..=4, x) if !(12..=14).contains(&x) => few,
            _ => many,
        }
    };
    format!("{n} {w}")
}

/// «1 ч 30 мин», «45 мин», «2 ч».
pub fn duration_text(m: u32) -> String {
    let (h, r) = (m / 60, m % 60);
    match (h, r) {
        (0, r) => format!("{r} {}", t("мин")),
        (h, 0) => format!("{h} {}", t("ч")),
        (h, r) => format!("{h} {} {r} {}", t("ч"), t("мин")),
    }
}

/// «15:00 – 15:30».
pub fn span_text(s: Slot) -> String {
    format!("{} – {}", s.start.format("%H:%M"), s.end.format("%H:%M"))
}

/// Слот дела в рабочем поясе.
pub fn wall_slot(task: &Task, zone: &str) -> Option<Slot> {
    task.span().map(|(a, b)| Slot { start: to_wall(a, zone), end: to_wall(b, zone) })
}

/// Приглашение по шаблону Outlook.
pub fn invite(task: &Task, zone: &str, remind_min: i64) -> String {
    let mut s = String::new();
    let line = |s: &mut String, k: &str, v: &str| {
        s.push_str(&format!("{}: {v}\n", t(k)));
    };
    line(&mut s, "Тема", &task.title);
    let (req, opt): (Vec<&String>, Vec<&String>) = task.people.iter().partition(|p| !p.ends_with('?'));
    let req = if req.is_empty() { t("—") } else { req.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", ") };
    let opt = if opt.is_empty() { t("—") } else { opt.iter().map(|x| x.trim_end_matches('?')).collect::<Vec<_>>().join(", ") };
    line(&mut s, "Участники", &format!("{req} | {}: {opt}", t("Опционально")));
    match (task.span(), wall_slot(task, zone)) {
        (Some((a, _)), Some(w)) => {
            line(&mut s, "Время", &format!("{}, {} ({})", w.start.format("%d.%m.%Y"), span_text(w), zone_label(zone, a)));
            if let Some(z) = task.zone.as_deref().filter(|z| *z != zone) {
                if let Some(o) = wall_slot(task, z) {
                    s.push_str(&format!("       {}, {} ({})\n", o.start.format("%d.%m.%Y"), span_text(o), zone_label(z, a)));
                }
            }
        }
        _ => line(&mut s, "Время", &format!("{} · {}", task.date.format("%d.%m.%Y"), t("время не указано"))),
    }
    line(&mut s, "Место / ВКС", &if task.place.is_empty() { t("Не указано") } else { task.place.clone() });
    let state = if task.tentative { "Tentative" } else { "Busy" };
    let remind = if is_en() { format!("{remind_min} min before") } else { format!("за {remind_min} мин") };
    s.push_str(&format!("{}: {state} | {}: {remind}\n", t("Статус"), t("Напоминание")));
    s.push_str(&format!("{}:\n", t("Повестка")));
    let (goal, points) = agenda_parts(&task.agenda);
    s.push_str(&format!("* {}: {}\n", t("Цель"), if goal.is_empty() { task.title.clone() } else { goal }));
    s.push_str(&format!("* {}: {}\n", t("Пункты"), if points.is_empty() { t("—") } else { points.join("; ") }));
    s
}

/// Повестка: первое предложение — цель, остальное через «;» — пункты.
pub fn agenda_parts(agenda: &str) -> (String, Vec<String>) {
    let mut parts = agenda.split(';').map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    let goal = parts.next().unwrap_or_default();
    (goal, parts.collect())
}

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

/// Строки длиннее 75 байт переносятся (RFC 5545), не разрывая символы.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in line.chars() {
        let l = c.len_utf8();
        if n + l > 75 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(c);
        n += l;
    }
    out.push_str("\r\n");
    out
}

/// Событие `.ics` в поясе `zone` (`tzid` — его имя для календаря; у пояса Windows — имя Windows,
/// Outlook его понимает). VTIMEZONE — со смещением на дату события.
pub fn ics(task: &Task, zone: &str, tzid: &str, remind_min: i64, stamp: chrono::DateTime<chrono::Utc>) -> Option<String> {
    let (a, _) = task.span()?;
    let w = wall_slot(task, zone)?;
    let off = offset_min(zone, a);
    let off_s = format!("{}{:02}{:02}", if off < 0 { '-' } else { '+' }, off.abs() / 60, off.abs() % 60);
    let mut desc = String::new();
    if !task.people.is_empty() {
        desc.push_str(&format!("{}: {}\n", t("Участники"), task.people.iter().map(|p| p.trim_end_matches('?')).collect::<Vec<_>>().join(", ")));
    }
    if !task.agenda.is_empty() {
        desc.push_str(&task.agenda);
    }
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//Windows Monitoring System//Planner//RU".into(),
        "METHOD:PUBLISH".into(),
        "BEGIN:VTIMEZONE".into(),
        format!("TZID:{tzid}"),
        "BEGIN:STANDARD".into(),
        "DTSTART:19700101T000000".into(),
        format!("TZOFFSETFROM:{off_s}"),
        format!("TZOFFSETTO:{off_s}"),
        "END:STANDARD".into(),
        "END:VTIMEZONE".into(),
        "BEGIN:VEVENT".into(),
        format!("UID:wms-{}-{}@planner", task.id, task.date.format("%Y%m%d")),
        format!("DTSTAMP:{}", stamp.format("%Y%m%dT%H%M%SZ")),
        format!("DTSTART;TZID={tzid}:{}", w.start.format("%Y%m%dT%H%M%S")),
        format!("DTEND;TZID={tzid}:{}", w.end.format("%Y%m%dT%H%M%S")),
        format!("SUMMARY:{}", ics_escape(&task.title)),
    ];
    if !task.place.is_empty() {
        lines.push(format!("LOCATION:{}", ics_escape(&task.place)));
    }
    if !desc.is_empty() {
        lines.push(format!("DESCRIPTION:{}", ics_escape(desc.trim_end())));
    }
    lines.push(format!("STATUS:{}", if task.tentative { "TENTATIVE" } else { "CONFIRMED" }));
    lines.push("TRANSP:OPAQUE".into());
    lines.push(format!("PRIORITY:{}", match task.priority {
        Priority::High => 1,
        Priority::Medium => 5,
        Priority::Low => 9,
    }));
    lines.extend(["BEGIN:VALARM".into(), format!("TRIGGER:-PT{}M", remind_min.max(0)), "ACTION:DISPLAY".into(), format!("DESCRIPTION:{}", ics_escape(&task.title)), "END:VALARM".into()]);
    lines.extend(["END:VEVENT".into(), "END:VCALENDAR".into()]);
    Some(lines.iter().map(|l| fold(l)).collect())
}

/// Сводка дня: «2 встречи, 1 задача · свободно 6 ч 30 мин рабочего времени».
pub fn summary(store: &Store, w: &WorkDay, zone: &str, date: NaiveDate) -> String {
    let day: Vec<&Task> = store.tasks.iter().filter(|t| !t.done && day_of(t, zone) == date).collect();
    let meetings = day.iter().filter(|t| t.kind == Kind::Meeting).count();
    let tasks = day.len() - meetings;
    let mut parts = vec![];
    if meetings > 0 {
        parts.push(plural(meetings, &t("встреча"), &t("встречи"), &t("встреч")));
    }
    if tasks > 0 {
        parts.push(plural(tasks, &t("задача"), &t("задачи"), &t("задач")));
    }
    let head = if parts.is_empty() { t("Дел нет") } else { parts.join(", ") };
    let free = free_minutes(store, w, zone, date);
    format!("{head} · {} {} {}", t("свободно"), duration_text(free), t("рабочего времени"))
}

/// День дела в рабочем поясе (у дел без времени — их дата).
pub fn day_of(task: &Task, zone: &str) -> NaiveDate {
    wall_slot(task, zone).map(|s| s.start.date()).unwrap_or(task.date)
}

/// Найти дело по словам названия: сначала на выбранный день, затем ближайшее впереди, затем любое.
pub fn find(store: &Store, what: &str, day: NaiveDate, zone: &str) -> Option<u64> {
    let words: Vec<String> = what.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return None;
    }
    let hit = |t: &&Task| {
        let title = t.title.to_lowercase();
        words.iter().all(|w| title.contains(w.as_str()))
    };
    let open: Vec<&Task> = store.tasks.iter().filter(|t| !t.done).filter(hit).collect();
    open.iter()
        .find(|t| day_of(t, zone) == day)
        .or_else(|| open.iter().filter(|t| day_of(t, zone) >= day).min_by_key(|t| (day_of(t, zone), t.time)))
        .or_else(|| open.first())
        .map(|t| t.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        // четверг
        NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
    }

    fn hm(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn add(s: &str) -> Draft {
        match parse(s, today()) {
            Intent::Add(d) => d,
            other => panic!("{s}: {other:?}"),
        }
    }

    #[test]
    fn meeting_with_everything() {
        let d = add("Созвон с @Петей завтра 15:00 45 мин по Берлину !high https://meet.google.com/abc — релиз; план на Q1; риски");
        assert_eq!(d.title, "Созвон с Петей");
        assert_eq!(d.kind, Kind::Meeting);
        assert_eq!(d.when.date, NaiveDate::from_ymd_opt(2026, 12, 11));
        assert_eq!(d.when.time, Some(hm(15, 0)));
        assert_eq!(d.when.duration(), Some(45));
        assert_eq!(d.when.zone.as_deref(), Some("Europe/Berlin"));
        assert_eq!(d.priority, Priority::High);
        assert_eq!(d.people, ["Петей"]);
        assert_eq!(d.place, "https://meet.google.com/abc");
        assert_eq!(d.agenda, "релиз; план на Q1; риски");
        assert_eq!(agenda_parts(&d.agenda), ("релиз".into(), vec!["план на Q1".into(), "риски".into()]));
    }

    #[test]
    fn tasks_and_meetings_are_told_apart() {
        let d = add("Написать отчёт 2ч !low");
        assert_eq!((d.kind, d.title.as_str(), d.when.duration(), d.priority), (Kind::Task, "Написать отчёт", Some(120), Priority::Low));
        assert_eq!(add("Обзор кода #встреча").kind, Kind::Meeting);
        assert_eq!(add("Стендап в 10").kind, Kind::Meeting);
        assert_eq!(add("Стендап в 10").when.time, Some(hm(10, 0)));
        assert_eq!(add("call with Anna 3pm EST").when.zone.as_deref(), Some("America/New_York"));
        assert_eq!(add("call with Anna 3pm EST").when.time, Some(hm(15, 0)));
        assert_eq!(add("Демо ?").tentative, true);
        assert_eq!(add("Обед с @Олей?").optional, ["Олей"]);
    }

    #[test]
    fn times_ranges_and_durations() {
        let d = add("Ретро с 14:00 до 15:30");
        assert_eq!((d.title.as_str(), d.when.time, d.when.end, d.when.duration()), ("Ретро", Some(hm(14, 0)), Some(hm(15, 30)), Some(90)));
        assert_eq!(add("Синк 10:00-10:45").when.duration(), Some(45));
        assert_eq!(add("Синк с 10 до 12").when.duration(), Some(120));
        assert_eq!(add("Ревью на 1,5 часа").when.duration(), Some(90));
        assert_eq!(add("Ревью 1ч30").when.duration(), Some(90));
        assert_eq!(add("Ревью на полчаса").when.duration(), Some(30));
        assert_eq!(add("Ревью полтора часа").when.duration(), Some(90));
        assert_eq!(add("review 90min").when.duration(), Some(90));
        // одно только время — название; «версия 2.10» — не дата
        assert_eq!(add("14:30").title, "14:30");
        assert_eq!(add("14:30").when, When::default());
        assert_eq!(add("версия 2.10").title, "версия 2.10");
        assert_eq!(add("версия 2.10").when.date, None);
    }

    #[test]
    fn dates() {
        let on = |s: &str| add(s).when.date;
        assert_eq!(on("x сегодня"), Some(today()));
        assert_eq!(on("x послезавтра"), NaiveDate::from_ymd_opt(2026, 12, 12));
        assert_eq!(on("x в пятницу"), NaiveDate::from_ymd_opt(2026, 12, 11));
        assert_eq!(on("x в четверг"), Some(today()));
        assert_eq!(on("x в понедельник"), NaiveDate::from_ymd_opt(2026, 12, 14));
        assert_eq!(on("x 12.12"), NaiveDate::from_ymd_opt(2026, 12, 12));
        assert_eq!(on("x 05.01"), NaiveDate::from_ymd_opt(2027, 1, 5));
        assert_eq!(on("x 5.1.2027"), NaiveDate::from_ymd_opt(2027, 1, 5));
        assert_eq!(on("x на 15 января"), NaiveDate::from_ymd_opt(2027, 1, 15));
        assert_eq!(on("x 3 мая"), NaiveDate::from_ymd_opt(2027, 5, 3));
        assert_eq!(on("x dec 24"), NaiveDate::from_ymd_opt(2026, 12, 24));
        assert_eq!(on("x через 3 дня"), NaiveDate::from_ymd_opt(2026, 12, 13));
        assert_eq!(on("x через 1 неделю"), NaiveDate::from_ymd_opt(2026, 12, 17));
        assert_eq!(add("x на 15 января").title, "x");
        assert_eq!(on("Купить 3 марки"), None);
        assert_eq!(add("Синк 10:00 - 10:45").when.duration(), Some(45));
    }

    #[test]
    fn zones_by_name_and_code() {
        assert_eq!(resolve_zone("Москве").as_deref(), Some("Europe/Moscow"));
        assert_eq!(resolve_zone("Нью-Йорку").as_deref(), Some("America/New_York"));
        assert_eq!(resolve_zone("Лондону").as_deref(), Some("Europe/London"));
        assert_eq!(resolve_zone("Tokyo").as_deref(), Some("Asia/Tokyo"));
        assert_eq!(resolve_zone("UTC+5").as_deref(), Some("Etc/GMT-5"));
        assert_eq!(resolve_zone("gmt-3").as_deref(), Some("Etc/GMT+3"));
        assert_eq!(resolve_zone("YEKT").as_deref(), Some("Asia/Yekaterinburg"));
        assert_eq!(resolve_zone("Нарнии"), None);
        assert_eq!(add("Созвон 15:00 UTC+5").when.zone.as_deref(), Some("Etc/GMT-5"));
        // Берлин зимой на два часа позади Москвы
        let wall = today().and_time(hm(15, 0));
        let local = to_local(wall, "Europe/Berlin");
        assert_eq!(to_wall(local, "Europe/Moscow"), today().and_time(hm(17, 0)));
        assert_eq!(offset_min("Europe/Berlin", local), 60);
    }

    #[test]
    fn other_intents() {
        assert_eq!(parse("отмени созвон с Петей", today()), Intent::Cancel("созвон с Петей".into()));
        assert_eq!(
            parse("перенеси стендап на завтра 11:00", today()),
            Intent::Move { what: "стендап".into(), when: When { date: NaiveDate::from_ymd_opt(2026, 12, 11), time: Some(hm(11, 0)), ..Default::default() } }
        );
        assert_eq!(parse("move standup 4pm", today()), Intent::Move { what: "standup".into(), when: When { time: Some(hm(16, 0)), ..Default::default() } });
        assert_eq!(parse("пояс Берлин", today()), Intent::Zone("Europe/Berlin".into()));
        assert_eq!(parse("работаю по Москве", today()), Intent::Zone("Europe/Moscow".into()));
        assert_eq!(parse("статус", today()), Intent::Status(None));
        assert_eq!(parse("что у меня завтра", today()), Intent::Status(NaiveDate::from_ymd_opt(2026, 12, 11)));
        // «что почитать» — не сводка, а задача
        assert!(matches!(parse("что почитать", today()), Intent::Add(_)));
    }

    fn store_with(items: &[(&str, u32, u32, u32)]) -> Store {
        let mut s = Store::default();
        for (title, h, m, len) in items {
            let mut t = Task::new(0, today(), Some(hm(*h, *m)), title.to_string());
            t.kind = Kind::Meeting;
            t.minutes = Some(*len);
            s.push(t);
        }
        s
    }

    fn slot(h: u32, m: u32, len: i64) -> Slot {
        let start = today().and_time(hm(h, m));
        Slot { start, end: start + Duration::minutes(len) }
    }

    #[test]
    fn rules_of_the_work_day() {
        let w = WorkDay::default();
        let s = store_with(&[("Стендап", 10, 0, 30), ("Ревью", 15, 0, 60)]);
        let early = today().and_time(hm(8, 0));
        assert_eq!(check(&s, &w, "local", slot(11, 0, 30), None, early), vec![]);
        assert_eq!(check(&s, &w, "local", slot(10, 15, 30), None, early), vec![Issue::Conflict(vec![1])]);
        assert_eq!(check(&s, &w, "local", slot(10, 35, 30), None, early), vec![Issue::Buffer(vec![1])]);
        assert_eq!(check(&s, &w, "local", slot(12, 30, 60), None, early), vec![Issue::Blocked("Обед".into(), 13 * 60, 14 * 60)]);
        assert_eq!(check(&s, &w, "local", slot(18, 30, 60), None, early), vec![Issue::OutsideHours]);
        assert_eq!(check(&s, &w, "local", slot(8, 0, 30), None, early), vec![Issue::OutsideHours]);
        assert_eq!(check(&s, &w, "local", slot(11, 0, 30), None, today().and_time(hm(12, 0))), vec![Issue::Past]);
        // своё время при переносе не мешает
        assert_eq!(check(&s, &w, "local", slot(10, 15, 30), Some(1), early), vec![]);
        let sat = Slot { start: slot(11, 0, 30).start + Duration::days(2), end: slot(11, 0, 30).end + Duration::days(2) };
        assert_eq!(check(&s, &w, "local", sat, None, early), vec![Issue::Weekend]);
    }

    #[test]
    fn free_windows_skip_busy_lunch_and_weekend() {
        let w = WorkDay::default();
        let s = store_with(&[("Стендап", 9, 0, 30), ("Ревью", 9, 45, 75)]);
        let now = today().and_time(hm(8, 0));
        let f = free_slots(&s, &w, "local", today(), 60, None, now, 2);
        // после ревью (до 11:00) нужен буфер 10 минут → 11:15; второе окно — сразу после первого
        assert_eq!(f, vec![slot(11, 15, 60), slot(14, 0, 60)]);
        // вечером пятницы окна — уже в понедельник
        let fri = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let late = fri.and_time(hm(18, 45));
        let f = free_slots(&Store::default(), &w, "local", fri, 30, None, late, 1);
        assert_eq!(f[0].start, NaiveDate::from_ymd_opt(2026, 12, 14).unwrap().and_time(hm(9, 0)));
        assert_eq!(free_minutes(&s, &w, "local", today()), 9 * 60 - 105);
    }

    #[test]
    fn invite_and_ics() {
        let _l = crate::i18n::lock_lang("ru");
        let mut t = Task::new(7, today(), Some(hm(15, 0)), "Созвон, релиз".into());
        t.kind = Kind::Meeting;
        t.people = vec!["Петя".into(), "Оля?".into()];
        t.agenda = "релиз; риски".into();
        let text = invite(&t, "local", 15);
        assert!(text.contains("Тема: Созвон, релиз\n"), "{text}");
        assert!(text.contains("Участники: Петя | Опционально: Оля\n"), "{text}");
        assert!(text.contains("10.12.2026, 15:00 – 15:30 (Время Windows / UTC"), "{text}");
        assert!(text.contains("Место / ВКС: Не указано\n"), "{text}");
        assert!(text.contains("Статус: Busy | Напоминание: за 15 мин\n"), "{text}");
        assert!(text.contains("* Цель: релиз\n* Пункты: риски\n"), "{text}");
        let stamp = chrono::Utc.with_ymd_and_hms(2026, 12, 10, 9, 0, 0).unwrap();
        let ics = ics(&t, "Europe/Moscow", "Europe/Moscow", 15, stamp).unwrap();
        let moscow = to_wall(today().and_time(hm(15, 0)), "Europe/Moscow");
        assert!(ics.contains(&format!("DTSTART;TZID=Europe/Moscow:{}\r\n", moscow.format("%Y%m%dT%H%M%S"))), "{ics}");
        assert!(ics.contains("TZOFFSETTO:+0300\r\n"));
        assert!(ics.contains("SUMMARY:Созвон\\, релиз\r\n"));
        assert!(ics.contains("TRIGGER:-PT15M\r\n"));
        assert!(ics.lines().all(|l| l.len() <= 75), "{ics}");
        assert!(super::ics(&Task::new(1, today(), None, "x".into()), "local", "x", 15, stamp).is_none());
        // длинная строка переносится, не разрывая букв
        let long = fold(&"я".repeat(100));
        assert!(long.split("\r\n").all(|l| l.len() <= 75));
        assert_eq!(long.replace("\r\n ", "").trim_end(), "я".repeat(100));
    }

    #[test]
    fn summary_and_find() {
        let _l = crate::i18n::lock_lang("ru");
        let mut s = store_with(&[("Стендап", 10, 0, 30), ("Ревью кода", 15, 0, 60)]);
        s.push(Task::new(0, today(), None, "Отчёт".into()));
        let w = WorkDay::default();
        assert_eq!(summary(&s, &w, "local", today()), "2 встречи, 1 задача · свободно 7 ч 30 мин рабочего времени");
        assert_eq!(find(&s, "ревью", today(), "local"), Some(2));
        assert_eq!(find(&s, "нет такого", today(), "local"), None);
        assert_eq!(plural(21, "встреча", "встречи", "встреч"), "21 встреча");
        assert_eq!(plural(12, "встреча", "встречи", "встреч"), "12 встреч");
        assert_eq!(duration_text(90), "1 ч 30 мин");
    }
}

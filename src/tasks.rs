//! Задачи и встречи планировщика: дата, необязательное время, длительность, статус на доске, приоритет.
//! Хранятся в `tasks.json` рядом с конфигом. Напоминание о деле со временем приходит за
//! `notifications.minutesBefore` минут до него. Даты и время хранятся по часам Windows; пояс, в котором
//! время было названо («по Берлину»), запоминается в `zone` — для показа.
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

/// Встреча привязана ко времени и занимает слот; задача — дело на доске, время ей можно назначить.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    Task,
    Meeting,
}

impl Kind {
    /// Длительность по умолчанию: встреча — 30 минут, задача — час.
    pub fn default_minutes(self) -> u32 {
        match self {
            Kind::Task => 60,
            Kind::Meeting => 30,
        }
    }
}

/// Колонка доски.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Backlog,
    Scheduled,
    InProgress,
    Done,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Backlog, Status::Scheduled, Status::InProgress, Status::Done];

    pub fn label(self) -> &'static str {
        match self {
            Status::Backlog => "Бэклог",
            Status::Scheduled => "В календаре",
            Status::InProgress => "В работе",
            Status::Done => "Готово",
        }
    }

    pub fn next(self) -> Option<Status> {
        Self::ALL.iter().position(|s| *s == self).and_then(|i| Self::ALL.get(i + 1).copied())
    }

    pub fn prev(self) -> Option<Status> {
        Self::ALL.iter().position(|s| *s == self).and_then(|i| i.checked_sub(1)).map(|i| Self::ALL[i])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    High,
    #[default]
    Medium,
    Low,
}

impl Priority {
    pub fn label(self) -> &'static str {
        match self {
            Priority::High => "Высокий",
            Priority::Medium => "Средний",
            Priority::Low => "Низкий||задача",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: u64,
    /// «2026-12-01».
    pub date: NaiveDate,
    /// «14:30»; без времени — задача на весь день.
    #[serde(default)]
    pub time: Option<NaiveTime>,
    pub title: String,
    #[serde(default)]
    pub done: bool,
    /// Напоминание уже показано (или отложено до этого момента).
    #[serde(default)]
    pub reminded: bool,
    /// Отложено до — местное время.
    #[serde(default)]
    pub snooze_until: Option<NaiveDateTime>,
    #[serde(default)]
    pub kind: Kind,
    /// Колонка доски; в старых файлах её нет — тогда по `done` и времени (`status()`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
    #[serde(default)]
    pub priority: Priority,
    /// Длительность в минутах; нет — по типу (`Kind::default_minutes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// Пояс IANA, в котором время было названо («по Берлину»), — для показа рядом с рабочим.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// Участники (`@Петя`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<String>,
    /// Место или ссылка на ВКС.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// Повестка: текст после « — ».
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agenda: String,
    /// Под вопросом (Tentative): на ленте дня — штриховка.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tentative: bool,
}

impl Task {
    pub fn new(id: u64, date: NaiveDate, time: Option<NaiveTime>, title: String) -> Self {
        Task { id, date, time, title, done: false, reminded: false, snooze_until: None, kind: Kind::Task, status: None, priority: Priority::Medium, minutes: None, zone: None, people: vec![], place: String::new(), agenda: String::new(), tentative: false }
    }

    /// Колонка доски: сделанное — «Готово», остальное — как поставили, а без отметки — по времени.
    pub fn status(&self) -> Status {
        if self.done {
            return Status::Done;
        }
        match self.status {
            Some(Status::Done) | None => {
                if self.time.is_some() {
                    Status::Scheduled
                } else {
                    Status::Backlog
                }
            }
            Some(s) => s,
        }
    }

    pub fn set_status(&mut self, s: Status) {
        self.done = s == Status::Done;
        self.status = Some(s);
    }

    pub fn set_done(&mut self, done: bool) {
        self.done = done;
        if !done && self.status == Some(Status::Done) {
            self.status = None;
        }
    }

    pub fn minutes(&self) -> u32 {
        self.minutes.unwrap_or(self.kind.default_minutes())
    }

    /// Начало и конец по часам Windows (у дел без времени — нет).
    pub fn span(&self) -> Option<(NaiveDateTime, NaiveDateTime)> {
        let start = self.date.and_time(self.time?);
        Some((start, start + chrono::Duration::minutes(self.minutes() as i64)))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub tasks: Vec<Task>,
    next_id: u64,
}

/// «Позвонить 14:30» → («Позвонить», 14:30): время в конце или начале строки становится временем задачи.
/// Простой разбор для тестов; строку ввода планировщика разбирает `agenda::parse`.
#[cfg(test)]
pub fn parse_input(raw: &str) -> (String, Option<NaiveTime>) {
    let words: Vec<&str> = raw.split_whitespace().collect();
    let as_time = |w: &str| {
        let (h, m) = w.split_once(':')?;
        (h.len() <= 2 && m.len() == 2).then_some(())?;
        NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0)
    };
    for (idx, rest) in [(words.len().wrapping_sub(1), 0..words.len().saturating_sub(1)), (0, 1..words.len())] {
        if let Some(t) = words.get(idx).and_then(|w| as_time(w)) {
            if words.len() > 1 {
                return (words[rest].join(" "), Some(t));
            }
        }
    }
    (words.join(" "), None)
}

impl Store {
    fn path() -> std::path::PathBuf {
        crate::config::data_dir().join("tasks.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn matches_disk(&self) -> bool {
        match std::fs::read_to_string(Self::path()) {
            Ok(text) => serde_json::from_str::<Self>(&text).is_ok_and(|stored| stored == *self),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound && self == &Self::default(),
        }
    }

    pub fn save(&self) {
        let path = Self::path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    #[cfg(test)]
    pub fn add(&mut self, date: NaiveDate, raw: &str) -> bool {
        let (title, time) = parse_input(raw);
        if title.is_empty() {
            return false;
        }
        let id = self.next_id();
        self.tasks.push(Task::new(id, date, time, title));
        true
    }

    /// Новый номер (номера не переиспользуются).
    pub fn next_id(&mut self) -> u64 {
        self.next_id = self.next_id.max(self.tasks.iter().map(|t| t.id).max().unwrap_or(0)) + 1;
        self.next_id
    }

    /// Добавить готовое дело (номер — новый).
    pub fn push(&mut self, mut task: Task) -> u64 {
        task.id = self.next_id();
        let id = task.id;
        self.tasks.push(task);
        id
    }

    pub fn get(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.tasks.retain(|t| t.id != id);
    }

    /// Задачи дня: сначала со временем (по времени), потом без; сделанные — в конце.
    pub fn on(&self, date: NaiveDate) -> Vec<&Task> {
        let mut v: Vec<&Task> = self.tasks.iter().filter(|t| t.date == date).collect();
        v.sort_by_key(|t| (t.done, t.time.is_none(), t.time, t.id));
        v
    }

    /// Есть ли на дату несделанные задачи (точка в календаре).
    pub fn has_open(&self, date: NaiveDate) -> bool {
        self.tasks.iter().any(|t| t.date == date && !t.done)
    }

    /// Задачи, о которых пора напомнить в момент `now` (за `before` минут до времени задачи или по
    /// истечении «отложить»). Помечает их показанными и возвращает идентификаторы.
    pub fn due(&mut self, now: NaiveDateTime, before: i64) -> Vec<u64> {
        let mut out = vec![];
        for t in self.tasks.iter_mut().filter(|t| !t.done) {
            let Some(time) = t.time else { continue };
            let at = t.date.and_time(time);
            let fire = match t.snooze_until {
                Some(s) => now >= s,
                // не напоминаем о том, что прошло больше часа назад (приложение было выключено)
                None => !t.reminded && now >= at - chrono::Duration::minutes(before) && now <= at + chrono::Duration::hours(1),
            };
            if fire {
                t.reminded = true;
                t.snooze_until = None;
                out.push(t.id);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn at(day: u32, h: u32, m: u32) -> NaiveDateTime {
        d(day).and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn input_with_time() {
        assert_eq!(parse_input("Позвонить врачу 14:30"), ("Позвонить врачу".into(), NaiveTime::from_hms_opt(14, 30, 0)));
        assert_eq!(parse_input("9:05 стендап"), ("стендап".into(), NaiveTime::from_hms_opt(9, 5, 0)));
        assert_eq!(parse_input("Купить молоко"), ("Купить молоко".into(), None));
        // одно только время — это название, а не задача без текста
        assert_eq!(parse_input("14:30"), ("14:30".into(), None));
        // точка — не время: «версия 2.10» остаётся названием
        assert_eq!(parse_input("версия 2.10"), ("версия 2.10".into(), None));
    }

    #[test]
    fn day_order_and_reminders() {
        let mut s = Store::default();
        assert!(s.add(d(1), "без времени"));
        assert!(s.add(d(1), "встреча 15:00"));
        assert!(s.add(d(1), "звонок 10:00"));
        assert!(!s.add(d(1), "   "));
        assert_eq!(s.on(d(1)).iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["звонок", "встреча", "без времени"]);
        assert!(s.has_open(d(1)) && !s.has_open(d(2)));

        assert!(s.due(at(1, 9, 49), 10).is_empty());
        let due = s.due(at(1, 9, 50), 10);
        assert_eq!(due.len(), 1);
        // второй раз о том же не напоминаем
        assert!(s.due(at(1, 9, 55), 10).is_empty());
        // «отложить»
        s.get_mut(due[0]).unwrap().snooze_until = Some(at(1, 10, 5));
        assert_eq!(s.due(at(1, 10, 5), 10), due);
        // сделанная задача не напоминает; давно прошедшая — тоже
        let meeting = s.tasks.iter().find(|t| t.title == "встреча").unwrap().id;
        s.get_mut(meeting).unwrap().done = true;
        assert!(s.due(at(1, 15, 0), 10).is_empty());
        assert!(s.add(d(1), "давно 08:00"));
        assert!(s.due(at(1, 12, 0), 10).is_empty());
    }

    #[test]
    fn remove_save_and_load() {
        let mut s = Store::default();
        assert!(s.add(d(3), "a"));
        assert!(s.add(d(3), "b 10:00"));
        let id = s.tasks[0].id;
        s.remove(id);
        assert_eq!(s.tasks.len(), 1);
        assert!(s.get_mut(id).is_none());
        // номера не переиспользуются
        assert!(s.add(d(3), "c"));
        assert!(s.tasks.iter().all(|t| t.id != id));
        s.save();
        assert_eq!(Store::load(), s);
        std::fs::write(Store::path(), "[").unwrap();
        assert_eq!(Store::load(), Store::default());
    }
}

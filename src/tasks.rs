//! Задачи планировщика: дата, необязательное время, отметка «сделано». Хранятся в `tasks.json`
//! рядом с конфигом. Напоминание о задаче со временем приходит за `notifications.minutesBefore`
//! минут до него. Даты и время задач — по часам Windows (как события календаря в версии на Tauri).
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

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
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub tasks: Vec<Task>,
    next_id: u64,
}

/// «Позвонить 14:30» → («Позвонить», 14:30): время в конце или начале строки становится временем задачи.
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

    pub fn save(&self) {
        let path = Self::path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn add(&mut self, date: NaiveDate, raw: &str) -> bool {
        let (title, time) = parse_input(raw);
        if title.is_empty() {
            return false;
        }
        self.next_id = self.next_id.max(self.tasks.iter().map(|t| t.id).max().unwrap_or(0)) + 1;
        self.tasks.push(Task { id: self.next_id, date, time, title, done: false, reminded: false, snooze_until: None });
        true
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

//! Pomodoro: фазы, профили, состояние таймера и история сессий (модель перенесена из версии на Tauri).
//! Таймер хранит не «тики», а отметки времени: остаток = длительность − (накоплено + сейчас − момент
//! старта). Поэтому отсчёт не дрейфует под нагрузкой и переживает перезапуск приложения.
use crate::config::Pomodoro as Cfg;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Work,
    Short,
    Long,
}

impl Phase {
    pub fn is_break(self) -> bool {
        matches!(self, Phase::Short | Phase::Long)
    }

    /// Подпись фазы (ключ перевода).
    pub fn label(self) -> &'static str {
        match self {
            Phase::Idle => "Готов к фокусу",
            Phase::Work => "Фокус",
            Phase::Short => "Короткий перерыв",
            Phase::Long => "Длинный перерыв",
        }
    }
}

pub struct Profile {
    pub id: &'static str,
    /// Название (ключ перевода).
    pub name: &'static str,
    /// Минуты.
    pub work: u32,
    pub short: u32,
    pub long: u32,
    /// Рабочих сессий до длинного перерыва.
    pub cycles: u32,
}

/// Встроенные пресеты.
pub const PROFILES: [Profile; 3] = [
    Profile { id: "classic", name: "Классика 25/5", work: 25, short: 5, long: 15, cycles: 4 },
    Profile { id: "deep50", name: "Глубокая работа 50/10", work: 50, short: 10, long: 30, cycles: 4 },
    Profile { id: "deep90", name: "Ультрадиан 90/20", work: 90, short: 20, long: 30, cycles: 2 },
];

pub fn profile(id: &str) -> &'static Profile {
    PROFILES.iter().find(|p| p.id == id).unwrap_or(&PROFILES[0])
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub phase: Phase,
    pub running: bool,
    /// Момент последнего запуска / возобновления, мс от эпохи.
    pub started_at: i64,
    /// Сколько мс фазы прошло до последней паузы.
    pub accumulated: i64,
    /// Длительность фазы, мс.
    pub duration: i64,
    /// Завершённых рабочих сессий в текущем цикле (до длинного перерыва).
    pub completed_in_set: u32,
}

/// Завершённая сессия фокуса.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// Конец сессии, мс от эпохи.
    pub end: i64,
    /// Чистое время фокуса, мс.
    pub ms: i64,
}

/// Что произошло при смене фазы — для уведомления и звука.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Фокус закончился, начался (или ждёт запуска) перерыв.
    WorkDone(Phase),
    /// Перерыв закончился.
    BreakDone,
}

const MIN: i64 = 60_000;

impl State {
    pub fn elapsed(&self, now: i64) -> i64 {
        self.accumulated + if self.running { (now - self.started_at).max(0) } else { 0 }
    }

    pub fn remaining(&self, now: i64) -> i64 {
        (self.duration - self.elapsed(now)).max(0)
    }

    /// 0..1.
    pub fn progress(&self, now: i64) -> f32 {
        if self.phase == Phase::Idle || self.duration <= 0 {
            0.0
        } else {
            (self.elapsed(now) as f32 / self.duration as f32).clamp(0.0, 1.0)
        }
    }

    fn begin(&mut self, phase: Phase, minutes: u32, now: i64, running: bool) {
        self.phase = phase;
        self.duration = minutes.max(1) as i64 * MIN;
        self.accumulated = 0;
        self.started_at = now;
        self.running = running;
    }

    /// Запуск фокуса из покоя, пауза или продолжение.
    pub fn toggle(&mut self, cfg: &Cfg, now: i64) {
        if self.phase == Phase::Idle {
            self.begin(Phase::Work, profile(&cfg.profile_id).work, now, true);
        } else if self.running {
            self.accumulated = self.elapsed(now);
            self.running = false;
        } else {
            self.started_at = now;
            self.running = true;
        }
    }

    /// Сброс в покой; цикл начинается заново.
    pub fn reset(&mut self) {
        *self = State::default();
    }

    /// ±минуты к текущей фазе: ±5, для коротких фаз ±1. Остаётся не меньше минуты.
    pub fn adjust(&mut self, plus: bool, now: i64) {
        if self.phase == Phase::Idle {
            return;
        }
        let step = if self.duration <= 10 * MIN { MIN } else { 5 * MIN };
        let min = self.elapsed(now) + MIN;
        self.duration = (self.duration + if plus { step } else { -step }).max(min).max(MIN);
    }

    /// Завершить фазу сейчас и перейти к следующей (кнопка «Пропустить» и конец отсчёта).
    /// Незаконченный фокус в историю не попадает.
    pub fn advance(&mut self, cfg: &Cfg, now: i64, finished: bool, history: &mut Vec<Session>) -> Option<Event> {
        let p = profile(&cfg.profile_id);
        match self.phase {
            Phase::Idle => None,
            Phase::Work => {
                if finished {
                    history.push(Session { end: now, ms: self.duration });
                    self.completed_in_set += 1;
                }
                let long = finished && self.completed_in_set >= p.cycles.max(1);
                if long {
                    self.completed_in_set = 0;
                }
                let next = if long { Phase::Long } else { Phase::Short };
                self.begin(next, if long { p.long } else { p.short }, now, cfg.auto_start_breaks);
                Some(Event::WorkDone(next))
            }
            Phase::Short | Phase::Long => {
                if cfg.auto_start_work {
                    self.begin(Phase::Work, p.work, now, true);
                } else {
                    let set = self.completed_in_set;
                    self.reset();
                    self.completed_in_set = set;
                }
                Some(Event::BreakDone)
            }
        }
    }

    /// Вызывать периодически: если отсчёт дошёл до нуля — смена фазы.
    pub fn tick(&mut self, cfg: &Cfg, now: i64, history: &mut Vec<Session>) -> Option<Event> {
        if self.phase != Phase::Idle && self.running && self.remaining(now) == 0 {
            self.advance(cfg, now, true, history)
        } else {
            None
        }
    }
}

/// «24:15» (или «1:02:05» для длинных фаз).
pub fn clock(ms: i64) -> String {
    let total = (ms as f64 / 1000.0).round() as i64;
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Что показывать на циферблате: остаток фазы, а в покое — длину фокуса выбранного профиля.
pub fn display_ms(s: &State, cfg: &Cfg, now: i64) -> i64 {
    if s.phase == Phase::Idle {
        profile(&cfg.profile_id).work as i64 * MIN
    } else {
        s.remaining(now)
    }
}

/// Документ `pomodoro.json`: состояние и история за 120 дней.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub state: State,
    pub history: Vec<Session>,
}

impl Store {
    fn path() -> std::path::PathBuf {
        crate::config::data_dir().join("pomodoro.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&mut self, now: i64) {
        self.history.retain(|s| now - s.end < 120 * 24 * 3600 * 1000);
        let path = Self::path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    /// (сессий, минут фокуса) с момента `since` (начало сегодняшнего дня).
    pub fn stats_since(&self, since: i64) -> (usize, i64) {
        let today: Vec<&Session> = self.history.iter().filter(|s| s.end >= since).collect();
        (today.len(), today.iter().map(|s| s.ms).sum::<i64>() / MIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Cfg {
        Cfg::default()
    }

    #[test]
    fn full_classic_cycle() {
        let c = cfg();
        let mut s = State::default();
        let mut hist = vec![];
        let mut now = 1_000_000;
        s.toggle(&c, now);
        assert_eq!((s.phase, s.running, s.duration), (Phase::Work, true, 25 * MIN));
        // три фокуса → короткие перерывы, четвёртый → длинный
        for i in 1..=4 {
            now += 25 * MIN;
            let e = s.tick(&c, now, &mut hist);
            let expect = if i == 4 { Phase::Long } else { Phase::Short };
            assert_eq!(e, Some(Event::WorkDone(expect)));
            assert_eq!(s.phase, expect);
            // перерыв по умолчанию стартует сам
            assert!(s.running);
            now += s.duration;
            assert_eq!(s.tick(&c, now, &mut hist), Some(Event::BreakDone));
            // фокус после перерыва по умолчанию сам не стартует
            assert_eq!(s.phase, Phase::Idle);
            s.toggle(&c, now);
        }
        assert_eq!(hist.len(), 4);
        assert_eq!(s.completed_in_set, 0);
    }

    #[test]
    fn pause_keeps_the_remaining_time() {
        let c = cfg();
        let mut s = State::default();
        s.toggle(&c, 0);
        s.toggle(&c, 10 * MIN); // пауза на 10-й минуте
        assert!(!s.running);
        assert_eq!(s.remaining(99 * MIN), 15 * MIN);
        s.toggle(&c, 100 * MIN); // продолжение
        assert_eq!(s.remaining(105 * MIN), 10 * MIN);
        assert_eq!(s.tick(&c, 105 * MIN, &mut vec![]), None);
    }

    #[test]
    fn adjust_and_skip() {
        let c = cfg();
        let mut s = State::default();
        let mut hist = vec![];
        s.toggle(&c, 0);
        s.adjust(true, 0);
        assert_eq!(s.duration, 30 * MIN);
        s.adjust(false, 0);
        s.adjust(false, 0);
        assert_eq!(s.duration, 20 * MIN);
        // нельзя урезать меньше уже прошедшего + минута
        for _ in 0..10 {
            s.adjust(false, 12 * MIN);
        }
        assert_eq!(s.duration, 13 * MIN);
        // пропуск фокуса: перерыв начинается, но сессия не засчитана
        assert_eq!(s.advance(&c, 12 * MIN, false, &mut hist), Some(Event::WorkDone(Phase::Short)));
        assert!(hist.is_empty());
        assert_eq!(s.completed_in_set, 0);
    }

    #[test]
    fn clock_text_and_state_round_trip() {
        assert_eq!(clock(25 * MIN), "25:00");
        assert_eq!(clock(62 * MIN + 5_000), "1:02:05");
        let mut st = Store::default();
        st.state.toggle(&cfg(), 5);
        st.history.push(Session { end: 7, ms: 25 * MIN });
        let back: Store = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(back, st);
        assert_eq!(st.stats_since(0), (1, 25));
    }

    #[test]
    fn phases_progress_and_display() {
        assert!(Phase::Short.is_break() && Phase::Long.is_break() && !Phase::Work.is_break() && !Phase::Idle.is_break());
        let labels: Vec<&str> = [Phase::Idle, Phase::Work, Phase::Short, Phase::Long].iter().map(|p| p.label()).collect();
        assert_eq!(labels, ["Готов к фокусу", "Фокус", "Короткий перерыв", "Длинный перерыв"]);
        assert_eq!(profile("deep50").work, 50);
        assert_eq!(profile("нет такого").id, "classic");

        let mut c = cfg();
        let mut s = State::default();
        assert_eq!(s.progress(0), 0.0);
        // в покое циферблат показывает длину фокуса профиля
        c.profile_id = "deep90".into();
        assert_eq!(display_ms(&s, &c, 0), 90 * MIN);
        s.toggle(&c, 0);
        assert_eq!(s.progress(45 * MIN), 0.5);
        assert_eq!(s.progress(500 * MIN), 1.0);
        assert_eq!(display_ms(&s, &c, 30 * MIN), 60 * MIN);
        // в покое ±минуты не действуют, у пропуска из покоя нет события
        let mut idle = State::default();
        idle.adjust(true, 0);
        assert_eq!(idle, State::default());
        assert_eq!(idle.advance(&c, 0, true, &mut vec![]), None);
        // короткая фаза меняется по минуте
        s.duration = 5 * MIN;
        s.adjust(true, 0);
        assert_eq!(s.duration, 6 * MIN);
    }

    #[test]
    fn auto_start_work_after_break() {
        let mut c = cfg();
        c.auto_start_work = true;
        c.auto_start_breaks = false;
        let mut s = State::default();
        let mut hist = vec![];
        s.toggle(&c, 0);
        assert_eq!(s.tick(&c, 25 * MIN, &mut hist), Some(Event::WorkDone(Phase::Short)));
        // перерыв ждёт запуска
        assert!(!s.running);
        assert_eq!(s.tick(&c, 99 * MIN, &mut hist), None);
        assert_eq!(s.advance(&c, 30 * MIN, true, &mut hist), Some(Event::BreakDone));
        assert_eq!((s.phase, s.running), (Phase::Work, true));
    }

    #[test]
    fn store_save_load_and_prune() {
        let day = 24 * 3600 * 1000;
        let now = 1_000 * day;
        let mut st = Store::default();
        st.history = vec![Session { end: now - 200 * day, ms: MIN }, Session { end: now - day, ms: 25 * MIN }];
        st.state.toggle(&cfg(), now);
        st.save(now);
        // история старше 120 дней не хранится
        assert_eq!(st.history.len(), 1);
        assert_eq!(Store::load(), st);
        std::fs::write(Store::path(), "мусор").unwrap();
        assert_eq!(Store::load(), Store::default());
    }
}

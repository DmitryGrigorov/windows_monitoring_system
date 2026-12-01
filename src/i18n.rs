//! Локализация RU/EN: ключ — сама русская строка, для английского берётся перевод из словаря.
//! Язык глобальный (меняется из настроек), поэтому `t()` можно звать откуда угодно.
//! Не вызывай `t()` в константах уровня модуля: язык может смениться после старта.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static EN_ON: AtomicBool = AtomicBool::new(false);

pub fn set_lang(lang: &str) {
    EN_ON.store(lang == "en", Ordering::Relaxed);
}

pub fn is_en() -> bool {
    EN_ON.load(Ordering::Relaxed)
}

/// Тесты, которым важен язык, берут эту блокировку: язык глобальный, а тесты идут параллельно.
#[cfg(test)]
pub fn lock_lang(lang: &str) -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_lang(lang);
    g
}

fn dict() -> &'static HashMap<&'static str, &'static str> {
    static D: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    D.get_or_init(|| EN.iter().copied().collect())
}

/// Перевод строки. Если перевода нет — возвращается сам ключ.
pub fn t(key: &str) -> String {
    if is_en() {
        dict().get(key).map(|s| s.to_string()).unwrap_or_else(|| key.to_string())
    } else {
        key.to_string()
    }
}

const EN: &[(&str, &str)] = &[
    // трей
    ("Настройки…", "Settings…"),
    ("Автозапуск с Windows", "Start with Windows"),
    ("Выход", "Quit"),
    ("Material HUD — системный монитор", "Material HUD — system monitor"),
    // единицы
    ("ГБ", "GB"),
    ("Вт", "W"),
    ("МБ/с", "MB/s"),
    ("КБ/с", "KB/s"),
    ("Б/с", "B/s"),
    ("МБ", "MB"),
    ("КБ", "KB"),
    ("об/мин", "RPM"),
    ("стоит (тихий режим)", "stopped (quiet mode)"),
    // карточки
    ("Ждём данные датчиков…", "Waiting for sensor data…"),
    ("Процессор", "Processor"),
    ("ГГц", "GHz"),
    ("МГц", "MHz"),
    ("Ядра", "Cores"),
    ("Самое загруженное: ядро", "Busiest: core"),
    ("в среднем", "avg"),
    ("программы", "user"),
    ("ядро ОС", "kernel"),
    ("фоновые", "low"),
    ("Процессы · потоки", "Processes · threads"),
    ("Средняя нагрузка 1 / 5 / 15 мин", "Load average 1 / 5 / 15 min"),
    ("Кто нагружает процессор", "Using the processor"),
    ("Кто занимает память", "Using memory"),
    ("Видеокарта", "Graphics"),
    ("Видеокарта не найдена", "No GPU found"),
    ("горячая точка", "hot spot"),
    ("Видеопамять", "Video memory"),
    ("Подробно", "Details"),
    ("Частота ядра · памяти", "Core · memory clock"),
    ("Мощность · лимит", "Power · limit"),
    ("Вентилятор", "Fan"),
    ("Память", "Memory"),
    ("Давление высокое — системе не хватает памяти", "High pressure — the system is short of memory"),
    ("Давление растёт — память заканчивается", "Pressure rising — memory is getting low"),
    ("Давление в норме — памяти достаточно", "Pressure normal — enough memory"),
    ("Приложения", "Apps"),
    ("Сжатая", "Compressed"),
    ("Кэш", "Cache"),
    ("Свободно", "Free"),
    ("Давление памяти, 2 мин", "Memory pressure, 2 min"),
    ("Доступно", "Available"),
    ("Выделено (commit)", "Committed"),
    ("Файл подкачки", "Page file"),
    ("Загрузка", "Download"),
    ("Отдача", "Upload"),
    ("За 2 мин, пик", "Last 2 min, peak"),
    ("Чтение", "Read"),
    ("Запись", "Write"),
    ("Температура NVMe", "NVMe temperature"),
    ("Потребление", "Power draw"),
    ("Процессор + видеокарта", "Processor + graphics"),
    ("Разряд батареи", "Battery discharge"),
    ("Датчики мощности недоступны", "Power sensors unavailable"),
    ("Батарея", "Battery"),
    ("от сети", "on AC"),
    ("Учитываются процессор и видеокарта. У дисков, вентиляторов и материнской платы нет датчиков мощности, поэтому реальное потребление от розетки выше.", "Counts the processor and graphics. Disks, fans and the motherboard have no power sensors, so the real draw from the wall is higher."),
    ("время Windows", "Windows time"),
    ("Закрепить", "Pin"),
    ("Открепить", "Unpin"),
    // системный монитор
    ("Системный монитор", "System monitor"),
    ("Системный монитор — Material HUD", "System monitor — Material HUD"),
    ("Подробнее в Системном мониторе", "Details in the System monitor"),
    ("д", "d"),
    ("за 2 минуты", "last 2 minutes"),
    ("Температура", "Temperature"),
    ("Логические ядра", "Logical cores"),
    ("Сейчас", "Now"),
    ("Частота", "Clock"),
    ("Мощность", "Power"),
    ("Процессы", "Processes"),
    ("Потоки", "Threads"),
    ("Средняя нагрузка", "Load average"),
    ("Время работы", "Uptime"),
    ("Все процессы", "All processes"),
    ("Показать в диспетчере процессов", "Show in the process manager"),
    ("Горячая точка", "Hot spot"),
    ("Частота ядра", "Core clock"),
    ("Частота памяти", "Memory clock"),
    ("Давление высокое — памяти не хватает", "High pressure — short of memory"),
    ("Давление растёт", "Pressure rising"),
    ("Давление в норме", "Pressure normal"),
    ("Из чего состоит", "Composition"),
    ("Давление памяти", "Memory pressure"),
    ("Давление — насколько системе тесно: растёт, когда мало доступной памяти, много сжатой или идёт обмен с диском. Занятая кэшем память давлением не считается.", "Pressure shows how cramped the system is: it rises when little memory is available, much is compressed or the disk is paged. Memory used by the cache does not count."),
    ("Выделено", "Committed"),
    ("Ошибки страниц", "Hard faults"),
    ("/с", "/s"),
    ("Резерв (standby)", "Standby"),
    ("Изменённая", "Modified"),
    ("пик", "peak"),
    ("Ошибки страниц (обмен с диском)", "Hard faults (paging)"),
    ("Кто потребляет", "Where it goes"),
    ("В среднем", "Average"),
    ("Пик", "Peak"),
    ("Лимит видеокарты", "Graphics limit"),
    ("Считаются процессор и видеокарта — у них есть датчики мощности. У дисков, вентиляторов, памяти и материнской платы таких датчиков нет, поэтому реальное потребление от розетки выше (обычно на 40–80 Вт у настольного ПК, плюс потери блока питания). Мощность процессора берётся из LibreHardwareMonitor или AIDA64.", "The processor and graphics are counted — they have power sensors. Disks, fans, memory and the motherboard have none, so the real draw from the wall is higher (typically by 40–80 W on a desktop, plus PSU losses). Processor power comes from LibreHardwareMonitor or AIDA64."),
    ("процессов", "processes"),
    ("Имя / командная строка", "Name / command line"),
    ("Пользователь", "User"),
    ("Приоритет", "Priority"),
    ("Диск R / W", "Disk R / W"),
    ("Реального времени", "Realtime"),
    ("Высокий", "High"),
    ("Выше обычного", "Above normal"),
    ("Обычный", "Normal"),
    ("Ниже обычного", "Below normal"),
    ("Низкий", "Idle"),
    ("Этот процесс завершать нельзя", "This process must not be terminated"),
    ("У процесса нет окон — используйте «Завершить»", "The process has no windows — use End task"),
    ("ЦП", "CPU"),
    ("Задачи", "Tasks"),
    ("потоков", "threads"),
    ("Нагрузка", "Load"),
    ("Работает", "Uptime"),
    ("Поиск: имя, PID, пользователь, команда", "Search: name, PID, user, command"),
    ("Дерево", "Tree"),
    ("Чьи процессы показывать", "Whose processes to show"),
    ("Мои процессы", "My processes"),
    ("Системные", "System"),
    ("Активные", "Active"),
    ("Только процессы, которые сейчас нагружают процессор или диск", "Only processes that are using the processor or the disk right now"),
    ("С видеопамятью", "Using video memory"),
    ("Столбцы", "Columns"),
    ("Несколько слов через пробел — должны совпасть все. F3 или Ctrl+F", "Several words separated by spaces must all match. F3 or Ctrl+F"),
    ("Пауза", "Pause"),
    ("Выбрано", "Selected"),
    ("Закрыть окно", "Close window"),
    ("Попросить программу закрыться, как кнопкой ✕", "Ask the program to close, like its ✕ button"),
    ("Завершить", "End task"),
    ("Завершить дерево", "End process tree"),
    ("Читаем список процессов…", "Reading the process list…"),
    ("Показано", "Shown"),
    ("Копировать путь", "Copy path"),
    ("Копировать командную строку", "Copy command line"),
    ("Завершить дерево процессов?", "End the process tree?"),
    ("Завершить процесс?", "End the process?"),
    ("Будут завершены процесс и все его дочерние процессы. Несохранённые данные пропадут.", "The process and all its child processes will be ended. Unsaved data will be lost."),
    ("Несохранённые данные этой программы пропадут.", "Unsaved data of this program will be lost."),
    ("Отмена", "Cancel"),
    // планировщик, пояса, Pomodoro, напоминания
    ("Планировщик", "Planner"),
    ("Планировщик — Material HUD", "Planner — Material HUD"),
    ("Открыть планировщик", "Open the planner"),
    ("Время Windows", "Windows time"),
    ("ч", "h"),
    ("Завтра", "Tomorrow"),
    ("Вчера", "Yesterday"),
    ("дн.", "d"),
    ("Сегодня", "Today"),
    ("Задач на сегодня нет", "No tasks for today"),
    ("и ещё", "and"),
    ("Готов к фокусу", "Ready to focus"),
    ("Фокус", "Focus"),
    ("Короткий перерыв", "Short break"),
    ("Длинный перерыв", "Long break"),
    ("Классика 25/5", "Classic 25/5"),
    ("Глубокая работа 50/10", "Deep work 50/10"),
    ("Ультрадиан 90/20", "Ultradian 90/20"),
    ("Старт", "Start"),
    ("Продолжить", "Resume"),
    ("Пропустить", "Skip"),
    ("Сброс", "Reset"),
    ("Сессий фокуса", "Focus sessions"),
    ("мин", "min"),
    ("Фокус завершён", "Focus finished"),
    ("Перерыв закончился", "The break is over"),
    ("Пора вернуться к фокусу", "Time to get back to focus"),
    ("Сегодня в", "Today at"),
    ("Готово", "Done"),
    ("Отложить на 10 минут", "Snooze 10 minutes"),
    ("Новая задача, время можно в конце: «Созвон 14:30»", "New task; a time may follow: “Call 14:30”"),
    ("Добавить", "Add"),
    ("На этот день задач нет", "No tasks for this day"),
    ("Удалить", "Delete"),
    ("Профиль", "Profile"),
    ("Перерыв начинается сам", "Breaks start on their own"),
    ("Фокус после перерыва начинается сам", "Focus starts on its own after a break"),
    ("Звук в конце фазы", "Sound at the end of a phase"),
    ("До длинного перерыва", "Until the long break"),
    ("В капсуле: щелчок по кольцу — старт / пауза, колесо мыши — ± минуты.", "In the capsule: click the ring to start / pause, mouse wheel for ± minutes."),
    ("Главный пояс показывается в капсуле; разница считается от него.", "The main zone is shown in the capsule; differences are counted from it."),
    ("Сделать главным", "Make it the main zone"),
    ("Своё название", "Custom name"),
    ("Добавить город", "Add a city"),
    ("Город или пояс: Токио, Berlin, America/…", "City or zone: Tokyo, Berlin, America/…"),
    ("Календарь и задачи", "Calendar and tasks"),
    ("Часовые пояса", "Time zones"),
    // окно настроек (заготовка)
    ("Настройки Material HUD", "Material HUD settings"),
    ("Язык интерфейса", "Interface language"),
    ("Капсула в панели задач", "Taskbar capsule"),
    ("Показывать капсулу", "Show the capsule"),
    ("Разделители между блоками", "Dividers between blocks"),
    ("Разделители по внешним краям", "Dividers at the outer edges"),
    ("Температуры", "Temperatures"),
    ("Дата", "Date"),
    ("Секунды", "Seconds"),
    ("Блоки", "Blocks"),
    ("Время", "Time"),
    ("Питание", "Power"),
    ("Сеть", "Network"),
    ("Диск", "Disk"),
    ("Полные настройки с предпросмотром появятся на следующих этапах переноса.", "Full settings with a live preview come in the next porting stages."),
    ("Источники датчиков", "Sensor sources"),
    ("Датчики процессора (AIDA64 или LibreHardwareMonitor)", "Processor sensors (AIDA64 or LibreHardwareMonitor)"),
    ("Видеокарта через NVML", "Graphics card via NVML"),
    ("работает", "works"),
    ("нет", "none"),
];

#[cfg(test)]
mod tests {
    #[test]
    fn dictionary_has_no_duplicate_keys() {
        let mut seen = std::collections::HashSet::new();
        for (k, _) in super::EN {
            assert!(seen.insert(*k), "duplicate key: {k}");
        }
    }
}

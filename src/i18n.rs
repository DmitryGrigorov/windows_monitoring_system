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
    ("ГБ/с", "GB/s"),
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
    // обновления
    ("Проверить обновления", "Check for updates"),
    ("Доступна версия", "Version available:"),
    ("Сейчас установлена", "Installed now:"),
    ("новая версия", "new version"),
    ("Что нового", "What's new"),
    ("Пропустить версию", "Skip this version"),
    // настройки
    ("Время и дата", "Time and date"),
    ("Pomodoro: кольцо и время", "Pomodoro: ring and time"),
    ("CPU: загрузка, °C, микро-график", "CPU: load, °C, micro graph"),
    ("GPU: загрузка, °C, видеопамять", "GPU: load, °C, video memory"),
    ("RAM: занято / всего + давление памяти", "RAM: used / total + memory pressure"),
    ("Питание: общее потребление, Вт", "Power: total draw, W"),
    ("Сеть: приём / отдача", "Network: down / up"),
    ("Диск: чтение / запись", "Disk: read / write"),
    ("Так капсула выглядит в панели задач — с текущими данными.", "This is how the capsule looks in the taskbar, with live data."),
    ("Капсула", "Capsule"),
    ("Показывать капсулу в панели задач", "Show the capsule in the taskbar"),
    ("Место", "Placement"),
    ("Авто", "Auto"),
    ("Слева", "Left"),
    ("Справа", "Right"),
    ("У трея", "By the tray"),
    ("Авто: у левого края, когда значки Windows 11 по центру, иначе перед треем.", "Auto: at the left edge when the Windows 11 icons are centred, otherwise before the tray."),
    ("Отступ, px", "Offset, px"),
    ("Блоки ленты", "Ribbon blocks"),
    ("Порядок — стрелками. Блоки без данных (нет видеокарты, нет датчиков мощности) скрываются сами.", "Reorder with the arrows. Blocks without data (no graphics card, no power sensors) hide on their own."),
    ("12-часовой формат", "12-hour clock"),
    ("Главный пояс и список поясов — в планировщике, вкладка «Часовые пояса».", "The main zone and the zone list are in the planner, Time zones tab."),
    ("Датчики", "Sensors"),
    ("Микро-график CPU", "CPU micro graph"),
    ("Раскладка", "Breakdown"),
    ("График", "Graph"),
    ("Нет", "None"),
    ("Жёлтый с, °C", "Yellow from, °C"),
    ("Красный с, °C", "Red from, °C"),
    ("Разделители", "Dividers"),
    ("Линии между блоками", "Lines between blocks"),
    ("И по внешним краям капсулы", "Also at the outer edges of the capsule"),
    ("Непрозрачность, %", "Opacity, %"),
    ("Длина, % высоты", "Length, % of height"),
    ("нужно действие", "needs action"),
    ("Загрузка процессора и видеокарты, память, диск и сеть читаются из самой Windows и работают всегда. Ниже — источники, от которых зависят остальные показания.", "Processor and graphics load, memory, disk and network come from Windows itself and always work. Below are the sources the other readings depend on."),
    ("Датчики процессора", "Processor sensors"),
    ("Температура и мощность процессора приходят из LibreHardwareMonitor; чего в нём нет, дополняет AIDA64.", "Processor temperature and power come from LibreHardwareMonitor; AIDA64 fills in what it lacks."),
    ("Температура и мощность процессора приходят из AIDA64. Бесплатная замена — LibreHardwareMonitor: если запустить его, данные будут браться из него.", "Processor temperature and power come from AIDA64. A free replacement is LibreHardwareMonitor: once it runs, the data is taken from it."),
    ("Температура и мощность процессора приходят из LibreHardwareMonitor.", "Processor temperature and power come from LibreHardwareMonitor."),
    ("Температура и мощность процессора и блок питания скрыты: Windows их не отдаёт. Нужна программа с драйвером датчиков — LibreHardwareMonitor.", "Processor temperature and power and the power block are hidden: Windows does not expose them. A program with a sensor driver is needed — LibreHardwareMonitor."),
    ("Скачать LibreHardwareMonitor", "Get LibreHardwareMonitor"),
    ("бесплатная программа с открытым кодом", "free and open source"),
    ("Как подключить: скачайте архив с официальной страницы, распакуйте в любую папку и запустите LibreHardwareMonitor.exe от имени администратора. Чтобы он стартовал сам: Options → Run On Windows Startup и Start Minimized. Material HUD подхватит датчики сам за несколько секунд.", "How to connect: download the archive from the official page, unpack it anywhere and run LibreHardwareMonitor.exe as administrator. To start it automatically: Options → Run On Windows Startup and Start Minimized. Material HUD picks the sensors up by itself within a few seconds."),
    ("Нет датчиков процессора", "No processor sensors"),
    ("Температуру и мощность даёт бесплатный LibreHardwareMonitor", "The free LibreHardwareMonitor provides temperature and power"),
    ("Видеокарта NVIDIA", "NVIDIA graphics"),
    ("Загрузка, температура, мощность, вентилятор и видеопамять — из драйвера NVIDIA (NVML).", "Load, temperature, power, fan and video memory come from the NVIDIA driver (NVML)."),
    ("Драйвер NVIDIA не отдаёт данные (NVML не найден): загрузка и видеопамять берутся из счётчиков Windows, температура и мощность — из AIDA64 / LibreHardwareMonitor.", "The NVIDIA driver gives no data (NVML not found): load and video memory come from Windows counters, temperature and power from AIDA64 / LibreHardwareMonitor."),
    ("Загрузка и видеопамять — из счётчиков Windows, температура и мощность — из AIDA64 / LibreHardwareMonitor.", "Load and video memory come from Windows counters, temperature and power from AIDA64 / LibreHardwareMonitor."),
    ("Загрузка и видеопамять есть (счётчики Windows). Для температуры и мощности запустите LibreHardwareMonitor или AIDA64.", "Load and video memory are available (Windows counters). For temperature and power start LibreHardwareMonitor or AIDA64."),
    ("Видеокарта не найдена — блок GPU скрыт.", "No graphics card found — the GPU block is hidden."),
    ("Права администратора", "Administrator rights"),
    ("Приложение запущено от администратора.", "The app runs as administrator."),
    ("Без прав администратора не видна память защищённых процессов (dwm, csrss) и нельзя завершать чужие процессы. Всё остальное работает.", "Without administrator rights the memory of protected processes (dwm, csrss) is not visible and other users' processes cannot be ended. Everything else works."),
    ("Цвет Material You", "Material You colour"),
    ("Из одного цвета строится вся палитра карточек, монитора и планировщика. Текст капсулы следует теме панели задач Windows.", "One colour builds the whole palette of the cards, the monitor and the planner. The capsule text follows the Windows taskbar theme."),
    ("Свой цвет, #RRGGBB", "Custom colour, #RRGGBB"),
    ("Шрифт капсулы", "Capsule font"),
    ("Размер, px", "Size, px"),
    ("Семейство", "Family"),
    ("Любой шрифт, установленный в Windows; если такого нет — Segoe UI.", "Any font installed in Windows; Segoe UI if there is no such font."),
    ("Напоминания", "Reminders"),
    ("Напоминать о задачах со временем", "Remind about tasks that have a time"),
    ("За сколько минут", "Minutes before"),
    ("Задачи, календарь и часовые пояса — в окне планировщика.", "Tasks, the calendar and time zones are in the planner window."),
    ("Запуск и опрос", "Startup and polling"),
    ("Период опроса датчиков, мс", "Sensor polling period, ms"),
    ("Чем реже опрос, тем меньше нагрузка от самого монитора.", "The rarer the polling, the lower the load from the monitor itself."),
    ("Обновления", "Updates"),
    ("Проверять новые версии", "Check for new versions"),
    ("Проверяем…", "Checking…"),
    ("Не удалось проверить", "Check failed"),
    ("Установлена последняя версия", "the latest version is installed"),
    ("Проверка ещё не выполнялась", "not checked yet"),
    ("Версия", "Version"),
    ("Проверить сейчас", "Check now"),
    ("Открыть страницу версии", "Open the release page"),
    ("Пропущена версия", "Skipped version"),
    ("Вернуть", "Undo"),
    ("Только уведомление: ничего не скачивается и не устанавливается. Запрос идёт на api.github.com, данные о вас не передаются.", "Notification only: nothing is downloaded or installed. The request goes to api.github.com; no data about you is sent."),
    ("Файлы", "Files"),
    ("Открыть папку настроек", "Open the settings folder"),
    ("Панель задач", "Taskbar"),
    ("Источники данных", "Data sources"),
    ("Внешний вид", "Appearance"),
    ("Планировщик и Pomodoro", "Planner and Pomodoro"),
    ("Система и обновления", "System and updates"),
    // плавающая капсула
    ("Капсула поверх всех окон", "Capsule on top of all windows"),
    ("Плавающая капсула", "Floating capsule"),
    ("Отдельная капсула с теми же блоками поверх всех окон, кроме полноэкранных игр. Перетащите её мышью куда удобно; щелчок по блоку — карточка.", "A separate capsule with the same blocks on top of all windows, except full-screen games. Drag it anywhere with the mouse; click a block for its card."),
    ("Непрозрачность подложки, %", "Background opacity, %"),
    ("Вернуть в правый верхний угол", "Back to the top-right corner"),
    // настройки: разделы и секции
    ("Блоки и датчики", "Blocks and sensors"),
    ("Источники", "Sources"),
    ("Цвет и шрифт", "Colour and font"),
    ("Система", "System"),
    ("Капсулы", "Capsules"),
    ("Данные", "Data"),
    ("Приложение", "App"),
    ("Так капсула выглядит в панели задач — с текущими данными", "This is how the capsule looks in the taskbar, with live data"),
    ("Так выглядят обе капсулы — с текущими данными", "How both capsules look, with live data"),
    ("выключена", "off"),
    ("Часы", "Clocks"),
    ("Часы и часовые пояса", "Clocks and time zones"),
    ("Календарь", "Calendar"),
    ("Мини-приложения", "Mini apps"),
    ("Щелчок по кольцу в капсуле — старт / пауза, колесо мыши — ± минуты, двойной щелчок — окно Pomodoro", "Click the ring in the capsule to start / pause, the mouse wheel for ± minutes, double-click for the Pomodoro window"),
    ("Профиль: фокус / перерыв / длинный перерыв", "Profile: focus / break / long break"),
    ("Таймер и история сессий", "Timer and session history"),
    ("Открыть Pomodoro", "Open Pomodoro"),
    ("Капсула показывает время главного пояса; колесо мыши на времени — следующий пояс", "The capsule shows the main zone's time; the mouse wheel on the time switches to the next zone"),
    ("главный", "main"),
    ("Добавить или убрать пояс", "Add or remove a zone"),
    ("Поиск по городам всей базы часовых поясов", "Search cities across the whole time zone database"),
    ("Открыть часовые пояса", "Open time zones"),
    ("Время в капсуле", "Time in the capsule"),
    ("Карточка в правом нижнем углу экрана перед задачей со временем", "A card in the bottom-right corner of the screen before a task with a time"),
    ("Двойной щелчок по времени в капсуле открывает его тоже", "Double-clicking the time in the capsule opens it too"),
    ("Открыть календарь", "Open calendar"),
    ("Палитра или #RRGGBB", "Picker or #RRGGBB"),
    ("В панели задач", "In the taskbar"),
    ("Поверх всех окон", "On top of all windows"),
    ("С текущими данными; ниже — она же в тусклом состоянии призрака", "With live data; below, the same capsule dimmed by ghost mode"),
    ("С текущими данными; справа — она же в тусклом состоянии призрака", "With live data; on the right, the same capsule dimmed by ghost mode"),
    ("С текущими данными", "With live data"),
    ("Поверх окон", "On top"),
    ("Авто: у левого края, когда значки Windows 11 по центру, иначе перед треем", "Auto: at the left edge when Windows 11 icons are centred, otherwise before the tray"),
    ("Отступ", "Offset"),
    ("Тонкие линии между блоками капсулы", "Thin lines between the capsule's blocks"),
    ("Непрозрачность", "Opacity"),
    ("Длина", "Length"),
    ("Доля высоты капсулы", "Share of the capsule's height"),
    ("Отдельная капсула с теми же блоками поверх всех окон, кроме полноэкранных игр", "A separate capsule with the same blocks on top of all windows, except full-screen games"),
    ("То же — в меню значка в трее", "Also in the tray icon menu"),
    ("Перетащите её мышью куда удобно; щелчок по блоку — карточка, двойной щелчок — Системный монитор, правый щелчок — меню.", "Drag it anywhere with the mouse; click a block for its card, double-click for the System monitor, right-click for the menu."),
    ("По умолчанию — правый верхний угол основного монитора", "By default, the top-right corner of the main monitor"),
    ("Вернуть в угол", "Back to the corner"),
    ("Вид", "Look"),
    ("Непрозрачность подложки", "Backing opacity"),
    ("Текст и графики остаются чёткими", "Text and graphs stay crisp"),
    ("Призрак", "Ghost"),
    ("Расположение блоков", "Block layout"),
    ("Столбиком — блоки друг под другом, карточка открывается сбоку", "Column: blocks one under another, cards open to the side"),
    ("В строку", "Row"),
    ("Столбиком", "Column"),
    ("Карточка блока", "Block card"),
    ("С какой стороны столбика она открывается", "Which side of the column it opens on"),
    ("Капсула становится прозрачной и не мешает видеть то, что под ней", "The capsule turns transparent and lets you see what is under it"),
    ("Когда капсула тусклая", "When the capsule is dimmed"),
    ("Выключен", "Off"),
    ("Под курсором", "Under the cursor"),
    ("Под курсором, щелчки насквозь", "Under the cursor, clicks pass through"),
    ("Пока курсор в стороне", "While the cursor is away"),
    ("Под курсором капсула становится полупрозрачной, щелчки по ней работают. Зажмите Ctrl — она снова непрозрачная.", "Under the cursor the capsule turns semi-transparent; clicks on it still work. Hold Ctrl to make it solid again."),
    ("Щелчки сквозь капсулу", "Click through the capsule"),
    ("То же — значок в правом нижнем углу капсулы. Капсула при этом всегда тусклая", "Same as the icon in the capsule's bottom-right corner. The capsule is always dim then"),
    ("Пока щелчки идут сквозь капсулу, она всегда тусклая. Зажмите Ctrl — капсула вернётся: её можно двигать и нажимать блоки. Значок в углу нажимается и без Ctrl.", "While clicks go through the capsule, it is always dim. Hold Ctrl to bring it back: you can drag it and click its blocks. The corner icon works without Ctrl."),
    ("Под курсором капсула почти исчезает, а щелчки уходят в окно под ней. Зажмите Ctrl — капсула вернётся: её можно двигать и нажимать блоки.", "Under the cursor the capsule almost disappears and clicks go to the window beneath. Hold Ctrl to bring it back: you can drag it and click its blocks."),
    ("Капсула тусклая, пока курсор в стороне, и становится непрозрачной, когда вы на неё наводите.", "The capsule stays dim while the cursor is away and turns solid when you point at it."),
    ("Капсула всегда непрозрачная.", "The capsule is always solid."),
    ("Непрозрачность в тусклом состоянии", "Opacity when dimmed"),
    ("Порядок общий, а набор блоков у капсулы в панели задач и у плавающей — свой. Блоки без данных (нет видеокарты, нет датчиков мощности) скрываются сами", "The order is shared; the taskbar and floating capsules each have their own set of blocks. Blocks without data (no graphics card, no power sensors) hide themselves"),
    ("Выше", "Up"),
    ("Ниже", "Down"),
    ("Главный пояс и список поясов — в планировщике, вкладка «Часовые пояса»", "The main zone and the zone list are in the planner, World clocks tab"),
    ("Жёлтый с", "Yellow from"),
    ("Красный с", "Red from"),
    ("Загрузка процессора и видеокарты, память, диск и сеть читаются из самой Windows и работают всегда. Ниже — источники, от которых зависят остальные показания", "CPU and GPU load, memory, disk and network come from Windows itself and always work. Below are the sources the other readings depend on"),
    ("Бесплатная программа с открытым кодом", "Free, open-source program"),
    ("Задачи, календарь и часовые пояса — в окне планировщика", "Tasks, the calendar and time zones are in the planner window"),
    ("Щелчок по кольцу в капсуле — старт / пауза, колесо мыши — ± минуты", "Click the ring in the capsule to start / pause, the mouse wheel for ± minutes"),
    ("Из одного цвета строится вся палитра карточек, монитора и планировщика. Текст капсулы в панели задач следует теме Windows", "One colour builds the whole palette of the cards, the monitor and the planner. The taskbar capsule's text follows the Windows theme"),
    ("Свой цвет", "Custom colour"),
    ("Любой шрифт, установленный в Windows; если такого нет — Segoe UI", "Any font installed in Windows; Segoe UI if it is missing"),
    ("Размер", "Size"),
    ("Период опроса датчиков", "Sensor polling period"),
    ("Чем реже опрос, тем меньше нагрузка от самого монитора", "The less often it polls, the lighter the monitor itself"),
    ("мс", "ms"),
    ("Только уведомление: ничего не скачивается и не устанавливается. Запрос идёт на api.github.com, данные о вас не передаются", "A notice only: nothing is downloaded or installed. The request goes to api.github.com and sends nothing about you"),
    ("Папка настроек", "Settings folder"),
    ("config.json, задачи, Pomodoro и журнал log.txt", "config.json, tasks, Pomodoro and the log.txt journal"),
    ("Открыть", "Open"),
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
    ("Следующий месяц", "Next month"),
    ("Предыдущий месяц", "Previous month"),
    ("Год", "Year"),
    ("Месяц", "Month"),
    ("Неделя", "Week"),
    ("Задач нет", "No tasks"),
    ("всё сделано", "all done"),
    ("сделано", "done"),
    ("Назад", "Back"),
    ("Вперёд", "Forward"),
    ("Выбрать год", "Choose a year"),
    ("Новая задача", "New task"),
    ("Сделано", "Done"),
    ("Закрыть", "Close"),
    ("Поиск", "Search"),
    ("Старт / пауза", "Start / pause"),
];

#[cfg(test)]
mod tests {
    /// Каждая строка `t("…")` из исходников переведена: иначе английский интерфейс покажет русский текст.
    #[test]
    fn every_ui_string_has_an_english_translation() {
        let dict = super::dict();
        let mut missing = std::collections::BTreeSet::new();
        for entry in walk(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path()) {
            let text = std::fs::read_to_string(&entry).unwrap();
            // тестовые модули не в счёт: их строки — данные проверок
            let code = text.split("#[cfg(test)]
mod tests").next().unwrap_or(&text);
            let mut rest = code;
            while let Some(i) = rest.find("t(\"") {
                let before = rest[..i].chars().last();
                rest = &rest[i + 3..];
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                    continue;
                }
                let Some(end) = rest.find('"') else { break };
                let key = &rest[..end];
                if key.chars().any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c)) || c == 'ё') && !dict.contains_key(key) {
                    missing.insert(format!("{}: {key}", entry.file_name().unwrap().to_string_lossy()));
                }
            }
        }
        assert!(missing.is_empty(), "нет перевода:
{}", missing.into_iter().collect::<Vec<_>>().join("
"));
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn dictionary_has_no_duplicate_keys() {
        let mut seen = std::collections::HashSet::new();
        for (k, _) in super::EN {
            assert!(seen.insert(*k), "duplicate key: {k}");
        }
    }
}

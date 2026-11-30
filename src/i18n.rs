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

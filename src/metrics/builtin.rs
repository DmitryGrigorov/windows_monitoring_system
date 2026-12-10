//! Встроенный источник датчиков процессора — без AIDA64 и LibreHardwareMonitor.
//!
//! Регистры процессора читает драйвер PawnIO (открытый код, подписан Microsoft; ставит пользователь с
//! pawnio.eu). Приложение говорит с ним напрямую через `DeviceIoControl`, как LibreHardwareMonitor, и
//! загружает в него подписанный модуль из официального выпуска PawnIO.Modules (`resources/pawnio`, LGPL-2.1):
//! `AMDFamily17.bin` — AMD Family 17h–1Ah (Ryzen Zen 1–5), `IntelMSR.bin` — процессоры Intel.
//!
//! Устройство драйвера открыто только администраторам и SYSTEM, поэтому источник работает, только когда
//! приложение запущено от имени администратора.

use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use super::lhm::LhmReadings;

/// Подписанные модули PawnIO (из выпуска PawnIO.Modules 0.2.12, без изменений).
const MODULE_AMD17: &[u8] = include_bytes!("../../resources/pawnio/AMDFamily17.bin");
const MODULE_INTEL: &[u8] = include_bytes!("../../resources/pawnio/IntelMSR.bin");

/// Коды IOCTL драйвера (`pawnio_um.h`): тип устройства 41394, METHOD_BUFFERED, FILE_ANY_ACCESS.
const fn ctl_code(function: u32) -> u32 {
    (41394 << 16) | (function << 2)
}
const IOCTL_LOAD_BINARY: u32 = ctl_code(0x821);
const IOCTL_EXECUTE_FN: u32 = ctl_code(0x841);

/// Регистр температуры Tctl в пространстве SMN (`THM_TCON_CUR_TMP`).
const SMN_TCTL: u64 = 0x0005_9800;
/// AMD: единицы энергии RAPL и счётчик энергии всего процессора.
const MSR_PWR_UNIT: u64 = 0xC001_0299;
const MSR_PKG_ENERGY: u64 = 0xC001_029B;
/// Intel: TjMax, термодатчик пакета и ядра (расстояние до TjMax), единицы RAPL и энергия пакета.
const MSR_TEMPERATURE_TARGET: u64 = 0x1A2;
const MSR_PACKAGE_THERM_STATUS: u64 = 0x1B1;
const MSR_THERM_STATUS: u64 = 0x19C;
const MSR_RAPL_POWER_UNIT: u64 = 0x606;
const MSR_PKG_ENERGY_STATUS: u64 = 0x611;

/// Чей процессор и как читать его датчики.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cpu {
    /// AMD Family 17h–1Ah: Tctl по SMN.
    Amd,
    /// Intel: `package` — есть термодатчик пакета (CPUID 6, EAX бит 6), `silvermont` — у Atom Silvermont /
    /// Airmont другие единицы энергии (как в LibreHardwareMonitor).
    Intel { package: bool, silvermont: bool },
}

/// Состояние встроенного источника для настроек.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Драйвер PawnIO не установлен.
    Missing,
    /// Драйвер есть, но открыть его может только администратор.
    NeedsAdmin,
    /// Процессор не поддерживается модулями (не AMD Ryzen и не Intel).
    Unsupported,
    Ok,
}

impl State {
    pub fn id(self) -> &'static str {
        match self {
            State::Missing => "missing",
            State::NeedsAdmin => "admin",
            State::Unsupported => "cpu",
            State::Ok => "ok",
        }
    }
}

pub struct Builtin {
    dev: Option<HANDLE>,
    cpu: Option<Cpu>,
    /// Intel: TjMax, от которого считается температура.
    tj_max: f32,
    state: State,
    retry_at: Instant,
    /// Поправка Tctl → Tdie у ранних Ryzen (как в Linux k10temp).
    tdie_offset: f32,
    /// Единица счётчика энергии, Дж.
    energy_unit: f64,
    /// Прошлый замер счётчика энергии для мощности.
    last_energy: Option<(u32, Instant)>,
    /// Последняя прочитанная температура: ею закрываются редкие неудачные чтения (`hold_temp`).
    last_temp: Option<(f32, Instant)>,
    /// Когда в журнал последний раз писалась причина неудачного чтения температуры.
    miss_logged: Option<Instant>,
}

/// Сколько держится последняя температура, пока новые чтения не удаются.
const TEMP_HOLD: Duration = Duration::from_secs(5);
/// Сколько ждать общий мьютекс PCI. Другие программы (MSI Center, утилиты плат, мониторы) держат его
/// десятки миллисекунд; с ожиданием в 10 мс температура пропадала на два такта из трёх.
const PCI_WAIT_MS: u32 = 200;

/// Почему не прочитан регистр SMN.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SmnError {
    /// Мьютекс `Global\Access_PCI` занят другой программой дольше `PCI_WAIT_MS`.
    Busy,
    /// Драйвер не выполнил вызов.
    Failed,
}

// HANDLE устройства используется только из потока `metrics`.
unsafe impl Send for Builtin {}

impl Builtin {
    pub fn new(cpu_name: &str) -> Self {
        Self { dev: None, cpu: cpu_kind(), tj_max: 100.0, state: State::Missing, retry_at: Instant::now(), tdie_offset: tdie_offset(cpu_name), energy_unit: 0.0, last_energy: None, last_temp: None, miss_logged: None }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Показания процессора; `None` — драйвера нет, нет прав или процессор не поддерживается.
    pub fn read(&mut self) -> Option<LhmReadings> {
        if self.dev.is_none() {
            if Instant::now() < self.retry_at {
                return None;
            }
            // драйвер могут поставить, пока приложение работает: пробуем раз в 30 с
            self.retry_at = Instant::now() + Duration::from_secs(30);
            self.open();
        }
        let dev = self.dev?;
        // `miss` — почему температуры нет (для журнала)
        let (temp, energy_msr, miss) = match self.cpu? {
            Cpu::Amd => match read_smn(dev, SMN_TCTL) {
                Ok(raw) => {
                    let t = tctl_celsius(raw) + self.tdie_offset;
                    (Some(t), MSR_PKG_ENERGY, format!("Tctl raw {raw:#010x} = {t:.1} C is out of range"))
                }
                Err(e) => (None, MSR_PKG_ENERGY, format!("SMN read: {e:?}")),
            },
            Cpu::Intel { package, .. } => {
                // без датчика пакета (до Sandy Bridge) — датчик ядра, на котором сейчас идёт поток
                let msr = if package { MSR_PACKAGE_THERM_STATUS } else { MSR_THERM_STATUS };
                let raw = read_msr(dev, msr);
                (raw.and_then(|v| intel_celsius(v, self.tj_max)), MSR_PKG_ENERGY_STATUS, format!("thermal status MSR {raw:x?}"))
            }
        };
        let power = read_msr(dev, energy_msr).and_then(|e| {
            let now = Instant::now();
            let e = e as u32;
            let w = self.last_energy.map(|(prev, t)| package_watts(prev, e, self.energy_unit, now.duration_since(t).as_secs_f64()));
            self.last_energy = Some((e, now));
            w.flatten()
        });
        if temp.is_none() && power.is_none() {
            // модуль перестал отвечать (драйвер переустановили?) — откроем заново
            self.close();
            return None;
        }
        let now = Instant::now();
        let fresh = temp.filter(|t| *t > 5.0 && *t < 125.0);
        if fresh.is_none() && self.miss_logged.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(60)) {
            self.miss_logged = Some(now);
            crate::journal::write(&format!("sensors: CPU temperature not read ({miss})"));
        }
        // одно неудачное чтение не должно стирать число в капсуле: держим прошлое показание
        let cpu_temp = hold_temp(&mut self.last_temp, fresh, now);
        Some(LhmReadings { cpu_temp, cpu_power: power, ..Default::default() })
    }

    fn open(&mut self) {
        let path = w!(r"\\?\GLOBALROOT\Device\PawnIO");
        let dev = unsafe { CreateFileW(PCWSTR(path.as_ptr()), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) };
        let dev = match dev {
            Ok(h) => h,
            Err(e) => {
                self.state = if e.code() == ERROR_ACCESS_DENIED.to_hresult() { State::NeedsAdmin } else { State::Missing };
                return;
            }
        };
        let module = match self.cpu {
            Some(Cpu::Amd) => MODULE_AMD17,
            Some(Cpu::Intel { .. }) => MODULE_INTEL,
            None => &[][..],
        };
        if module.is_empty() || unsafe { DeviceIoControl(dev, IOCTL_LOAD_BINARY, Some(module.as_ptr() as _), module.len() as u32, None, 0, None, None) }.is_err() {
            self.state = State::Unsupported;
            unsafe { let _ = CloseHandle(dev); }
            return;
        }
        let unit = match self.cpu {
            Some(Cpu::Intel { silvermont, .. }) => {
                self.tj_max = read_msr(dev, MSR_TEMPERATURE_TARGET).map(tj_max).unwrap_or(100.0);
                read_msr(dev, MSR_RAPL_POWER_UNIT).map(|u| if silvermont { silvermont_energy_unit(u) } else { energy_unit(u) })
            }
            _ => read_msr(dev, MSR_PWR_UNIT).map(energy_unit),
        };
        let Some(unit) = unit else {
            self.state = State::Unsupported;
            unsafe { let _ = CloseHandle(dev); }
            return;
        };
        self.energy_unit = unit;
        self.dev = Some(dev);
        self.state = State::Ok;
        crate::journal::write(&format!("sensors: built-in source (PawnIO) is ready, {:?}", self.cpu));
    }

    fn close(&mut self) {
        if let Some(dev) = self.dev.take() {
            unsafe { let _ = CloseHandle(dev); }
        }
        self.last_energy = None;
        self.last_temp = None;
    }
}

/// Новое показание запоминается; без него возвращается прошлое, пока оно не старше `TEMP_HOLD`.
fn hold_temp(last: &mut Option<(f32, Instant)>, fresh: Option<f32>, now: Instant) -> Option<f32> {
    match fresh {
        Some(t) => {
            *last = Some((t, now));
            Some(t)
        }
        None => last.filter(|(_, at)| now.duration_since(*at) <= TEMP_HOLD).map(|(t, _)| t),
    }
}

impl Drop for Builtin {
    fn drop(&mut self) {
        self.close();
    }
}

/// Вызов функции модуля: имя — 32 байта ASCII с нулями, за ним аргументы i64; ответ — массив u64.
fn execute(dev: HANDLE, name: &str, args: &[u64]) -> Option<Vec<u64>> {
    let input = pack_call(name, args);
    // размер ответа модуль проверяет строго (`DEFINE_IOCTL_SIZED(.., 1, 1)`): ровно одно значение
    let mut out = [0u64; 1];
    let mut got = 0u32;
    unsafe { DeviceIoControl(dev, IOCTL_EXECUTE_FN, Some(input.as_ptr() as _), input.len() as u32, Some(out.as_mut_ptr() as _), std::mem::size_of_val(&out) as u32, Some(&mut got), None) }.ok()?;
    Some(out[..(got as usize / 8).min(out.len())].to_vec())
}

fn read_msr(dev: HANDLE, msr: u64) -> Option<u64> {
    execute(dev, "ioctl_read_msr", &[msr]).and_then(|v| v.first().copied())
}

fn pack_call(name: &str, args: &[u64]) -> Vec<u8> {
    let mut buf = vec![0u8; 32];
    let n = name.len().min(31);
    buf[..n].copy_from_slice(&name.as_bytes()[..n]);
    for a in args {
        buf.extend_from_slice(&a.to_le_bytes());
    }
    buf
}

/// Чтение SMN идёт через конфигурационное пространство PCI: другие программы (LibreHardwareMonitor и
/// прочие) делят его по общему мьютексу `Global\Access_PCI`.
fn read_smn(dev: HANDLE, addr: u64) -> Result<u32, SmnError> {
    let mutex = unsafe { CreateMutexW(None, false, w!(r"Global\Access_PCI")) }.ok();
    let locked = mutex.is_some_and(|m| {
        let r = unsafe { WaitForSingleObject(m, PCI_WAIT_MS) };
        r == WAIT_OBJECT_0 || r == WAIT_ABANDONED
    });
    let v = if mutex.is_none() || locked { execute(dev, "ioctl_read_smn", &[addr]).and_then(|v| v.first().copied()).ok_or(SmnError::Failed) } else { Err(SmnError::Busy) };
    if let Some(m) = mutex {
        unsafe {
            if locked {
                let _ = ReleaseMutex(m);
            }
            let _ = CloseHandle(m);
        }
    }
    v.map(|v| v as u32)
}

/// Какой модуль подходит процессору: AMD семейства 17h–1Ah (`AMDFamily17`) или любой Intel (`IntelMSR`).
fn cpu_kind() -> Option<Cpu> {
    use std::arch::x86_64::__cpuid;
    let v = __cpuid(0);
    let vendor: Vec<u8> = [v.ebx, v.edx, v.ecx].iter().flat_map(|r| r.to_le_bytes()).collect();
    let eax = __cpuid(1).eax;
    let thermal = if v.eax >= 6 { __cpuid(6).eax } else { 0 };
    classify(&vendor, eax, thermal)
}

/// Разбор CPUID: производитель, сигнатура (лист 1, EAX) и возможности термоконтроля (лист 6, EAX).
fn classify(vendor: &[u8], signature: u32, thermal: u32) -> Option<Cpu> {
    let base = (signature >> 8) & 0xF;
    let family = if base == 0xF { base + ((signature >> 20) & 0xFF) } else { base };
    let model = ((signature >> 4) & 0xF) | if base == 0x6 || base == 0xF { ((signature >> 16) & 0xF) << 4 } else { 0 };
    match vendor {
        b"AuthenticAMD" if (0x17..=0x1A).contains(&family) => Some(Cpu::Amd),
        b"GenuineIntel" => Some(Cpu::Intel { package: thermal & 0x40 != 0, silvermont: family == 6 && matches!(model, 0x37 | 0x4A | 0x4D | 0x5A | 0x5D | 0x4C) }),
        _ => None,
    }
}

/// Intel: TjMax — биты 23:16 MSR_TEMPERATURE_TARGET (0 — не заполнено, берём 100 °C).
fn tj_max(target: u64) -> f32 {
    match (target >> 16) & 0xFF {
        0 => 100.0,
        t => t as f32,
    }
}

/// Intel: температура = TjMax − расстояние до него (биты 22:16), если показание действительно (бит 31).
fn intel_celsius(status: u64, tj_max: f32) -> Option<f32> {
    (status & 0x8000_0000 != 0).then(|| tj_max - ((status >> 16) & 0x7F) as f32)
}

/// Tctl в градусах: биты 31:21 — по 0,125 °C; при RANGE_SEL или TJ_SEL шкала сдвинута на 49 °C.
fn tctl_celsius(raw: u32) -> f32 {
    let mut t = (raw >> 21) as f32 * 0.125;
    if raw & 0x80000 != 0 || raw & 0x30000 == 0x30000 {
        t -= 49.0;
    }
    t
}

/// Поправка Tctl → Tdie по модели (Linux k10temp, LibreHardwareMonitor); у Zen 2 и новее её нет.
fn tdie_offset(name: &str) -> f32 {
    let has = |s: &str| name.contains(s);
    if has("1600X") || has("1700X") || has("1800X") {
        -20.0
    } else if has("Threadripper 19") || has("Threadripper 29") {
        -27.0
    } else if has("2700X") {
        -10.0
    } else {
        0.0
    }
}

/// Единица счётчика энергии: 0,5^ESU Дж (ESU — биты 12:8 MSR PWR_UNIT).
fn energy_unit(pwr_unit: u64) -> f64 {
    0.5f64.powi(((pwr_unit >> 8) & 0x1F) as i32)
}

/// Atom Silvermont / Airmont: единица энергии — 2^ESU мкДж.
fn silvermont_energy_unit(pwr_unit: u64) -> f64 {
    1e-6 * (1u64 << ((pwr_unit >> 8) & 0x1F)) as f64
}

/// Мощность по двум замерам 32-битного счётчика энергии (с переполнением).
fn package_watts(prev: u32, now: u32, unit: f64, secs: f64) -> Option<f32> {
    if secs < 0.2 || unit <= 0.0 {
        return None;
    }
    let w = now.wrapping_sub(prev) as f64 * unit / secs;
    (w >= 0.0 && w < 1000.0).then_some(w as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_codes_match_pawnio_header() {
        assert_eq!(IOCTL_LOAD_BINARY, 0xA1B2_2084);
        assert_eq!(IOCTL_EXECUTE_FN, 0xA1B2_2104);
    }

    #[test]
    fn call_buffer_layout() {
        let b = pack_call("ioctl_read_msr", &[0xC001_0299]);
        assert_eq!(b.len(), 40);
        assert_eq!(&b[..14], b"ioctl_read_msr");
        assert!(b[14..32].iter().all(|c| *c == 0));
        assert_eq!(u64::from_le_bytes(b[32..].try_into().unwrap()), 0xC001_0299);
        // длинное имя обрезается, последний байт имени — всегда ноль
        assert_eq!(pack_call(&"x".repeat(40), &[])[31], 0);
    }

    #[test]
    fn intel_sensors_math() {
        // Core i7-12700K: family 6, model 0x97; есть термодатчик пакета
        assert_eq!(classify(b"GenuineIntel", 0x0009_0672, 0x40), Some(Cpu::Intel { package: true, silvermont: false }));
        // Core 2 без датчика пакета; Atom Silvermont (model 0x37)
        assert_eq!(classify(b"GenuineIntel", 0x0001_067A, 0), Some(Cpu::Intel { package: false, silvermont: false }));
        assert_eq!(classify(b"GenuineIntel", 0x0003_0673, 0), Some(Cpu::Intel { package: false, silvermont: true }));
        // Ryzen 9 5950X (19h), старый AMD (10h) и чужой производитель
        assert_eq!(classify(b"AuthenticAMD", 0x00A2_0F10, 0), Some(Cpu::Amd));
        assert_eq!(classify(b"AuthenticAMD", 0x0010_0F42, 0), None);
        assert_eq!(classify(b"CentaurHauls", 0x0000_06F2, 0), None);
        // TjMax 100 °C, расстояние 38 °C → 62 °C; без бита «действительно» — ничего
        assert_eq!(tj_max(0x0064_0000), 100.0);
        assert_eq!(tj_max(0), 100.0);
        assert_eq!(tj_max(0x005F_0000), 95.0);
        assert_eq!(intel_celsius(0x8826_0000, 100.0), Some(62.0));
        assert_eq!(intel_celsius(0x0826_0000, 100.0), None);
        // единицы энергии: обычно 1/2^14 Дж, у Silvermont 2^5 мкДж
        assert_eq!(energy_unit(0x000A_0E03), 0.5f64.powi(14));
        assert_eq!(silvermont_energy_unit(0x0000_0505), 32e-6);
    }

    #[test]
    fn temperature_and_power_math() {
        // 60 °C: 480 шагов по 0,125
        assert_eq!(tctl_celsius(480 << 21), 60.0);
        // сдвиг шкалы на 49 °C
        assert_eq!(tctl_celsius((480 << 21) | 0x80000), 11.0);
        assert_eq!(tctl_celsius((480 << 21) | 0x30000), 11.0);
        assert_eq!(tdie_offset("AMD Ryzen 7 1700X Eight-Core Processor"), -20.0);
        assert_eq!(tdie_offset("AMD Ryzen 9 5950X 16-Core Processor"), 0.0);
        assert_eq!(tdie_offset("AMD Ryzen Threadripper 2950X"), -27.0);
        assert_eq!(tdie_offset("AMD Ryzen 7 2700X"), -10.0);
        // неудачное чтение закрывается прошлым показанием, но не дольше TEMP_HOLD
        let t0 = Instant::now();
        let mut last = None;
        assert_eq!(hold_temp(&mut last, None, t0), None);
        assert_eq!(hold_temp(&mut last, Some(48.0), t0), Some(48.0));
        assert_eq!(hold_temp(&mut last, None, t0 + Duration::from_secs(2)), Some(48.0));
        assert_eq!(hold_temp(&mut last, None, t0 + TEMP_HOLD), Some(48.0));
        assert_eq!(hold_temp(&mut last, None, t0 + TEMP_HOLD + Duration::from_secs(1)), None);
        assert_eq!(hold_temp(&mut last, Some(51.0), t0 + Duration::from_secs(9)), Some(51.0));
        // ESU = 16 → 1/65536 Дж
        let unit = energy_unit(0x000A_1003);
        assert_eq!(unit, 0.5f64.powi(16));
        // 65536 единиц за секунду — 1 Вт; переполнение счётчика
        assert_eq!(package_watts(0, 65536 * 90, unit, 1.0), Some(90.0));
        assert_eq!(package_watts(u32::MAX - 65535, 65536 * 50 - 65536, unit, 1.0), Some(50.0));
        assert_eq!(package_watts(0, 10, unit, 0.1), None);
    }

    /// Живая проверка от администратора с установленным PawnIO: показания рядом с AIDA64.
    /// `cargo test live_pawnio -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_pawnio() {
        let name = sysinfo::System::new_all().ok().and_then(|s| s.cpus().first().map(|c| c.brand().to_string())).unwrap_or_default();
        let mut b = Builtin::new(&name);
        for _ in 0..5 {
            let own = b.read();
            let aida = crate::metrics::aida::read();
            println!("{:?} own temp {:?} power {:?} | aida temp {:?} power {:?}", b.state(), own.as_ref().and_then(|r| r.cpu_temp), own.as_ref().and_then(|r| r.cpu_power), aida.as_ref().and_then(|r| r.cpu_temp), aida.as_ref().and_then(|r| r.cpu_power));
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    #[test]
    fn without_driver_nothing_is_read() {
        let mut b = Builtin::new("AMD Ryzen 9 5950X");
        // на машинах без драйвера (и без прав) показаний нет, состояние понятное
        assert!(b.cpu.is_some(), "этот тест рассчитан на AMD Ryzen или Intel");
        if b.read().is_none() {
            assert_ne!(b.state(), State::Ok);
            assert!(!b.state().id().is_empty());
        }
    }
}

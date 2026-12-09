//! Встроенный источник датчиков процессора — без AIDA64 и LibreHardwareMonitor.
//!
//! Регистры процессора читает драйвер PawnIO (открытый код, подписан Microsoft; ставит пользователь с
//! pawnio.eu). Приложение говорит с ним напрямую через `DeviceIoControl`, как LibreHardwareMonitor, и
//! загружает в него подписанный модуль `AMDFamily17.bin` из официального выпуска PawnIO.Modules
//! (`resources/pawnio`, LGPL-2.1). Модуль работает с AMD Family 17h–1Ah (Ryzen Zen 1–5).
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

/// Подписанный модуль PawnIO для AMD Family 17h–1Ah (из выпуска PawnIO.Modules 0.2.12, без изменений).
const MODULE_AMD17: &[u8] = include_bytes!("../../resources/pawnio/AMDFamily17.bin");

/// Коды IOCTL драйвера (`pawnio_um.h`): тип устройства 41394, METHOD_BUFFERED, FILE_ANY_ACCESS.
const fn ctl_code(function: u32) -> u32 {
    (41394 << 16) | (function << 2)
}
const IOCTL_LOAD_BINARY: u32 = ctl_code(0x821);
const IOCTL_EXECUTE_FN: u32 = ctl_code(0x841);

/// Регистр температуры Tctl в пространстве SMN (`THM_TCON_CUR_TMP`).
const SMN_TCTL: u64 = 0x0005_9800;
/// Единицы энергии RAPL и счётчик энергии всего процессора.
const MSR_PWR_UNIT: u64 = 0xC001_0299;
const MSR_PKG_ENERGY: u64 = 0xC001_029B;

/// Состояние встроенного источника для настроек.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Драйвер PawnIO не установлен.
    Missing,
    /// Драйвер есть, но открыть его может только администратор.
    NeedsAdmin,
    /// Процессор не поддерживается модулем (не AMD Ryzen).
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
    state: State,
    retry_at: Instant,
    /// Поправка Tctl → Tdie у ранних Ryzen (как в Linux k10temp).
    tdie_offset: f32,
    /// Единица счётчика энергии, Дж.
    energy_unit: f64,
    /// Прошлый замер счётчика энергии для мощности.
    last_energy: Option<(u32, Instant)>,
}

// HANDLE устройства используется только из потока `metrics`.
unsafe impl Send for Builtin {}

impl Builtin {
    pub fn new(cpu_name: &str) -> Self {
        Self { dev: None, state: State::Missing, retry_at: Instant::now(), tdie_offset: tdie_offset(cpu_name), energy_unit: 0.0, last_energy: None }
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
        let temp = read_smn(dev, SMN_TCTL).map(|raw| tctl_celsius(raw) + self.tdie_offset);
        let power = execute(dev, "ioctl_read_msr", &[MSR_PKG_ENERGY]).and_then(|v| v.first().copied()).and_then(|e| {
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
        Some(LhmReadings { cpu_temp: temp.filter(|t| *t > 5.0 && *t < 125.0), cpu_power: power, ..Default::default() })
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
        if !is_amd_zen() || unsafe { DeviceIoControl(dev, IOCTL_LOAD_BINARY, Some(MODULE_AMD17.as_ptr() as _), MODULE_AMD17.len() as u32, None, 0, None, None) }.is_err() {
            self.state = State::Unsupported;
            unsafe { let _ = CloseHandle(dev); }
            return;
        }
        let Some(unit) = execute(dev, "ioctl_read_msr", &[MSR_PWR_UNIT]).and_then(|v| v.first().copied()) else {
            self.state = State::Unsupported;
            unsafe { let _ = CloseHandle(dev); }
            return;
        };
        self.energy_unit = energy_unit(unit);
        self.dev = Some(dev);
        self.state = State::Ok;
        crate::journal::write("sensors: built-in source (PawnIO) is ready");
    }

    fn close(&mut self) {
        if let Some(dev) = self.dev.take() {
            unsafe { let _ = CloseHandle(dev); }
        }
        self.last_energy = None;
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
fn read_smn(dev: HANDLE, addr: u64) -> Option<u32> {
    let mutex = unsafe { CreateMutexW(None, false, w!(r"Global\Access_PCI")) }.ok();
    let locked = mutex.is_some_and(|m| {
        let r = unsafe { WaitForSingleObject(m, 10) };
        r == WAIT_OBJECT_0 || r == WAIT_ABANDONED
    });
    let v = if mutex.is_none() || locked { execute(dev, "ioctl_read_smn", &[addr]).and_then(|v| v.first().copied()) } else { None };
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

/// Процессор AMD семейства 17h–1Ah (то, что принимает модуль `AMDFamily17`).
fn is_amd_zen() -> bool {
    use std::arch::x86_64::__cpuid;
    let v = __cpuid(0);
    let vendor: Vec<u8> = [v.ebx, v.edx, v.ecx].iter().flat_map(|r| r.to_le_bytes()).collect();
    if vendor != b"AuthenticAMD" {
        return false;
    }
    let eax = __cpuid(1).eax;
    let family = ((eax >> 8) & 0xF) + ((eax >> 20) & 0xFF);
    (0x17..=0x1A).contains(&family)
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
        if b.read().is_none() {
            assert_ne!(b.state(), State::Ok);
            assert!(!b.state().id().is_empty());
        }
    }
}

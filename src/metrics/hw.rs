//! Сведения об оборудовании, которые показывает Диспетчер задач в правом столбце: топология и кэш
//! процессора, базовая частота, виртуализация; модули памяти; физические диски (модель, тип, объём,
//! системный ли, есть ли файл подкачки). Всё это почти не меняется, поэтому читается редко
//! (`Collector` — при старте, диски — раз в минуту), а WMI — только здесь.

use super::model::{CpuInfo, MemInfo};
use std::collections::HashMap;
use wmi::{Variant, WMIConnection};

/* ─────────────────────────── процессор ─────────────────────────── */

/// Ядра, сокеты и кэш — из `GetLogicalProcessorInformationEx`; базовая частота — из реестра
/// (`~MHz`, то же число, что «Базовая скорость»); виртуализация — флаг прошивки.
pub fn cpu_info(logical: u32) -> CpuInfo {
    let mut info = CpuInfo { logical, ..Default::default() };
    unsafe {
        use windows::Win32::System::SystemInformation::*;
        let mut len = 0u32;
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut len);
        if len > 0 {
            let mut buf = vec![0u8; len as usize];
            if GetLogicalProcessorInformationEx(RelationAll, Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX), &mut len).is_ok() {
                let mut off = 0usize;
                while off + 8 <= len as usize {
                    let rel = i32::from_ne_bytes(buf[off..off + 4].try_into().unwrap_or_default());
                    let size = u32::from_ne_bytes(buf[off + 4..off + 8].try_into().unwrap_or_default()) as usize;
                    if size == 0 {
                        break;
                    }
                    match rel {
                        0 => info.cores += 1,    // RelationProcessorCore
                        3 => info.sockets += 1,  // RelationProcessorPackage
                        2 if off + 16 <= buf.len() => {
                            // CACHE_RELATIONSHIP: Level u8, Associativity u8, LineSize u16, CacheSize u32
                            let level = buf[off + 8];
                            let bytes = u32::from_ne_bytes(buf[off + 12..off + 16].try_into().unwrap_or_default()) as u64;
                            match level {
                                1 => info.l1 += bytes,
                                2 => info.l2 += bytes,
                                3 => info.l3 += bytes,
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                    off += size;
                }
            }
        }
        use windows::Win32::System::Threading::{IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED};
        info.virtualization = Some(IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED).as_bool());
    }
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    info.base_mhz = key.ok().and_then(|k| k.get_value::<u32, _>("~MHz").ok()).filter(|v| *v > 0).map(|v| v as f32);
    info
}

/* ─────────────────────────── WMI ─────────────────────────── */

fn num(v: Option<&Variant>) -> Option<u64> {
    match v? {
        Variant::String(s) => s.trim().parse().ok(),
        Variant::UI1(x) => Some(*x as u64),
        Variant::UI2(x) => Some(*x as u64),
        Variant::UI4(x) => Some(*x as u64),
        Variant::UI8(x) => Some(*x),
        Variant::I1(x) => u64::try_from(*x).ok(),
        Variant::I2(x) => u64::try_from(*x).ok(),
        Variant::I4(x) => u64::try_from(*x).ok(),
        Variant::I8(x) => u64::try_from(*x).ok(),
        _ => None,
    }
}

fn text(v: Option<&Variant>) -> String {
    match v {
        Some(Variant::String(s)) => s.trim().to_string(),
        _ => String::new(),
    }
}

fn query(conn: &WMIConnection, q: &str) -> Vec<HashMap<String, Variant>> {
    conn.raw_query(q).unwrap_or_default()
}

/// Тип памяти по SMBIOS.
pub fn memory_kind(smbios: u64) -> &'static str {
    match smbios {
        20 => "DDR",
        21 => "DDR2",
        24 => "DDR3",
        26 => "DDR4",
        27 => "LPDDR",
        28 => "LPDDR2",
        29 => "LPDDR3",
        30 => "LPDDR4",
        34 => "DDR5",
        35 => "LPDDR5",
        _ => "",
    }
}

pub fn form_factor(code: u64) -> &'static str {
    match code {
        8 => "DIMM",
        12 => "SODIMM",
        13 => "SRIMM",
        _ => "",
    }
}

/// Модули памяти (`Win32_PhysicalMemory`), число слотов (`Win32_PhysicalMemoryArray`) и сколько
/// установлено физически (`GetPhysicallyInstalledSystemMemory`). `visible` — сколько видит система.
pub fn mem_info(visible: u64) -> MemInfo {
    let mut info = MemInfo::default();
    let mut kb = 0u64;
    if unsafe { windows::Win32::System::SystemInformation::GetPhysicallyInstalledSystemMemory(&mut kb) }.is_ok() {
        info.installed = kb * 1024;
        info.reserved = info.installed.saturating_sub(visible);
    }
    let Ok(conn) = WMIConnection::new() else { return info };
    let modules = query(&conn, "SELECT Capacity, Speed, ConfiguredClockSpeed, FormFactor, SMBIOSMemoryType FROM Win32_PhysicalMemory");
    info.slots_used = modules.len() as u32;
    for m in &modules {
        if info.kind.is_empty() {
            info.kind = memory_kind(num(m.get("SMBIOSMemoryType")).unwrap_or(0)).into();
        }
        if info.form_factor.is_empty() {
            info.form_factor = form_factor(num(m.get("FormFactor")).unwrap_or(0)).into();
        }
        // Диспетчер задач показывает Speed (МТ/с), а не разогнанную ConfiguredClockSpeed
        let speed = num(m.get("Speed")).or_else(|| num(m.get("ConfiguredClockSpeed"))).filter(|v| *v > 0);
        info.speed_mts = info.speed_mts.or(speed.map(|v| v as u32));
    }
    let arrays = query(&conn, "SELECT MemoryDevices, Use FROM Win32_PhysicalMemoryArray");
    let slots: u64 = arrays.iter().filter(|a| num(a.get("Use")).map(|u| u == 3).unwrap_or(true)).filter_map(|a| num(a.get("MemoryDevices"))).sum();
    info.slots_total = (slots > 0).then_some(slots as u32);
    info
}

/* ─────────────────────────── диски ─────────────────────────── */

/// Неизменное о физическом диске.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskStatic {
    pub health: super::health::DiskHealth,
    pub model: String,
    pub kind: String,
    pub capacity: u64,
}

/// «SSD (NVMe)», «HDD (SATA)», у внешних без типа носителя — шина («USB»).
pub fn disk_kind(media: u64, bus: u64) -> String {
    let media = match media {
        3 => "HDD",
        4 => "SSD",
        5 => "SCM",
        _ => "",
    };
    let bus = match bus {
        1 => "SCSI",
        2 => "ATAPI",
        3 => "ATA",
        6 => "Fibre Channel",
        7 => "USB",
        8 => "RAID",
        9 => "iSCSI",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        15 => "File Backed Virtual",
        16 => "Storage Spaces",
        17 => "NVMe",
        _ => "",
    };
    match (media, bus) {
        ("", "") => String::new(),
        ("", b) => b.into(),
        (m, "") => m.into(),
        (m, b) => format!("{m} ({b})"),
    }
}

/// Модель, тип и объём физических дисков по номеру (`MSFT_PhysicalDisk`; если пространства
/// имён Storage нет — `Win32_DiskDrive` без типа носителя).
pub fn disks_static() -> HashMap<u32, DiskStatic> {
    let mut out = HashMap::new();
    if let Ok(conn) = WMIConnection::with_namespace_path("root\\Microsoft\\Windows\\Storage") {
        let counters = query(&conn, "SELECT DeviceId, Temperature, Wear, PowerOnHours, ReadErrorsUncorrected, WriteErrorsUncorrected FROM MSFT_StorageReliabilityCounter");
        for d in query(&conn, "SELECT DeviceId, FriendlyName, MediaType, BusType, Size, HealthStatus, FirmwareVersion FROM MSFT_PhysicalDisk") {
            let Some(index) = text(d.get("DeviceId")).parse::<u32>().ok() else { continue };
            let media = num(d.get("MediaType")).unwrap_or(0);
            let bus = num(d.get("BusType")).unwrap_or(0);
            let mut health = super::health::DiskHealth {
                windows: num(d.get("HealthStatus")).and_then(|v| v.try_into().ok()),
                firmware: text(d.get("FirmwareVersion")),
                ..Default::default()
            };
            if let Some(row) = counters.iter().find(|r| num(r.get("DeviceId")) == Some(index as u64)) {
                health.temp_c = num(row.get("Temperature")).filter(|v| (1..=125).contains(v)).map(|v| v as i16);
                if media == 4 || bus == 17 {
                    health.wear = num(row.get("Wear")).filter(|v| *v <= 100).map(|v| v as u8);
                }
                health.hours = num(row.get("PowerOnHours"));
                health.read_errors = num(row.get("ReadErrorsUncorrected"));
                health.write_errors = num(row.get("WriteErrorsUncorrected"));
            }
            if bus == 17 {
                health.nvme = super::health::read_nvme(index);
            }
            out.insert(index, DiskStatic { model: text(d.get("FriendlyName")), kind: disk_kind(media, bus), capacity: num(d.get("Size")).unwrap_or(0), health });
        }
    }
    if out.is_empty() {
        if let Ok(conn) = WMIConnection::new() {
            for d in query(&conn, "SELECT Index, Model, InterfaceType, Size FROM Win32_DiskDrive") {
                let Some(index) = num(d.get("Index")) else { continue };
                out.insert(index as u32, DiskStatic { model: text(d.get("Model")), kind: text(d.get("InterfaceType")), capacity: num(d.get("Size")).unwrap_or(0), ..Default::default() });
            }
        }
    }
    out
}

/// Буквы дисков с файлом подкачки («C»).
pub fn pagefile_letters() -> Vec<char> {
    let Ok(conn) = WMIConnection::new() else { return vec![] };
    query(&conn, "SELECT Name FROM Win32_PageFileUsage").iter().filter_map(|p| text(p.get("Name")).chars().next()).map(|c| c.to_ascii_uppercase()).collect()
}

/// Буква тома с Windows.
pub fn system_letter() -> Option<char> {
    std::env::var("SystemDrive").ok().and_then(|s| s.chars().next()).map(|c| c.to_ascii_uppercase())
}

/// Размер тома по букве.
pub fn volume_size(letter: char) -> u64 {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut total = 0u64;
    let root = HSTRING::from(format!("{letter}:\\"));
    if unsafe { GetDiskFreeSpaceExW(&root, None, Some(&mut total), None) }.is_ok() {
        total
    } else {
        0
    }
}

/// Номер диска и буквы из имени экземпляра счётчика PhysicalDisk: «0 C: E:» → (0, "C: E:").
pub fn disk_instance(name: &str) -> Option<(u32, String)> {
    let mut parts = name.split_whitespace();
    let index = parts.next()?.parse().ok()?;
    Some((index, parts.collect::<Vec<_>>().join(" ")))
}

/* ─────────────────────────── ядро ─────────────────────────── */

/// Дескрипторы и пулы ядра (`GetPerformanceInfo`): (дескрипторы, выгружаемый, невыгружаемый).
pub fn perf_info() -> (u32, u64, u64) {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    let mut pi = PERFORMANCE_INFORMATION { cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    if unsafe { GetPerformanceInfo(&mut pi, pi.cb) }.is_ok() {
        let page = pi.PageSize as u64;
        (pi.HandleCount, pi.KernelPaged as u64 * page, pi.KernelNonpaged as u64 * page)
    } else {
        (0, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_memory_disks_and_instances() {
        assert_eq!((memory_kind(26), memory_kind(34), memory_kind(0)), ("DDR4", "DDR5", ""));
        assert_eq!((form_factor(8), form_factor(12), form_factor(0)), ("DIMM", "SODIMM", ""));
        assert_eq!(disk_kind(4, 17), "SSD (NVMe)");
        assert_eq!(disk_kind(3, 11), "HDD (SATA)");
        assert_eq!(disk_kind(0, 7), "USB");
        assert_eq!(disk_kind(4, 0), "SSD");
        assert_eq!(disk_kind(0, 0), "");
        assert_eq!(disk_instance("0 C: E:"), Some((0, "C: E:".into())));
        assert_eq!(disk_instance("2"), Some((2, String::new())));
        assert_eq!(disk_instance("_Total"), None);
    }

    /// Настоящая машина: у процессора есть ядра и кэш, у системы — дескрипторы и пулы.
    #[test]
    fn this_machine() {
        let cpu = cpu_info(4);
        assert!(cpu.cores >= 1 && cpu.sockets >= 1 && cpu.l1 > 0, "{cpu:?}");
        let (handles, paged, nonpaged) = perf_info();
        assert!(handles > 0 && paged > 0 && nonpaged > 0);
        assert!(system_letter().is_some_and(|c| volume_size(c) > 0));
        let mem = mem_info(1);
        assert!(mem.installed > 0);
    }
}

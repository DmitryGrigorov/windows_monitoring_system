//! Read-only NVMe SMART / Health Information Log (page 02h).
use serde::Serialize;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows::Win32::{Foundation::HANDLE, System::IO::DeviceIoControl};

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskHealth {
    pub windows: Option<u8>,
    pub firmware: String,
    pub temp_c: Option<i16>,
    pub wear: Option<u8>,
    pub hours: Option<u64>,
    pub read_errors: Option<u64>,
    pub write_errors: Option<u64>,
    pub nvme: Option<Nvme>,
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Nvme {
    pub warnings: u8,
    pub temp_c: Option<i16>,
    pub spare: Option<u8>,
    pub threshold: Option<u8>,
    pub used: u8,
    pub read_bytes: Option<u64>,
    pub written_bytes: Option<u64>,
    pub cycles: Option<u64>,
    pub hours: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum State {
    Unknown,
    WindowsOk,
    Ok,
    Warning,
    Critical,
}

impl DiskHealth {
    pub fn used(&self) -> Option<u8> {
        self.nvme.as_ref().map(|n| n.used).or(self.wear)
    }

    pub fn state(&self) -> State {
        let n = self.nvme.as_ref();
        if self.windows == Some(2) || n.is_some_and(|v| v.warnings != 0) {
            State::Critical
        } else if self.windows == Some(1)
            || self.used().is_some_and(|v| v >= 90)
            || n.is_some_and(|v| {
                v.media_errors.unwrap_or(0) > 0
                    || v.spare.zip(v.threshold).is_some_and(|(s, t)| s < t)
            })
            || self.read_errors.unwrap_or(0) > 0
            || self.write_errors.unwrap_or(0) > 0
        {
            State::Warning
        } else if n.is_some() {
            State::Ok
        } else if self.windows == Some(0) {
            State::WindowsOk
        } else {
            State::Unknown
        }
    }
}

fn parse_log(b: &[u8]) -> Option<Nvme> {
    let b = b.get(..512)?;
    if b.iter().all(|&x| x == 0) || b.iter().all(|&x| x == 255) {
        return None;
    }
    let kelvin = u16::from_le_bytes([b[1], b[2]]);
    // NVMe counters are 128-bit little endian. Do not silently truncate them.
    let counter = |at: usize| -> Option<u64> {
        u128::from_le_bytes(b[at..at + 16].try_into().ok()?)
            .try_into()
            .ok()
    };
    Some(Nvme {
        warnings: b[0],
        temp_c: (223..=473).contains(&kelvin).then(|| kelvin as i16 - 273),
        spare: (b[3] <= 100).then_some(b[3]),
        threshold: (b[4] <= 100).then_some(b[4]),
        used: b[5],
        read_bytes: counter(32).and_then(|v| v.checked_mul(512_000)),
        written_bytes: counter(48).and_then(|v| v.checked_mul(512_000)),
        cycles: counter(112),
        hours: counter(128),
        unsafe_shutdowns: counter(144),
        media_errors: counter(160),
    })
}

fn descriptor(buf: &[u8]) -> Option<Nvme> {
    let word = |i: usize| Some(u32::from_le_bytes(buf.get(i..i + 4)?.try_into().ok()?));
    if word(0)? != 48
        || word(4)? < 48
        || word(8)? != 3
        || word(12)? != 2
        || word(24)? < 40
        || word(28)? < 512
    {
        return None;
    }
    let start = 8usize.checked_add(word(24)? as usize)?;
    parse_log(buf.get(start..)?)
}

pub fn read_nvme(index: u32) -> Option<Nvme> {
    // Zero requested access. No raw read/write, pass-through or configuration commands.
    let disk = std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(3)
        .open(format!(r"\\.\PhysicalDrive{index}"))
        .ok()?;
    // winioctl.h: STORAGE_PROPERTY_QUERY header + STORAGE_PROTOCOL_SPECIFIC_DATA + log.
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002d1400;
    for property in [49u32, 50] {
        // adapter, then device
        let mut buf = [0u8; 8 + 40 + 512];
        for (i, v) in [property, 0, 3, 2, 2, 0, 40, 512].into_iter().enumerate() {
            buf[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let len = buf.len() as u32;
        let mut returned = 0;
        let ptr = buf.as_mut_ptr().cast();
        // Synchronous buffered query, disk and buffer stay alive throughout the call.
        let result = unsafe {
            DeviceIoControl(
                HANDLE(disk.as_raw_handle()),
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(ptr),
                len,
                Some(ptr),
                len,
                Some(&mut returned),
                None,
            )
        };
        if result.is_ok() {
            if let Some(log) = buf.get(..returned as usize).and_then(descriptor) {
                return Some(log);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "reads local storage counters"]
    fn local_storage() {
        for (index, disk) in crate::metrics::hw::disks_static() {
            println!("{index} {} {:?}", disk.kind, disk.health);
        }
    }
    #[test]
    fn nvme_fields_and_invalid_buffers() {
        let mut b = [0u8; 560];
        for (i, v) in [48u32, 48, 3, 2, 2, 0, 40, 512].into_iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        assert!(descriptor(&b).is_none());
        b[48..54].copy_from_slice(&[0, 57, 1, 100, 10, 7]);
        b[48 + 48] = 2;
        b[48 + 129] = 1;
        b[48 + 160] = 5;
        let n = descriptor(&b).unwrap();
        assert_eq!(
            (
                n.temp_c,
                n.spare,
                n.used,
                n.hours,
                n.written_bytes,
                n.media_errors
            ),
            (Some(40), Some(100), 7, Some(256), Some(1_024_000), Some(5))
        );
        assert!(descriptor(&b[..559]).is_none());
        b[24..28].fill(255);
        assert!(descriptor(&b).is_none());
    }
    #[test]
    fn missing_data_and_precedence() {
        let mut h = DiskHealth::default();
        assert_eq!(h.state(), State::Unknown);
        h.windows = Some(0);
        assert_eq!(h.state(), State::WindowsOk);
        h.nvme = Some(Nvme {
            used: 101,
            ..Default::default()
        });
        assert_eq!(h.state(), State::Warning);
        h.nvme.as_mut().unwrap().warnings = 4;
        assert_eq!(h.state(), State::Critical);
        h.nvme = None;
        h.read_errors = Some(1);
        assert_eq!(h.state(), State::Warning);
        h.windows = Some(2);
        assert_eq!(h.state(), State::Critical);
    }
}

//! Thin safe wrapper over Windows Performance Data Helper (PDH).
//!
//! PDH gives us, without admin rights and with ~µs overhead per sample:
//! actual CPU clock (like Task Manager), standby / modified / free page lists,
//! hard page faults, disk throughput, ACPI thermal zones and GPU engine load
//! for any vendor (WDDM counters).

use std::collections::HashMap;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Performance::*;

const PDH_FMT_NOCAP100: u32 = 0x8000;
const PDH_MORE_DATA: u32 = 0x800007D2;

pub struct Pdh {
    query: PDH_HQUERY,
    counters: HashMap<&'static str, PDH_HCOUNTER>,
}

// PDH handles are plain opaque pointers used from a single thread.
unsafe impl Send for Pdh {}

impl Pdh {
    pub fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        if status != 0 {
            return None;
        }
        Some(Self { query, counters: HashMap::new() })
    }

    /// Add a counter by its English (locale-independent) path. Silently
    /// ignores counters that do not exist on this machine.
    pub fn add(&mut self, key: &'static str, path: &str) -> bool {
        let mut counter = PDH_HCOUNTER::default();
        let status = unsafe { PdhAddEnglishCounterW(self.query, &HSTRING::from(path), 0, &mut counter) };
        if status == 0 {
            self.counters.insert(key, counter);
            true
        } else {
            false
        }
    }

    pub fn collect(&self) {
        unsafe {
            PdhCollectQueryData(self.query);
        }
    }

    pub fn get(&self, key: &str) -> Option<f64> {
        let counter = *self.counters.get(key)?;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        let status = unsafe {
            PdhGetFormattedCounterValue(counter, PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100), None, &mut value)
        };
        if status != 0 || (value.CStatus != 0 && value.CStatus != 1) {
            return None;
        }
        Some(unsafe { value.Anonymous.doubleValue })
    }

    /// Values for a wildcard counter (`...(*)...`) as (instance name, value).
    pub fn get_array(&self, key: &str) -> Vec<(String, f64)> {
        let Some(&counter) = self.counters.get(key) else { return vec![] };
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
        let mut size = 0u32;
        let mut count = 0u32;
        let status = unsafe { PdhGetFormattedCounterArrayW(counter, fmt, &mut size, &mut count, None) };
        if status != PDH_MORE_DATA || size == 0 {
            return vec![];
        }
        // Buffer must be 8-byte aligned and hold the items plus their strings.
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8) + 1];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let status = unsafe { PdhGetFormattedCounterArrayW(counter, fmt, &mut size, &mut count, Some(items)) };
        if status != 0 {
            return vec![];
        }
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            let item = unsafe { &*items.add(i) };
            if item.FmtValue.CStatus != 0 && item.FmtValue.CStatus != 1 {
                continue;
            }
            let name = unsafe { item.szName.to_string() }.unwrap_or_default();
            out.push((name, unsafe { item.FmtValue.Anonymous.doubleValue }));
        }
        out
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

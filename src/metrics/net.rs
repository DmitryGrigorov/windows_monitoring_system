//! Сетевые адаптеры по отдельности, как в Диспетчере задач: имя подключения, устройство, тип,
//! отдача и приём, адреса IPv4 / IPv6, DNS-суффикс, скорость канала; у Wi-Fi — SSID и уровень сигнала.
//!
//! Список подключений (`GetAdaptersAddresses`) и Wi-Fi (WLAN API) читаются раз в 5 секунд, счётчики
//! байтов (`GetIfEntry2`) — каждый такт.

use super::model::NetAdapter;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};

const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_LOOPBACK: u32 = 24;
const IF_TYPE_WIFI: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;

#[derive(Clone)]
struct Known {
    luid: NET_LUID_LH,
    guid: String,
    /// Есть шлюз по умолчанию — через это подключение идёт интернет.
    gateway: bool,
    info: NetAdapter,
}

pub struct NetAdapters {
    known: Vec<Known>,
    listed_at: Instant,
    /// Прошлые счётчики байтов по LUID: (приём, отдача, когда).
    last: HashMap<u64, (u64, u64, Instant)>,
}

impl NetAdapters {
    pub fn new() -> Self {
        Self { known: vec![], listed_at: Instant::now() - Duration::from_secs(60), last: HashMap::new() }
    }

    pub fn collect(&mut self) -> Vec<NetAdapter> {
        if self.listed_at.elapsed() >= Duration::from_secs(5) {
            self.known = list();
            let wifi = wlan();
            for k in &mut self.known {
                match wifi.get(&k.guid.to_ascii_lowercase()) {
                    Some(Some((ssid, signal))) => {
                        k.info.ssid = Some(ssid.clone());
                        k.info.signal_pct = Some(*signal);
                    }
                    Some(None) => k.info.location_needed = true,
                    None => {}
                }
            }
            self.listed_at = Instant::now();
        }
        let now = Instant::now();
        let mut out = Vec::with_capacity(self.known.len());
        for k in &self.known {
            let mut row = MIB_IF_ROW2 { InterfaceLuid: k.luid, ..Default::default() };
            let mut a = k.info.clone();
            if unsafe { GetIfEntry2(&mut row) }.is_ok() {
                let key = unsafe { k.luid.Value };
                if let Some((rx, tx, at)) = self.last.get(&key) {
                    let dt = now.duration_since(*at).as_secs_f64().max(0.001);
                    a.rx_bps = row.InOctets.saturating_sub(*rx) as f64 / dt;
                    a.tx_bps = row.OutOctets.saturating_sub(*tx) as f64 / dt;
                }
                self.last.insert(key, (row.InOctets, row.OutOctets, now));
            }
            out.push(a);
        }
        out
    }
}

/// Счётчики байтов (принято, отдано) интерфейсов, которые складываются в общую скорость сети, по LUID.
///
/// Только интерфейсы самих сетевых карт (флаг `HardwareInterface`, без `FilterInterface`): у каждой карты
/// в таблице Windows ещё несколько интерфейсов-фильтров (Npcap, WFP, QoS, VirtualBox) с теми же байтами,
/// а виртуальные коммутаторы Hyper-V / WSL и VPN повторяют трафик карты. Нет ни одной карты — все
/// работающие интерфейсы, кроме фильтров, петли и туннелей.
pub fn counters() -> HashMap<u64, (u64, u64)> {
    let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return HashMap::new();
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let rows: Vec<(u64, bool, u64, u64)> = rows
            .iter()
            .filter(|r| {
                let flags = r.InterfaceAndOperStatusFlags._bitfield;
                flags & 0b10 == 0 && r.OperStatus == IfOperStatusUp && r.Type != IF_TYPE_LOOPBACK && r.Type != IF_TYPE_TUNNEL
            })
            .map(|r| (r.InterfaceLuid.Value, r.InterfaceAndOperStatusFlags._bitfield & 0b1 != 0, r.InOctets, r.OutOctets))
            .collect();
        FreeMibTable(t as _);
        pick(&rows)
    }
}

/// `(LUID, сетевая карта?, принято, отдано)` → только карты, а если карт нет — все.
fn pick(rows: &[(u64, bool, u64, u64)]) -> HashMap<u64, (u64, u64)> {
    let hw = rows.iter().any(|r| r.1);
    rows.iter().filter(|r| r.1 || !hw).map(|r| (r.0, (r.2, r.3))).collect()
}

/// Сколько байтов принято и отдано между двумя снимками `counters`. Интерфейс, которого не было в
/// прошлом снимке (подключился только что), в этот такт не считается — иначе весь его счётчик с
/// момента включения выглядел бы как всплеск скорости.
pub fn delta(before: &HashMap<u64, (u64, u64)>, now: &HashMap<u64, (u64, u64)>) -> (u64, u64) {
    now.iter().filter_map(|(k, n)| before.get(k).map(|b| (n.0.saturating_sub(b.0), n.1.saturating_sub(b.1)))).fold((0, 0), |(a, b), (x, y)| (a + x, b + y))
}

/// Вымышленные имена, устройства и адреса вместо настоящих — для снимков в README (debug,
/// `MHUD_DEMO_NET=1`); скорости остаются живыми.
#[cfg(any(debug_assertions, test))]
pub fn demo(adapters: &mut [NetAdapter]) {
    for (i, a) in adapters.iter_mut().enumerate() {
        let (rx, tx) = (a.rx_bps, a.tx_bps);
        *a = match i {
            0 => NetAdapter {
                name: "Ethernet".into(),
                description: "Intel(R) Ethernet Controller I226-V".into(),
                kind: "Ethernet".into(),
                ipv4: vec!["192.168.1.20".into()],
                ipv6: vec!["fe80::1c2a:5e:7b10:4d3%12".into()],
                dns_suffix: "lan".into(),
                link_mbps: Some(2500),
                ..Default::default()
            },
            1 => NetAdapter {
                name: "Wi-Fi".into(),
                description: "Intel(R) Wi-Fi 7 BE200 320MHz".into(),
                kind: "Wi-Fi".into(),
                ipv4: vec!["192.168.1.21".into()],
                ipv6: vec!["fe80::9a41:3c:e2f0:17a%9".into()],
                dns_suffix: "lan".into(),
                ssid: Some("Home".into()),
                signal_pct: Some(82),
                link_mbps: Some(2882),
                ..Default::default()
            },
            n => NetAdapter {
                name: format!("Ethernet {n}"),
                description: "Virtual Ethernet Adapter".into(),
                kind: "Ethernet".into(),
                ipv4: vec![format!("10.0.{n}.1")],
                link_mbps: Some(10_000),
                ..Default::default()
            },
        };
        a.rx_bps = rx;
        a.tx_bps = tx;
    }
}

fn wide(p: windows::core::PWSTR) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { p.to_string() }.unwrap_or_default()
    }
}

/// Подключённые адаптеры, кроме петли и туннелей.
fn list() -> Vec<Known> {
    let mut out = vec![];
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_INCLUDE_GATEWAYS;
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64>;
    loop {
        buf = vec![0u64; (size as usize).div_ceil(8)];
        let r = unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
        if r == 111 {
            // ERROR_BUFFER_OVERFLOW — размер уже исправлен
            continue;
        }
        if r != 0 {
            return out;
        }
        break;
    }
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !p.is_null() {
        let a = unsafe { &*p };
        p = a.Next;
        if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_LOOPBACK || a.IfType == IF_TYPE_TUNNEL {
            continue;
        }
        let mut info = NetAdapter {
            name: wide(a.FriendlyName),
            description: wide(a.Description),
            kind: match a.IfType {
                IF_TYPE_WIFI => "Wi-Fi".into(),
                IF_TYPE_ETHERNET => "Ethernet".into(),
                _ => String::new(),
            },
            dns_suffix: wide(a.DnsSuffix),
            link_mbps: (a.TransmitLinkSpeed > 0 && a.TransmitLinkSpeed != u64::MAX).then_some(a.TransmitLinkSpeed / 1_000_000),
            ..Default::default()
        };
        let mut u = a.FirstUnicastAddress;
        while !u.is_null() {
            let ua = unsafe { &*u };
            u = ua.Next;
            let sa = ua.Address.lpSockaddr;
            if sa.is_null() {
                continue;
            }
            let family = unsafe { (*sa).sa_family };
            if family == AF_INET {
                let v4 = unsafe { &*(sa as *const SOCKADDR_IN) };
                let b = unsafe { v4.sin_addr.S_un.S_addr }.to_ne_bytes();
                info.ipv4.push(std::net::Ipv4Addr::from(b).to_string());
            } else if family == AF_INET6 {
                let v6 = unsafe { &*(sa as *const SOCKADDR_IN6) };
                let b = unsafe { v6.sin6_addr.u.Byte };
                let ip = std::net::Ipv6Addr::from(b);
                let scope = unsafe { v6.Anonymous.sin6_scope_id };
                // локальный адрес канала — с зоной, как у Диспетчера задач: fe80::…%7
                let text = if ip.segments()[0] & 0xffc0 == 0xfe80 && scope != 0 { format!("{ip}%{scope}") } else { ip.to_string() };
                info.ipv6.push(text);
            }
        }
        let guid = unsafe { std::ffi::CStr::from_ptr(a.AdapterName.0 as *const std::ffi::c_char) }.to_string_lossy().trim_matches(|c| c == '{' || c == '}').to_string();
        out.push(Known { luid: a.Luid, guid, gateway: !a.FirstGatewayAddress.is_null(), info });
    }
    // сначала подключения со шлюзом (настоящий выход в сеть, а не виртуальные адаптеры VMware /
    // Hyper-V), затем, как в Диспетчере задач, Ethernet перед Wi-Fi; внутри — по имени
    out.sort_by_key(|k| (!k.gateway, k.info.kind != "Ethernet", k.info.kind != "Wi-Fi", k.info.name.clone()));
    out
}

/// SSID и уровень сигнала подключённых Wi-Fi-интерфейсов по GUID (строчными, без скобок);
/// `None` — Windows не отдала их: с Windows 11 24H2 нужен доступ приложений к местоположению.
fn wlan() -> HashMap<String, Option<(String, u32)>> {
    use windows::Win32::NetworkManagement::WiFi::*;
    let mut out = HashMap::new();
    unsafe {
        let mut version = 0u32;
        let mut handle = windows::Win32::Foundation::HANDLE::default();
        if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
            return out;
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list) == 0 && !list.is_null() {
            let n = (*list).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), n);
            for it in items {
                if it.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut size = 0u32;
                let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
                let guid = format!("{:?}", it.InterfaceGuid).to_ascii_lowercase();
                if WlanQueryInterface(handle, &it.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) == 0 && !data.is_null() {
                    let attr = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let s = &attr.wlanAssociationAttributes.dot11Ssid;
                    let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).to_string();
                    out.insert(guid, Some((ssid, attr.wlanAssociationAttributes.wlanSignalQuality)));
                    WlanFreeMemory(data);
                } else {
                    out.insert(guid, None);
                }
            }
            WlanFreeMemory(list as *const std::ffi::c_void);
        }
        WlanCloseHandle(handle, None);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Npcap, WFP и прочие фильтры повторяют байты карты; виртуальный коммутатор — тоже. Считается карта один раз.
    #[test]
    fn network_total_counts_each_byte_once() {
        // (LUID, карта?, принято, отдано) — фильтры в таблицу `pick` не попадают вовсе (их отсекает флаг)
        let rows = [(1, true, 1000, 100), (2, false, 900, 90), (3, true, 50, 5)];
        let now = pick(&rows);
        assert_eq!(now.len(), 2, "только карты");
        let before: HashMap<u64, (u64, u64)> = [(1, (400, 40))].into();
        // карта 3 появилась только сейчас — её счётчик не всплеск
        assert_eq!(delta(&before, &now), (600, 60));
        // карт нет (например, только VPN-адаптер) — считаются все
        assert_eq!(pick(&[(7, false, 10, 1)]).len(), 1);
        // счётчик сбросился — не отрицательная скорость
        assert_eq!(delta(&[(1, (5000, 500))].into(), &now), (0, 0));
        assert!(!counters().is_empty() || cfg!(not(windows)));
    }

    #[test]
    fn demo_hides_real_names_and_addresses() {
        let real = NetAdapter { name: "Мой Wi-Fi".into(), ipv4: vec!["10.1.2.3".into()], ssid: Some("МояСеть".into()), rx_bps: 5.0, location_needed: true, ..Default::default() };
        let mut list = vec![real.clone(), real.clone(), real];
        demo(&mut list);
        assert_eq!(list.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Ethernet", "Wi-Fi", "Ethernet 2"]);
        assert!(list.iter().all(|a| a.rx_bps == 5.0 && !a.location_needed && !a.ipv4.contains(&"10.1.2.3".to_string()) && a.ssid.as_deref() != Some("МояСеть")));
    }

    /// Настоящая машина: хотя бы один подключённый адаптер с адресом; скорость — со второго замера.
    #[test]
    fn adapters_of_this_machine() {
        let mut n = NetAdapters::new();
        let first = n.collect();
        std::thread::sleep(Duration::from_millis(300));
        let second = n.collect();
        assert_eq!(first.len(), second.len());
        for a in &second {
            assert!(!a.name.is_empty());
            assert!(a.rx_bps >= 0.0 && a.tx_bps >= 0.0);
        }
        // GUID в формате, который совпадает с ключами WLAN
        let g = windows::core::GUID::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        assert_eq!(format!("{g:?}").to_ascii_lowercase(), "01234567-89ab-cdef-0123-456789abcdef");
    }
}


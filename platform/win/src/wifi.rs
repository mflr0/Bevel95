//! The Wi-Fi networks in range, for Windows 7's network flyout (its list under the connected
//! networks): the Native Wi-Fi API (wlanapi), a handle opened and closed by each call.
//!
//! Windows 11 counts the network list and a scan as location use (Microsoft's "Changes to API
//! behavior for Wi-Fi access and location"; `status::read_signal` avoids them for that reason):
//! these are asked only when the owner opens the flyout or presses its refresh button, and an
//! answer of "access denied" (location turned off for desktop apps) gives an empty list, logged.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::{
    DOT11_SSID, WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanConnect, WlanDisconnect,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, dot11_BSS_type_any,
    wlan_connection_mode_profile, wlan_interface_state_not_ready,
};
use windows_sys::core::GUID;

use crate::log::log;

/// A Wi-Fi network in range, one per name.
#[derive(Clone)]
pub struct Available {
    pub ssid: String,
    /// The WLAN API's signal quality, 0 to 100.
    pub signal: u8,
    pub secured: bool,
    pub connected: bool,
    pub has_profile: bool,
    /// The saved profile's name (empty without one).
    pub profile: String,
    /// The adapter that sees it.
    pub interface: GUID,
}

/// One entry per network name (the strongest kept, connected if any of them is, a profile if any
/// has one), the connected first, then the strongest first; hidden networks (no name) left out.
fn sorted(found: Vec<Available>) -> Vec<Available> {
    let mut out: Vec<Available> = Vec::new();
    for n in found.into_iter().filter(|n| !n.ssid.is_empty()) {
        match out.iter_mut().find(|o| o.ssid == n.ssid) {
            Some(o) => {
                let (connected, has_profile) = (o.connected || n.connected, o.has_profile || n.has_profile);
                let profile = if o.profile.is_empty() { n.profile.clone() } else { o.profile.clone() };
                if n.signal > o.signal || (n.connected && !o.connected) {
                    *o = n;
                }
                (o.connected, o.has_profile) = (connected, has_profile);
                if o.profile.is_empty() {
                    o.profile = profile;
                }
            }
            None => out.push(n),
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    out
}

/// Runs `f` with an open WLAN handle and the interfaces' list, both freed after; `None` when the
/// API refuses (logged as `what`).
fn with_interfaces<R>(what: &str, f: impl FnOnce(HANDLE, &[WLAN_INTERFACE_INFO]) -> R) -> Option<R> {
    // SAFETY: the WLAN API with valid out-pointers; the list is read within its count and freed
    // with WlanFreeMemory, the handle closed, before returning.
    unsafe {
        let (mut version, mut handle) = (0u32, null_mut());
        let e = WlanOpenHandle(2, null(), &mut version, &mut handle);
        if e != 0 {
            log(&format!("wi-fi: {what}: WlanOpenHandle error {e}"));
            return None;
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        let e = WlanEnumInterfaces(handle, null(), &mut list);
        if e != 0 || list.is_null() {
            log(&format!("wi-fi: {what}: WlanEnumInterfaces error {e}"));
            WlanCloseHandle(handle, null());
            return None;
        }
        let first = std::ptr::addr_of!((*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
        let infos = std::slice::from_raw_parts(first, (*list).dwNumberOfItems as usize);
        let result = f(handle, infos);
        WlanFreeMemory(list.cast());
        WlanCloseHandle(handle, null());
        Some(result)
    }
}

fn text(chars: &[u16]) -> String {
    let len = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
    String::from_utf16_lossy(&chars[..len])
}

/// The network list was refused in this run (logged once).
static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The networks in range now (what the last scan found; no scan).
pub fn available() -> Vec<Available> {
    let found = with_interfaces("list", |handle, infos| {
        let mut found = Vec::new();
        for i in infos.iter().filter(|i| i.isState != wlan_interface_state_not_ready) {
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
            // SAFETY: a valid handle and interface id; the list is read within its count and freed.
            unsafe {
                let e = WlanGetAvailableNetworkList(handle, &i.InterfaceGuid, 0, null(), &mut list);
                if e != 0 || list.is_null() {
                    // 5: access denied (Windows 11's location setting); said once a run.
                    if !REFUSED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        log(&format!("wi-fi: WlanGetAvailableNetworkList error {e}; the flyout lists no Wi-Fi network"));
                    }
                    continue;
                }
                let first = std::ptr::addr_of!((*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
                for n in std::slice::from_raw_parts(first, (*list).dwNumberOfItems as usize) {
                    let len = (n.dot11Ssid.uSSIDLength as usize).min(n.dot11Ssid.ucSSID.len());
                    found.push(Available {
                        ssid: String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len]).into_owned(),
                        signal: n.wlanSignalQuality.min(100) as u8,
                        secured: n.bSecurityEnabled != 0,
                        connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                        has_profile: n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
                        profile: text(&n.strProfileName),
                        interface: i.InterfaceGuid,
                    });
                }
                WlanFreeMemory(list.cast());
            }
        }
        found
    });
    sorted(found.unwrap_or_default())
}

/// Asks every adapter to look for networks again (the answer comes later: read `available`
/// after a moment).
pub fn scan() {
    with_interfaces("scan", |handle, infos| {
        for i in infos.iter().filter(|i| i.isState != wlan_interface_state_not_ready) {
            // SAFETY: a valid handle and interface id; no SSID nor extra data.
            let e = unsafe { WlanScan(handle, &i.InterfaceGuid, null(), null(), null()) };
            if e != 0 {
                log(&format!("wi-fi: WlanScan error {e}"));
            }
        }
    });
}

/// Connects to `n` with its saved profile; false without one (the caller opens Windows' own list,
/// which asks for the password) or when Windows refuses.
pub fn connect(n: &Available) -> bool {
    if !n.has_profile || n.profile.is_empty() {
        return false;
    }
    let profile: Vec<u16> = n.profile.encode_utf16().chain(Some(0)).collect();
    with_interfaces("connect", |handle, _| {
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: profile.as_ptr(),
            pDot11Ssid: null_mut::<DOT11_SSID>(),
            pDesiredBssidList: null_mut(),
            dot11BssType: dot11_BSS_type_any,
            dwFlags: 0,
        };
        // SAFETY: a valid handle; the profile's name lives until the call returns.
        let e = unsafe { WlanConnect(handle, &n.interface, &params, null()) };
        if e != 0 {
            log(&format!("wi-fi: WlanConnect error {e}"));
        }
        e == 0
    })
    .unwrap_or(false)
}

/// Disconnects the adapter `interface`.
pub fn disconnect(interface: &GUID) -> bool {
    with_interfaces("disconnect", |handle, _| {
        // SAFETY: a valid handle and interface id.
        let e = unsafe { WlanDisconnect(handle, interface, null()) };
        if e != 0 {
            log(&format!("wi-fi: WlanDisconnect error {e}"));
        }
        e == 0
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, signal: u8, connected: bool, profile: &str) -> Available {
        Available {
            ssid: ssid.into(),
            signal,
            secured: true,
            connected,
            has_profile: !profile.is_empty(),
            profile: profile.into(),
            interface: GUID::from_u128(0),
        }
    }

    /// One entry a name (the strongest, keeping the connection and the profile), the connected
    /// first, then by signal; no hidden networks.
    #[test]
    fn the_list_is_one_name_each_connected_first() {
        let list = sorted(vec![
            net("A", 40, false, ""),
            net("B", 90, false, ""),
            net("", 99, false, ""),
            net("A", 70, false, "A"),
            net("C", 30, true, "C"),
            net("B", 50, false, "B"),
        ]);
        let got: Vec<(&str, u8, bool, &str)> = list.iter().map(|n| (n.ssid.as_str(), n.signal, n.connected, n.profile.as_str())).collect();
        assert_eq!(got, [("C", 30, true, "C"), ("B", 90, false, "B"), ("A", 70, false, "A")]);
        assert!(list.iter().all(|n| n.has_profile));
    }

    /// The real list on this PC (prints counts and signals only).
    #[test]
    #[ignore = "asks this PC's Wi-Fi adapter; run on request"]
    fn this_pcs_networks() {
        let list = available();
        println!("networks: {}, connected: {}, signals: {:?}", list.len(), list.iter().any(|n| n.connected), list.iter().map(|n| n.signal).collect::<Vec<_>>());
    }
}

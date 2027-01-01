//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::BluetoothLEDevice;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

mod bluetooth;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub name: String,
    pub address: Option<u64>,
    pub connected: bool,
    pub battery: Option<u8>,
    pub container: Option<u128>,
    pub confirmed: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BluetoothAction {
    pub address: u64,
    pub connect: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BluetoothChange {
    Pending(BluetoothAction),
    Failed(BluetoothAction),
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    /// Force a fresh baseline even if the cached levels were identical.
    pub alert_epoch: u64,
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Wifi>,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    pub bluetooth_change: Option<BluetoothChange>,
}
impl Net {
    fn device(&self, address: u64) -> Option<&Bluetooth> {
        self.devices.iter().find(|d| d.address == Some(address))
    }

    fn can_change(&self, action: BluetoothAction) -> bool {
        self.bluetooth == Some(true) && !matches!(self.bluetooth_change, Some(BluetoothChange::Pending(_))) && self.device(action.address).is_some_and(|d| d.connected != action.connect)
    }

    fn reconcile_bluetooth(&mut self, waiting_for_handle: bool) {
        if let Some(BluetoothChange::Pending(action) | BluetoothChange::Failed(action)) = self.bluetooth_change {
            if self.device(action.address).is_none_or(|d| !waiting_for_handle && d.connected == action.connect) {
                self.bluetooth_change = None;
            }
        }
    }
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for networks and devices.
    Scan,
    ScanBluetooth,
    WatchBluetooth(bool),
    ChargeAlerts(bool),
    ChargeEvent,
    PollBluetooth,
    WifiPower(bool),
    BluetoothPower(bool),
    BluetoothDevice(BluetoothAction),
    Connect(String, Option<String>),
    /// Attempt number and remaining checks. An old timer cannot finish a newer join.
    Check(u64, u8),
    Disconnect,
}

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
fn power(kind: RadioKind, on: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    if let Some(r) = radio(kind) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars) = (false, String::new(), false, 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

enum Join<'a> {
    Saved(&'a str),
    Open,
    Temporary(&'a str),
}
impl Wifi {
    fn join<'a>(&'a self, password: Option<&'a str>) -> Option<Join<'a>> {
        // Windows may have saved the network while the password prompt was open.
        if !self.profile.is_empty() {
            return Some(Join::Saved(&self.profile));
        }
        if self.known {
            return None;
        }
        match (self.secure, password) {
            (true, Some(p)) if !p.is_empty() => Some(Join::Temporary(p)),
            (false, None) => Some(Join::Open),
            _ => None,
        }
    }
}

fn connected(c: &WLAN_CONNECTION_ATTRIBUTES, ssid: &str) -> bool {
    let s = &c.wlanAssociationAttributes.dot11Ssid;
    c.isState == wlan_interface_state_connected && s.ucSSID.get(..s.uSSIDLength as usize) == Some(ssid.as_bytes())
}
fn can_save(c: &WLAN_CONNECTION_ATTRIBUTES, ssid: &str) -> bool {
    connected(c, ssid) && c.wlanConnectionMode == wlan_connection_mode_temporary_profile
}

struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let found = (*l).dwNumberOfItems > 0;
            if found {
                w.interface = (*l).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(l as _);
            found.then_some(w)
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Wifi> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        o.secure |= w.secure;
                        if o.profile.is_empty() {
                            o.profile = w.profile;
                        }
                        o.connected |= w.connected;
                    }
                    None => out.push(w),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|w| (!w.connected, !w.known, std::cmp::Reverse(w.signal)));
            Ok(out)
        }
    }
    /// Only Windows holds the tentative password while the connection is pending.
    fn connect(&self, ssid: &str, password: Option<&str>) -> Option<bool> {
        let list = self.list().ok()?;
        let w = list.iter().find(|w| w.ssid == ssid)?;
        let (mode, name) = match w.join(password)? {
            Join::Saved(name) => (wlan_connection_mode_profile, HSTRING::from(name)),
            Join::Temporary(p) => (wlan_connection_mode_temporary_profile, HSTRING::from(profile(ssid, p))),
            Join::Open => {
                let mut why = 0;
                let xml = HSTRING::from(profile(ssid, ""));
                if unsafe { WlanSetProfile(self.handle, &self.interface, 0, &xml, None, false, None, &mut why) } != 0 {
                    return None;
                }
                (wlan_connection_mode_profile, HSTRING::from(ssid))
            }
        };
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: mode, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        (unsafe { WlanConnect(self.handle, &self.interface, &c, None) } == 0).then_some(mode == wlan_connection_mode_temporary_profile)
    }
    fn joined(&self, ssid: &str, temporary: bool) -> bool {
        unsafe {
            let mut data = std::ptr::null_mut();
            let mut bytes = 0;
            if WlanQueryInterface(self.handle, &self.interface, wlan_intf_opcode_current_connection, None, &mut bytes, &mut data, None) != 0 || data.is_null() {
                return false;
            }
            let ok = if bytes as usize >= std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                let c = &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
                if temporary && can_save(c, ssid) {
                    // Never overwrite another profile. A save denied by Windows leaves the connection usable.
                    WlanSaveTemporaryProfile(self.handle, &self.interface, &HSTRING::from(ssid), None, 0, false, None);
                }
                connected(c, ssid)
            } else {
                false
            };
            WlanFreeMemory(data);
            ok
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}
fn profile(ssid: &str, password: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password))
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let mode = if password.is_empty() { "manual" } else { "auto" };
    let s = esc(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security}</security></MSM></WLANProfile>")
}

#[derive(Default)]
struct BluetoothWorker {
    watching: bool,
    deadline: Option<Instant>,
    next_battery: Option<Instant>,
    connecting: Option<Receiver<Result<Option<BluetoothLEDevice>>>>,
    le: HashMap<u64, BluetoothLEDevice>,
}

impl BluetoothWorker {
    fn begin(&mut self, action: BluetoothAction) {
        let address = action.address;
        if action.connect {
            let (send, receive) = channel();
            self.connecting = Some(receive);
            self.deadline = Some(Instant::now() + Duration::from_secs(12));
            crate::util::thread("bluetooth-connect", move || {
                let _ = send.send(bluetooth::connect(address));
            });
        } else {
            if let Some(device) = self.le.remove(&address) {
                let _ = device.Close();
            }
            let wait = if bluetooth::disconnect(address).is_ok() { 4 } else { 0 };
            self.deadline = Some(Instant::now() + Duration::from_secs(wait));
        }
    }

    fn receive_link(&mut self, address: u64) {
        let Some(receive) = &self.connecting else { return };
        match receive.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Ok(Some(device))) => {
                self.le.insert(address, device);
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => self.deadline = Some(Instant::now()),
        }
        self.connecting = None;
    }

    fn scan(&mut self, net: &mut Net) {
        let now = Instant::now();
        let refresh_battery = self.next_battery.is_none_or(|t| now >= t);
        if let Ok(devices) = bluetooth::paired(&net.devices, refresh_battery) {
            if refresh_battery {
                self.next_battery = Some(now + Duration::from_secs(15));
            }
            net.devices = devices;
        } else {
            for d in &mut net.devices {
                d.battery = None;
                d.confirmed = false;
            }
        }
        if let Some(BluetoothChange::Pending(action)) = net.bluetooth_change {
            self.receive_link(action.address);
            if self.deadline.is_some_and(|t| Instant::now() >= t) {
                net.bluetooth_change = Some(BluetoothChange::Failed(action));
                self.connecting = None;
            }
        }
        // Windows may report a connection before the GATT request returns.
        // Keep the receiver until we can take ownership of the device.
        net.reconcile_bluetooth(self.connecting.is_some());
        let pending = match net.bluetooth_change {
            Some(BluetoothChange::Pending(action)) => Some(action.address),
            _ => {
                self.deadline = None;
                self.connecting = None;
                None
            }
        };
        self.le.retain(|&address, _| pending == Some(address) || net.device(address).is_some_and(|d| d.connected));
    }
}

pub fn start(post: Post<Net>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for kind in [RadioKind::WiFi, RadioKind::Bluetooth] {
            if let Some(r) = radio(kind) {
                let send = own.clone();
                let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                    let _ = send.send(if kind == RadioKind::Bluetooth { Cmd::ScanBluetooth } else { Cmd::Refresh });
                    Ok(())
                }));
                // Keep it: the event dies with the object.
                std::mem::forget(r);
            }
        }
        let mut net = Net::default();
        let mut last = None;
        let mut cmd = Cmd::ScanBluetooth;
        let mut bluetooth = BluetoothWorker::default();
        let mut attempt = 0u64;
        let mut pending = None;
        let mut next_scan = Instant::now();
        let queued = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut changes = None;
        loop {
            match cmd {
                Cmd::ChargeAlerts(on) => {
                    changes = None;
                    if on {
                        changes = bluetooth::Changes::new(own.clone(), queued.clone()).ok();
                        net.alert_epoch = net.alert_epoch.wrapping_add(1);
                        cmd = Cmd::ScanBluetooth;
                    } else {
                        cmd = Cmd::Refresh;
                    }
                }
                Cmd::ChargeEvent => {
                    queued.store(false, std::sync::atomic::Ordering::Relaxed);
                    cmd = if changes.is_some() { Cmd::ScanBluetooth } else { Cmd::Refresh };
                }
                _ => {}
            }
            if matches!(cmd, Cmd::ScanBluetooth | Cmd::Scan) {
                bluetooth.next_battery = None;
            }
            let scan = matches!(cmd, Cmd::Scan);
            let scan_bluetooth = matches!(cmd, Cmd::Scan | Cmd::ScanBluetooth | Cmd::WatchBluetooth(true) | Cmd::BluetoothPower(_) | Cmd::BluetoothDevice(_));
            match cmd {
                Cmd::WifiPower(on) => {
                    pending = None;
                    power(RadioKind::WiFi, on);
                }
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::WatchBluetooth(on) => {
                    bluetooth.watching = on;
                    bluetooth.next_battery = None;
                }
                Cmd::BluetoothDevice(action) if net.can_change(action) => {
                    net.bluetooth_change = Some(BluetoothChange::Pending(action));
                    last = Some(net.clone());
                    post(net.clone());
                    bluetooth.begin(action);
                }
                Cmd::Connect(ssid, pw) => {
                    attempt = attempt.wrapping_add(1);
                    pending = Wlan::open().and_then(|w| w.connect(&ssid, pw.as_deref()).map(|temporary| (w, ssid.clone(), temporary)));
                    if pending.is_some() {
                        net.failed = None;
                        later(&own, 1500, Cmd::Check(attempt, 10));
                    } else {
                        net.failed = Some(ssid);
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Check(id, left) if id == attempt => {
                    if let Some((w, ssid, temporary)) = &pending {
                        let on = w.joined(ssid, *temporary);
                        if !on && left > 0 {
                            later(&own, 1500, Cmd::Check(id, left - 1));
                        } else {
                            net.failed = (!on).then(|| ssid.clone());
                            pending = None;
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                }
                Cmd::Disconnect => unsafe {
                    pending = None;
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                },
                _ => {}
            }
            status(&mut net);
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            if scan {
                if let Some(w) = Wlan::open() {
                    unsafe { WlanScan(w.handle, &w.interface, None, None, None) };
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                }
            }
            if net.bluetooth != Some(true) {
                net.devices.clear();
                net.bluetooth_change = None;
                bluetooth = BluetoothWorker { watching: bluetooth.watching, ..Default::default() };
            } else if scan_bluetooth || (bluetooth.watching || bluetooth.deadline.is_some()) && Instant::now() >= next_scan {
                bluetooth.scan(&mut net);
                next_scan = Instant::now() + Duration::from_millis(500);
            }
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
            cmd = if net.bluetooth == Some(true) && (bluetooth.watching || bluetooth.deadline.is_some()) {
                let wait = next_scan.saturating_duration_since(Instant::now());
                match rx.recv_timeout(wait) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => Cmd::PollBluetooth,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(c) => c,
                    Err(_) => break,
                }
            };
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::{Bluetooth, BluetoothAction, BluetoothChange, Join, Net, Wifi};

    #[test]
    fn wifi_uses_the_latest_saved_profile_even_after_a_password_prompt() {
        let mut network = Wifi { ssid: "Office".into(), known: true, secure: true, profile: "Office 2".into(), ..Default::default() };
        for password in [None, Some("from-stale-dialog")] {
            assert!(matches!(network.join(password), Some(Join::Saved("Office 2"))));
        }
        network.known = false;
        assert!(matches!(network.join(Some("from-stale-dialog")), Some(Join::Saved("Office 2"))));
        network.profile.clear();
        network.known = true;
        assert!(network.join(Some("from-stale-dialog")).is_none());
    }

    #[test]
    fn wifi_only_tries_a_new_password_in_a_temporary_profile() {
        let mut network = Wifi { ssid: "Office".into(), secure: true, ..Default::default() };
        assert!(network.join(None).is_none());
        assert!(network.join(Some("")).is_none());
        assert!(matches!(network.join(Some("example-password")), Some(Join::Temporary(_))));
        network.secure = false;
        assert!(network.join(Some("example-password")).is_none());
        assert!(matches!(network.join(None), Some(Join::Open)));
    }

    #[test]
    fn wifi_can_only_save_the_requested_temporary_connection() {
        use super::*;
        let mut c = WLAN_CONNECTION_ATTRIBUTES { isState: wlan_interface_state_connected, wlanConnectionMode: wlan_connection_mode_temporary_profile, ..Default::default() };
        c.wlanAssociationAttributes.dot11Ssid.uSSIDLength = 3;
        c.wlanAssociationAttributes.dot11Ssid.ucSSID[..3].copy_from_slice(b"ABC");
        assert!(can_save(&c, "ABC"));
        assert!(!can_save(&c, "AB"));
        assert!(!can_save(&c, "XYZ"));
        c.isState = wlan_interface_state_disconnected;
        assert!(!can_save(&c, "ABC"));
        c.isState = wlan_interface_state_connected;
        c.wlanConnectionMode = wlan_connection_mode_profile;
        assert!(!can_save(&c, "ABC"));
    }

    #[test]
    fn names_cannot_break_the_profile() {
        let p = super::profile("a<b>&\"c", "p&<w");
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "");
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
    }

    #[test]
    fn bluetooth_changes_wait_for_the_selected_device() {
        let device = |address, connected| Bluetooth { address: Some(address), connected, name: "AirPods Pro".into(), ..Default::default() };
        for connect in [true, false] {
            let mut net = Net { bluetooth: Some(true), ..Net::default() };
            let action = BluetoothAction { address: 1, connect };
            net.devices = vec![device(1, !connect), device(2, !connect)];
            assert!(net.can_change(action));
            net.bluetooth_change = Some(BluetoothChange::Pending(action));
            net.devices = vec![device(1, !connect), device(2, connect)];
            net.reconcile_bluetooth(false);
            assert_eq!(net.bluetooth_change, Some(BluetoothChange::Pending(action)));
            assert!(!net.can_change(action));
            net.devices = vec![device(1, connect), device(2, connect)];
            net.reconcile_bluetooth(connect);
            if connect {
                assert_eq!(net.bluetooth_change, Some(BluetoothChange::Pending(action)));
                net.reconcile_bluetooth(false);
            }
            assert_eq!(net.bluetooth_change, None);
            assert!(!net.can_change(action));
        }
    }
}

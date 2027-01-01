use super::Bluetooth;
use std::mem::size_of;
use windows::core::*;
use windows::Devices::Bluetooth::GenericAttributeProfile::GattCommunicationStatus;
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::{IPropertyValue, IReference};
use windows::Win32::Devices::Bluetooth::{BluetoothFindFirstRadio, BluetoothFindNextRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS};
use windows::Win32::Foundation::{CloseHandle, ERROR_DEVICE_NOT_CONNECTED, ERROR_NOT_FOUND, HANDLE};
use windows::Win32::System::Ioctl::FILE_DEVICE_BLUETOOTH;
use windows::Win32::System::IO::DeviceIoControl;

use smooth_core::charge::{match_levels, Identity};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use windows::Devices::Enumeration::{DeviceWatcher, DeviceWatcherStatus};
use windows::Foundation::TypedEventHandler;
const AEP_CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");
const CONTAINER: &HSTRING = h!("System.Devices.ContainerId");
const BTH: &HSTRING = h!("System.Devices.DeviceInstanceId:~<\"BTH\"");
fn container(d: &DeviceInformation, key: &HSTRING) -> Option<u128> {
    let id = d.Properties().ok()?.Lookup(key).ok()?.cast::<IPropertyValue>().ok()?.GetGuid().ok()?.to_u128();
    (id != 0).then_some(id)
}
const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
const ADDRESS: &HSTRING = h!("System.Devices.Aep.DeviceAddress");
const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
// Windows SDK bthioctl.h: method buffered, any access, one BTH_ADDR as input.
const IOCTL_BTH_DISCONNECT_DEVICE: u32 = (FILE_DEVICE_BLUETOOTH << 16) | (3 << 2);

fn address(text: &str) -> Option<u64> {
    let hex = text.trim().replace([':', '-'], "");
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(&hex, 16).ok().filter(|a| *a != 0)
}

fn add_device(devices: &mut Vec<Bluetooth>, device: Bluetooth) {
    match devices.iter_mut().find(|d| device.address.is_some() && device.address == d.address) {
        Some(d) => {
            if device.connected && !d.connected {
                d.name = device.name;
                d.container = device.container;
            }
            d.connected |= device.connected;
        }
        None => devices.push(device),
    }
}

pub(super) fn paired(previous: &[Bluetooth], refresh_battery: bool) -> Result<Vec<Bluetooth>> {
    let classic = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let le = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
    let selector = HSTRING::from(format!("({classic}) OR ({le})"));
    let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), ADDRESS.clone(), AEP_CONTAINER.clone()].into();
    let devices = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&selector, &props, DeviceInformationKind::AssociationEndpoint)?.join()?;
    let mut out = vec![];
    for d in devices {
        let name = d.Name()?.to_string();
        if name.is_empty() {
            continue;
        }
        let props = d.Properties()?;
        let connected = props.Lookup(CONNECTED).and_then(|v| v.cast::<IPropertyValue>()?.GetBoolean()).unwrap_or(false);
        let address = props.Lookup(ADDRESS).and_then(|v| v.cast::<IPropertyValue>()?.GetString()).ok().and_then(|s| address(&s.to_string()));
        add_device(&mut out, Bluetooth { name, address, connected, container: container(&d, AEP_CONTAINER), ..Default::default() });
    }
    // A duplicate or missing name must not turn every half-second scan into a battery read.
    let newly_connected = out.iter().any(|d| {
        d.connected
            && !previous
                .iter()
                .any(|old| old.connected && old.address == d.address && old.container == d.container && (d.address.is_some() || d.container.is_some() || d.name.eq_ignore_ascii_case(&old.name)))
    });
    if (refresh_battery || newly_connected) && out.iter().any(|d| d.connected) {
        let readings = battery_levels().unwrap_or_default();
        let devices: Vec<_> = out.iter().map(|d| Identity { name: &d.name, container: d.container }).collect();
        let values: Vec<_> = readings.iter().map(|(name, id, level)| (Identity { name, container: *id }, *level)).collect();
        let levels = match_levels(&devices, &values);
        for (d, v) in out.iter_mut().zip(levels) {
            if let Some((level, reliable)) = v.filter(|_| d.connected) {
                d.battery = Some(level);
                d.confirmed = reliable;
            }
        }
    } else {
        for i in 0..out.len() {
            if let Some(old) = cached(&out[i], &out, previous) {
                out[i].battery = old.battery;
                out[i].confirmed = old.confirmed;
            }
        }
    }
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase(), d.address));
    Ok(out)
}

/// No cross-device reuse on a cache hit, including an unconfirmed name match.
/// Count disconnected names too, just as on the original fresh reading.
fn cached<'a>(d: &Bluetooth, current: &[Bluetooth], previous: &'a [Bluetooth]) -> Option<&'a Bluetooth> {
    if !d.connected {
        return None;
    }
    let same = |other: &&Bluetooth| {
        if let Some(id) = d.container {
            return other.container == Some(id);
        }
        if let Some(addr) = d.address {
            return other.address == Some(addr);
        }
        !d.name.is_empty() && d.name.eq_ignore_ascii_case(&other.name)
    };
    if current.iter().filter(same).count() != 1 {
        return None;
    }
    let mut candidates = previous.iter().filter(same);
    let old = candidates.next()?;
    if candidates.next().is_some() || !old.connected || d.container != old.container || d.address != old.address {
        return None;
    }
    if !old.confirmed && (d.name != old.name || current.iter().filter(|v| v.name.eq_ignore_ascii_case(&d.name)).count() != 1) {
        return None;
    }
    Some(old)
}

fn battery_levels() -> Result<Vec<(String, Option<u128>, u8)>> {
    let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone(), CONTAINER.clone()].into();
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
    Ok(all
        .into_iter()
        .filter_map(|d| {
            let level = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<IReference<u8>>().ok()?.Value().ok()?;
            Some((d.Name().ok()?.to_string(), container(&d, CONTAINER), level))
        })
        .collect())
}

// An uncached request asks Windows to contact the remote device. Opening a
// device object alone can just return cached information. Prefer Classic on
// dual-mode headsets so a BLE companion link doesn't stand in for audio.
pub(super) fn connect(address: u64) -> Result<Option<BluetoothLEDevice>> {
    if let Ok(device) = BluetoothDevice::FromBluetoothAddressAsync(address).and_then(|op| op.join()) {
        if device.DeviceInformation()?.Pairing()?.IsPaired()? {
            device.GetRfcommServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
            return Ok(None);
        }
    }
    let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)?.join()?;
    if !device.DeviceInformation()?.Pairing()?.IsPaired()? {
        return Err(Error::from_hresult(ERROR_NOT_FOUND.to_hresult()));
    }
    let services = device.GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
    if services.Status()? != GattCommunicationStatus::Success {
        return Err(Error::from_hresult(ERROR_DEVICE_NOT_CONNECTED.to_hresult()));
    }
    // Dropping the last handle can immediately release a GATT connection.
    Ok(Some(device))
}

pub(super) fn disconnect(address: u64) -> Result<()> {
    let params = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
    let mut radio = HANDLE::default();
    unsafe {
        let search = BluetoothFindFirstRadio(&params, &mut radio)?;
        let result = loop {
            let mut bytes = 0;
            let result = DeviceIoControl(radio, IOCTL_BTH_DISCONNECT_DEVICE, Some((&address as *const u64).cast()), size_of::<u64>() as u32, None, 0, Some(&mut bytes), None);
            let _ = CloseHandle(radio);
            if result.is_ok() || BluetoothFindNextRadio(search, &mut radio).is_err() {
                break result;
            }
        };
        let _ = BluetoothFindRadioClose(search);
        result
    }
}

/// Watch properties, never poll in the background. Ignore enumeration events.
pub(super) struct Changes(DeviceWatcher, i64, i64, i64);
impl Changes {
    pub(super) fn new(tx: std::sync::mpsc::Sender<super::Cmd>, queued: Arc<AtomicBool>) -> Result<Self> {
        let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone(), h!("System.Devices.Connected").clone()].into();
        let w = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(BTH, &props, DeviceInformationKind::Device)?;
        let notify = move |w: windows::core::Ref<'_, DeviceWatcher>| {
            if w.as_ref().and_then(|w| w.Status().ok()) == Some(DeviceWatcherStatus::EnumerationCompleted) && !queued.swap(true, Ordering::Relaxed) {
                let _ = tx.send(super::Cmd::ChargeEvent);
            }
            Ok(())
        };
        let add = notify.clone();
        let remove = notify.clone();
        let a = w.Added(&TypedEventHandler::new(move |w, _| add(w)))?;
        let b = w.Removed(&TypedEventHandler::new(move |w, _| remove(w)))?;
        let c = w.Updated(&TypedEventHandler::new(move |w, _| notify(w)))?;
        let guard = Self(w, a, b, c);
        guard.0.Start()?;
        Ok(guard)
    }
}
impl Drop for Changes {
    fn drop(&mut self) {
        let _ = self.0.Stop();
        let _ = self.0.RemoveAdded(self.1);
        let _ = self.0.RemoveRemoved(self.2);
        let _ = self.0.RemoveUpdated(self.3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Uses a local Windows DeviceWatcher, no connection or power changes"]
    fn device_charge_watcher_lifecycle() {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        let (tx, _) = std::sync::mpsc::channel();
        for _ in 0..50 {
            let guard = Changes::new(tx.clone(), Arc::new(AtomicBool::new(false))).unwrap();
            let watcher = guard.0.clone();
            drop(guard);
            assert!(matches!(watcher.Status().unwrap(), DeviceWatcherStatus::Stopping | DeviceWatcherStatus::Stopped));
        }
    }

    #[test]
    fn device_charge_cache_respects_reconnect_and_ambiguity() {
        let a = Bluetooth { name: "Fixture".into(), connected: true, battery: Some(0), ..Default::default() };
        let mut b = a.clone();
        let previous = std::slice::from_ref(&a);
        assert_eq!(cached(&a, previous, previous).unwrap().battery, Some(0));
        b.connected = false;
        assert!(cached(&a, &[a.clone(), b.clone()], previous).is_none());
        assert!(cached(&a, previous, std::slice::from_ref(&b)).is_none());
        b.connected = true;
        b.address = Some(7);
        assert!(cached(&b, std::slice::from_ref(&b), previous).is_none());
    }

    #[test]
    fn same_name_does_not_merge_two_devices() {
        let first = address("01:23:45:67:89:AB");
        let second = address("01-23-45-67-89-AC");
        assert_eq!(first, Some(0x0123_4567_89AB));
        assert_eq!(second, Some(0x0123_4567_89AC));
        assert!(address("00:00:00:00:00:00").is_none());
        assert!(address("01:23:45").is_none());
        let mut devices = vec![];
        for (address, connected) in [(first, false), (second, true), (first, true)] {
            add_device(&mut devices, Bluetooth { name: "AirPods Pro".into(), address, connected, ..Default::default() });
        }
        assert_eq!(devices.len(), 2);
        assert!(devices.iter().all(|d| d.connected));
        assert_eq!((devices[0].address, devices[1].address), (first, second));
    }
}

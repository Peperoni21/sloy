use super::Bluetooth;
use std::mem::size_of;
use windows::core::*;
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::{IPropertyValue, IReference};
use windows::Win32::Devices::Bluetooth::{BluetoothFindFirstRadio, BluetoothFindNextRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Ioctl::FILE_DEVICE_BLUETOOTH;
use windows::Win32::System::IO::DeviceIoControl;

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
            }
            d.connected |= device.connected;
        }
        None => devices.push(device),
    }
}

pub(super) fn paired() -> Result<Vec<Bluetooth>> {
    let classic = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let le = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
    let selector = HSTRING::from(format!("({classic}) OR ({le})"));
    let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), ADDRESS.clone()].into();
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
        add_device(&mut out, Bluetooth { name, address, connected, battery: None });
    }
    if out.iter().any(|d| d.connected) {
        for (name, level) in battery_levels().unwrap_or_default() {
            // Some drivers expose the battery only on a device with a similar name.
            let mut matching = out.iter_mut().filter(|d| d.connected && name.starts_with(&d.name));
            if let (Some(d), None) = (matching.next(), matching.next()) {
                d.battery = Some(level.min(100));
            }
        }
    }
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase(), d.address));
    Ok(out)
}

fn battery_levels() -> Result<Vec<(String, u8)>> {
    let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone()].into();
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
    Ok(all
        .into_iter()
        .filter_map(|d| {
            let level = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<IReference<u8>>().ok()?.Value().ok()?;
            Some((d.Name().ok()?.to_string(), level))
        })
        .collect())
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

#[cfg(test)]
mod tests {
    use super::*;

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
            add_device(&mut devices, Bluetooth { name: "AirPods Pro".into(), address, connected, battery: None });
        }
        assert_eq!(devices.len(), 2);
        assert!(devices.iter().all(|d| d.connected));
        assert_eq!((devices[0].address, devices[1].address), (first, second));
    }
}

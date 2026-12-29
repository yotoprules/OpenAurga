//! Bluetooth through what Windows brings for it since version 10.

use openaurga_text::{mark, t, tf};
use super::{End, Found};
use openaurga_client::manage::{is_command_characteristic, Advert, Pieces, BLUETOOTH_COMPANY};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Result as WinResult, RuntimeType};
use windows::Devices::Bluetooth::Advertisement::*;
use windows::Devices::Bluetooth::GenericAttributeProfile::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Radios::RadioState;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows_future::{AsyncStatus, IAsyncOperation};

const STEP: Duration = Duration::from_secs(10);
const OLD: &str = mark("This version of Windows doesn't offer Bluetooth to programs.");

/// Lets this thread use these parts of Windows. Harmless if it was done before.
fn begin() {
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}

/// Waits for something that Windows does in the background.
fn wait<T: RuntimeType + 'static>(op: WinResult<IAsyncOperation<T>>, time: Duration) -> Result<T, String> {
    let text = |e: windows::core::Error| e.message().to_string();
    let op = op.map_err(text)?;
    let end = Instant::now() + time;
    while op.Status().map_err(text)? == AsyncStatus::Started {
        if Instant::now() > end {
            let _ = op.Cancel();
            return Err(t("it took too long").into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    op.GetResults().map_err(text)
}

fn bytes(b: &IBuffer) -> WinResult<Vec<u8>> {
    let mut data = vec![0; b.Length()? as usize];
    DataReader::FromBuffer(b)?.ReadBytes(&mut data)?;
    Ok(data)
}

#[derive(Default)]
struct Heard {
    devices: HashMap<String, Found>,
    /// Names come in broadcasts of their own.
    names: HashMap<String, String>,
}

fn hear(e: &BluetoothLEAdvertisementReceivedEventArgs, heard: &Mutex<Heard>) -> WinResult<()> {
    // Older versions of Windows don't tell the kind of address.
    let kind = e.BluetoothAddressType().map_or(String::new(), |t| t.0.to_string());
    let address = format!("{:012x}/{kind}", e.BluetoothAddress()?);
    let says = e.Advertisement()?;
    let mut heard = heard.lock().unwrap();
    let name = says.LocalName()?.to_string();
    if !name.is_empty() {
        heard.names.insert(address.clone(), name);
    }
    for m in says.ManufacturerData()? {
        if m.CompanyId()? == BLUETOOTH_COMPANY {
            if let Some(advert) = Advert::parse(&bytes(&m.Data()?)?) {
                let found = Found { advert, name: String::new(), address: address.clone(), signal: e.RawSignalStrengthInDBm()? };
                heard.devices.insert(address.clone(), found);
            }
        }
    }
    Ok(())
}

pub fn search(end: &End, report: &mut dyn FnMut(Vec<Found>)) -> Result<(), String> {
    begin();
    let adapter = BluetoothAdapter::GetDefaultAsync();
    if adapter.is_err() {
        return Err(t(OLD).into());
    }
    let adapter = wait(adapter, STEP).map_err(|_| t("This computer has no Bluetooth adapter."))?;
    if adapter.IsLowEnergySupported() == Ok(false) {
        return Err(t("This computer's Bluetooth adapter is too old for the AURGA. It needs Bluetooth 4 or newer.").into());
    }
    if wait(adapter.GetRadioAsync(), STEP).is_ok_and(|r| r.State().is_ok_and(|s| s != RadioState::On)) {
        return Err(t("Bluetooth is turned off.").into());
    }
    let heard = Arc::new(Mutex::new(Heard::default()));
    let started = || -> WinResult<_> {
        let watcher = BluetoothLEAdvertisementWatcher::new()?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
        let heard = heard.clone();
        let token = watcher.Received(&TypedEventHandler::new(move |_, e: windows::core::Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            e.as_ref().map_or(Ok(()), |e| hear(e, &heard))
        }))?;
        watcher.Start()?;
        Ok((watcher, token))
    };
    let (watcher, token) = started().map_err(|e| tf!("The Bluetooth search didn't start: {reason}.", reason = e.message().trim_end_matches('.')))?;
    let mut over = Ok(());
    while !end.within(Duration::from_millis(500)) {
        if watcher.Status() == Ok(BluetoothLEAdvertisementWatcherStatus::Aborted) {
            over = Err(t("The Bluetooth search stopped. Check that Bluetooth is turned on.").into());
            break;
        }
        let heard = heard.lock().unwrap();
        let named = |f: &Found| Found { name: heard.names.get(&f.address).cloned().unwrap_or_default(), ..f.clone() };
        report(heard.devices.values().map(named).collect());
    }
    let _ = watcher.RemoveReceived(token);
    let _ = watcher.Stop();
    over
}

pub struct Connection {
    device: BluetoothLEDevice,
    /// Held because Windows keeps the connection for as long as any of them is open.
    services: Vec<GattDeviceService>,
    characteristic: Option<GattCharacteristic>,
    token: i64,
    heard: Receiver<Vec<u8>>,
}

impl Connection {
    pub fn open(address: &str) -> Result<Self, String> {
        begin();
        let failed = |e: String| tf!("the Bluetooth connection failed: {reason}", reason = e.trim_end_matches('.'));
        let (number, kind) = address.split_once('/').unwrap_or((address, ""));
        let number = u64::from_str_radix(number, 16).map_err(|_| t("the device's address isn't valid"))?;
        let device = match kind.parse() {
            Ok(k) => BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(number, BluetoothAddressType(k)),
            Err(_) => BluetoothLEDevice::FromBluetoothAddressAsync(number),
        };
        let device = wait(device, STEP).map_err(failed)?;
        let (tell, heard) = channel();
        // From here on, dropping it closes everything again.
        let mut c = Self { device, services: Vec::new(), characteristic: None, token: 0, heard };
        // Asking for the services is what connects. The first try often fails.
        let mut problem = String::new();
        for _ in 0..3 {
            match c.find() {
                Ok(true) => break,
                Ok(false) => return Err(t("the device doesn't offer its settings over Bluetooth").into()),
                Err(e) => problem = e,
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let Some(chosen) = &c.characteristic else { return Err(failed(problem)) };
        let handler = TypedEventHandler::new(move |_, e: windows::core::Ref<GattValueChangedEventArgs>| {
            if let Some(e) = e.as_ref() {
                let _ = tell.send(bytes(&e.CharacteristicValue()?)?);
            }
            Ok(())
        });
        c.token = chosen.ValueChanged(&handler).map_err(|e| failed(e.message()))?;
        // The official app skips this step, so the device may send its answers even if it fails.
        let on = GattClientCharacteristicConfigurationDescriptorValue::Notify;
        let _ = wait(chosen.WriteClientCharacteristicConfigurationDescriptorAsync(on), STEP);
        Ok(c)
    }

    /// Looks for the characteristic. Returns false if the device doesn't have it.
    fn find(&mut self) -> Result<bool, String> {
        let text = |e: windows::core::Error| e.message().to_string();
        let status = |s: WinResult<GattCommunicationStatus>| match s {
            Ok(GattCommunicationStatus::Success) => Ok(()),
            Ok(GattCommunicationStatus::Unreachable) => Err(t("it can't be reached").to_string()),
            Ok(s) => Err(tf!("error {n}", n = s.0)),
            Err(e) => Err(text(e)),
        };
        let fresh = BluetoothCacheMode::Uncached;
        let r = wait(self.device.GetGattServicesWithCacheModeAsync(fresh), STEP * 2)?;
        status(r.Status())?;
        self.services = r.Services().map_err(text)?.into_iter().collect();
        for s in &self.services {
            // Windows keeps some standard services to itself.
            let Ok(r) = wait(s.GetCharacteristicsWithCacheModeAsync(fresh), STEP) else { continue };
            if status(r.Status()).is_err() {
                continue;
            }
            for c in r.Characteristics().map_err(text)? {
                let uuid = format!("{:?}", c.Uuid().map_err(text)?);
                let kind = c.CharacteristicProperties().map_err(text)?;
                if is_command_characteristic(&uuid) && kind.contains(GattCharacteristicProperties::Notify) {
                    self.characteristic = Some(c);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

impl Pieces for Connection {
    fn write(&mut self, piece: &[u8]) -> Result<(), String> {
        let lost = |e: String| tf!("the Bluetooth connection was lost ({reason})", reason = e.trim_end_matches('.'));
        let c = self.characteristic.as_ref().ok_or(t("the Bluetooth connection was lost"))?;
        let buffer = || -> WinResult<IBuffer> {
            let w = DataWriter::new()?;
            w.WriteBytes(piece)?;
            w.DetachBuffer()
        };
        let buffer = buffer().map_err(|e| e.message().to_string())?;
        match wait(c.WriteValueWithOptionAsync(&buffer, GattWriteOption::WriteWithResponse), STEP).map_err(lost)? {
            GattCommunicationStatus::Success => Ok(()),
            s => Err(lost(tf!("error {n}", n = s.0))),
        }
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        match self.heard.recv_timeout(wait) {
            Ok(p) => Ok(Some(p)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(t("the Bluetooth connection was lost").into()),
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(c) = self.characteristic.take() {
            let _ = c.RemoveValueChanged(self.token);
        }
        for s in &self.services {
            let _ = s.Close();
        }
        let _ = self.device.Close();
    }
}

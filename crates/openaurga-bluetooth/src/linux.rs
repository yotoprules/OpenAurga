//! Bluetooth through BlueZ, the service that Linux desktops use for it.

use openaurga_text::{mark, t, tf};
use super::{End, Found};
use openaurga_client::manage::{is_command_characteristic, Advert, Pieces, BLUETOOTH_COMPANY};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};
use zbus::blocking::{connection::Builder, Connection as Bus, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};
use zbus::MatchRule;

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";
const MISSING: &str = mark("This computer's Bluetooth service isn't running.");

type Properties = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

fn bus() -> Result<Bus, String> {
    let bus = Builder::system().and_then(|b| b.method_timeout(Duration::from_secs(20)).build());
    bus.map_err(|_| t(MISSING).into())
}

fn call<B: serde::Serialize + DynamicType>(bus: &Bus, path: &str, interface: &str, method: &str, body: &B) -> zbus::Result<zbus::Message> {
    bus.call_method(Some(BLUEZ), path, Some(interface), method, body)
}

fn objects(bus: &Bus) -> Result<Objects, String> {
    let answer = call(bus, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", &()).map_err(|_| t(MISSING))?;
    answer.body().deserialize().map_err(|e| e.to_string())
}

fn get<'a, T: TryFrom<&'a Value<'a>>>(p: &'a Properties, name: &str) -> Option<T> {
    p.get(name).and_then(|v| T::try_from(&**v).ok())
}

/// What BlueZ says, without its error's technical name.
fn reason(e: zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(name, text, _) => text.filter(|t| !t.is_empty()).unwrap_or(name.to_string()),
        e => e.to_string(),
    }
}

pub fn search(end: &End, report: &mut dyn FnMut(Vec<Found>)) -> Result<(), String> {
    let bus = bus()?;
    let all = objects(&bus)?;
    let adapters: Vec<_> = all.iter().filter_map(|(path, i)| Some((path, i.get(ADAPTER)?))).collect();
    if adapters.is_empty() {
        return Err(t("This computer has no Bluetooth adapter.").into());
    }
    let on: Vec<_> = adapters.iter().filter(|(_, p)| get(p, "Powered") == Some(true)).map(|(path, _)| path.as_str()).collect();
    if on.is_empty() {
        return Err(t("Bluetooth is turned off.").into());
    }
    let mut problem = None;
    let mut going = 0;
    for a in &on {
        let filter = HashMap::from([("Transport", Value::from("le"))]);
        let _ = call(&bus, a, ADAPTER, "SetDiscoveryFilter", &(filter,));
        match call(&bus, a, ADAPTER, "StartDiscovery", &()) {
            Err(e) if !e.to_string().contains("InProgress") => problem = Some(reason(e)),
            _ => going += 1,
        }
    }
    if let Some(p) = problem.filter(|_| going == 0) {
        return Err(tf!("The Bluetooth search didn't start: {reason}.", reason = p));
    }
    // The search ends with the connection to the bus at the latest.
    while !end.within(Duration::from_millis(700)) {
        report(objects(&bus)?.iter().filter_map(|(path, i)| found(path, i.get(DEVICE)?)).collect());
    }
    for a in &on {
        let _ = call(&bus, a, ADAPTER, "StopDiscovery", &());
    }
    Ok(())
}

fn found(path: &OwnedObjectPath, p: &Properties) -> Option<Found> {
    // Devices known from earlier only have a signal once they are heard again.
    let signal: i16 = get(p, "RSSI")?;
    let Value::Dict(data) = &**p.get("ManufacturerData")? else { return None };
    let data: HashMap<u16, Value> = data.try_clone().ok()?.try_into().ok()?;
    let data = data.get(&BLUETOOTH_COMPANY).and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok())?;
    let name = get::<&str>(p, "Name").unwrap_or_default().to_string();
    Some(Found { advert: Advert::parse(&data)?, name, address: path.to_string(), signal })
}

pub struct Connection {
    bus: Bus,
    device: String,
    characteristic: String,
    heard: Receiver<Vec<u8>>,
}

impl Connection {
    pub fn open(address: &str) -> Result<Self, String> {
        let bus = bus()?;
        // Ends the connection to the device again if anything below fails.
        let (tell, heard) = channel();
        let mut c = Self { bus, device: address.into(), characteristic: String::new(), heard };
        let connect = |c: &Self| call(&c.bus, address, DEVICE, "Connect", &());
        // The first try often fails when the radio has just searched.
        let mut tries = connect(&c);
        for _ in 0..2 {
            if tries.is_err() {
                sleep(Duration::from_millis(700));
                tries = connect(&c);
            }
        }
        tries.map_err(|e| tf!("the Bluetooth connection failed: {reason}", reason = reason(e)))?;
        let end = Instant::now() + Duration::from_secs(12);
        c.characteristic = loop {
            let all = objects(&c.bus)?;
            let ready = all.iter().any(|(p, i)| p.as_str() == address && i.get(DEVICE).and_then(|d| get(d, "ServicesResolved")) == Some(true));
            let fits = |p: &Properties| {
                let flags = p.get("Flags").and_then(|f| Vec::<String>::try_from(f.try_clone().ok()?).ok()).unwrap_or_default();
                get::<&str>(p, "UUID").is_some_and(is_command_characteristic) && flags.iter().any(|f| f == "notify")
            };
            let mut own = all.iter().filter(|(p, _)| p.as_str().starts_with(&format!("{address}/")));
            if let Some((path, _)) = own.find(|(_, i)| ready && i.get(CHARACTERISTIC).is_some_and(fits)) {
                break path.to_string();
            }
            if ready || Instant::now() > end {
                return Err(t("the device doesn't offer its settings over Bluetooth").into());
            }
            sleep(Duration::from_millis(200));
        };
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)
            .and_then(|r| r.path(c.characteristic.clone()))
            .and_then(|r| r.interface("org.freedesktop.DBus.Properties"))
            .and_then(|r| r.member("PropertiesChanged"))
            .map_err(|e| e.to_string())?
            .build();
        let signals = MessageIterator::for_match_rule(rule, &c.bus, Some(256)).map_err(|e| e.to_string())?;
        spawn(move || {
            for m in signals.map_while(Result::ok) {
                let body = m.body();
                let Ok((_, changed, _)) = body.deserialize::<(String, Properties, Vec<String>)>() else { continue };
                let Some(value) = changed.get("Value").and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok()) else { continue };
                if tell.send(value).is_err() {
                    break;
                }
            }
        });
        call(&c.bus, &c.characteristic, CHARACTERISTIC, "StartNotify", &())
            .map_err(|e| tf!("the device doesn't send answers over Bluetooth ({reason})", reason = reason(e)))?;
        Ok(c)
    }
}

impl Pieces for Connection {
    fn write(&mut self, piece: &[u8]) -> Result<(), String> {
        let how = HashMap::from([("type", Value::from("request"))]);
        call(&self.bus, &self.characteristic, CHARACTERISTIC, "WriteValue", &(piece, how))
            .map_err(|e| tf!("the Bluetooth connection was lost ({reason})", reason = reason(e)))?;
        Ok(())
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
        let _ = call(&self.bus, &self.device, DEVICE, "Disconnect", &());
        // This also ends the thread that listens.
        let _ = self.bus.clone().close();
    }
}

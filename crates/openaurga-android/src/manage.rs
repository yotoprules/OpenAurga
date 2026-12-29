//! The AURGA's own settings, for `Management.kt`. Everything travels as lists of texts.

use openaurga_text::{mark, t};
use jni::objects::{JByteArray, JObject, JValue};
use jni::JNIEnv;
use openaurga_client::firmware::{self, Failure, Step};
use openaurga_client::manage::*;
use std::cell::RefCell;
use std::net::IpAddr;
use std::time::Duration;

/// A Bluetooth connection that the Kotlin side holds, an object with the interface `Native.Link`.
pub struct Link<'a, 'b> {
    pub env: JNIEnv<'a>,
    pub object: &'b JObject<'a>,
}

const LOST: &str = mark("the Bluetooth connection was lost");

/// Without this, the next call into Kotlin would end the program.
fn clear<T>(env: &mut JNIEnv, r: jni::errors::Result<T>) -> Option<T> {
    if r.is_err() {
        let _ = env.exception_clear();
    }
    r.ok()
}

fn text(env: &mut JNIEnv, o: JObject) -> Option<String> {
    if o.is_null() { None } else { env.get_string(&o.into()).map(Into::into).ok() }
}

impl Pieces for Link<'_, '_> {
    fn write(&mut self, piece: &[u8]) -> Result<(), String> {
        // Objects in here are only needed for a moment, but an answer can take hundreds of calls.
        let object = self.object;
        let r = self.env.with_local_frame(8, |env| -> jni::errors::Result<Option<String>> {
            let data = env.byte_array_from_slice(piece)?;
            let problem = env.call_method(object, "write", "([B)Ljava/lang/String;", &[(&data).into()])?.l()?;
            Ok(text(env, problem))
        });
        match clear(&mut self.env, r) {
            Some(None) => Ok(()),
            Some(Some(problem)) => Err(problem),
            None => Err(t(LOST).into()),
        }
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let object = self.object;
        let r = self.env.with_local_frame(8, |env| -> jni::errors::Result<Option<Vec<u8>>> {
            let data = env.call_method(object, "next", "(I)[B", &[JValue::Int(wait.as_millis() as i32)])?.l()?;
            if data.is_null() { Ok(None) } else { env.convert_byte_array(JByteArray::from(data)).map(Some) }
        });
        clear(&mut self.env, r).ok_or_else(|| t(LOST).into())
    }
}

const SETTINGS: usize = 8;

pub fn settings(t: &[String]) -> Option<Settings> {
    let [name, passcode, hotspot_password, country, channel, auto_off, wake_mac, wake_port] = t.first_chunk::<SETTINGS>()?.clone();
    Some(Settings {
        name,
        passcode,
        hotspot_password,
        country,
        channel: channel.parse().ok()?,
        hotspot_auto_off: auto_off == "1",
        wake_mac,
        wake_port: wake_port.parse().ok()?,
    })
}

pub fn operation(t: &[String]) -> Option<Op> {
    let (name, rest) = t.split_first()?;
    let at = |i: usize| rest.get(i).cloned().unwrap_or_default();
    Some(match name.as_str() {
        "load" => Op::Load,
        "save" => Op::Save { before: settings(rest)?, after: settings(rest.get(SETTINGS..)?)? },
        "networks" => Op::Networks,
        "join" => {
            let address = FixedAddress { ip: at(3), mask: at(4), gateway: at(5), dns: at(6) };
            Op::Join(Join { name: at(0), station: at(1), password: at(2), address: (rest.len() > 3).then_some(address) })
        }
        "forget" => Op::Forget { name: at(0), station: at(1) },
        "usb" => Op::UsbSpeed(at(0).parse().ok()?),
        "wireguard" => Op::WireGuard(at(0)),
        "restart" => Op::Restart,
        "reset" => Op::FactoryReset,
        _ => return None,
    })
}

fn yes(b: bool) -> String {
    u8::from(b).to_string()
}

/// What happened, the passcode that counts from now on, and what the operation returned.
pub fn answer(r: Result<Outcome, Problem>, passcode: String) -> Vec<String> {
    let (word, mut data) = match r {
        Ok(Outcome::Info(i)) => {
            let abilities = [i.has_wake(), i.has_fixed_address(), i.has_hotspot_auto_off(), i.has_usb_speed(), i.has_maintenance()];
            let abilities = abilities.map(yes).concat();
            let on = yes(i.on_network());
            let usb = i.usb_speed.map(|s| s.to_string()).unwrap_or_default();
            let s = i.settings;
            let mut all = vec![s.name, s.passcode, s.hotspot_password, s.country, s.channel.to_string(), yes(s.hotspot_auto_off)];
            all.extend([s.wake_mac, s.wake_port.to_string(), i.id, i.build.to_string(), i.network, i.station, i.ip]);
            all.extend([on, usb, yes(i.wireguard), abilities]);
            ("info", all)
        }
        Ok(Outcome::Networks(n)) => {
            let one = |n: Network| [n.name, n.station, yes(n.secured), n.signal.to_string(), n.channel.to_string()];
            ("networks", n.into_iter().flat_map(one).collect())
        }
        Ok(Outcome::Joined(ip)) => ("joined", vec![ip.unwrap_or_default()]),
        Ok(Outcome::Away) => ("away", Vec::new()),
        Err(Problem::Passcode) => ("passcode", Vec::new()),
        Err(Problem::Other(e)) => ("problem", vec![e]),
    };
    let mut all = vec![word.to_string(), passcode];
    all.append(&mut data);
    all
}

/// Installs the newest firmware. `source` is an object with the interface `Native.Firmware`.
pub fn update<'a>(env: &mut JNIEnv<'a>, ip: IpAddr, passcode: &str, source: &JObject<'a>) -> [String; 2] {
    // Both functions below call into Kotlin, but never at the same time.
    let env = RefCell::new(env);
    let fetch = |host: &str, path: &str, _: &mut dyn FnMut(u8)| -> Result<Vec<u8>, String> {
        let mut env = env.borrow_mut();
        let r = env.with_local_frame(8, |env| -> jni::errors::Result<Option<Vec<u8>>> {
            let (host, path) = (env.new_string(host)?, env.new_string(path)?);
            let data = env.call_method(source, "fetch", "(Ljava/lang/String;Ljava/lang/String;)[B", &[(&host).into(), (&path).into()])?.l()?;
            if data.is_null() { Ok(None) } else { env.convert_byte_array(JByteArray::from(data)).map(Some) }
        });
        clear(&mut env, r).flatten().ok_or_else(|| t("AURGA's website didn't answer").into())
    };
    let mut step = |s: Step| {
        let (kind, percent) = match s {
            Step::Downloading(p) => (0, p),
            Step::Sending(p) => (1, p),
            Step::Installing(p) => (2, p),
        };
        let mut env = env.borrow_mut();
        let r = env.call_method(source, "step", "(II)V", &[JValue::Int(kind), JValue::Int(percent.into())]);
        clear(&mut env, r);
    };
    match firmware::update(ip, passcode, &fetch, &mut step) {
        Ok(build) => ["done".into(), build.to_string()],
        Err(Failure::Before(Problem::Passcode)) => ["before".into(), t("the passcode wasn't accepted").into()],
        Err(Failure::Before(Problem::Other(e))) => ["before".into(), e.trim_end_matches(['.', '。', '।']).into()],
        Err(Failure::Unclear(e)) => ["unclear".into(), e],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_to_kotlin_and_back() {
        let s = Settings { name: "A".into(), passcode: "code".into(), country: "GB".into(), channel: 36, wake_port: 9, ..Default::default() };
        let info = Info { settings: s.clone(), version: "5.0".into(), ..Default::default() };
        let t = answer(Ok(Outcome::Info(info)), "code".into());
        assert_eq!((&*t[0], &*t[1], t.len()), ("info", "code", 19));
        assert_eq!(t[18], "11000");
        assert!(settings(&t[2..]) == Some(s.clone()));
        let save: Vec<String> = [vec!["save".to_string()], t[2..10].to_vec(), t[2..10].to_vec()].concat();
        assert!(operation(&save) == Some(Op::Save { before: s.clone(), after: s }));
        assert!(operation(&save[..12]).is_none() && operation(&[]).is_none());
        let join = ["join", "n", "s", "p"].map(String::from);
        assert!(matches!(operation(&join), Some(Op::Join(Join { address: None, .. }))));
    }
}

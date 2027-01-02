//! The AURGA's own settings as lists of texts, which is how the apps pass them around.

use openaurga_client::firmware::{Failure, Step};
use openaurga_client::manage::*;
use openaurga_text::t;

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

/// What came of installing firmware: "done", "before" or "unclear", and the build or a reason.
pub fn installed(r: Result<u64, Failure>) -> [String; 2] {
    match r {
        Ok(build) => ["done".into(), build.to_string()],
        Err(Failure::Before(Problem::Passcode)) => ["before".into(), t("the passcode wasn't accepted").into()],
        Err(Failure::Before(Problem::Other(e))) => ["before".into(), e.trim_end_matches(['.', '。', '।']).into()],
        Err(Failure::Unclear(e)) => ["unclear".into(), e],
    }
}

/// How far that is, as a number for the kind of step, and percent.
pub fn progress(s: Step) -> (i32, i32) {
    match s {
        Step::Downloading(p) => (0, p.into()),
        Step::Sending(p) => (1, p.into()),
        Step::Installing(p) => (2, p.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_to_the_app_and_back() {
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

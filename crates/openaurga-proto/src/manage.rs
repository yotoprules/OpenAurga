//! The text commands that read and change the AURGA's own settings, over the network or Bluetooth.
//!
//! Every command carries the passcode, encrypted with a fresh nonce. Names and passwords are sent as
//! hexadecimal, so nothing typed by the user can break out of its quotes.

use openaurga_text::{t, tf};
use crate::discovery::Reply;
use crate::passcode;
use md5::{Digest, Md5};
use std::fmt;

/// The TCP port that takes these commands, one on each connection.
pub const MANAGE_PORT: u16 = 32465;

pub const MIN_PASSCODE: usize = 4;
pub const MIN_WIFI_PASSWORD: usize = 8;
pub const MAX_HOTSPOT_PASSWORD: usize = 32;
/// Wi-Fi itself allows no more.
pub const MAX_WIFI_PASSWORD: usize = 64;
pub const MAX_NAME: usize = 32;
/// Stands for any station with the network's name.
const ANY_STATION: &str = "00:00:00:00:00:00";

/// Which way a passcode travels changes how the nonce becomes the key.
#[derive(Clone, Copy)]
enum Use {
    /// The current passcode, with every command.
    Login,
    /// The current passcode, in the answer to [`get_info`].
    Answer,
    /// A new passcode.
    Change,
}

fn encrypt(data: &mut [u8], nonce: &[u8; 16], u: Use) {
    let mut key = *nonce;
    let (swaps, inverted) = match u {
        Use::Login => ([(0, 4), (7, 9)], 11),
        Use::Answer => ([(0, 4), (7, 9)], 6),
        Use::Change => ([(7, 10), (2, 5)], 3),
    };
    for (a, b) in swaps {
        key.swap(a, b);
    }
    key[inverted] = !key[inverted];
    passcode::apply(&key, data);
}

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    s.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

/// The part of every command that proves the passcode.
fn login(passcode: &str, nonce: &[u8; 16]) -> String {
    let mut data = passcode.as_bytes().to_vec();
    encrypt(&mut data, nonce, Use::Login);
    format!("key=\"{}{}\"", to_hex(nonce), to_hex(&data))
}

/// What the user can change on one page. The device takes all of it at once.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Settings {
    /// Also the name of its hotspot.
    pub name: String,
    pub passcode: String,
    pub hotspot_password: String,
    pub country: String,
    pub channel: u32,
    /// Turns the hotspot off while the device is on another Wi-Fi network.
    pub hotspot_auto_off: bool,
    /// The computer that the device wakes. Empty for none.
    pub wake_mac: String,
    /// 0 for the usual one.
    pub wake_port: u16,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Info {
    pub id: String,
    pub version: String,
    pub build: u64,
    /// The Wi-Fi network it is on, if any.
    pub network: String,
    pub station: String,
    pub ip: String,
    pub hotspot_ip: String,
    /// 0 is USB 1.1, and 1 is USB 2.0.
    pub usb_speed: Option<u8>,
    pub wireguard: bool,
    pub settings: Settings,
}

impl Info {
    pub fn on_network(&self) -> bool {
        !matches!(self.ip.as_str(), "" | "0.0.0.0")
    }

    fn major(&self) -> u32 {
        self.version.split('.').next().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
    }

    // The official app hides these on firmware that doesn't have them yet.

    pub fn has_wake(&self) -> bool {
        self.major() > 2
    }

    pub fn has_fixed_address(&self) -> bool {
        self.major() > 2
    }

    pub fn has_hotspot_auto_off(&self) -> bool {
        self.build >= 240_920_213_229
    }

    pub fn has_usb_speed(&self) -> bool {
        self.usb_speed.is_some() && self.build > 230_920_165_920
    }

    /// WireGuard, restarting and going back to the factory settings.
    pub fn has_maintenance(&self) -> bool {
        self.build > 241_001_165_920
    }
}

/// A Wi-Fi network that the device can see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    pub station: String,
    pub secured: bool,
    /// Percent.
    pub signal: u8,
    pub channel: u32,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Join {
    pub name: String,
    /// Empty for a network that hides its name.
    pub station: String,
    /// Empty for an open network.
    pub password: String,
    pub address: Option<FixedAddress>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FixedAddress {
    pub ip: String,
    pub mask: String,
    pub gateway: String,
    /// May be empty.
    pub dns: String,
}

/// Why the device didn't do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Passcode,
    Code(i32),
    /// The answer makes no sense.
    Garbled,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Refusal::Passcode => f.write_str(t("the passcode is wrong")),
            Refusal::Code(n) => f.write_str(&tf!("the AURGA refused (error {n})", n)),
            Refusal::Garbled => f.write_str(t("the AURGA sent an answer this program doesn't understand")),
        }
    }
}

// Commands

pub fn get_info(passcode: &str, nonce: &[u8; 16]) -> String {
    format!("get device_info {}", login(passcode, nonce))
}

/// Check the settings with [`problem`] first.
pub fn set_info(passcode: &str, nonce: &[u8; 16], s: &Settings) -> String {
    let mut new = s.passcode.as_bytes().to_vec();
    encrypt(&mut new, nonce, Use::Change);
    format!("set device_info {} name=\"{}\" auto_disable_hotspot=\"{}\" device_passcode=\"{}\" network_password=\"{}\" country=\"{}\" channel=\"{}\" wol_mac=\"{}\" wol_port=\"{}\"",
        login(passcode, nonce),
        to_hex(s.name.as_bytes()),
        u8::from(s.hotspot_auto_off),
        to_hex(&new),
        to_hex(s.hotspot_password.as_bytes()),
        plain(&s.country),
        s.channel,
        plain(&s.wake_mac),
        s.wake_port,
    )
}

/// Has it look for Wi-Fi networks. The list is ready some seconds later.
pub fn scan_networks(passcode: &str, nonce: &[u8; 16]) -> String {
    format!("scan_network {}", login(passcode, nonce))
}

pub fn get_networks(passcode: &str, nonce: &[u8; 16]) -> String {
    format!("get wlan_ap_list {}", login(passcode, nonce))
}

pub fn join_network(passcode: &str, nonce: &[u8; 16], j: &Join) -> String {
    let station = if j.station.is_empty() { ANY_STATION } else { &j.station };
    let a = j.address.clone().unwrap_or_default();
    format!("set access_point {} ssid=\"{}\" bssid=\"{}\" password=\"{}\" static=\"{}\" ip=\"{}\" mask=\"{}\" gateway=\"{}\" dns=\"{}\"",
        login(passcode, nonce),
        to_hex(j.name.as_bytes()),
        plain(station),
        to_hex(j.password.as_bytes()),
        u8::from(j.address.is_some()),
        plain(&a.ip),
        plain(&a.mask),
        plain(&a.gateway),
        plain(&a.dns),
    )
}

pub fn forget_network(passcode: &str, nonce: &[u8; 16], name: &str, station: &str) -> String {
    format!("remove_access_point {} bssid=\"{}\" ssid=\"{}\" ", login(passcode, nonce), plain(station), to_hex(name.as_bytes()))
}

pub fn set_usb_speed(passcode: &str, nonce: &[u8; 16], speed: u8) -> String {
    format!("set hid_speed {} speed=\"{speed}\" ", login(passcode, nonce))
}

/// An empty text turns WireGuard off.
pub fn set_wireguard(passcode: &str, nonce: &[u8; 16], config: &str) -> String {
    format!("set wireguard {} config=\"{}\" ", login(passcode, nonce), to_hex(config.trim().as_bytes()))
}

// These two aren't always answered, because the device goes away.

pub fn restart(passcode: &str, nonce: &[u8; 16]) -> String {
    format!("reboot {} \n", login(passcode, nonce))
}

pub fn factory_reset(passcode: &str, nonce: &[u8; 16]) -> String {
    format!("factory_reset {} \n", login(passcode, nonce))
}

/// Has it wait for new firmware on [`FIRMWARE_PORT`].
pub fn update_firmware(passcode: &str, nonce: &[u8; 16]) -> String {
    format!("update_firmware {} \n", login(passcode, nonce))
}

/// For values that are sent as they are.
fn plain(t: &str) -> String {
    t.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '-')).collect()
}

// Answers

/// Reads the answer to a command that only succeeds or fails.
pub fn read_result(answer: &str) -> Result<(), Refusal> {
    let r = Reply::parse(answer.as_bytes()).ok_or(Refusal::Garbled)?;
    match r.get("rc").and_then(|c| c.trim().parse().ok()) {
        Some(0) => Ok(()),
        Some(2) => Err(Refusal::Passcode),
        Some(n) => Err(Refusal::Code(n)),
        None => Err(Refusal::Garbled),
    }
}

pub fn read_info(answer: &str) -> Result<Info, Refusal> {
    read_result(answer)?;
    let r = Reply::parse(answer.as_bytes()).ok_or(Refusal::Garbled)?;
    let text = |k| r.get(k).unwrap_or_default().trim().to_string();
    // Saving sends everything back, so a value that is missing here must not quietly become an empty one there.
    let hex = |k| match r.get(k) {
        Some(v) => from_hex(v.trim()).and_then(|b| String::from_utf8(b).ok()).ok_or(Refusal::Garbled),
        None => Err(Refusal::Garbled),
    };
    let passcode = match r.get("key").map(|k| from_hex(k.trim()).ok_or(Refusal::Garbled)).transpose()? {
        Some(all) if all.len() > 16 => {
            let (nonce, data) = all.split_first_chunk::<16>().ok_or(Refusal::Garbled)?;
            let mut data = data.to_vec();
            encrypt(&mut data, nonce, Use::Answer);
            while data.last() == Some(&0) {
                data.pop();
            }
            String::from_utf8(data).map_err(|_| Refusal::Garbled)?
        }
        _ => String::new(),
    };
    Ok(Info {
        id: text("id").to_lowercase(),
        version: text("version"),
        build: text("build").parse().unwrap_or(0),
        network: hex("ssid").unwrap_or_default(),
        station: text("bssid"),
        ip: text("ip"),
        hotspot_ip: text("apip"),
        usb_speed: text("hid_speed").parse().ok(),
        wireguard: text("wireguard") == "1",
        settings: Settings {
            name: hex("name")?,
            passcode,
            hotspot_password: hex("network_password")?,
            country: text("country"),
            channel: text("channel").parse().map_err(|_| Refusal::Garbled)?,
            hotspot_auto_off: text("auto_disable_hotspot") == "1",
            wake_mac: text("wol_mac"),
            wake_port: text("wol_port").parse().unwrap_or(0),
        },
    })
}

/// The strongest first. Networks that hide their name are left out.
pub fn read_networks(answer: &str) -> Result<Vec<Network>, Refusal> {
    if answer.trim_start().starts_with("rc=") {
        read_result(answer)?;
    }
    let mut list: Vec<Network> = Vec::new();
    let mut current: Option<Network> = None;
    for (key, value) in Reply::parse(answer.as_bytes()).unwrap_or_default().fields {
        let value = value.trim();
        if key == "ssid" {
            list.extend(current.take());
            let name = String::from_utf8_lossy(&from_hex(value).unwrap_or_default()).trim_matches('\0').to_string();
            current = Some(Network { name, station: String::new(), secured: true, signal: 0, channel: 0 });
        }
        let Some(n) = &mut current else { continue };
        match key.as_str() {
            "bssid" => n.station = value.into(),
            "secured" => n.secured = value == "1",
            "signal" => n.signal = value.parse::<i32>().unwrap_or(0).clamp(0, 100) as u8,
            "channel" => n.channel = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    list.extend(current);
    list.retain(|n| !n.name.is_empty());
    list.sort_by_key(|n| std::cmp::Reverse(n.signal));
    Ok(list)
}

// Firmware

/// The TCP port that takes new firmware, open for a short time after [`update_firmware`].
pub const FIRMWARE_PORT: u16 = 13579;
/// Where the newest firmware is, on `aurga.com`, and the text that describes it on `www.aurga.com`.
pub const FIRMWARE_IMAGE: (&str, &str) = ("aurga.com", "/fw/latest.img");
pub const FIRMWARE_LATEST: (&str, &str) = ("www.aurga.com", "/fw/latest.txt");

/// The build number of the newest firmware and its checksum, separated by a bar.
pub fn read_latest(text: &str) -> Option<(u64, Option<[u8; 16]>)> {
    let mut parts = text.split('|').map(str::trim);
    let build = parts.next()?.parse().ok()?;
    let sum = parts.next().and_then(from_hex).and_then(|s| s.try_into().ok());
    Some((build, sum))
}

pub fn checksum(image: &[u8]) -> [u8; 16] {
    Md5::digest(image).into()
}

/// What goes ahead of the firmware itself.
pub fn firmware_header(size: u32, sum: &[u8; 16]) -> [u8; 20] {
    let mut h = [0; 20];
    h[..4].copy_from_slice(&size.to_le_bytes());
    h[4..].copy_from_slice(sum);
    h
}

// Checks before sending

/// What is wrong with settings that the user typed, going by the limits of the official app.
pub fn problem(s: &Settings) -> Option<&'static str> {
    let printable = |t: &str| t.bytes().all(|b| (0x20..0x7f).contains(&b));
    let code = s.passcode.len();
    let wifi = s.hotspot_password.len();
    if s.name.trim().is_empty() {
        Some(t("The AURGA needs a name."))
    } else if s.name.len() > MAX_NAME {
        Some(t("The name is too long. It can have 32 characters, or fewer with accents or symbols."))
    } else if !printable(&s.passcode) || !printable(&s.hotspot_password) {
        Some(t("Use only plain English letters, digits and symbols in the passcode and the password."))
    } else if s.passcode.trim() != s.passcode || s.hotspot_password.trim() != s.hotspot_password {
        Some(t("The passcode and the password can't begin or end with a space."))
    } else if code != 0 && !(MIN_PASSCODE..=passcode::MAX_LEN).contains(&code) {
        Some(t("The passcode needs 4 to 16 characters."))
    } else if wifi != 0 && !(MIN_WIFI_PASSWORD..=MAX_HOTSPOT_PASSWORD).contains(&wifi) {
        Some(t("The hotspot's password needs 8 to 32 characters."))
    } else if !s.wake_mac.is_empty() && crate::wake::parse_mac(&s.wake_mac).is_none() {
        Some(t("A MAC address has twelve digits, 0 to 9 and A to F."))
    } else {
        None
    }
}

pub fn join_problem(j: &Join) -> Option<&'static str> {
    let ip = |t: &str| t.trim().parse::<std::net::Ipv4Addr>().ok();
    if j.name.is_empty() || j.name.len() > MAX_NAME {
        return Some(t("The network's name needs 1 to 32 characters."));
    }
    if !j.password.is_empty() && !(MIN_WIFI_PASSWORD..=MAX_WIFI_PASSWORD).contains(&j.password.len()) {
        return Some(t("Wi-Fi passwords have at least 8 characters."));
    }
    let a = j.address.as_ref()?;
    let (Some(own), Some(mask), Some(gateway)) = (ip(&a.ip), ip(&a.mask), ip(&a.gateway)) else {
        return Some(t("Type the address, mask and gateway as four numbers each, such as 192.168.1.20."));
    };
    if !a.dns.trim().is_empty() && ip(&a.dns).is_none() {
        return Some(t("Type the DNS server as four numbers, or leave it empty."));
    }
    let (own, mask, gateway) = (own.to_bits(), mask.to_bits(), gateway.to_bits());
    if mask == 0 || mask.leading_ones() + mask.trailing_zeros() != 32 {
        return Some(t("That isn't a valid mask. Most home networks use 255.255.255.0."));
    }
    if own & mask != gateway & mask || own == gateway {
        return Some(t("The address and the gateway aren't on the same network, so the AURGA couldn't be reached."));
    }
    None
}

/// The usual way to write a MAC address, or an empty text for none.
pub fn tidy_mac(text: &str) -> String {
    crate::wake::parse_mac(text).map(|m| m.map(|b| format!("{b:02X}")).join(":")).unwrap_or_default()
}

// Bluetooth

/// The number that marks the device's own data in what it broadcasts.
pub const BLUETOOTH_COMPANY: u16 = 0x5351;
const CHUNK: usize = 19;
const FIRST: u8 = 0x40;
const LAST: u8 = 0x80;
/// The start of an answer: the version of the protocol and three bytes of unknown use.
const ANSWER_HEADER: usize = 4;
const ANSWER_VERSION: u8 = 15;
const MAX_ANSWER: usize = 64 * 1024;

/// What a device broadcasts over Bluetooth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advert {
    /// The same as in discovery.
    pub id: String,
    pub ip: [u8; 4],
    pub hotspot_ip: [u8; 4],
}

impl Advert {
    /// `data` is what follows [`BLUETOOTH_COMPANY`].
    pub fn parse(data: &[u8]) -> Option<Self> {
        let four = |at: usize| [data[at], data[at + 1], data[at + 2], data[at + 3]];
        (data.len() == 23).then(|| Self { id: to_hex(&data[2..10]), ip: four(10), hotspot_ip: four(14) })
    }
}

/// Whether this is the characteristic that takes the commands. `uuid` is written the usual way.
pub fn is_command_characteristic(uuid: &str) -> bool {
    uuid.get(4..8).is_some_and(|part| part.eq_ignore_ascii_case("9ab0"))
}

/// Cuts a command into the pieces to write, in this order.
pub fn pieces(command: &str) -> Vec<Vec<u8>> {
    let count = command.len().div_ceil(CHUNK);
    let mark = |i: usize| if i == 0 { FIRST } else { 0 } | if i + 1 == count { LAST } else { 0 };
    let piece = |(i, c): (usize, &[u8])| [&[c.len() as u8 | mark(i)], c].concat();
    command.as_bytes().chunks(CHUNK).enumerate().map(piece).collect()
}

/// Puts an answer back together from its pieces.
#[derive(Default)]
pub struct Collector {
    data: Vec<u8>,
    begun: bool,
}

impl Collector {
    /// Returns the answer once it is complete.
    pub fn push(&mut self, piece: &[u8]) -> Option<Result<String, Refusal>> {
        let (head, rest) = piece.split_first()?;
        if head & FIRST != 0 {
            self.data.clear();
            self.begun = true;
        }
        // The rest of an answer that nobody waits for any more.
        if !self.begun {
            return None;
        }
        self.data.extend(rest.iter().take(usize::from(head & 0x3f)));
        if head & LAST == 0 && self.data.len() < MAX_ANSWER {
            return None;
        }
        self.begun = false;
        let data = std::mem::take(&mut self.data);
        Some(match data.get(ANSWER_HEADER..) {
            Some(text) if data[0] == ANSWER_VERSION => Ok(String::from_utf8_lossy(text).into_owned()),
            _ => Err(Refusal::Garbled),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "cd072cd8be6f9f62ac4c09c28206e7e3";

    fn nonce(s: &str) -> [u8; 16] {
        from_hex(s).unwrap().try_into().unwrap()
    }

    fn settings() -> Settings {
        Settings {
            name: "Büro \"2\"".into(),
            passcode: "passw0rd".into(),
            hotspot_password: "hot\"spot 1".into(),
            country: "GB".into(),
            channel: 36,
            hotspot_auto_off: true,
            wake_mac: "00:11:22:AA:BB:CC".into(),
            wake_port: 9,
        }
    }

    // Expected values came from running the functions in the official Android client.
    #[test]
    fn matches_official_client() {
        let long = "a long passcode of thirty-two b.";
        for (code, n, wants) in [
            ("passw0rd", NONCE, ["eefb885a1ec6a809", "22352e09c136729a", "329a10b5fb60419d"]),
            (
                long,
                "f5b165224a58b791df6af1d8303e61cd",
                [
                    "00db3df2c93575a263477ed9c88a777e2f4893ca46060745b01a478d3861e8c0",
                    "b17388d0a84003cf30483d8aa1b69c6d82d5fe1f09a0cca01af4b36484c6b90d",
                    "b33313321ff82b71ce82e15ba38a96059935d238ee393d905b6a7caede38970f",
                ],
            ),
        ] {
            for (u, want) in [Use::Login, Use::Answer, Use::Change].into_iter().zip(wants) {
                let mut data = code.as_bytes().to_vec();
                encrypt(&mut data, &nonce(n), u);
                assert_eq!(to_hex(&data), want);
            }
        }
    }

    #[test]
    fn writes_commands_like_the_official_client() {
        let n = nonce(NONCE);
        let key = format!("key=\"{NONCE}eefb885a1ec6a809\"");
        assert_eq!(get_info("passw0rd", &n), format!("get device_info {key}"));
        assert_eq!(get_info("", &n), format!("get device_info key=\"{NONCE}\""));
        assert_eq!(
            set_info("passw0rd", &n, &settings()),
            format!("set device_info {key} name=\"42c3bc726f20223222\" auto_disable_hotspot=\"1\" device_passcode=\"329a10b5fb60419d\" network_password=\"686f742273706f742031\" country=\"GB\" channel=\"36\" wol_mac=\"00:11:22:AA:BB:CC\" wol_port=\"9\"")
        );
        let mut j = Join { name: "Home".into(), password: "secret 99".into(), ..Default::default() };
        assert_eq!(
            join_network("passw0rd", &n, &j),
            format!("set access_point {key} ssid=\"486f6d65\" bssid=\"00:00:00:00:00:00\" password=\"736563726574203939\" static=\"0\" ip=\"\" mask=\"\" gateway=\"\" dns=\"\"")
        );
        j.address = Some(FixedAddress { ip: "10.0.0.2".into(), mask: "255.0.0.0".into(), gateway: "10.0.0.1".into(), dns: String::new() });
        assert!(join_network("", &n, &j).ends_with("static=\"1\" ip=\"10.0.0.2\" mask=\"255.0.0.0\" gateway=\"10.0.0.1\" dns=\"\""));
    }

    #[test]
    fn values_cannot_leave_their_quotes() {
        let s = Settings { country: "G\" x=\"".into(), wake_mac: "a\"\n".into(), ..settings() };
        let text = set_info("", &[0; 16], &s);
        assert!(text.contains("country=\"Gx\"") && text.contains("wol_mac=\"a\"") && !text.contains('\n'));
    }

    fn answer(code: &str) -> String {
        let n = nonce(NONCE);
        let mut data = code.as_bytes().to_vec();
        encrypt(&mut data, &n, Use::Answer);
        let s = settings();
        format!(
            "rc=\"0\" id=\"53EC4E71D0000000\" key=\"{NONCE}{}\" name=\"{}\" bssid=\"aa:bb:cc:dd:ee:ff\" ssid=\"486f6d65\" ip=\"192.168.1.7\" apip=\"192.168.172.1\" channel=\"36\" country=\"GB\" network_password=\"{}\" version=\"5.0.0.0\" build=\"261116115828\" hid_speed=\"1\" wol_mac=\"00:11:22:AA:BB:CC\" wol_port=\"9\" auto_disable_hotspot=\"1\" wireguard=\"0\"",
            to_hex(&data),
            to_hex(s.name.as_bytes()),
            to_hex(s.hotspot_password.as_bytes())
        )
    }

    #[test]
    fn reads_the_settings() {
        let i = read_info(&answer("passw0rd")).ok().unwrap();
        assert!(i.settings == settings());
        assert_eq!((&*i.id, &*i.network, i.usb_speed, i.wireguard), ("53ec4e71d0000000", "Home", Some(1), false));
        assert!(i.on_network() && i.has_wake() && i.has_maintenance() && i.has_hotspot_auto_off() && i.has_usb_speed());
        assert_eq!(read_info(&answer("")).ok().unwrap().settings.passcode, "");
        // No values are made up for what is missing.
        for missing in ["network_password", "channel", "name"] {
            let text = answer("").replace(&format!(" {missing}="), " other=");
            assert_eq!(read_info(&text).err(), Some(Refusal::Garbled), "{missing}");
        }
        assert_eq!(read_info("rc=\"2\"").err(), Some(Refusal::Passcode));
        assert_eq!(read_info("").err(), Some(Refusal::Garbled));
    }

    #[test]
    fn reads_results() {
        assert_eq!(read_result("rc=\"0\""), Ok(()));
        assert_eq!(read_result("rc=\"2\" "), Err(Refusal::Passcode));
        assert_eq!(read_result("rc=\"-4\""), Err(Refusal::Code(-4)));
        assert_eq!(read_result("hello"), Err(Refusal::Garbled));
    }

    #[test]
    fn reads_networks() {
        let one = |name: &str, signal| {
            let name = to_hex(name.as_bytes());
            format!("ssid=\"{name}\" bssid=\"aa:bb:cc:dd:ee:ff\" secured=\"1\" signal=\"{signal}\" signal_level=\"3\" channel=\"36\" ")
        };
        let list = read_networks(&[one("Far", 20), one("", 99), one("Near \"é\"", 90)].concat()).unwrap();
        assert_eq!(list.iter().map(|n| (&*n.name, n.signal)).collect::<Vec<_>>(), [("Near \"é\"", 90), ("Far", 20)]);
        assert_eq!((list[0].secured, list[0].channel, &*list[0].station), (true, 36, "aa:bb:cc:dd:ee:ff"));
        assert_eq!(read_networks("rc=\"2\""), Err(Refusal::Passcode));
        assert_eq!(read_networks(""), Ok(Vec::new()));
    }

    #[test]
    fn finds_mistakes() {
        let with = |f: fn(&mut Settings)| {
            let mut s = settings();
            f(&mut s);
            problem(&s).is_some()
        };
        assert!(!with(|_| {}));
        assert!(!with(|s| s.passcode.clear()));
        assert!(!with(|s| s.hotspot_password.clear()));
        assert!(!with(|s| s.wake_mac.clear()));
        assert!(with(|s| s.name = " ".into()));
        assert!(with(|s| s.name = "é".repeat(17)));
        assert!(with(|s| s.passcode = "123".into()));
        assert!(with(|s| s.passcode = "1".repeat(17)));
        assert!(with(|s| s.passcode = "pässword".into()));
        assert!(with(|s| s.passcode = "word ".into()));
        assert!(with(|s| s.hotspot_password = "1234567".into()));
        assert!(with(|s| s.wake_mac = "00:11".into()));

        let address = |ip: &str, mask: &str, gateway: &str| {
            let address = Some(FixedAddress { ip: ip.into(), mask: mask.into(), gateway: gateway.into(), dns: String::new() });
            join_problem(&Join { name: "Home".into(), address, ..Default::default() }).is_some()
        };
        assert!(!address("192.168.1.20", "255.255.255.0", "192.168.1.1"));
        assert!(address("192.168.2.20", "255.255.255.0", "192.168.1.1"));
        assert!(address("192.168.1.1", "255.255.255.0", "192.168.1.1"));
        assert!(address("192.168.1.20", "255.0.255.0", "192.168.1.1"));
        assert!(address("192.168.1.20", "0.0.0.0", "192.168.1.1"));
        assert!(address("192.168.1", "255.255.255.0", "192.168.1.1"));
        assert!(join_problem(&Join { name: "Home".into(), password: "short".into(), ..Default::default() }).is_some());
        assert_eq!(tidy_mac("00-11-22-aa-bb-cc"), "00:11:22:AA:BB:CC");
        assert_eq!(tidy_mac(""), "");
    }

    #[test]
    fn bluetooth_pieces_go_together_again() {
        assert_eq!(pieces("ab"), [vec![0xc2, b'a', b'b']]);
        for size in [1, 18, 19, 20, 38, 39, 500] {
            let text: String = ('a'..='z').cycle().take(size).collect();
            let sent = pieces(&text);
            assert!(sent.iter().all(|p| p.len() <= 20) && sent.len() == size.div_ceil(19));
            // An answer is cut up the same way, after its header.
            let answer = format!("\u{f}\0\0\0{text}");
            let mut c = Collector::default();
            assert!(c.push(&[0x02, b'x', b'x']).is_none());
            let mut results: Vec<_> = pieces(&answer).iter().map(|p| c.push(p)).collect();
            assert_eq!(results.pop().unwrap(), Some(Ok(text)));
            assert!(results.iter().all(Option::is_none));
        }
        let mut c = Collector::default();
        assert_eq!(c.push(&[0xc5, 14, 0, 0, 0, b'a']), Some(Err(Refusal::Garbled)));
        assert_eq!(c.push(&[0xc1, 15]), Some(Err(Refusal::Garbled)));
        assert_eq!(c.push(&[]), None);
    }

    #[test]
    fn reads_broadcasts() {
        let mut data = vec![0; 23];
        data[2..10].copy_from_slice(&[0x53, 0xec, 0x4e, 0x71, 0xd0, 0, 0, 1]);
        data[10..14].copy_from_slice(&[192, 168, 1, 7]);
        data[14..18].copy_from_slice(&[192, 168, 172, 1]);
        let a = Advert::parse(&data).unwrap();
        assert_eq!((&*a.id, a.ip, a.hotspot_ip), ("53ec4e71d0000001", [192, 168, 1, 7], [192, 168, 172, 1]));
        assert_eq!(Advert::parse(&data[1..]), None);
        assert!(is_command_characteristic("00009ab0-0000-1000-8000-00805f9b34fb"));
        assert!(!is_command_characteristic("00002a00-0000-1000-8000-00805f9b34fb"));
        assert!(!is_command_characteristic("9ab0"));
    }

    #[test]
    fn firmware_is_described_the_way_the_website_does_it() {
        let sum = checksum(b"abc");
        assert_eq!(to_hex(&sum), "900150983cd24fb0d6963f7d28e17f72");
        let text = "261116115828|900150983cd24fb0d6963f7d28e17f72\n";
        assert_eq!(read_latest(text), Some((261_116_115_828, Some(sum))));
        assert_eq!(read_latest("5"), Some((5, None)));
        assert_eq!(read_latest("5|zz"), Some((5, None)));
        assert_eq!(read_latest("<html>"), None);
        let h = firmware_header(0x0102_0304, &sum);
        assert_eq!((&h[..4], &h[4..]), (&[4, 3, 2, 1][..], &sum[..]));
    }
}

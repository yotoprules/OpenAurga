//! What the client remembers, and the text file it is kept in.

use openaurga_client::bandwidth::AUTOMATIC;
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedDevice {
    /// From discovery. Empty until a device that was added by address has answered.
    pub id: String,
    pub ip: String,
    /// The device's own name.
    pub name: String,
    /// The user's name for it, if any.
    pub nickname: String,
    pub passcode: Option<String>,
    pub quality: Option<u8>,
    /// The last address typed for waking a computer.
    pub mac: String,
}

impl SavedDevice {
    pub fn title(&self) -> &str {
        [&self.nickname, &self.name, &self.ip].into_iter().find(|t| !t.is_empty()).map_or("AURGA", |t| t)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub devices: Vec<SavedDevice>,
    /// Other addresses and networks to search.
    pub places: Vec<String>,
    pub theme: Theme,
    /// The code of a language, or empty for that of the system.
    pub language: String,
    pub sound: bool,
    pub input: bool,
    pub start_full: bool,
    pub relative_mouse: bool,
    pub show_pointer: bool,
    pub shape: u32,
    pub cut_bars: bool,
    pub tear: bool,
    pub decode_on_processor: bool,
    pub log: bool,
    pub check_updates: bool,
    /// The version that the user doesn't want to be asked about, if any.
    pub skip_update: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            places: Vec::new(),
            theme: Theme::System,
            language: String::new(),
            sound: true,
            input: true,
            start_full: false,
            relative_mouse: false,
            show_pointer: false,
            shape: 0,
            cut_bars: true,
            tear: false,
            decode_on_processor: false,
            log: true,
            check_updates: true,
            skip_update: String::new(),
        }
    }
}

const THEMES: [(&str, Theme); 3] = [("system", Theme::System), ("light", Theme::Light), ("dark", Theme::Dark)];

impl Settings {
    /// Reads the file. `reveal` turns a stored passcode back into text. Lines it doesn't know are skipped.
    pub fn parse(text: &str, reveal: impl Fn(&str) -> Option<String>) -> Self {
        let mut s = Self::default();
        // Versions before 0.2 stored one device among the settings.
        let mut old = SavedDevice::default();
        let mut in_device = false;
        for line in text.lines() {
            if line == "[device]" {
                s.devices.push(SavedDevice::default());
                in_device = true;
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let on = value == "1";
            let device = if in_device { s.devices.last_mut() } else { Some(&mut old) };
            if let Some(d) = device {
                match key {
                    "id" => d.id = value.into(),
                    "ip" => d.ip = value.into(),
                    "name" => d.name = value.into(),
                    "nickname" => d.nickname = value.into(),
                    "passcode" => d.passcode = reveal(value),
                    "quality" => d.quality = value.parse().ok().filter(|q| *q <= AUTOMATIC),
                    "mac" => d.mac = value.into(),
                    _ => {}
                }
            }
            if in_device {
                continue;
            }
            match key {
                "place" => s.places.push(value.into()),
                "theme" => s.theme = THEMES.iter().find(|t| t.0 == value).map_or(Theme::System, |t| t.1),
                "language" => s.language = value.into(),
                "sound" => s.sound = on,
                "muted" => s.sound = !on,
                "input" => s.input = on,
                "start_full" => s.start_full = on,
                "relative_mouse" => s.relative_mouse = on,
                "show_pointer" => s.show_pointer = on,
                "shape" => s.shape = value.parse().unwrap_or(0),
                "cut_bars" => s.cut_bars = on,
                "keep_bars" => s.cut_bars = !on,
                "tear" => s.tear = on,
                "decode_on_processor" => s.decode_on_processor = on,
                "log" => s.log = on,
                "check_updates" => s.check_updates = on,
                "skip_update" => s.skip_update = value.into(),
                _ => {}
            }
        }
        if !old.ip.is_empty() {
            s.devices.insert(0, old);
        }
        s
    }

    /// `hide` encrypts a passcode for storing. One that can't be encrypted isn't stored.
    pub fn format(&self, hide: impl Fn(&str) -> Option<String>) -> String {
        let theme = THEMES.iter().find(|t| t.1 == self.theme).map_or("system", |t| t.0);
        let mut out = format!("theme={theme}\nlanguage={}\nshape={}\n", clean(&self.language), self.shape);
        for (key, on) in [
            ("sound", self.sound),
            ("input", self.input),
            ("start_full", self.start_full),
            ("relative_mouse", self.relative_mouse),
            ("show_pointer", self.show_pointer),
            ("cut_bars", self.cut_bars),
            ("tear", self.tear),
            ("decode_on_processor", self.decode_on_processor),
            ("log", self.log),
            ("check_updates", self.check_updates),
        ] {
            let _ = writeln!(out, "{key}={}", on as u8);
        }
        if !self.skip_update.is_empty() {
            let _ = writeln!(out, "skip_update={}", clean(&self.skip_update));
        }
        for p in &self.places {
            let _ = writeln!(out, "place={}", clean(p));
        }
        for d in &self.devices {
            let quality = d.quality.map(|q| q.to_string()).unwrap_or_default();
            let passcode = d.passcode.as_deref().and_then(&hide).unwrap_or_default();
            let _ = writeln!(out, "[device]");
            for (key, value) in [
                ("id", d.id.as_str()),
                ("ip", &d.ip),
                ("name", &d.name),
                ("nickname", &d.nickname),
                ("mac", &d.mac),
                ("quality", &quality),
                ("passcode", &passcode),
            ] {
                if !value.is_empty() {
                    let _ = writeln!(out, "{key}={}", clean(value));
                }
            }
        }
        out
    }
}

fn clean(t: &str) -> String {
    t.replace(['\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flip(t: &str) -> Option<String> {
        (!t.is_empty()).then(|| t.chars().rev().collect())
    }

    #[test]
    fn survives_a_round_trip() {
        let s = Settings {
            devices: vec![
                SavedDevice {
                    id: "0123456789abcdef".into(),
                    ip: "192.168.1.20".into(),
                    name: "a=b".into(),
                    nickname: "Office".into(),
                    passcode: Some("secret".into()),
                    quality: Some(2),
                    mac: "00:11:22:33:44:55".into(),
                },
                SavedDevice { ip: "10.0.0.9".into(), quality: Some(AUTOMATIC), ..Default::default() },
            ],
            places: vec!["10.0.0.*".into()],
            theme: Theme::Dark,
            language: "zh-Hant".into(),
            sound: false,
            shape: 3,
            cut_bars: false,
            log: false,
            check_updates: false,
            skip_update: "1.2.3".into(),
            ..Default::default()
        };
        let text = s.format(flip);
        assert!(text.contains("terces") && !text.contains("secret"));
        assert_eq!(Settings::parse(&text, flip), s);
        assert_eq!(Settings::parse(&Settings::default().format(flip), flip), Settings::default());
    }

    #[test]
    fn reads_the_format_of_older_versions() {
        let old = "ip=192.168.1.20\nid=ab\nname=Mine\npasscode=edoc\nmuted=1\nshow_pointer=1\nshape=2\nkeep_bars=1\ntear=1\n";
        let s = Settings::parse(old, flip);
        assert_eq!(s.devices.len(), 1);
        let d = &s.devices[0];
        assert_eq!((&*d.ip, &*d.id, &*d.name, d.passcode.as_deref()), ("192.168.1.20", "ab", "Mine", Some("code")));
        assert!(!s.sound && s.show_pointer && !s.cut_bars && s.tear && s.shape == 2);
        assert!(Settings::parse("ip=\nmuted=0\n", flip).devices.is_empty());
    }
}

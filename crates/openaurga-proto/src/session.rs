use crate::packet::{u16_at, Packet};
use crate::passcode;

/// Payload of a handshake (type 4). An empty passcode asks for access without one.
pub fn handshake(passcode: &str, nonce: [u8; 16]) -> Option<Vec<u8>> {
    let mut p = vec![0u8; 49];
    p[1..17].copy_from_slice(&nonce);
    if !passcode.is_empty() {
        p[0] = 1;
        p[17..33].copy_from_slice(&passcode::encrypt(passcode, &nonce)?);
    }
    Some(p)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandshakeReply {
    Accepted(Accepted),
    PasscodeNeeded,
    AccountNeeded,
    Unknown(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub protocol: u8,
    /// Channels and sample rate, if the device is sending sound.
    pub audio: Option<(u8, u16)>,
    pub has_video: bool,
    pub hevc: bool,
    pub parameter_sets: Vec<u8>,
}

pub fn parse_handshake_reply(p: &Packet) -> Option<HandshakeReply> {
    let d = &p.payload;
    Some(match *d.get(1)? {
        0 => {
            let has_video = d.get(6).is_some_and(|v| *v != 0);
            let len = d.get(7).copied().unwrap_or(0) as usize;
            let audio = (d.get(2).is_some_and(|v| *v != 0)).then(|| Some((*d.get(3)?, u16_at(d, 4)?)));
            HandshakeReply::Accepted(Accepted {
                protocol: p.version,
                audio: audio.flatten(),
                has_video,
                hevc: p.version >= 3 && d.get(58) == Some(&1),
                parameter_sets: if has_video { d.get(8..8 + len).unwrap_or(&[]).to_vec() } else { Vec::new() },
            })
        }
        1 | 2 => HandshakeReply::PasscodeNeeded,
        3 => HandshakeReply::AccountNeeded,
        s => HandshakeReply::Unknown(s),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Audio(bool),
    Input(bool),
    /// 0 needs the least bandwidth, 3 looks best.
    Quality(u8),
    FrameRate(u8),
    Refresh,
    Wake,
    /// Restarts the device itself, not the connected computer.
    Restart,
}

impl Command {
    pub fn payload(self) -> Vec<u8> {
        let mut p = vec![0u8; 65];
        (p[0], p[1]) = match self {
            Command::Audio(on) => (1, on as u8),
            Command::Input(on) => (2, on as u8),
            Command::Quality(q) => (3, q),
            Command::FrameRate(fps) => (4, fps),
            Command::Refresh => (5, 0),
            Command::Wake => (7, 0),
            Command::Restart => (8, 0),
        };
        p
    }
}

/// The most text the device takes at once.
pub const MAX_PASTE: usize = 4096;

/// Payload of a command that makes the device type `text`.
///
/// The device only types ASCII, so common typographic characters become their plain form. Also returns
/// how many characters were left out because they have none or didn't fit.
pub fn paste(text: &str) -> (Vec<u8>, usize) {
    let (mut typed, mut left_out, mut full) = (String::new(), 0, false);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for c in text.chars() {
        let mut buf = [0; 4];
        let plain = match c {
            '\u{2013}' => "-",
            '\u{2014}' => "--",
            '\u{2018}' | '\u{2019}' => "'",
            '\u{201c}' | '\u{201d}' => "\"",
            '\u{2026}' => "...",
            '\u{a0}' => " ",
            ' '..='~' | '\n' | '\t' => c.encode_utf8(&mut buf),
            _ => "",
        };
        full |= typed.len() + plain.len() > MAX_PASTE;
        if plain.is_empty() || full {
            left_out += 1;
        } else {
            typed.push_str(plain);
        }
    }
    let mut p = vec![9];
    p.extend((typed.len() as u16).to_le_bytes());
    p.extend(typed.into_bytes());
    (p, left_out)
}

/// Every key held down right now, as an input record.
pub fn keyboard(modifiers: u8, keys: [u8; 6]) -> Vec<u8> {
    let [a, b, c, d, e, f] = keys;
    record(&[1, modifiers, 0, a, b, c, d, e, f])
}

/// Mouse position in 0..=32767 across the picture, as an input record.
pub fn mouse(buttons: u8, x: u16, y: u16, wheel: i8) -> Vec<u8> {
    let ([xl, xh], [yl, yh]) = (x.to_le_bytes(), y.to_le_bytes());
    record(&[4, buttons, xl, xh, yl, yh, wheel as u8])
}

/// Mouse movement, for programs that need it instead of a position.
pub fn mouse_move(buttons: u8, dx: i8, dy: i8, wheel: i8) -> Vec<u8> {
    record(&[2, buttons, dx as u8, dy as u8, wheel as u8])
}

/// Any report of a USB input device, as an input record.
pub fn record(report: &[u8]) -> Vec<u8> {
    let mut r = ((report.len() + 3) as u16).to_le_bytes().to_vec();
    r.push(8);
    r.extend(report);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::kind;

    #[test]
    fn handshake_layout() {
        let p = handshake("1234", [7; 16]).unwrap();
        assert_eq!((p.len(), p[0], &p[1..17]), (49, 1, &[7u8; 16][..]));
        assert_eq!(p[17..33], passcode::encrypt("1234", &[7; 16]).unwrap());
        assert_eq!(handshake("", [7; 16]).unwrap()[0], 0);
    }

    #[test]
    fn accepted_reply() {
        let mut d = vec![0u8; 66];
        d[2] = 1;
        d[3] = 2;
        d[4..6].copy_from_slice(&48000u16.to_le_bytes());
        d[6] = 1;
        d[7] = 3;
        d[8..11].copy_from_slice(&[9, 8, 7]);
        d[58] = 1;
        let r = parse_handshake_reply(&Packet::new(kind::HANDSHAKE, 1, d)).unwrap();
        let HandshakeReply::Accepted(a) = r else { panic!() };
        assert_eq!((a.audio, a.hevc, a.parameter_sets), (Some((2, 48000)), true, vec![9, 8, 7]));
    }

    #[test]
    fn short_reply_does_not_panic() {
        assert_eq!(parse_handshake_reply(&Packet::new(4, 1, vec![1])), None);
        assert!(parse_handshake_reply(&Packet::new(4, 1, vec![1, 0, 1, 2])).is_some());
    }

    #[test]
    fn paste_keeps_what_the_device_can_type() {
        assert_eq!(paste("a\r\nb\u{2019}\u{2026}"), (b"\x09\x07\x00a\nb'...".to_vec(), 0));
        assert_eq!(paste("h\u{e9}\u{1f600}!"), (b"\x09\x02\x00h!".to_vec(), 2));
        let (p, left_out) = paste(&"x".repeat(5000));
        assert_eq!((p.len(), &p[..3], left_out), (4099, &[9u8, 0, 16][..], 904));
    }

    #[test]
    fn keyboard_record() {
        assert_eq!(keyboard(0, [57, 0, 0, 0, 0, 0]), [12, 0, 8, 1, 0, 0, 57, 0, 0, 0, 0, 0]);
        assert_eq!(mouse(1, 0x1234, 0x7fff, -1), [10, 0, 8, 4, 1, 0x34, 0x12, 0xff, 0x7f, 0xff]);
        assert_eq!(mouse_move(2, -1, 5, 1), [8, 0, 8, 2, 2, 0xff, 5, 1]);
    }
}

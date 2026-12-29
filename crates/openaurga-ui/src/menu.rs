//! What is in the menu that opens over the picture.

use openaurga_text::{mark, t, tf};
use crate::settings::Settings;
use crate::{QUALITIES, SHAPES};
use openaurga_client::bandwidth::AUTOMATIC;
use openaurga_client::input::InputEvent;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseMode {
    Absolute,
    Relative,
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Full,
    Sound,
    Mouse(MouseMode),
    /// Modifier bits and a key, as USB numbers them.
    Keys((u8, u8)),
    Paste,
    /// Press these keys over and over until told to stop, for getting into the BIOS. With their name.
    Press(&'static str, (u8, u8)),
    StopPressing,
    Quality(u8),
    Shape(u32),
    Bars,
    Tear,
    Pointer,
    Measure,
    Wake,
    Restart,
    Disconnect,
}

/// What is on at the moment.
pub struct Now {
    pub full: bool,
    pub sound: bool,
    pub mouse: MouseMode,
    pub quality: Option<u8>,
    /// Keys are being pressed over and over.
    pub pressing: bool,
    pub can_wake: bool,
    pub can_tear: bool,
    pub settings: Settings,
}

const CTRL_ALT: u8 = 0b101;
pub const CTRL_ALT_DEL: (u8, u8) = (CTRL_ALT, 0x4c);
const F1: u8 = 0x3a;
/// How long a key that is pressed over and over stays down, and then up.
pub const PRESS_TIME: Duration = Duration::from_millis(100);

/// The keys that computers use to open their BIOS, boot menu or recovery.
pub const START_KEYS: [(&str, (u8, u8)); 13] = [
    (mark("Del"), (0, 0x4c)),
    (mark("Esc"), (0, 0x29)),
    (mark("Enter"), (0, 0x28)),
    ("F1", (0, F1)),
    ("F2", (0, F1 + 1)),
    ("F8", (0, F1 + 7)),
    ("F9", (0, F1 + 8)),
    ("F10", (0, F1 + 9)),
    ("F11", (0, F1 + 10)),
    ("F12", (0, F1 + 11)),
    (mark("Ctrl+Alt+Esc"), (CTRL_ALT, 0x29)),
    (mark("Option (Mac)"), (0b100, 0)),
    (mark("Cmd+R (Mac)"), (0b1000, 0x15)),
];

/// The keys as they are while pressed, or let go.
pub fn stroke((modifiers, key): (u8, u8), down: bool) -> InputEvent {
    if down { InputEvent::Keys { modifiers, keys: [key, 0, 0, 0, 0, 0] } } else { InputEvent::Keys { modifiers: 0, keys: [0; 6] } }
}

pub enum Item {
    /// Name, whether it has a mark, and what it does.
    Pick(String, bool, Choice),
    Menu(&'static str, Vec<Item>),
    Line,
}

fn pick(name: &str, on: bool, c: Choice) -> Item {
    Item::Pick(name.into(), on, c)
}

/// `\t` separates a name from its keyboard shortcut.
pub fn items(now: &Now) -> Vec<Item> {
    let s = &now.settings;
    let input = now.mouse != MouseMode::Off;
    let mouse = [
        (t("Absolute mouse (recommended)"), MouseMode::Absolute),
        (t("Relative mouse (for games)"), MouseMode::Relative),
        (t("Off, only watch"), MouseMode::Off),
    ];
    let mut keys = vec![
        pick(t("Ctrl+Alt+Del\tCtrl+Alt+End"), false, Choice::Keys(CTRL_ALT_DEL)),
        pick(t("Windows key"), false, Choice::Keys((0b1000, 0))),
        Item::Line,
    ];
    keys.extend((0..6).map(|i| pick(&format!("Ctrl+Alt+F{}", i + 1), false, Choice::Keys((CTRL_ALT, F1 + i)))));
    keys.push(pick("Alt+F7", false, Choice::Keys((0b100, F1 + 6))));
    let quality = std::iter::once((AUTOMATIC, mark("Automatic (HD or Streaming)"))).chain((0u8..).zip(QUALITIES));
    let shapes = SHAPES.iter().zip(0u32..);

    let mut all = vec![
        pick(t("Full screen\tCtrl+Alt+Enter"), now.full, Choice::Full),
        pick(t("Sound"), now.sound, Choice::Sound),
        Item::Menu(t("Input"), mouse.map(|(name, m)| pick(name, now.mouse == m, Choice::Mouse(m))).into()),
    ];
    if input {
        all.push(Item::Menu(t("Send keys"), keys));
        if now.pressing {
            all.push(pick(t("Stop pressing"), false, Choice::StopPressing));
        } else {
            let keys = START_KEYS.iter().map(|(name, k)| pick(t(name), false, Choice::Press(name, *k)));
            all.push(Item::Menu(t("Keep pressing (for the BIOS)"), keys.collect()));
        }
        all.push(pick(t("Paste text"), false, Choice::Paste));
    }
    let mut picture = vec![
        pick(t("Cut off black bars"), s.cut_bars, Choice::Bars),
        pick(t("Show this PC's pointer"), s.show_pointer, Choice::Pointer),
        Item::Line,
    ];
    if now.can_tear {
        picture.insert(1, pick(t("Lowest delay in full screen"), s.tear, Choice::Tear));
    }
    picture.extend(shapes.map(|(name, i)| pick(&tf!("Shape: {name}", name = t(name)), s.shape == i, Choice::Shape(i))));
    let mut device = Vec::new();
    if now.can_wake {
        device.push(pick(t("Wake its computer"), false, Choice::Wake));
    }
    if input {
        device.push(pick(t("Measure delay"), false, Choice::Measure));
    }
    device.push(pick(t("Restart AURGA..."), false, Choice::Restart));
    all.extend([
        Item::Line,
        Item::Menu(t("Picture"), picture),
        Item::Menu(
            t("Network bandwidth"),
            quality.map(|(i, name)| pick(t(name), now.quality == Some(i), Choice::Quality(i))).collect(),
        ),
        Item::Menu(t("Advanced"), device),
        Item::Line,
        pick(t("Disconnect"), false, Choice::Disconnect),
    ]);
    all
}

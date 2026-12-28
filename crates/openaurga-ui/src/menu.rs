//! What is in the menu that opens over the picture.

use crate::settings::Settings;
use crate::{QUALITIES, SHAPES};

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
    pub can_wake: bool,
    pub can_tear: bool,
    pub settings: Settings,
}

const CTRL_ALT: u8 = 0b101;
pub const CTRL_ALT_DEL: (u8, u8) = (CTRL_ALT, 0x4c);
const F1: u8 = 0x3a;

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
        ("Absolute mouse (recommended)", MouseMode::Absolute),
        ("Relative mouse (for games)", MouseMode::Relative),
        ("Off, only watch", MouseMode::Off),
    ];
    let mut keys = vec![
        pick("Ctrl+Alt+Del\tCtrl+Alt+End", false, Choice::Keys(CTRL_ALT_DEL)),
        pick("Windows key", false, Choice::Keys((0b1000, 0))),
        Item::Line,
    ];
    keys.extend((0..6).map(|i| pick(&format!("Ctrl+Alt+F{}", i + 1), false, Choice::Keys((CTRL_ALT, F1 + i)))));
    keys.push(pick("Alt+F7", false, Choice::Keys((0b100, F1 + 6))));
    let quality = QUALITIES.iter().zip(0u8..);
    let shapes = SHAPES.iter().zip(0u32..);

    let mut all = vec![
        pick("Full screen\tCtrl+Alt+Enter", now.full, Choice::Full),
        pick("Sound", now.sound, Choice::Sound),
        Item::Menu("Input", mouse.map(|(name, m)| pick(name, now.mouse == m, Choice::Mouse(m))).into()),
    ];
    if input {
        all.push(Item::Menu("Send keys", keys));
        all.push(pick("Paste text", false, Choice::Paste));
    }
    let mut picture = vec![
        pick("Cut off black bars", s.cut_bars, Choice::Bars),
        pick("Show this PC's pointer", s.show_pointer, Choice::Pointer),
        Item::Line,
    ];
    if now.can_tear {
        picture.insert(1, pick("Lowest delay in full screen", s.tear, Choice::Tear));
    }
    picture.extend(shapes.map(|(name, i)| pick(&format!("Shape: {name}"), s.shape == i, Choice::Shape(i))));
    let mut device = Vec::new();
    if now.can_wake {
        device.push(pick("Wake its computer", false, Choice::Wake));
    }
    if input {
        device.push(pick("Measure delay", false, Choice::Measure));
    }
    device.push(pick("Restart AURGA...", false, Choice::Restart));
    all.extend([
        Item::Line,
        Item::Menu("Picture", picture),
        Item::Menu(
            "Network bandwidth",
            quality.map(|(name, i)| pick(name, now.quality == Some(i), Choice::Quality(i))).collect(),
        ),
        Item::Menu("Advanced", device),
        Item::Line,
        pick("Disconnect", false, Choice::Disconnect),
    ]);
    all
}

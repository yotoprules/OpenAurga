//! The menu that opens over the picture.

use openaurga_ui::menu::{items, Item};
pub use openaurga_ui::menu::{stroke, Choice, MouseMode, Now, CTRL_ALT_DEL, PRESS_TIME};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;

fn build(items: Vec<Item>, choices: &mut Vec<Choice>) -> Result<HMENU> {
    unsafe {
        let m = CreatePopupMenu()?;
        for i in items {
            match i {
                Item::Pick(name, on, c) => {
                    choices.push(c);
                    AppendMenuW(m, if on { MF_CHECKED } else { MF_STRING }, choices.len(), &HSTRING::from(name))?;
                }
                Item::Menu(name, inside) => {
                    AppendMenuW(m, MF_POPUP, build(inside, choices)?.0 as usize, &HSTRING::from(name))?
                }
                Item::Line => AppendMenuW(m, MF_SEPARATOR, 0, None)?,
            }
        }
        Ok(m)
    }
}

/// Shows the menu at the pointer and waits for a choice.
pub fn show(window: HWND, now: &Now) -> Option<Choice> {
    let mut choices = Vec::new();
    let menu = build(items(now), &mut choices).ok()?;
    let mut at = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut at);
        SetCursor(LoadCursorW(None, IDC_ARROW).ok());
        let side = if openaurga_text::right_to_left() { TPM_LAYOUTRTL } else { TPM_LEFTALIGN };
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | side, at.x, at.y, None, window, None);
        let _ = DestroyMenu(menu);
        choices.get((picked.0 as usize).checked_sub(1)?).copied()
    }
}

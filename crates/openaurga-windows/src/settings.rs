//! Keeps the settings in a file. Windows encrypts the passcodes for the current user.

use openaurga_ui::settings::Settings;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

fn in_folder(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(name).join("settings.txt"))
}

fn path() -> Option<PathBuf> {
    in_folder("OpenAurga")
}

fn read() -> Option<String> {
    let new = path()?;
    if new.exists() {
        return std::fs::read_to_string(new).ok();
    }
    // Where versions before the program was named OpenAurga kept them.
    std::fs::read_to_string(in_folder("AurgaClient")?).ok()
}

pub fn load() -> Settings {
    Settings::parse(&read().unwrap_or_default(), |hidden| String::from_utf8(crypt(&from_hex(hidden)?, false)?).ok())
}

pub fn save(s: &Settings) {
    let Some(path) = path() else { return };
    let text = s.format(|passcode| crypt(passcode.as_bytes(), true).map(|b| to_hex(&b)));
    let _ = path.parent().map(std::fs::create_dir_all);
    // Written beside the old file first, so a crash can't leave half a file.
    let new = path.with_extension("new");
    if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &path)) {
        crate::log::log!("could not save the settings: {e}");
    }
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.is_empty() || !s.is_ascii() {
        return None;
    }
    s.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        }
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(copy)
    }
}

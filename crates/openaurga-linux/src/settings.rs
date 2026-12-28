//! Keeps the settings in a file that only the user can read.
//!
//! Passcodes in it are encrypted with a key from the desktop's keyring. Without a keyring they are stored
//! as they are, protected by the file's permissions alone.

use crate::log::log;
use ctr::cipher::{KeyIvInit, StreamCipher};
use openaurga_ui::settings::Settings;
use std::ffi::{c_char, c_int, CString};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::OnceLock;

type Key = [u8; 16];

extern "C" {
    fn oa_secret_load(to: *mut c_char, size: c_int) -> c_int;
    fn oa_secret_save(secret: *const c_char) -> c_int;
}

/// This program's folder in one of the places that the XDG rules name.
pub fn folder(variable: &str, usual: &str) -> Option<PathBuf> {
    let set = std::env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute());
    Some(set.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)))?.join("openaurga"))
}

fn path() -> Option<PathBuf> {
    Some(folder("XDG_CONFIG_HOME", ".config")?.join("settings.txt"))
}

pub fn load() -> Settings {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    Settings::parse(&text, |stored| reveal(stored, keyring_key))
}

pub fn save(s: &Settings) {
    let Some(path) = path() else { return };
    let text = s.format(|passcode| hide(passcode, keyring_key()));
    // Written beside the old file first, so a crash can't leave half a file.
    let new = path.with_extension("new");
    let write = || {
        if let Some(folder) = path.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        }
        let _ = std::fs::remove_file(&new);
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
        file.write_all(text.as_bytes())?;
        std::fs::rename(&new, &path)
    };
    if let Err(e) = write() {
        log!("could not save the settings: {e}");
    }
}

/// The key for passcodes, made on first use. Only asked for once a passcode needs it.
fn keyring_key() -> Option<Key> {
    static KEY: OnceLock<Option<Key>> = OnceLock::new();
    *KEY.get_or_init(|| {
        let mut text = [0u8; 64];
        let length = unsafe { oa_secret_load(text.as_mut_ptr().cast(), text.len() as c_int) };
        let length = usize::try_from(length).ok();
        if length.is_none() {
            log!("no keyring, so passcodes are only protected by the settings file's permissions");
        }
        if let Some(k) = std::str::from_utf8(&text[..length?]).ok().and_then(from_hex).and_then(|k| k.try_into().ok()) {
            return Some(k);
        }
        let mut key = Key::default();
        getrandom::getrandom(&mut key).ok()?;
        let saved = CString::new(to_hex(&key)).is_ok_and(|t| unsafe { oa_secret_save(t.as_ptr()) } != 0);
        if !saved {
            log!("the keyring refused the key, so passcodes are only protected by the settings file's permissions");
        }
        saved.then_some(key)
    })
}

const ENCRYPTED: &str = "1:";
const PLAIN: &str = "0:";
/// Tells whether it was decrypted with the right key.
const MARK: &[u8] = b"passcode";

fn cipher(key: &Key, nonce: &[u8; 16]) -> ctr::Ctr128BE<aes::Aes128> {
    ctr::Ctr128BE::new(key.into(), nonce.into())
}

fn hide(passcode: &str, key: Option<Key>) -> Option<String> {
    let Some(key) = key else { return Some(format!("{PLAIN}{}", to_hex(passcode.as_bytes()))) };
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).ok()?;
    let mut data = [MARK, passcode.as_bytes()].concat();
    cipher(&key, &nonce).apply_keystream(&mut data);
    Some(format!("{ENCRYPTED}{}{}", to_hex(&nonce), to_hex(&data)))
}

fn reveal(stored: &str, key: impl Fn() -> Option<Key>) -> Option<String> {
    let data = if let Some(plain) = stored.strip_prefix(PLAIN) {
        from_hex(plain)?
    } else {
        let all = from_hex(stored.strip_prefix(ENCRYPTED)?)?;
        let (nonce, data) = all.split_first_chunk::<16>()?;
        let mut data = data.to_vec();
        cipher(&key()?, nonce).apply_keystream(&mut data);
        data.strip_prefix(MARK)?.to_vec()
    };
    String::from_utf8(data).ok()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passcodes_survive_with_and_without_a_keyring() {
        for key in [None, Some([7; 16])] {
            let stored = hide("hunter22", key).unwrap();
            assert!(!stored.contains("hunter22"));
            assert_eq!(reveal(&stored, || key).as_deref(), Some("hunter22"));
        }
        let stored = hide("hunter22", Some([7; 16])).unwrap();
        assert_ne!(stored, hide("hunter22", Some([7; 16])).unwrap());
        assert_eq!(reveal(&stored, || Some([8; 16])), None);
        assert_eq!(reveal(&stored, || None), None);
        for bad in ["", "1:", "1:00", "0:", "0:zz", "deadbeef"] {
            assert_eq!(reveal(bad, || Some([7; 16])), None, "{bad}");
        }
    }

    /// Needs a desktop session with a keyring, so it only runs when asked for with `--ignored`.
    #[test]
    #[ignore]
    fn the_keyring_keeps_the_key() {
        let mut text = [0u8; 64];
        let key = keyring_key().expect("no key");
        let length = unsafe { oa_secret_load(text.as_mut_ptr().cast(), text.len() as c_int) };
        assert_eq!(&text[..length as usize], to_hex(&key).as_bytes());
    }
}

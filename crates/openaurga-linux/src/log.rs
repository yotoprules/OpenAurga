//! A small text log for finding problems. Never holds passcodes, input or pictures.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static FILE: Mutex<Option<File>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(true);
const MAX_SIZE: u64 = 1 << 20;

pub fn path() -> Option<PathBuf> {
    crate::settings::folder("XDG_STATE_HOME", ".local/state").map(|f| f.join("openaurga-log.txt"))
}

pub fn turn(on: bool) {
    ON.store(on, Relaxed);
}

pub fn open() {
    let Some(path) = path() else { return };
    let _ = path.parent().map(std::fs::create_dir_all);
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_SIZE);
    let file = OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(path);
    *FILE.lock().unwrap() = file.ok();
    line(&format!("--- OpenAurga {} started", env!("CARGO_PKG_VERSION")));
}

pub fn line(text: &str) {
    if !ON.load(Relaxed) {
        return;
    }
    if let Ok(mut f) = FILE.lock() {
        if let Some(f) = f.as_mut() {
            let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let s = t.as_secs() % 86400;
            let _ = writeln!(f, "{:02}:{:02}:{:02}.{:03}Z {text}", s / 3600, s / 60 % 60, s % 60, t.subsec_millis());
        }
    }
}

macro_rules! log {
    ($($t:tt)*) => { $crate::log::line(&format!($($t)*)) };
}
pub(crate) use log;

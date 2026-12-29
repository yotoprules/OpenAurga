//! Replaces this program with a newer version, through the installer or, for a portable copy, by itself.
//!
//! Windows doesn't let anyone overwrite a running program, but it can be renamed. So the running one moves
//! aside first, and comes back if anything goes wrong.

use crate::log::log;
use crate::net;
use openaurga_text::{t, tf};
use openaurga_ui::update::{download, Going, Step};
use std::path::Path;
use std::os::windows::io::AsRawHandle;
use std::process::Command;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::WaitForInputIdle;

/// What the running program is renamed to, and a new one that doesn't start.
const OLD: &str = "old.exe";
const BROKEN: &str = "broken.exe";

/// Removes what the last update left behind. The old version may still be closing.
pub fn clean_up() {
    let Ok(exe) = std::env::current_exe() else { return };
    for file in [OLD, BROKEN].map(|e| exe.with_extension(e)).into_iter().filter(|f| f.exists()) {
        std::thread::spawn(move || {
            for _ in 0..60 {
                if std::fs::remove_file(&file).is_ok() {
                    return log!("removed what an update left behind");
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
}

/// Whether the installer put the program into this folder.
fn installed_in(folder: &Path) -> bool {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let to = Some(text.as_mut_ptr().cast());
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\OpenAurga"), w!("Folder"), RRF_RT_REG_SZ, None, to, Some(&mut size)) };
    if read.is_err() {
        return false;
    }
    let text = String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]);
    match (Path::new(&text).canonicalize(), folder.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Returns once the new version is running, or nothing if the user cancelled it.
pub fn install(version: &str, going: &Going, step: &mut dyn FnMut(Step)) -> Result<Option<()>, String> {
    let exe = std::env::current_exe().map_err(|e| tf!("this program's file wasn't found ({reason}).", reason = e))?;
    let folder = exe.parent().ok_or(t("this program's folder wasn't found."))?;
    let installed = installed_in(folder);
    log!("this copy is {}", if installed { "installed" } else { "portable" });
    let file = if installed { "OpenAurga-setup.exe" } else { "OpenAurga-portable.zip" };
    let data = download(version, file, &net::fetch_update, &mut |n| step(Step::Downloading(n)))?;
    let files = if installed { Vec::new() } else { unzip(&data).ok_or(t("the downloaded zip file couldn't be read."))? };
    if !going.install() {
        return Ok(None);
    }
    step(Step::Installing);
    let old = exe.with_extension(OLD);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old)
        .map_err(|e| tf!("the running program couldn't be replaced ({reason}). Close other windows of OpenAurga and try again.", reason = e))?;
    let done = if installed { run_setup(&data) } else { unpack(&files, &exe) };
    if let Err(e) = done.and_then(|()| start(&exe)) {
        put_back(&old, &exe);
        return Err(e);
    }
    Ok(Some(()))
}

fn put_back(old: &Path, exe: &Path) {
    // Windows may still have one open that crashed, so it moves aside too. The next start removes it.
    if std::fs::remove_file(exe).is_err() && exe.exists() {
        if let Err(e) = std::fs::rename(exe, exe.with_extension(BROKEN)) {
            log!("could not move the new version away: {e}");
        }
    }
    if let Err(e) = std::fs::rename(old, exe) {
        log!("could not put the old version back: {e}");
    }
}

/// Starts the new version and waits until its window is there, so that one that doesn't run gets noticed.
fn start(exe: &Path) -> Result<(), String> {
    let mut new = Command::new(exe).spawn().map_err(|e| tf!("the new version couldn't be started ({reason}).", reason = e))?;
    let doesnt_run = || Err(t("the new version doesn't run on this computer.").into());
    // A program that has crashed can stay around for as long as Windows shows a message about it.
    let ready = unsafe { WaitForInputIdle(HANDLE(new.as_raw_handle()), 20000) };
    if ready != 0 {
        log!("the new version didn't get ready: {ready:#x}");
        let _ = new.kill();
        let _ = new.wait();
        return doesnt_run();
    }
    for _ in 0..10 {
        if let Ok(Some(status)) = new.try_wait() {
            log!("the new version ended at once: {status}");
            return doesnt_run();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn run_setup(data: &[u8]) -> Result<(), String> {
    // A new folder of its own, because programs also load libraries that lie beside them.
    let folder = std::env::temp_dir().join(format!("OpenAurga-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let setup = folder.join("OpenAurga-setup.exe");
    let saved = std::fs::create_dir(&folder).and_then(|()| std::fs::write(&setup, data));
    let result = match saved {
        Err(e) => Err(tf!("the installer couldn't be saved ({reason}).", reason = e)),
        Ok(()) => match Command::new(&setup).arg("/S").status() {
            Err(e) => Err(tf!("the installer couldn't be started ({reason}).", reason = e)),
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(tf!("the installer failed ({reason}).", reason = s)),
        },
    };
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// Writes the new program, and replaces those of the other files that the user has kept beside it.
fn unpack(files: &[(String, Vec<u8>)], exe: &Path) -> Result<(), String> {
    let program = files.iter().find(|f| f.0 == "openaurga.exe").ok_or(t("the download holds no program."))?;
    std::fs::write(exe, &program.1).map_err(|e| tf!("the new program couldn't be saved ({reason}).", reason = e))?;
    for (name, data) in files {
        let to = exe.with_file_name(name);
        if ["LICENSE", "NOTICE.md", "THIRD-PARTY-LICENSES.txt"].contains(&name.as_str()) && to.exists() {
            if let Err(e) = std::fs::write(&to, data) {
                log!("could not replace {name}: {e}");
            }
        }
    }
    Ok(())
}

/// Reads a zip file through the list at its end. Its checksum has been compared already.
fn unzip(zip: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let short = |at: usize| Some(u16::from_le_bytes(zip.get(at..at + 2)?.try_into().ok()?) as usize);
    let long = |at: usize| Some(u32::from_le_bytes(zip.get(at..at + 4)?.try_into().ok()?) as usize);
    let end = zip.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (count, mut at) = (short(end + 10)?, long(end + 16)?);
    let mut files = Vec::new();
    for _ in 0..count {
        if zip.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let (method, packed, size) = (short(at + 10)?, long(at + 20)?, long(at + 24)?);
        let (name, extra, comment, from) = (short(at + 28)?, short(at + 30)?, short(at + 32)?, long(at + 42)?);
        let text = String::from_utf8_lossy(zip.get(at + 46..at + 46 + name)?).into_owned();
        let from = from + 30 + short(from + 26)? + short(from + 28)?;
        let data = zip.get(from..from + packed)?;
        let data = match method {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, openaurga_ui::update::MAX_FILE).ok()?,
            _ => return None,
        };
        if data.len() != size {
            return None;
        }
        files.push((text, data));
        at += 46 + name + extra + comment;
    }
    Some(files)
}

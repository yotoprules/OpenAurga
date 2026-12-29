//! Replaces the AppImage that this program runs from with a newer one.

use crate::net;
use openaurga_text::{t, tf};
use openaurga_ui::update::{download, Going, Step};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILE: &str = "OpenAurga-x86_64.AppImage";
/// Makes an AppImage unpack itself, for systems that can't mount it.
const UNPACK: &str = "APPIMAGE_EXTRACT_AND_RUN";

/// The file this program was started from, unless it was built or installed another way.
pub fn appimage() -> Option<PathBuf> {
    // Other programs that are AppImages pass their own on to what they start.
    let folder = PathBuf::from(std::env::var_os("APPDIR")?).canonicalize().ok()?;
    let own = std::env::current_exe().ok()?.canonicalize().ok()?.starts_with(folder);
    let file = PathBuf::from(std::env::var_os("APPIMAGE")?);
    (own && file.is_file()).then_some(file)
}

/// A new version that is in place.
#[derive(Debug)]
pub struct New {
    file: PathBuf,
    unpack: bool,
}

/// Returns nothing if the user cancelled it.
pub fn install(version: &str, going: &Going, step: &mut dyn FnMut(Step)) -> Result<Option<New>, String> {
    let file = appimage().ok_or(t("this program isn't running from an AppImage."))?;
    let data = download(version, FILE, &net::fetch_update, &mut |n| step(Step::Downloading(n)))?;
    let folder = file.parent().unwrap_or(Path::new("/"));
    let mut name = OsString::from(".");
    name.push(file.file_name().unwrap_or_default());
    name.push(".new");
    let new = folder.join(name);
    let result = write(&new, &file, &data)
        .map_err(|e| tf!("the new version couldn't be saved in {folder} ({reason}).", folder = folder.display(), reason = e))
        .and_then(|()| works(&new, version))
        .and_then(|unpack| {
            if !going.install() {
                return Ok(None);
            }
            step(Step::Installing);
            // The running program keeps the old file until it ends.
            fs::rename(&new, &file).map_err(|e| tf!("{file} couldn't be replaced ({reason}).", file = file.display(), reason = e))?;
            Ok(Some(New { file, unpack }))
        });
    if !matches!(result, Ok(Some(_))) {
        let _ = fs::remove_file(&new);
    }
    result
}

fn write(new: &Path, old: &Path, data: &[u8]) -> io::Result<()> {
    let mode = fs::metadata(old)?.permissions().mode() & 0o777 | 0o100;
    match fs::remove_file(new) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut f = OpenOptions::new().write(true).create_new(true).mode(mode).open(new)?;
    f.write_all(data)?;
    f.sync_all()
}

/// Starts the new version once to see that it runs here. Returns whether it has to unpack itself for that.
fn works(new: &Path, version: &str) -> Result<bool, String> {
    let mut seen = String::new();
    for unpack in [std::env::var_os(UNPACK).is_some(), true] {
        match command(new, unpack).arg("--version").output() {
            Ok(o) if String::from_utf8_lossy(&o.stdout).trim() == format!("OpenAurga {version}") => return Ok(unpack),
            Ok(o) => seen = format!("{}, {}", o.status, String::from_utf8_lossy(&o.stderr).trim()),
            Err(e) => seen = e.to_string(),
        }
    }
    crate::log::log!("the new version doesn't run: {seen}");
    Err(t("the new version doesn't run on this computer.").into())
}

fn command(file: &Path, unpack: bool) -> Command {
    let mut c = Command::new(file);
    for name in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        c.env_remove(name);
    }
    if unpack {
        c.env(UNPACK, "1");
    }
    c.stdin(Stdio::null());
    // An open file from the old AppImage would keep it mounted for as long as the new one runs.
    unsafe {
        c.pre_exec(|| {
            for f in 3..1024 {
                libc::fcntl(f, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            Ok(())
        });
    }
    c
}

pub fn start(new: New) -> Result<(), String> {
    command(&new.file, new.unpack)
        .spawn()
        .map(drop)
        .map_err(|e| tf!("it is installed but couldn't be started ({reason}). Close OpenAurga and start it again.", reason = e))
}

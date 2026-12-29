//! Asks AURGA's website for the newest firmware and GitHub for the newest version of this program.

use openaurga_text::{t, tf};
use openaurga_ui::update::{self, Release};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(h: *mut core::ffi::c_void) -> Result<Self> {
        if h.is_null() { Err(windows::core::Error::from_win32()) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// The build number of the newest firmware.
pub fn newest_firmware() -> std::result::Result<u64, String> {
    let (_, text) = fetch("www.aurga.com", "/fw/latest.txt").map_err(|e| no_answer(t("AURGA's website"), &e))?;
    // The file holds the build number and a checksum, with a bar in between.
    text.split('|').next().and_then(|n| n.trim().parse().ok()).ok_or_else(|| tf!("{who} sent something unexpected.", who = t("AURGA's website")).into())
}

pub fn newest_release(running: &str) -> std::result::Result<Release, String> {
    let (status, text) = fetch(update::HOST, update::PATH).map_err(|e| no_answer("GitHub", &e))?;
    match status {
        200 => update::compare(&text, running),
        // Also what GitHub says while the repository is private.
        404 => Ok(Release::None),
        n => Err(tf!("{who} refused the request (error {status})", who = "GitHub", status = n)),
    }
}

/// Windows has no texts for these errors, so the number is all there is.
fn no_answer(who: &str, e: &windows::core::Error) -> String {
    tf!("{who} didn't answer ({reason}).", who, reason = tf!("error {n}", n = e.code().0 & 0xffff))
}

/// Gets a file for the firmware update.
pub fn fetch_large(host: &str, path: &str, progress: &mut dyn FnMut(u8)) -> std::result::Result<Vec<u8>, String> {
    fetch_file(t("AURGA's website"), host, path, openaurga_client::firmware::MAX_IMAGE, progress)
}

/// Gets a file of a new version of this program.
pub fn fetch_update(host: &str, path: &str, progress: &mut dyn FnMut(u8)) -> std::result::Result<Vec<u8>, String> {
    fetch_file("GitHub", host, path, update::MAX_FILE, progress)
}

fn fetch_file(who: &str, host: &str, path: &str, most: usize, progress: &mut dyn FnMut(u8)) -> std::result::Result<Vec<u8>, String> {
    let (status, data) = get(host, path, most, progress).map_err(|e| no_answer(who, &e))?;
    if status == 200 { Ok(data) } else { Err(tf!("{who} refused the request (error {status})", who, status)) }
}

/// Gets a small file. Returns the status and the text.
fn fetch(host: &str, path: &str) -> Result<(u32, String)> {
    let (status, data) = get(host, path, 1 << 20, &mut |_| {})?;
    Ok((status, String::from_utf8_lossy(&data).into()))
}

/// Gets at most `most` bytes, and reports percent.
fn get(host: &str, path: &str, most: usize, progress: &mut dyn FnMut(u8)) -> Result<(u32, Vec<u8>)> {
    unsafe {
        let (none, agent) = (PCWSTR::null(), w!("OpenAurga"));
        let session = Handle::new(WinHttpOpen(agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, none, none, 0))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000)?;
        let site = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let (path, accept) = (HSTRING::from(path), std::ptr::null());
        let request =
            Handle::new(WinHttpOpenRequest(site.0, w!("GET"), &path, none, none, accept, WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        let query = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let to = Some((&raw mut status).cast());
        WinHttpQueryHeaders(request.0, query, none, to, &mut size, std::ptr::null_mut())?;
        // Not every server says how much there is.
        let (mut size, mut length) = (0u32, 4u32);
        let query = WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER;
        let _ = WinHttpQueryHeaders(request.0, query, none, Some((&raw mut size).cast()), &mut length, std::ptr::null_mut());
        let (mut data, mut told) = (Vec::new(), 0);
        while data.len() <= most {
            let (mut part, mut n) = ([0u8; 8192], 0);
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            data.extend(&part[..n as usize]);
            let percent = (data.len() * 100).checked_div(size as usize).unwrap_or(0).min(100) as u8;
            if percent != told {
                told = percent;
                progress(percent);
            }
        }
        Ok((status, data))
    }
}

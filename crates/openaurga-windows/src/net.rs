//! Asks AURGA's website for the newest firmware and GitHub for the newest version of this program.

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
    let (_, text) = fetch("www.aurga.com", "/fw/latest.txt").map_err(|e| no_answer("AURGA's website", &e))?;
    // The file holds the build number and a checksum, with a bar in between.
    text.split('|').next().and_then(|n| n.trim().parse().ok()).ok_or_else(|| "the website sent something unexpected.".into())
}

pub fn newest_release(running: &str) -> std::result::Result<Release, String> {
    let (status, text) = fetch(update::HOST, update::PATH).map_err(|e| no_answer("GitHub", &e))?;
    match status {
        200 => update::compare(&text, running),
        // Also what GitHub says while the repository is private.
        404 => Ok(Release::None),
        n => Err(format!("GitHub refused the request (error {n}).")),
    }
}

/// Windows has no texts for these errors, so the number is all there is.
fn no_answer(who: &str, e: &windows::core::Error) -> String {
    format!("{who} didn't answer (error {}).", e.code().0 & 0xffff)
}

/// Gets a small file. Returns the status and the text.
fn fetch(host: &str, path: &str) -> Result<(u32, String)> {
    const MOST: usize = 1 << 20;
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
        let mut text = Vec::new();
        while text.len() < MOST {
            let (mut part, mut n) = ([0u8; 8192], 0);
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            text.extend(&part[..n as usize]);
        }
        Ok((status, String::from_utf8_lossy(&text).into()))
    }
}

//! Asks AURGA's website for the newest firmware and GitHub for the newest version of this program.

use openaurga_text::{t, tf};
use openaurga_ui::update::{self, Release};
use std::io::Read;
use std::time::Duration;

/// The build number of the newest firmware.
pub fn newest_firmware() -> Result<u64, String> {
    let (_, text) = fetch("www.aurga.com", "/fw/latest.txt").map_err(|e| no_answer(t("AURGA's website"), &e))?;
    // The file holds the build number and a checksum, with a bar in between.
    text.split('|').next().and_then(|n| n.trim().parse().ok()).ok_or_else(|| tf!("{who} sent something unexpected.", who = t("AURGA's website")).into())
}

pub fn newest_release(running: &str) -> Result<Release, String> {
    let (status, text) = fetch(update::HOST, update::PATH).map_err(|e| no_answer("GitHub", &e))?;
    match status {
        200 => update::compare(&text, running),
        404 => Ok(Release::None),
        n => Err(tf!("{who} refused the request (error {status})", who = "GitHub", status = n)),
    }
}

fn no_answer(who: &str, e: &ureq::Error) -> String {
    tf!("{who} didn't answer ({reason}).", who, reason = e)
}

/// Gets a file for the firmware update.
pub fn fetch_large(host: &str, path: &str, progress: &mut dyn FnMut(u8)) -> Result<Vec<u8>, String> {
    fetch_file(t("AURGA's website"), host, path, openaurga_client::firmware::MAX_IMAGE, progress)
}

/// Gets a file of a new version of this program.
pub fn fetch_update(host: &str, path: &str, progress: &mut dyn FnMut(u8)) -> Result<Vec<u8>, String> {
    fetch_file("GitHub", host, path, update::MAX_FILE, progress)
}

fn fetch_file(who: &str, host: &str, path: &str, most: usize, progress: &mut dyn FnMut(u8)) -> Result<Vec<u8>, String> {
    let (status, data) = get(host, path, most, progress).map_err(|e| no_answer(who, &e))?;
    if status == 200 { Ok(data) } else { Err(tf!("{who} refused the request (error {status})", who, status)) }
}

/// Gets a small file. Returns the status and the text.
fn fetch(host: &str, path: &str) -> Result<(u16, String), ureq::Error> {
    let (status, data) = get(host, path, 1 << 20, &mut |_| {})?;
    Ok((status, String::from_utf8_lossy(&data).into()))
}

/// Gets at most `most` bytes, and reports percent.
fn get(host: &str, path: &str, most: usize, progress: &mut dyn FnMut(u8)) -> Result<(u16, Vec<u8>), ureq::Error> {
    // Fails if it was done before, which is fine. It's marked as deprecated for lacking protection against
    // future quantum computers, which public version numbers don't need.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        // Enough for a large file over a slow connection.
        .timeout_recv_body(Some(Duration::from_secs(if most > 1 << 20 { 1200 } else { 15 })))
        .http_status_as_error(false)
        .https_only(true)
        .user_agent("OpenAurga")
        .build()
        .new_agent();
    let mut answer = agent.get(format!("https://{host}{path}")).call()?;
    let size = answer.body().content_length().unwrap_or(0) as usize;
    let mut reader = answer.body_mut().as_reader();
    let (mut data, mut part, mut told) = (Vec::new(), [0; 16384], 0);
    while data.len() <= most {
        let n = reader.read(&mut part)?;
        if n == 0 {
            break;
        }
        data.extend(&part[..n]);
        let percent = (data.len() * 100).checked_div(size).unwrap_or(0).min(100) as u8;
        if percent != told {
            told = percent;
            progress(percent);
        }
    }
    Ok((answer.status().as_u16(), data))
}

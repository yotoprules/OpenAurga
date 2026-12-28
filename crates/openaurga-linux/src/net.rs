//! Asks AURGA's website for the newest firmware and GitHub for the newest version of this program.

use openaurga_ui::update::{self, Release};
use std::time::Duration;

/// The build number of the newest firmware.
pub fn newest_firmware() -> Result<u64, String> {
    let (_, text) = fetch("www.aurga.com", "/fw/latest.txt").map_err(|e| no_answer("AURGA's website", &e))?;
    // The file holds the build number and a checksum, with a bar in between.
    text.split('|').next().and_then(|n| n.trim().parse().ok()).ok_or_else(|| "the website sent something unexpected.".into())
}

pub fn newest_release(running: &str) -> Result<Release, String> {
    let (status, text) = fetch(update::HOST, update::PATH).map_err(|e| no_answer("GitHub", &e))?;
    match status {
        200 => update::compare(&text, running),
        404 => Ok(Release::None),
        n => Err(format!("GitHub refused the request (error {n}).")),
    }
}

fn no_answer(who: &str, e: &ureq::Error) -> String {
    format!("{who} didn't answer ({e}).")
}

/// Gets a small file. Returns the status and the text.
fn fetch(host: &str, path: &str) -> Result<(u16, String), ureq::Error> {
    // Fails if it was done before, which is fine. It's marked as deprecated for lacking protection against
    // future quantum computers, which public version numbers don't need.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .https_only(true)
        .user_agent("OpenAurga")
        .build()
        .new_agent();
    let mut answer = agent.get(format!("https://{host}{path}")).call()?;
    let text = answer.body_mut().with_config().limit(1 << 20).lossy_utf8(true).read_to_string()?;
    Ok((answer.status().as_u16(), text))
}

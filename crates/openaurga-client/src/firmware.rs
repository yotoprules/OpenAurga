//! Installs AURGA's newest firmware, over the network only.
//!
//! The device never says whether it worked, so this asks for its build number afterwards.

use openaurga_text::{t, tf};
use crate::manage::{run, Channel, Direct, Info, Op, Outcome, Problem};
pub use openaurga_proto::manage::checksum as sum;
use openaurga_proto::manage as wire;
use std::io::Write;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// More than this isn't firmware for the device.
pub const MAX_IMAGE: usize = 256 << 20;
const MIN_IMAGE: usize = 64 << 10;
/// The official app sends pieces of this size, with a pause after each.
const PIECE: usize = 64 << 10;
const PAUSE: Duration = Duration::from_millis(20);
/// The official app tells the user to wait this long before using the device again.
const INSTALL_TIME: Duration = Duration::from_secs(80);
/// How long to look for the device after that.
const RETURN_TIME: Duration = Duration::from_secs(160);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Percent.
    Downloading(u8),
    Sending(u8),
    /// The device is on its own now. Percent of the usual time.
    Installing(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Nothing was changed.
    Before(Problem),
    /// The device may or may not have changed.
    Unclear(String),
}

fn before(text: impl Into<String>) -> Failure {
    Failure::Before(Problem::Other(text.into()))
}

/// Gets a file from a host by its path, at most [`MAX_IMAGE`] long. Reports percent.
pub type Fetch<'a> = &'a dyn Fn(&str, &str, &mut dyn FnMut(u8)) -> Result<Vec<u8>, String>;

/// Downloads and installs the newest firmware. Returns the build number that the device then reports.
pub fn update(ip: IpAddr, passcode: &str, fetch: Fetch, step: &mut dyn FnMut(Step)) -> Result<u64, Failure> {
    let (build, image) = prepare(&mut Direct(ip), passcode, fetch, step)?;
    send(ip, passcode, &image, step)?;
    let began = Instant::now();
    while began.elapsed() < INSTALL_TIME {
        step(Step::Installing((began.elapsed().as_secs() * 100 / INSTALL_TIME.as_secs()) as u8));
        sleep(Duration::from_secs(1));
    }
    step(Step::Installing(100));
    let mut seen = None;
    while began.elapsed() < INSTALL_TIME + RETURN_TIME {
        match load(&mut Direct(ip), passcode) {
            Ok(i) if i.build == build => return Ok(build),
            Ok(i) => seen = Some(i.build),
            // New firmware could have reset the passcode, but it is running.
            Err(Problem::Passcode) => return Err(Failure::Unclear(t("The AURGA is back but doesn't accept its passcode any more. Connect to see whether it was reset.").into())),
            Err(_) => {}
        }
        sleep(Duration::from_secs(5));
    }
    Err(Failure::Unclear(match seen {
        Some(b) => tf!("The AURGA is back, but still has build {b}. The update didn't take.", b),
        None => t("The AURGA hasn't come back yet. Leave it plugged in for ten more minutes, then search again. Its address may also have changed.").into(),
    }))
}

fn load(to: &mut dyn Channel, passcode: &str) -> Result<Info, Problem> {
    match run(to, &mut passcode.to_string(), &Op::Load)? {
        Outcome::Info(i) => Ok(i),
        _ => Err(Problem::Other(t("the AURGA sent an unexpected answer").into())),
    }
}

/// Everything that can go wrong without touching the device's firmware comes first.
fn prepare(to: &mut dyn Channel, passcode: &str, fetch: Fetch, step: &mut dyn FnMut(Step)) -> Result<(u64, Vec<u8>), Failure> {
    let now = load(to, passcode).map_err(Failure::Before)?;
    step(Step::Downloading(0));
    let (host, path) = wire::FIRMWARE_LATEST;
    let text = fetch(host, path, &mut |_| {}).map_err(before)?;
    let (build, sum) = wire::read_latest(&String::from_utf8_lossy(&text)).ok_or_else(|| before(tf!("{who} sent something unexpected.", who = t("AURGA's website"))))?;
    let sum = sum.ok_or_else(|| before(t("AURGA's website gave no checksum for the firmware")))?;
    if build <= now.build {
        return Err(before(t("this AURGA already has the newest firmware")));
    }
    let (host, path) = wire::FIRMWARE_IMAGE;
    let image = fetch(host, path, &mut |p| step(Step::Downloading(p))).map_err(before)?;
    if image.len() < MIN_IMAGE || image.len() > MAX_IMAGE || wire::checksum(&image) != sum {
        return Err(before(t("the download was damaged. Try again.")));
    }
    Ok((build, image))
}

fn send(ip: IpAddr, passcode: &str, image: &[u8], step: &mut dyn FnMut(Step)) -> Result<(), Failure> {
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| before(e.to_string()))?;
    step(Step::Sending(0));
    let answer = Direct(ip).ask(&wire::update_firmware(passcode, &nonce), Duration::from_secs(1)).map_err(before)?;
    if let Some(a) = answer {
        wire::read_result(&a).map_err(|r| Failure::Before(r.into()))?;
    }
    sleep(Duration::from_secs(1));
    let to = SocketAddr::new(ip, wire::FIRMWARE_PORT);
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(4))
        .map_err(|e| before(tf!("the AURGA didn't get ready for the firmware ({reason}). Restart it before you try again", reason = e)))?;
    let broke = |e: std::io::Error| {
        Failure::Unclear(tf!("The connection broke while the firmware was being sent ({reason}). Leave the AURGA plugged in for ten minutes before you do anything else, then search for it again.", reason = e))
    };
    s.set_write_timeout(Some(Duration::from_secs(30))).map_err(broke)?;
    s.write_all(&wire::firmware_header(image.len() as u32, &wire::checksum(image))).map_err(broke)?;
    for (i, piece) in image.chunks(PIECE).enumerate() {
        s.write_all(piece).map_err(broke)?;
        step(Step::Sending(((i * PIECE + piece.len()) * 100 / image.len()) as u8));
        sleep(PAUSE);
    }
    s.flush().map_err(broke)?;
    // Closing at once could cut off what is still on its way.
    sleep(Duration::from_secs(2));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Device(u64);

    impl Channel for Device {
        fn ask(&mut self, _: &str, _: Duration) -> Result<Option<String>, String> {
            Ok(Some(format!("rc=\"0\" name=\"41\" network_password=\"\" channel=\"36\" build=\"{}\"", self.0)))
        }
    }

    fn try_with(has: u64, latest: &str, image: Vec<u8>) -> Result<(u64, Vec<u8>), Failure> {
        let fetch = |_: &str, path: &str, _: &mut dyn FnMut(u8)| {
            Ok(if path.ends_with("txt") { latest.as_bytes().to_vec() } else { image.clone() })
        };
        prepare(&mut Device(has), "", &fetch, &mut |_| {})
    }

    #[test]
    fn only_newer_and_undamaged_firmware_gets_through() {
        let image = vec![7; MIN_IMAGE];
        let sum = wire::to_hex(&wire::checksum(&image));
        assert_eq!(try_with(5, &format!("6|{sum}"), image.clone()), Ok((6, image.clone())));
        let mut damaged = image.clone();
        damaged[9] = 0;
        for (has, latest, image) in [
            (6, format!("6|{sum}"), image.clone()),
            (5, "6".into(), image.clone()),
            (5, "<html>".into(), image.clone()),
            (5, format!("6|{sum}"), damaged),
            (5, format!("6|{}", wire::to_hex(&wire::checksum(b"x"))), b"x".to_vec()),
        ] {
            assert!(matches!(try_with(has, &latest, image), Err(Failure::Before(_))));
        }
    }
}

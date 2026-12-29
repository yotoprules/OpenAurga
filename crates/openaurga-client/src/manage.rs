//! Reads and changes the AURGA's own settings, over the network or Bluetooth.

use openaurga_text::{t, tf};
pub use openaurga_proto::manage::*;
pub use openaurga_proto::regions::{region, regions, Region};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const ANSWER_TIME: Duration = Duration::from_secs(10);
/// How long to wait for an answer to a command that makes the device go away.
const GOODBYE_TIME: Duration = Duration::from_secs(2);
/// The device needs this long to look for networks. The official app waits as long.
const SCAN_TIME: Duration = Duration::from_secs(5);
/// How long to watch whether the device gets onto a network, and how often to ask.
const JOIN_TIME: Duration = Duration::from_secs(30);
const JOIN_STEP: Duration = Duration::from_secs(3);
const MAX_ANSWER: usize = 64 * 1024;

/// A way to hand a command to the device.
pub trait Channel {
    /// Returns `None` if the device took the command but sent no answer in time.
    fn ask(&mut self, command: &str, wait: Duration) -> Result<Option<String>, String>;
}

/// Commands over the network. Every one uses a connection of its own, as the device expects.
pub struct Direct(pub IpAddr);

impl Channel for Direct {
    fn ask(&mut self, command: &str, wait: Duration) -> Result<Option<String>, String> {
        let silent = |e: std::io::Error| tf!("the AURGA didn't answer over the network ({reason})", reason = e);
        let to = SocketAddr::new(self.0, MANAGE_PORT);
        let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(4)).map_err(silent)?;
        s.set_write_timeout(Some(ANSWER_TIME)).map_err(silent)?;
        s.write_all(format!("{}\n", command.trim_end_matches('\n')).as_bytes()).map_err(silent)?;
        let end = Instant::now() + wait;
        let mut answer = Vec::new();
        let mut part = [0; 4096];
        while !answer.contains(&b'\n') && answer.len() < MAX_ANSWER {
            let left = end.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            s.set_read_timeout(Some(left)).map_err(silent)?;
            match s.read(&mut part) {
                Ok(n) if n > 0 => answer.extend(&part[..n]),
                _ => break,
            }
        }
        let text = String::from_utf8_lossy(&answer);
        Ok(text.split('\n').next().map(str::trim).filter(|t| !t.is_empty()).map(Into::into))
    }
}

/// A connection to the device's Bluetooth characteristic.
pub trait Pieces {
    /// Writes up to 20 bytes and waits until the device has them.
    fn write(&mut self, piece: &[u8]) -> Result<(), String>;
    /// The next piece that the device sent, or `None` if there is none in time.
    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String>;
}

pub struct Bluetooth<P>(pub P);

impl<P: Pieces> Channel for Bluetooth<P> {
    fn ask(&mut self, command: &str, wait: Duration) -> Result<Option<String>, String> {
        // Drops what is left of an earlier answer that came too late.
        while self.0.next(Duration::ZERO)?.is_some() {}
        for p in pieces(command) {
            self.0.write(&p)?;
        }
        let end = Instant::now() + wait;
        let mut answer = Collector::default();
        loop {
            let Some(p) = self.0.next(end.saturating_duration_since(Instant::now()))? else { return Ok(None) };
            if let Some(result) = answer.push(&p) {
                return result.map(Some).map_err(|e| e.to_string());
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Op {
    Load,
    Save { before: Settings, after: Settings },
    /// Looks for WiFi networks, which takes some seconds.
    Networks,
    Join(Join),
    Forget { name: String, station: String },
    UsbSpeed(u8),
    /// The configuration, or an empty text to turn it off.
    WireGuard(String),
    Restart,
    FactoryReset,
}

impl Op {
    /// For the log. Never shows what the user typed.
    pub fn name(&self) -> &'static str {
        match self {
            Op::Load => "load",
            Op::Save { .. } => "save",
            Op::Networks => "look for networks",
            Op::Join(_) => "join a network",
            Op::Forget { .. } => "forget a network",
            Op::UsbSpeed(_) => "USB mode",
            Op::WireGuard(_) => "WireGuard",
            Op::Restart => "restart",
            Op::FactoryReset => "factory reset",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The device's settings as they are now.
    Info(Info),
    Networks(Vec<Network>),
    /// The device is on the network with this address, or hasn't been seen there yet.
    Joined(Option<String>),
    /// It was done, and the device goes away for a while.
    Away,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The passcode wasn't accepted.
    Passcode,
    Other(String),
}

impl From<Refusal> for Problem {
    fn from(r: Refusal) -> Self {
        match r {
            Refusal::Passcode => Problem::Passcode,
            r => Problem::Other(r.to_string()),
        }
    }
}

type Answer<T> = Result<T, Problem>;

struct Talk<'a> {
    to: &'a mut dyn Channel,
    passcode: &'a mut String,
}

impl Talk<'_> {
    fn send(&mut self, wait: Duration, command: impl FnOnce(&str, &[u8; 16]) -> String) -> Answer<Option<String>> {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).map_err(|e| Problem::Other(e.to_string()))?;
        self.to.ask(&command(self.passcode, &nonce), wait).map_err(Problem::Other)
    }

    fn ask(&mut self, command: impl FnOnce(&str, &[u8; 16]) -> String) -> Answer<String> {
        self.send(ANSWER_TIME, command)?.ok_or_else(|| Problem::Other(t("the AURGA didn't answer in time").into()))
    }

    fn load(&mut self) -> Answer<Info> {
        Ok(read_info(&self.ask(get_info)?)?)
    }

    fn save(&mut self, before: &Settings, after: &Settings) -> Answer<Outcome> {
        // The device takes all settings at once, so one that changed elsewhere meanwhile would be undone.
        let now = self.load()?;
        if now.settings != *before {
            return Err(Problem::Other(t("the settings were changed from somewhere else meanwhile. Open them again").into()));
        }
        if let Some(p) = problem(after) {
            return Err(Problem::Other(p.trim_end_matches(['.', '。', '।']).into()));
        }
        read_result(&self.ask(|p, n| set_info(p, n, after))?)?;
        let old = std::mem::replace(self.passcode, after.passcode.clone());
        // The device restarts by itself for these.
        if (&before.name, &before.hotspot_password, &before.country) != (&after.name, &after.hotspot_password, &after.country) {
            return Ok(Outcome::Away);
        }
        thread::sleep(Duration::from_millis(500));
        match self.load() {
            Ok(i) => Ok(Outcome::Info(i)),
            Err(Problem::Passcode) => {
                *self.passcode = old;
                Err(Problem::Other(t("the AURGA didn't take the new passcode. The old one still counts").into()))
            }
            Err(Problem::Other(_)) => Ok(Outcome::Away),
        }
    }

    fn join(&mut self, j: &Join) -> Answer<Outcome> {
        if let Some(p) = join_problem(j) {
            return Err(Problem::Other(p.trim_end_matches(['.', '。', '।']).into()));
        }
        read_result(&self.ask(|p, n| join_network(p, n, j))?)?;
        // Over the network, the device usually disappears from its old address here.
        let end = Instant::now() + JOIN_TIME;
        while Instant::now() < end {
            thread::sleep(JOIN_STEP);
            if let Ok(i) = self.load() {
                if i.network == j.name && i.on_network() {
                    return Ok(Outcome::Joined(Some(i.ip)));
                }
            }
        }
        Ok(Outcome::Joined(None))
    }

    /// For commands after which the device goes away, maybe before it has answered.
    fn goodbye(&mut self, command: impl FnOnce(&str, &[u8; 16]) -> String) -> Answer<Outcome> {
        if let Some(answer) = self.send(GOODBYE_TIME, command)? {
            read_result(&answer)?;
        }
        Ok(Outcome::Away)
    }
}

/// Does one thing. Takes from a moment up to half a minute. `passcode` changes when the device's does.
pub fn run(to: &mut dyn Channel, passcode: &mut String, op: &Op) -> Answer<Outcome> {
    let mut t = Talk { to, passcode };
    match op {
        Op::Load => t.load().map(Outcome::Info),
        Op::Save { before, after } => t.save(before, after),
        Op::Networks => {
            read_result(&t.ask(scan_networks)?)?;
            thread::sleep(SCAN_TIME);
            Ok(Outcome::Networks(read_networks(&t.ask(get_networks)?)?))
        }
        Op::Join(j) => t.join(j),
        Op::Forget { name, station } => {
            read_result(&t.ask(|p, n| forget_network(p, n, name, station))?)?;
            Ok(Outcome::Away)
        }
        Op::UsbSpeed(s) => t.goodbye(|p, n| set_usb_speed(p, n, *s)),
        Op::WireGuard(config) => {
            read_result(&t.ask(|p, n| set_wireguard(p, n, config))?)?;
            t.load().map(Outcome::Info)
        }
        Op::Restart => t.goodbye(restart),
        Op::FactoryReset => t.goodbye(factory_reset),
    }
}

/// What a [`Manager`] reports.
pub enum Report {
    /// The connection stands.
    Opened,
    /// It couldn't be made.
    Closed(String),
    /// The result of an operation, and the passcode that counts from now on.
    Done { op: Op, result: Answer<Outcome>, passcode: String },
}

/// Does operations one after the other on a thread of its own, which ends when this is dropped.
pub struct Manager {
    orders: Sender<(Op, Option<String>)>,
    reports: Receiver<Report>,
}

impl Manager {
    /// `open` makes the connection. `wake` is called whenever there is a report to fetch.
    pub fn start(
        open: impl FnOnce() -> Result<Box<dyn Channel>, String> + Send + 'static,
        mut passcode: String,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (orders, to_do) = channel::<(Op, Option<String>)>();
        let (tell, reports) = channel();
        thread::spawn(move || {
            let report = |r| {
                let heard = tell.send(r).is_ok();
                wake();
                heard
            };
            let mut to = match open() {
                Ok(c) => c,
                Err(e) => {
                    report(Report::Closed(e));
                    return;
                }
            };
            if !report(Report::Opened) {
                return;
            }
            while let Ok((op, new)) = to_do.recv() {
                passcode = new.unwrap_or(passcode);
                let result = run(to.as_mut(), &mut passcode, &op);
                if !report(Report::Done { op, result, passcode: passcode.clone() }) {
                    return;
                }
            }
        });
        Self { orders, reports }
    }

    /// `passcode` replaces the one used so far.
    pub fn order(&self, op: Op, passcode: Option<String>) {
        let _ = self.orders.send((op, passcode));
    }

    pub fn report(&self) -> Option<Report> {
        match self.reports.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Answers with what it was given, in turn, and keeps the commands.
    #[derive(Default)]
    struct Script {
        answers: VecDeque<Option<String>>,
        asked: Vec<String>,
    }

    impl Channel for Script {
        fn ask(&mut self, command: &str, _: Duration) -> Result<Option<String>, String> {
            self.asked.push(command.split(" key=").next().unwrap().into());
            self.answers.pop_front().ok_or_else(|| "gone".into())
        }
    }

    fn script(answers: &[&str]) -> Script {
        Script { answers: answers.iter().map(|a| Some(a.to_string())).collect(), asked: Vec::new() }
    }

    const OK: &str = "rc=\"0\"";
    const WRONG: &str = "rc=\"2\"";

    fn info(name: &str) -> String {
        format!("rc=\"0\" name=\"{}\" network_password=\"\" channel=\"36\" country=\"GB\"", to_hex(name.as_bytes()))
    }

    fn settings(name: &str, passcode: &str) -> Settings {
        Settings { name: name.into(), passcode: passcode.into(), country: "GB".into(), channel: 36, ..Default::default() }
    }

    fn save(to: &mut Script, passcode: &mut String, after: Settings) -> Answer<Outcome> {
        run(to, passcode, &Op::Save { before: settings("A", ""), after })
    }

    #[test]
    fn a_new_passcode_only_counts_if_the_device_took_it() {
        let mut code = String::new();
        let mut s = script(&[&info("A"), OK, &info("A")]);
        assert!(matches!(save(&mut s, &mut code, settings("A", "new1")), Ok(Outcome::Info(_))));
        assert_eq!(code, "new1");
        assert_eq!(s.asked, ["get device_info", "set device_info", "get device_info"]);

        for answers in [&[&info("A"), WRONG][..], &[&info("A"), OK, WRONG], &[&info("A"), "rc=\"5\""]] {
            let mut code = "old1".to_string();
            assert!(save(&mut script(answers), &mut code, settings("A", "new1")).is_err());
            assert_eq!(code, "old1");
        }
    }

    #[test]
    fn nothing_is_saved_over_changes_from_elsewhere_or_with_mistakes() {
        let mut s = script(&[&info("B"), OK]);
        assert!(save(&mut s, &mut String::new(), settings("C", "")).is_err());
        assert_eq!(s.asked, ["get device_info"]);
        let mut s = script(&[&info("A"), OK]);
        assert!(save(&mut s, &mut String::new(), settings("A", "1")).is_err());
        assert_eq!(s.asked, ["get device_info"]);
    }

    #[test]
    fn a_new_name_restarts_the_device() {
        let mut s = script(&[&info("A"), OK]);
        assert!(matches!(save(&mut s, &mut String::new(), settings("B", "")), Ok(Outcome::Away)));
    }

    #[test]
    fn going_away_needs_no_answer() {
        for (answer, fine) in [(None, true), (Some(OK), true), (Some(WRONG), false)] {
            let mut s = Script { answers: [answer.map(Into::into)].into(), asked: Vec::new() };
            assert_eq!(run(&mut s, &mut String::new(), &Op::Restart).is_ok(), fine);
        }
        assert!(run(&mut Script::default(), &mut String::new(), &Op::FactoryReset).is_err());
    }

    struct Radio {
        waiting: VecDeque<Vec<u8>>,
        heard: Collector,
    }

    impl Pieces for Radio {
        fn write(&mut self, piece: &[u8]) -> Result<(), String> {
            // The device's answers begin with four bytes more, so the text is given those to be readable here.
            if piece[0] & 0x40 != 0 {
                self.heard.push(&[0x44, 15, 0, 0, 0]);
            }
            if let Some(Ok(text)) = self.heard.push(&[&[piece[0] & !0x40], &piece[1..]].concat()) {
                self.waiting.extend(pieces(&format!("\u{f}\0\0\0you said {text}")));
            }
            Ok(())
        }

        fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
            Ok(self.waiting.pop_front())
        }
    }

    #[test]
    fn bluetooth_carries_long_commands_and_drops_old_answers() {
        let mut b = Bluetooth(Radio { waiting: pieces("\u{f}\0\0\0old").into(), heard: Collector::default() });
        let long = "x".repeat(300);
        assert_eq!(b.ask(&long, ANSWER_TIME), Ok(Some(format!("you said {long}"))));
        assert_eq!(b.ask("short", ANSWER_TIME), Ok(Some("you said short".into())));
    }
}

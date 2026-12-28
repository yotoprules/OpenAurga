mod session;

use openaurga_proto::session::{keyboard, Command, HandshakeReply};
use openaurga_proto::SESSION_PORT;
use openaurga_client::discover::{discover, nearby, Device};
use openaurga_client::link::Link;
use session::{Measured, Session};
use std::fmt::Display;
use std::io::{self, Write};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CAPS_LOCK: u8 = 57;

const HELP: &str = "openaurga-probe: checks a connection to an AURGA Viewer on your local network

Usage: openaurga-probe [--ip ADDRESS] [--seconds N]

  --ip ADDRESS   connect to this address instead of searching
  --seconds N    length of each video test (default 10)";

/// Prints to the screen and keeps a copy for the report file.
#[derive(Default)]
struct Report(String);

impl Report {
    fn say(&mut self, line: impl Display) {
        println!("{line}");
        self.note(line);
    }

    fn note(&mut self, line: impl Display) {
        self.0.push_str(&format!("{line}\r\n"));
    }
}

fn ask(question: &str) -> String {
    print!("{question}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
    line.trim().to_string()
}

struct Options {
    ip: Option<IpAddr>,
    time: Duration,
}

fn options() -> Result<Option<Options>, String> {
    let mut o = Options { ip: None, time: Duration::from_secs(10) };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--ip" => o.ip = Some(args.next().and_then(|v| v.parse().ok()).ok_or("--ip needs an address")?),
            "--seconds" => {
                let n = args.next().and_then(|v| v.parse().ok()).filter(|n| (1..=60).contains(n));
                o.time = Duration::from_secs(n.ok_or("--seconds needs a number from 1 to 60")?);
            }
            "--help" | "-h" => return Ok(None),
            _ => return Err(format!("unknown option {a}")),
        }
    }
    Ok(Some(o))
}

fn choose(found: Vec<Device>) -> Device {
    if found.len() == 1 {
        return found.into_iter().next().unwrap();
    }
    for (i, d) in found.iter().enumerate() {
        println!("  {}. {} at {}", i + 1, d.name(), d.ip);
    }
    loop {
        if let Some(d) = ask("Which one? ").parse::<usize>().ok().and_then(|n| found.get(n.wrapping_sub(1))) {
            return d.clone();
        }
    }
}

fn find(link: &Link, ip: Option<IpAddr>, r: &mut Report) -> Result<IpAddr, String> {
    println!("Looking for your AURGA...");
    let mut found = discover(link, &ip.map_or_else(nearby, |ip| vec![ip]));
    if found.is_empty() && ip.is_none() {
        r.note(format!("nothing answered on {} addresses", nearby().len()));
        println!("I couldn't find it automatically.");
        let typed = ask("Type its IP address, or press Enter to stop: ");
        let ip = typed.parse().map_err(|_| "No AURGA found.".to_string())?;
        found = discover(link, &[ip]);
        if found.is_empty() {
            r.say("It did not answer the search, but I'll try to connect anyway.");
            return Ok(ip);
        }
    }
    if found.is_empty() {
        r.say("It did not answer the search, but I'll try to connect anyway.");
        return Ok(ip.unwrap());
    }
    let d = choose(found);
    r.say(format!("Found \"{}\" at {}", d.name(), d.ip));
    for (k, v) in &d.reply.fields {
        // Identifiers are not needed to understand the protocol.
        let v = if matches!(k.as_str(), "id" | "account") { "(hidden)" } else { v };
        r.note(format!("  {k} = {v}"));
    }
    if d.reply.major_version().is_some_and(|v| v < 2) {
        r.say("Its firmware uses the older connection, which this tool doesn't support.");
        return Err("Firmware too old for this tool.".into());
    }
    Ok(d.ip)
}

fn login(s: &mut Session, r: &mut Report) -> Result<(), String> {
    println!("Connecting...");
    let mut reply = s.connect("")?;
    for attempt in 0.. {
        match reply {
            HandshakeReply::Accepted(a) => {
                r.say("Logged in.");
                r.note(format!(
                    "  passcode used = {}, protocol = {}, audio = {:?}, video = {}, codec = {}, parameter sets = {} bytes",
                    attempt > 0,
                    a.protocol,
                    a.audio,
                    a.has_video,
                    if a.hevc { "H.265" } else { "H.264" },
                    a.parameter_sets.len()
                ));
                return s.start(&a);
            }
            HandshakeReply::PasscodeNeeded if attempt < 3 => {
                println!("{}", if attempt == 0 { "It needs a passcode." } else { "That passcode was not accepted." });
                let code = rpassword::prompt_password("Passcode (nothing shows as you type): ")
                    .map_err(|e| format!("Could not read the passcode: {e}"))?;
                reply = s.connect(code.trim())?;
            }
            HandshakeReply::PasscodeNeeded => return Err("The passcode was not accepted.".into()),
            HandshakeReply::AccountNeeded => {
                return Err("The device wants an AURGA account login, which this tool doesn't support yet.".into())
            }
            HandshakeReply::Unknown(n) => return Err(format!("The device refused the login with status {n}.")),
        }
    }
    unreachable!()
}

fn describe(m: &Measured, name: &str, time: Duration, r: &mut Report) {
    r.say(format!("{name}: {:.1} frames per second", m.frames.len() as f64 / time.as_secs_f64()));
    let mut gaps: Vec<f64> = m.frames.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect();
    gaps.sort_by(f64::total_cmp);
    if let Some(max) = gaps.last() {
        r.note(format!(
            "  gap between frames: median {:.1} ms, 95% under {:.1} ms, longest {max:.1} ms",
            gaps[gaps.len() / 2],
            gaps[gaps.len() * 95 / 100]
        ));
    }
    r.note(format!(
        "  {:.1} Mbit/s, {} keyframes, checksums {} good {} bad, longest silence {} ms",
        m.bytes as f64 * 8.0 / 1e6 / time.as_secs_f64(),
        m.keyframes,
        m.checksum_ok,
        m.checksum_bad,
        m.longest_silence.as_millis()
    ));
    r.note(format!("  audio: {} packets, {} bytes", m.audio_packets, m.audio_bytes));
    r.note(format!("  latency report (capture, encoder, to network, network): {:?}", m.latency));
    r.note(format!("  packets by type: {:?}, HDMI changes: {:?}", m.kinds, m.signal_changes));
}

fn run(o: &Options, stamp: u64, r: &mut Report) -> Result<(), String> {
    let link = Link::open().map_err(|e| format!("Could not open a network socket: {e}"))?;
    r.note(format!("local port = {}", link.port));
    let ip = find(&link, o.ip, r)?;
    let mut s = Session::new(&link, SocketAddr::new(ip, SESSION_PORT));
    login(&mut s, r)?;

    println!("\nPlay something that moves all the time on the connected computer, such as a 60fps video.");
    s.ask("Press Enter when it's playing. ");
    if !s.alive() {
        return Err("The device closed the connection while waiting.".into());
    }

    let secs = o.time.as_secs();
    println!("\nMeasuring for {secs} seconds at the device's own setting...");
    let before = s.measure(o.time, |_| false);
    describe(&before, "Device's own setting", o.time, r);

    println!("Asking for 60fps and measuring for {secs} seconds...");
    let taken = s.command(Command::FrameRate(60));
    let after = s.measure(o.time, |_| false);
    describe(&after, "After asking for 60fps", o.time, r);
    r.note(format!("  60fps command acknowledged = {taken}"));

    let asked = s.command(Command::Refresh);
    let refresh = s.measure(Duration::from_secs(2), |m| m.keyframes > 0);
    r.note(format!("refresh: acknowledged = {asked}, keyframe within 2 s = {}", refresh.keyframes > 0));
    r.note(format!("video blocks: {:?}", s.video.stats));

    if !s.recording.is_empty() {
        let name = format!("aurga-{stamp}.{}", if s.hevc { "h265" } else { "h264" });
        match std::fs::write(&name, &s.recording) {
            Ok(()) => r.say(format!("Saved the video as {name}")),
            Err(e) => r.say(format!("Could not save the video: {e}")),
        }
    }
    if before.frames.is_empty() && after.frames.is_empty() {
        r.say("No video arrived. Check that the connected computer is on and sending a picture.");
    }

    println!("\nKeyboard test: this turns Caps Lock on for two seconds, then off, on the connected computer.");
    if s.ask("Run it? (y/n) ").eq_ignore_ascii_case("y") {
        let mut acks = 0;
        for _ in 0..2 {
            for key in [CAPS_LOCK, 0] {
                acks += u32::from(s.input(keyboard(0, [key, 0, 0, 0, 0, 0])));
                s.measure(Duration::from_millis(60), |_| false);
            }
            s.measure(Duration::from_secs(2), |_| false);
        }
        let seen = s.ask("Did Caps Lock turn on and off there? (y/n) ");
        r.say(format!("Keyboard test: {acks} of 4 key reports acknowledged, seen working = {seen}"));
    }

    // Hand the frame rate back to the device. 0 is the official clients' automatic setting.
    s.command(Command::FrameRate(0));
    r.note(format!("connection still up at the end = {}", s.alive()));
    Ok(())
}

fn main() {
    let o = match options() {
        Ok(Some(o)) => o,
        Ok(None) => return println!("{HELP}"),
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut r = Report::default();
    r.note(format!("openaurga-probe {}", env!("CARGO_PKG_VERSION")));
    if let Err(e) = run(&o, stamp, &mut r) {
        r.say(format!("Stopped: {e}"));
    }
    let name = format!("aurga-{stamp}-report.txt");
    match std::fs::write(&name, &r.0) {
        Ok(()) => println!("\nSaved the details as {name}"),
        Err(e) => println!("\nCould not save the report ({e}). Here it is:\n\n{}", r.0),
    }
    ask("Press Enter to close. ");
}

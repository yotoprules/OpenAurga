use openaurga_client::link::Link;
use openaurga_proto::packet::{kind, parse_datagram, u32_at, Packet};
use openaurga_proto::session::{handshake, parse_handshake_reply, Accepted, Command, HandshakeReply};
use openaurga_proto::video::{is_keyframe, Assembler, Frame};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

const REPEAT: Duration = Duration::from_millis(500);
const GIVE_UP: Duration = Duration::from_secs(4);
const INPUT_REPEAT: Duration = Duration::from_millis(20);
const PATIENCE: Duration = Duration::from_millis(100);

/// What arrived during one stretch of the test.
#[derive(Default)]
pub struct Measured {
    pub frames: Vec<Instant>,
    pub bytes: u64,
    pub keyframes: u32,
    pub checksum_ok: u32,
    pub checksum_bad: u32,
    pub audio_packets: u32,
    pub audio_bytes: u64,
    pub longest_silence: Duration,
    pub latency: Option<[u32; 4]>,
    pub kinds: BTreeMap<u8, u32>,
    pub signal_changes: Vec<bool>,
}

pub struct Session<'a> {
    link: &'a Link,
    device: SocketAddr,
    next_no: u32,
    input_no: u32,
    input_acked: u32,
    acked: Vec<(u8, u32)>,
    replies: Vec<Packet>,
    last_heard: Instant,
    seen_status: BTreeMap<u8, u32>,
    pub video: Assembler,
    pub hevc: bool,
    pub measured: Measured,
    /// Video in the order it should be decoded.
    pub recording: Vec<u8>,
}

impl<'a> Session<'a> {
    pub fn new(link: &'a Link, device: SocketAddr) -> Self {
        let mut r = [0u8; 2];
        let _ = getrandom::getrandom(&mut r);
        Self {
            link,
            device,
            next_no: u32::from(u16::from_le_bytes(r)) % 10000,
            input_no: 0,
            input_acked: 0,
            acked: Vec::new(),
            replies: Vec::new(),
            last_heard: Instant::now(),
            seen_status: BTreeMap::new(),
            video: Assembler::default(),
            hevc: false,
            measured: Measured::default(),
            recording: Vec::new(),
        }
    }

    pub fn connect(&mut self, passcode: &str) -> Result<HandshakeReply, String> {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
        let body = handshake(passcode, nonce).ok_or("The passcode is longer than 16 characters.")?;
        self.replies.clear();
        if !self.reliable(kind::HANDSHAKE, body) {
            return Err("The device did not answer the login request.".into());
        }
        let reply = self.replies.last().and_then(parse_handshake_reply);
        reply.ok_or_else(|| "The device sent a login reply I could not read.".into())
    }

    pub fn start(&mut self, a: &Accepted) -> Result<(), String> {
        self.hevc = a.hevc;
        self.recording.extend(&a.parameter_sets);
        if !self.reliable(kind::READY, Vec::new()) {
            return Err("The device accepted the login but did not start the session.".into());
        }
        for c in [Command::Wake, Command::Audio(true), Command::Input(true), Command::Refresh] {
            self.command(c);
        }
        Ok(())
    }

    /// Sends a command and says whether the device acknowledged it.
    pub fn command(&mut self, c: Command) -> bool {
        self.reliable(kind::COMMAND, c.payload())
    }

    fn reliable(&mut self, k: u8, body: Vec<u8>) -> bool {
        self.next_no += 1;
        let wire = Packet::new(k, self.next_no, body).encode();
        self.until_acked(&wire, REPEAT, |s| s.acked.contains(&(k, s.next_no)))
    }

    pub fn input(&mut self, record: Vec<u8>) -> bool {
        self.input_no += 1;
        let wire = Packet::new(kind::INPUT, self.input_no, record).encode();
        self.until_acked(&wire, INPUT_REPEAT, |s| s.input_acked == s.input_no)
    }

    fn until_acked(&mut self, wire: &[u8], repeat: Duration, done: impl Fn(&Self) -> bool) -> bool {
        self.acked.clear();
        let begin = Instant::now();
        while begin.elapsed() < GIVE_UP {
            self.link.send(wire, self.device);
            let sent = Instant::now();
            while sent.elapsed() < repeat {
                self.pump(Duration::from_millis(2));
                if done(self) {
                    return true;
                }
            }
        }
        false
    }

    pub fn alive(&self) -> bool {
        self.last_heard.elapsed() < GIVE_UP
    }

    /// Runs the session for a while and returns what arrived.
    pub fn measure(&mut self, time: Duration, stop: impl Fn(&Measured) -> bool) -> Measured {
        self.measured = Measured::default();
        let begin = Instant::now();
        while begin.elapsed() < time && self.alive() && !stop(&self.measured) {
            self.pump(Duration::from_millis(2));
        }
        std::mem::take(&mut self.measured)
    }

    /// Asks a question while the session keeps running, since the device expects constant replies.
    pub fn ask(&mut self, question: &str) -> String {
        let question = question.to_string();
        let answer = std::thread::spawn(move || crate::ask(&question));
        while !answer.is_finished() {
            self.pump(Duration::from_millis(2));
        }
        answer.join().unwrap_or_default()
    }

    fn pump(&mut self, wait: Duration) {
        let mut next = self.link.receive(wait);
        while let Some(d) = next {
            if d.from == self.device {
                self.measured.longest_silence =
                    self.measured.longest_silence.max(d.at.saturating_duration_since(self.last_heard));
                self.last_heard = d.at;
                for p in parse_datagram(&d.data) {
                    self.handle(p, d.at);
                }
            }
            next = self.link.receive(Duration::ZERO);
        }
        let now = Instant::now();
        for ack in self.video.poll(now) {
            self.link.send(&ack, self.device);
        }
        while let Some(f) = self.video.next_frame(now, PATIENCE) {
            self.frame(f, now);
        }
    }

    fn handle(&mut self, p: Packet, at: Instant) {
        *self.measured.kinds.entry(p.kind).or_default() += 1;
        match p.kind {
            kind::VIDEO | kind::PARITY => {
                for ack in self.video.push(&p, at) {
                    self.link.send(&ack, self.device);
                }
                while let Some(f) = self.video.next_frame(at, PATIENCE) {
                    self.frame(f, at);
                }
            }
            kind::AUDIO => {
                self.measured.audio_packets += 1;
                self.measured.audio_bytes += p.payload.len() as u64;
            }
            kind::INPUT => self.input_acked = p.no,
            kind::HANDSHAKE | kind::READY | kind::COMMAND => {
                self.acked.push((p.kind, p.no));
                if p.kind == kind::HANDSHAKE {
                    self.replies.push(p);
                }
            }
            kind::LATENCY => {
                self.link.send(&p.echo().encode(), self.device);
                if let [Some(a), Some(b), Some(c), Some(d)] = [0, 4, 8, 12].map(|i| u32_at(&p.payload, i)) {
                    self.video.set_round_trip_us(d);
                    self.measured.latency = Some([a, b, c, d]);
                }
            }
            kind::HDMI | kind::AUDIO_FORMAT => {
                self.link.send(&p.echo().encode(), self.device);
                let new = self.seen_status.insert(p.kind, p.no) != Some(p.no);
                if new && p.kind == kind::HDMI {
                    self.measured.signal_changes.push(p.id == 1);
                    self.video.reset();
                    if p.id == 1 {
                        self.recording.extend(&p.payload);
                        // Not waited for: this runs while another packet may be in flight.
                        self.next_no += 1;
                        let r = Packet::new(kind::COMMAND, self.next_no, Command::Refresh.payload());
                        self.link.send(&r.encode(), self.device);
                    }
                }
            }
            _ => {}
        }
    }

    fn frame(&mut self, f: Frame, at: Instant) {
        let m = &mut self.measured;
        m.frames.push(at);
        m.bytes += f.data.len() as u64;
        m.keyframes += u32::from(is_keyframe(&f.data, self.hevc));
        match f.checksum_ok {
            Some(true) => m.checksum_ok += 1,
            Some(false) => m.checksum_bad += 1,
            None => {}
        }
        self.recording.extend(f.data);
    }
}

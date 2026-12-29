use openaurga_text::{t, tf};
use crate::bandwidth::{Automatic, AUTOMATIC};
use crate::discover::{discover, nearby};
use crate::input::{InputEvent, InputQueue};
use crate::link::{Datagram, Incoming, Link};
use crate::{u32_pair, Control, Event, Options, State, Stats, Target, QUIET, SLOW_FRAME};
use openaurga_proto::packet::{kind, parse_datagram, u32_at, Packet};
use openaurga_proto::session::{handshake, parse_handshake_reply, Command, HandshakeReply};
use openaurga_proto::video::{is_keyframe, Assembler, Frame};
use openaurga_proto::SESSION_PORT;
use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::thread;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(2);
const REPEAT: Duration = Duration::from_millis(200);
/// How long one reliable packet is repeated before it counts as failed.
const GIVE_UP: Duration = Duration::from_secs(4);
/// The device normally sends several packets a second, so this long without one means trouble.
const SILENCE: Duration = Duration::from_secs(2);
/// The same while it still answers commands, as a device does that no longer knows about the session.
const NO_STREAM: Duration = Duration::from_secs(6);
const PATIENCE: Duration = Duration::from_millis(100);
/// Time for a requested keyframe to arrive before asking again.
const KEYFRAME_WAIT: Duration = Duration::from_millis(400);

type OnEvent = Box<dyn FnMut(Event) + Send>;

struct Flight {
    kind: u8,
    no: u32,
    wire: Vec<u8>,
    began: Instant,
    sent: Instant,
}

pub(crate) struct Worker {
    link: Link<Control>,
    target: Target,
    options: Options,
    on_event: OnEvent,
    state: State,
    ever_connected: bool,
    failed_logins: u32,
    last_heard: Instant,
    /// When the device last sent something on its own account.
    last_stream: Instant,
    /// Whether the connected computer sends a picture.
    signal: bool,

    next_no: u32,
    queue: VecDeque<(u8, Vec<u8>)>,
    flight: Option<Flight>,

    input: InputQueue,
    last_keys: Option<InputEvent>,
    /// Set while the bandwidth is chosen here.
    automatic: Option<Automatic>,
    video: Assembler,
    hevc: bool,
    parameter_sets: Vec<u8>,
    /// Set while the decoder can't continue. Holds the time a keyframe was last asked for.
    need_keyframe: Option<Instant>,
    audio_no: Option<u32>,
    seen_status: BTreeMap<u8, u32>,
    stats: Stats,
    /// When the last frame began to arrive, and whether it was slow.
    last_frame: Option<(Instant, bool)>,
    /// Totals from connections before this one.
    earlier: Stats,
    stats_sent: Instant,
}

impl Worker {
    pub fn new(link: Link<Control>, target: Target, options: Options, on_event: OnEvent) -> Self {
        let now = Instant::now();
        let mut r = [0u8; 2];
        let _ = getrandom::getrandom(&mut r);
        Self {
            link,
            target,
            options,
            on_event,
            state: State::Connecting,
            ever_connected: false,
            failed_logins: 0,
            last_heard: now,
            last_stream: now,
            signal: false,
            next_no: u32::from(u16::from_le_bytes(r)) % 10000,
            queue: VecDeque::new(),
            flight: None,
            input: InputQueue::default(),
            last_keys: None,
            automatic: None,
            video: Assembler::default(),
            hevc: false,
            parameter_sets: Vec::new(),
            need_keyframe: None,
            audio_no: None,
            seen_status: BTreeMap::new(),
            stats: Stats::default(),
            last_frame: None,
            earlier: Stats::default(),
            stats_sent: now,
        }
    }

    pub fn run(mut self) {
        (self.on_event)(Event::State(State::Connecting));
        self.log_in();
        loop {
            let mut next = self.link.receive_any(TICK);
            while let Some(m) = next {
                match m {
                    Incoming::Datagram(d) => self.datagram(d),
                    Incoming::Other(Control::Input(e)) => self.user_input(e),
                    Incoming::Other(Control::Options(o)) => self.change_options(o),
                    Incoming::Other(Control::Command(body)) => {
                        if self.state == State::Connected {
                            self.queue.push_back((kind::COMMAND, body));
                            self.send_reliable(Instant::now());
                        }
                    }
                    Incoming::Other(Control::Refresh) => {
                        if self.state == State::Connected && self.need_keyframe.is_none() {
                            self.ask_for_keyframe(Instant::now());
                        }
                    }
                    Incoming::Other(Control::Found(ip)) => {
                        if self.state != State::Connected && ip != self.target.ip {
                            self.target.ip = ip;
                            self.log_in();
                        }
                    }
                    Incoming::Other(Control::Stop) => return self.goodbye(),
                }
                next = self.link.receive_any(Duration::ZERO);
            }
            self.timers(Instant::now());
            if matches!(self.state, State::PasscodeNeeded { .. } | State::Failed(_)) {
                return;
            }
        }
    }

    fn device(&self) -> SocketAddr {
        SocketAddr::new(self.target.ip, SESSION_PORT)
    }

    fn send(&self, wire: &[u8]) {
        self.link.send(wire, self.device());
    }

    fn set_state(&mut self, s: State) {
        if s != self.state {
            self.state = s.clone();
            (self.on_event)(Event::State(s));
        }
    }

    /// Starts over with a new login and forgets everything tied to the old connection.
    fn log_in(&mut self) {
        let mut nonce = [0u8; 16];
        if getrandom::getrandom(&mut nonce).is_err() {
            return self.set_state(State::Failed(t("The system did not provide random numbers.").into()));
        }
        let Some(body) = handshake(&self.target.passcode, nonce) else {
            return self.set_state(State::PasscodeNeeded { wrong: true });
        };
        self.queue.clear();
        self.flight = None;
        self.queue.push_back((kind::HANDSHAKE, body));
    }

    fn connection_lost(&mut self) {
        self.set_state(if self.ever_connected { State::Reconnecting } else { State::Connecting });
        self.log_in();
    }

    /// No answer to a login for a while.
    fn login_failed(&mut self) {
        self.failed_logins += 1;
        self.search();
        if !self.ever_connected && self.failed_logins >= 2 {
            return self.set_state(State::Failed(t("The AURGA did not answer. Check that it is on and on this network.").into()));
        }
        self.log_in();
    }

    /// Looks for the device in the background, since the router may have given it a new address.
    fn search(&self) {
        let Some(id) = self.target.id.clone() else { return };
        let found = self.link.sender();
        thread::spawn(move || {
            let Ok(link) = Link::<()>::open() else { return };
            if let Some(d) = discover(&link, &nearby()).iter().find(|d| d.reply.get("id") == Some(&id)) {
                let _ = found.send(Incoming::Other(Control::Found(d.ip)));
            }
        });
    }

    /// Lets go of any held keys so they don't stick on the connected computer.
    fn goodbye(&mut self) {
        if self.state != State::Connected {
            return;
        }
        self.user_input(InputEvent::Keys { modifiers: 0, keys: [0; 6] });
        let end = Instant::now() + Duration::from_millis(100);
        while Instant::now() < end {
            self.timers(Instant::now());
            if self.input.idle() {
                return;
            }
            if let Some(d) = self.link.receive(TICK) {
                self.datagram(d);
            }
        }
    }

    fn user_input(&mut self, e: InputEvent) {
        if let InputEvent::Keys { .. } = e {
            self.last_keys = Some(e);
        }
        if self.state == State::Connected {
            self.input.push(e);
            self.send_input(Instant::now());
        }
    }

    fn send_input(&mut self, now: Instant) {
        if let Some(wire) = self.input.next(now) {
            self.send(&wire);
        }
    }

    fn change_options(&mut self, new: Options) {
        let old = std::mem::replace(&mut self.options, new);
        if self.state != State::Connected {
            return;
        }
        if new.sound != old.sound {
            self.command(Command::Audio(new.sound));
        }
        if new.input != old.input {
            self.command(Command::Input(new.input));
        }
        if new.quality != old.quality {
            self.choose_bandwidth(Instant::now());
        }
    }

    /// Passes on the bandwidth setting in the options.
    fn choose_bandwidth(&mut self, now: Instant) {
        let automatic = self.options.quality == Some(AUTOMATIC);
        self.automatic = automatic.then(|| self.automatic.take().unwrap_or_else(|| Automatic::new(now)));
        let level = self.automatic.as_ref().map(Automatic::level).or(self.options.quality);
        if let Some(q) = level {
            self.bandwidth(q, if automatic { "automatic" } else { "chosen" }.into());
        }
    }

    fn bandwidth(&mut self, level: u8, why: String) {
        self.stats.bandwidth = Some(level);
        self.command(Command::Quality(level));
        (self.on_event)(Event::Bandwidth { level, why });
    }

    fn command(&mut self, c: Command) {
        self.queue.push_back((kind::COMMAND, c.payload()));
        self.send_reliable(Instant::now());
    }

    fn send_reliable(&mut self, now: Instant) {
        if self.flight.is_none() {
            let Some((kind, body)) = self.queue.pop_front() else { return };
            self.next_no += 1;
            let wire = Packet::new(kind, self.next_no, body).encode();
            self.send(&wire);
            self.flight = Some(Flight { kind, no: self.next_no, wire, began: now, sent: now });
        }
    }

    fn timers(&mut self, now: Instant) {
        self.send_reliable(now);
        let mut failed = None;
        let mut repeat = None;
        if let Some(f) = &mut self.flight {
            if now.duration_since(f.began) >= GIVE_UP {
                failed = Some(f.kind);
            } else if now.duration_since(f.sent) >= REPEAT {
                f.sent = now;
                repeat = Some(f.wire.clone());
            }
        }
        if let Some(wire) = repeat {
            self.send(&wire);
        }
        match failed {
            Some(kind::COMMAND) => self.flight = None,
            Some(_) => return self.login_failed(),
            None => {}
        }
        if self.state != State::Connected {
            return;
        }
        let forgotten = self.signal && now.duration_since(self.last_stream) >= NO_STREAM;
        if now.duration_since(self.last_heard) >= SILENCE || forgotten {
            return self.connection_lost();
        }
        self.send_input(now);
        for ack in self.video.poll(now) {
            self.send(&ack);
        }
        self.deliver_video(now);
        if self.need_keyframe.is_some_and(|asked| now.duration_since(asked) >= KEYFRAME_WAIT) {
            self.ask_for_keyframe(now);
        }
        if let Some(s) = self.automatic.as_mut().and_then(|a| a.poll(now)) {
            self.bandwidth(s.level, s.why);
        }
        if now.duration_since(self.stats_sent) >= Duration::from_secs(1) {
            self.stats_sent = now;
            let v = self.video.stats;
            self.stats.lost_frames = self.earlier.lost_frames + v.lost_frames;
            self.stats.repeated_blocks = self.earlier.repeated_blocks + v.repeated_blocks;
            self.stats.rebuilt_blocks = self.earlier.rebuilt_blocks + v.rebuilt_blocks;
            (self.on_event)(Event::Stats(self.stats));
        }
    }

    fn ask_for_keyframe(&mut self, now: Instant) {
        self.need_keyframe = Some(now);
        self.command(Command::Refresh);
    }

    fn datagram(&mut self, d: Datagram) {
        if d.from != self.device() {
            return;
        }
        self.last_heard = d.at;
        for p in parse_datagram(&d.data) {
            self.packet(p, d.at);
        }
    }

    fn packet(&mut self, p: Packet, at: Instant) {
        if !matches!(p.kind, kind::HANDSHAKE | kind::READY | kind::COMMAND | kind::INPUT) {
            self.last_stream = at;
        }
        match p.kind {
            kind::HANDSHAKE | kind::READY | kind::COMMAND => {
                if self.flight.as_ref().is_some_and(|f| f.kind == p.kind && f.no == p.no) {
                    self.flight = None;
                    match p.kind {
                        kind::HANDSHAKE => self.login_reply(&p),
                        kind::READY => self.ready(at),
                        _ => {}
                    }
                    self.send_reliable(at);
                }
            }
            _ if self.state != State::Connected => {}
            kind::VIDEO | kind::PARITY => {
                for ack in self.video.push(&p, at) {
                    self.send(&ack);
                }
                self.deliver_video(at);
            }
            kind::AUDIO => {
                if self.audio_no.is_none_or(|last| p.no > last) {
                    self.audio_no = Some(p.no);
                    (self.on_event)(Event::Audio(p.payload));
                }
            }
            kind::INPUT => {
                if let Some(took) = self.input.acknowledged(p.no, at) {
                    self.stats.input_us = took.as_micros() as u32;
                }
                self.send_input(at);
            }
            kind::LATENCY => {
                self.send(&p.echo().encode());
                if let Some(us) = u32_at(&p.payload, 12) {
                    self.video.set_round_trip_us(us);
                    self.stats.network_us = us;
                }
            }
            kind::HDMI | kind::AUDIO_FORMAT => {
                self.send(&p.echo().encode());
                if self.seen_status.insert(p.kind, p.no) != Some(p.no) {
                    self.status(p, at);
                }
            }
            _ => {}
        }
    }

    fn login_reply(&mut self, p: &Packet) {
        match parse_handshake_reply(p) {
            Some(HandshakeReply::Accepted(a)) => {
                self.hevc = a.hevc;
                self.parameter_sets = a.parameter_sets;
                let (channels, rate) = a.audio.map_or((0, 0), |(c, r)| (c.into(), r.into()));
                (self.on_event)(Event::AudioFormat { channels, rate });
                self.signal = a.has_video;
                (self.on_event)(Event::Signal(a.has_video));
                self.queue.push_back((kind::READY, Vec::new()));
            }
            Some(HandshakeReply::PasscodeNeeded) => {
                self.set_state(State::PasscodeNeeded { wrong: !self.target.passcode.is_empty() })
            }
            Some(HandshakeReply::AccountNeeded) => {
                self.set_state(State::Failed(t("This AURGA only accepts its owner's AURGA account, which isn't supported.").into()))
            }
            Some(HandshakeReply::Unknown(n)) => self.set_state(State::Failed(tf!("The AURGA refused the login (status {n}).", n))),
            None => self.log_in(),
        }
    }

    fn ready(&mut self, at: Instant) {
        if self.ever_connected {
            self.stats.reconnects += 1;
        }
        self.ever_connected = true;
        self.failed_logins = 0;
        self.last_stream = at;
        let old = std::mem::take(&mut self.video).stats;
        self.earlier.lost_frames += old.lost_frames;
        self.earlier.repeated_blocks += old.repeated_blocks;
        self.earlier.rebuilt_blocks += old.rebuilt_blocks;
        self.input = InputQueue::default();
        self.audio_no = None;
        self.seen_status.clear();
        self.set_state(State::Connected);
        self.new_stream();
        for c in [Command::Wake, Command::Audio(self.options.sound), Command::Input(self.options.input)] {
            self.command(c);
        }
        if let Some(a) = &mut self.automatic {
            a.restarted(at);
        }
        self.choose_bandwidth(at);
        self.ask_for_keyframe(at);
        // Keys may have been pressed or let go while the connection was down.
        if let Some(e) = self.last_keys {
            self.input.push(e);
        }
    }

    fn new_stream(&mut self) {
        let parameter_sets = self.parameter_sets.clone();
        (self.on_event)(Event::Stream { hevc: self.hevc, parameter_sets });
    }

    fn status(&mut self, p: Packet, at: Instant) {
        if p.kind == kind::AUDIO_FORMAT {
            if let Some((channels, rate)) = u32_pair(&p) {
                (self.on_event)(Event::AudioFormat { channels, rate });
            }
            return;
        }
        let signal = p.id == 1;
        // The device also reports this after a new bandwidth setting. A decoder can go on with the next
        // keyframe then, and the picture stays as it is.
        let same = signal && self.signal && p.payload == self.parameter_sets;
        self.signal = signal;
        if !same {
            (self.on_event)(Event::Signal(signal));
        }
        if signal {
            self.video.reset();
            self.last_frame = None;
            if !same {
                self.parameter_sets = p.payload;
                self.new_stream();
            }
            if let Some(a) = &mut self.automatic {
                a.restarted(at);
            }
            self.ask_for_keyframe(at);
        }
    }

    fn count_arrival(&mut self, f: &Frame, now: Instant) {
        let s = &mut self.stats;
        let took = f.transfer.as_micros() as u64;
        s.transfer_us += took;
        s.video_bytes += f.data.len() as u64;
        let slow = f.transfer >= SLOW_FRAME;
        if slow {
            s.slow_frames += 1;
            s.slow_us += took;
        }
        let began = now - f.transfer;
        if let Some((before, was_slow)) = self.last_frame.replace((began, slow)) {
            s.quiet_gaps += u64::from(!was_slow && began.saturating_duration_since(before) > QUIET);
        }
    }

    fn deliver_video(&mut self, now: Instant) {
        loop {
            let lost = self.video.stats.lost_frames;
            let Some(f) = self.video.next_frame(now, PATIENCE) else { return };
            let key = is_keyframe(&f.data, self.hevc);
            let damaged = self.video.stats.lost_frames != lost || f.checksum_ok == Some(false);
            if key && f.checksum_ok != Some(false) {
                self.need_keyframe = None;
            } else if damaged && self.need_keyframe.is_none() {
                self.ask_for_keyframe(now);
            }
            self.stats.frames += 1;
            self.count_arrival(&f, now);
            if let Some(a) = &mut self.automatic {
                a.frame(f.data.len(), now);
            }
            if self.need_keyframe.is_none() {
                (self.on_event)(Event::Video { data: f.data, at: now });
            }
        }
    }
}

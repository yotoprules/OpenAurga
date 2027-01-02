use openaurga_text::{t, tf};
use crate::discover::{discover, nearby};
use crate::input::{InputEvent, InputQueue};
use crate::link::{Datagram, Incoming, Link};
use crate::{u32_pair, Control, Event, Options, State, Stats, Target, QUIET, SLOW_FRAME};
use openaurga_proto::discovery::request;
use openaurga_proto::packet::{kind, parse_datagram, u32_at, Packet};
use openaurga_proto::session::{handshake, parse_handshake_reply, Command, HandshakeReply};
use openaurga_proto::video::{is_keyframe, Assembler, Frame};
use openaurga_proto::{DISCOVERY_PORT, SESSION_PORT};
use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TICK: Duration = Duration::from_millis(2);
const REPEAT: Duration = Duration::from_millis(200);
/// How long one reliable packet is repeated before it counts as failed.
const GIVE_UP: Duration = Duration::from_secs(4);
/// The device normally sends several packets a second, so this long without one means trouble.
const SILENCE: Duration = Duration::from_secs(2);
/// The same while it still answers commands.
const STREAM_STOPPED: Duration = Duration::from_secs(3);
/// A device often stops its stream like that 2 or 3 seconds after it restarted. Shortly after a restart this
/// much is enough, as its wait for the old port to go quiet only begins once we notice.
const STOPPED_AFTER_RESTART: Duration = Duration::from_millis(600);
const AFTER_RESTART: Duration = Duration::from_secs(15);
/// Away for at least this long means that it restarted. It takes about 25 seconds.
const RESTART: Duration = Duration::from_secs(10);
/// How long the stream may take to begin after logging in again from the same port. Normally it's instant,
/// but a device whose stream stopped accepts the login and then never sends one.
const AGAIN: Duration = Duration::from_secs(2);
/// The same from a new port. The device first waits until the old one was quiet for 4 seconds. Sometimes
/// it doesn't begin even then, and only does for the next login.
const FROM_NEW_PORT: Duration = Duration::from_secs(6);
/// How long a device that restarted is left alone once it answers. A stream that runs 2 or 3 seconds
/// after that stops for good.
const SETTLE: Duration = Duration::from_secs(5);
/// How often to ask whether it's back, and how long until trying a login without an answer.
const ASK: Duration = Duration::from_millis(500);
const NO_ANSWER: Duration = Duration::from_secs(40);
const PATIENCE: Duration = Duration::from_millis(100);
/// Time for a requested keyframe to arrive before asking again.
const KEYFRAME_WAIT: Duration = Duration::from_millis(400);

/// Waiting for a device that was away for long, and so has probably restarted.
struct Return {
    since: Instant,
    asked: Option<Instant>,
    searched: Instant,
    answered: Option<Instant>,
}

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
    /// Whether it has sent anything since the login.
    streaming: bool,
    /// Whether an earlier login used the same port.
    port_used: bool,
    /// When the connection was lost, until it's back.
    lost: Option<Instant>,
    returning: Option<Return>,
    /// Set for a while after the device restarted.
    restarted: bool,
    /// When the current login was accepted.
    logged_in: Instant,
    /// Whether the connected computer sends a picture.
    signal: bool,

    next_no: u32,
    queue: VecDeque<(u8, Vec<u8>)>,
    flight: Option<Flight>,

    input: InputQueue,
    last_keys: Option<InputEvent>,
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
            streaming: false,
            port_used: false,
            lost: None,
            returning: None,
            restarted: false,
            logged_in: now,
            signal: false,
            next_no: u32::from(u16::from_le_bytes(r)) % 10000,
            queue: VecDeque::new(),
            flight: None,
            input: InputQueue::default(),
            last_keys: None,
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
                            if self.returning.is_none() {
                                self.log_in();
                            }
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
        self.lost.get_or_insert(self.last_heard);
        self.set_state(if self.ever_connected { State::Reconnecting } else { State::Connecting });
        self.log_in();
    }

    /// The device still answers, but sends no picture, sound or reports. Logging in again from the same
    /// port doesn't change that. From another one it does, once the old port has been quiet for a while.
    fn stream_stopped(&mut self) {
        let what = if self.streaming { "stopped" } else { "didn't begin" };
        let before = self.link.port;
        let result = match self.link.renew() {
            Ok(()) => format!("port {before} to {}", self.link.port),
            Err(e) => format!("no new port: {e}"),
        };
        (self.on_event)(Event::Log(format!("the stream {what}, starting over: {result}")));
        self.port_used = self.link.port == before;
        self.connection_lost();
    }

    /// No answer to a login for a while.
    fn login_failed(&mut self) {
        self.failed_logins += 1;
        self.search();
        if !self.ever_connected && self.failed_logins >= 2 {
            return self.set_state(State::Failed(t("The AURGA did not answer. Check that it is on and on this network.").into()));
        }
        if self.lost.is_some_and(|since| since.elapsed() >= RESTART) {
            let now = Instant::now();
            self.queue.clear();
            self.flight = None;
            self.returning = Some(Return { since: now, asked: None, searched: now, answered: None });
            return;
        }
        self.log_in();
    }

    /// Asks for the device without logging in, and logs in once it has settled.
    fn wait_for_return(&mut self, now: Instant) {
        let Some(r) = &mut self.returning else { return };
        let ready = match r.answered {
            Some(at) => now.duration_since(at) >= SETTLE,
            None => now.duration_since(r.since) >= NO_ANSWER,
        };
        if ready {
            self.returning = None;
            return self.log_in();
        }
        if r.answered.is_some() {
            return;
        }
        let ask = r.asked.is_none_or(|at| now.duration_since(at) >= ASK);
        let search = now.duration_since(r.searched) >= GIVE_UP;
        if ask {
            r.asked = Some(now);
        }
        if search {
            r.searched = now;
        }
        if ask {
            let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
            self.link.send(request(self.link.port, time).as_bytes(), SocketAddr::new(self.target.ip, DISCOVERY_PORT));
        }
        if search {
            self.search();
        }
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
        if let Some(q) = new.quality.filter(|_| new.quality != old.quality) {
            self.command(Command::Quality(q));
        }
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
        if self.returning.is_some() {
            return self.wait_for_return(now);
        }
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
        self.restarted &= now.duration_since(self.logged_in) < AFTER_RESTART;
        let patience = match (self.streaming, self.port_used) {
            (true, _) if self.restarted => STOPPED_AFTER_RESTART,
            (true, _) => STREAM_STOPPED,
            (false, true) => AGAIN,
            (false, false) => FROM_NEW_PORT,
        };
        // Checked first, because without input such a device is silent as well.
        if self.signal && now.duration_since(self.last_stream) >= patience {
            return self.stream_stopped();
        }
        // A device that waits for the old port to go quiet may have nothing to say.
        let waiting = self.signal && !self.streaming;
        if !waiting && now.duration_since(self.last_heard) >= SILENCE {
            self.port_used = true;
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
        if d.from == SocketAddr::new(self.target.ip, DISCOVERY_PORT) {
            if let Some(r) = self.returning.as_mut().filter(|r| r.answered.is_none()) {
                r.answered = Some(d.at);
                (self.on_event)(Event::Log("the AURGA is back, giving it a moment".into()));
            }
            return;
        }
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
            if self.state == State::Connected && !self.streaming {
                self.streaming = true;
                let took = at.duration_since(self.logged_in).as_millis();
                (self.on_event)(Event::Log(format!("the stream began {took} ms after the login")));
            }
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
        self.streaming = false;
        self.logged_in = at;
        self.restarted = self.lost.take().is_some_and(|since| at.duration_since(since) >= RESTART);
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
        if let Some(q) = self.options.quality {
            self.command(Command::Quality(q));
        }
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
        self.signal = signal;
        (self.on_event)(Event::Signal(signal));
        if signal {
            self.video.reset();
            self.parameter_sets = p.payload;
            self.new_stream();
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
            if self.need_keyframe.is_none() {
                (self.on_event)(Event::Video { data: f.data, at: now });
            }
        }
    }
}

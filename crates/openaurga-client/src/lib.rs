//! Everything a client needs apart from decoding and the interface.

pub mod bandwidth;
pub mod bars;
pub mod discover;
pub mod firmware;
pub mod input;
pub mod link;
pub mod manage;
pub mod measure;
pub mod scancode;
mod session;

use openaurga_text::t;
use openaurga_proto::packet::Packet;
use openaurga_proto::session::{paste, Command};
pub use openaurga_proto::wake::parse_mac;
pub use openaurga_proto::sps::without_reordering;
pub use openaurga_proto::video::is_keyframe;
use openaurga_proto::wake::wake_on_lan;
use openaurga_proto::SESSION_PORT;
use input::InputEvent;
use link::{Incoming, Link};
use session::Worker;
use std::io;
use std::net::IpAddr;
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Instant;

#[derive(Clone)]
pub struct Target {
    pub ip: IpAddr,
    /// Used to find the device again if its address changes.
    pub id: Option<String>,
    pub passcode: String,
}

/// What the device should send and accept. Kept when the session reconnects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub sound: bool,
    pub input: bool,
    /// 0 needs the least bandwidth, 3 looks best, and [`bandwidth::AUTOMATIC`] switches as needed.
    /// `None` leaves the device's own setting alone.
    pub quality: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Connecting,
    Connected,
    /// The connection dropped and is being restored.
    Reconnecting,
    /// Ends the session. `wrong` is false if no passcode was given.
    PasscodeNeeded { wrong: bool },
    /// Ends the session.
    Failed(String),
}

#[derive(Debug)]
pub enum Event {
    State(State),
    /// A new stream begins with these parameter sets.
    Stream { hevc: bool, parameter_sets: Vec<u8> },
    /// A complete frame. After a loss the next one is always a keyframe.
    Video { data: Vec<u8>, at: Instant },
    /// 16-bit PCM.
    Audio(Vec<u8>),
    /// Zero channels means no sound.
    AudioFormat { channels: u32, rate: u32 },
    /// Whether the connected computer is sending a picture.
    Signal(bool),
    /// The device was told to use this bandwidth setting. `why` is for the log.
    Bandwidth { level: u8, why: String },
    Stats(Stats),
}

/// A frame that takes this long delays the next one at 60 frames per second.
pub const SLOW_FRAME: std::time::Duration = std::time::Duration::from_millis(10);
/// At least one frame is missing after this long at 60 frames per second.
pub const QUIET: std::time::Duration = std::time::Duration::from_millis(28);

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub frames: u64,
    pub lost_frames: u64,
    /// Total time between the first and the last block of each frame.
    pub transfer_us: u64,
    /// Frames that began to arrive but took more than [`SLOW_FRAME`], and how long they took together.
    /// The device had sent them, or was busy doing so.
    pub slow_frames: u64,
    pub slow_us: u64,
    /// Times that no frame began for more than [`QUIET`], although the one before had arrived quickly.
    pub quiet_gaps: u64,
    pub video_bytes: u64,
    pub repeated_blocks: u64,
    pub rebuilt_blocks: u64,
    pub reconnects: u32,
    /// The setting last sent to the device.
    pub bandwidth: Option<u8>,
    /// As reported by the device.
    pub network_us: u32,
    /// Time from sending the latest input until the device confirmed it.
    pub input_us: u32,
}

impl Stats {
    /// How the frames since `a` arrived, for the log. Tells pauses in the network from ones before it.
    pub fn arrival(&self, a: &Stats, seconds: u64) -> String {
        format!(
            "{:.1} Mbit/s, slow frames {} ({} ms), quiet gaps {}, bandwidth {}",
            (self.video_bytes - a.video_bytes) as f64 * 8.0 / 1e6 / seconds.max(1) as f64,
            self.slow_frames - a.slow_frames,
            (self.slow_us - a.slow_us) / 1000,
            self.quiet_gaps - a.quiet_gaps,
            self.bandwidth.and_then(|b| bandwidth::NAMES.get(b as usize)).unwrap_or(&"not set")
        )
    }
}

pub(crate) enum Control {
    Input(InputEvent),
    Options(Options),
    /// Payload of a command to pass on as it is.
    Command(Vec<u8>),
    Refresh,
    /// The device was found at this address.
    Found(IpAddr),
    Stop,
}

/// A session with one device. It reconnects by itself and ends when dropped.
pub struct Client {
    control: Sender<Incoming<Control>>,
    thread: Option<JoinHandle<()>>,
}

impl Client {
    /// `on_event` runs on the network thread, so it must return quickly.
    pub fn start(
        target: Target,
        options: Options,
        on_event: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<Self> {
        let link = Link::open()?;
        let control = link.sender();
        let thread = thread::Builder::new()
            .name("openaurga session".into())
            .spawn(move || Worker::new(link, target, options, Box::new(on_event)).run())?;
        Ok(Self { control, thread: Some(thread) })
    }

    pub fn input(&self, event: InputEvent) {
        let _ = self.control.send(Incoming::Other(Control::Input(event)));
    }

    pub fn set_options(&self, o: Options) {
        let _ = self.control.send(Incoming::Other(Control::Options(o)));
    }

    /// Has the device type this text. Returns how many characters it can't type.
    pub fn paste(&self, text: &str) -> usize {
        let (body, left_out) = paste(text);
        if body.len() > 3 {
            let _ = self.control.send(Incoming::Other(Control::Command(body)));
        }
        left_out
    }

    /// Restarts the device. The session comes back by itself.
    pub fn restart_device(&self) {
        let _ = self.control.send(Incoming::Other(Control::Command(Command::Restart.payload())));
    }

    /// The same as [`Client::input`], for use on another thread.
    pub fn input_sender(&self) -> impl Fn(InputEvent) + Send + 'static {
        let control = self.control.clone();
        move |e| {
            let _ = control.send(Incoming::Other(Control::Input(e)));
        }
    }

    /// A function that asks for a keyframe, for when a decoder has to start over.
    pub fn refresher(&self) -> impl Fn() + Send + 'static {
        let control = self.control.clone();
        move || {
            let _ = control.send(Incoming::Other(Control::Refresh));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.control.send(Incoming::Other(Control::Stop));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Has the device wake a computer on its network. Without `mac`, that is the computer whose address was
/// saved in the device's own settings. Nothing confirms that it worked.
pub fn wake_computer(ip: IpAddr, id: &str, mac: Option<[u8; 6]>) -> io::Result<()> {
    let link = Link::<()>::open()?;
    for _ in 0..3 {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).map_err(|e| io::Error::other(e.to_string()))?;
        let wire = wake_on_lan(id, mac, nonce)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, t("the AURGA's id isn't known")))?;
        link.send(&wire, (ip, SESSION_PORT).into());
        thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}

fn u32_pair(p: &Packet) -> Option<(u32, u32)> {
    use openaurga_proto::packet::u32_at;
    Some((u32_at(&p.payload, 0)?, u32_at(&p.payload, 4)?))
}

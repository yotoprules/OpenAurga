//! A session whose video, sound and news wait here until the app's threads fetch them.

use openaurga_client::bandwidth::NAMES;
use openaurga_client::input::{InputEvent, Keyboard};
use openaurga_client::{is_keyframe, without_reordering, Client, Event, Options, State, Target};
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A decoder this far behind won't catch up by itself.
const MAX_FRAMES: usize = 30;
/// Sound beyond this is dropped by the app anyway.
const MAX_SOUND: usize = 1 << 17;
const ASK_AGAIN: Duration = Duration::from_millis(500);

/// A queue that one thread fills and another waits on.
struct Waiting<T> {
    inner: Mutex<(T, bool)>,
    news: Condvar,
}

impl<T: Default> Default for Waiting<T> {
    fn default() -> Self {
        Self { inner: Mutex::default(), news: Condvar::new() }
    }
}

impl<T> Waiting<T> {
    fn lock(&self) -> MutexGuard<'_, (T, bool)> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, f: impl FnOnce(&mut T)) {
        f(&mut self.lock().0);
        self.news.notify_all();
    }

    fn close(&self) {
        self.lock().1 = true;
        self.news.notify_all();
    }

    /// Waits until `take` returns something. `Err` once the session has ended.
    fn wait<R>(&self, time: Duration, mut take: impl FnMut(&mut T) -> Option<R>) -> Result<Option<R>, Closed> {
        let end = Instant::now() + time;
        let mut inner = self.lock();
        loop {
            if inner.1 {
                return Err(Closed);
            }
            if let Some(r) = take(&mut inner.0) {
                return Ok(Some(r));
            }
            let Some(left) = end.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) else { return Ok(None) };
            inner = self.news.wait_timeout(inner, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Closed;

#[derive(Default)]
struct Video {
    hevc: bool,
    parameter_sets: Vec<u8>,
    /// The app hasn't been told about this stream yet.
    new_stream: bool,
    /// The parameter sets still have to go in front of a frame.
    fresh: bool,
    /// Since when nothing but a keyframe is of use.
    need_keyframe: Option<Instant>,
    frames: VecDeque<Vec<u8>>,
}

impl Video {
    fn start(&mut self) {
        self.frames.clear();
        self.fresh = true;
        self.need_keyframe = Some(Instant::now());
    }

    /// Returns whether the device should be asked for a keyframe.
    fn push(&mut self, data: Vec<u8>) -> bool {
        if let Some(since) = self.need_keyframe {
            if !is_keyframe(&data, self.hevc) {
                let ask = since.elapsed() >= ASK_AGAIN;
                if ask {
                    self.need_keyframe = Some(Instant::now());
                }
                return ask;
            }
            self.need_keyframe = None;
        }
        if self.frames.len() >= MAX_FRAMES {
            self.frames.clear();
            self.need_keyframe = Some(Instant::now());
            return true;
        }
        self.frames.push_back(data);
        false
    }

    fn next(&mut self) -> Option<Next> {
        if std::mem::take(&mut self.new_stream) {
            return Some(Next::Stream);
        }
        let mut data = self.frames.pop_front()?;
        if std::mem::take(&mut self.fresh) {
            data.splice(0..0, self.parameter_sets.iter().copied());
        }
        if !self.hevc {
            data = without_reordering(&data).unwrap_or(data);
        }
        Some(Next::Frame(data))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// The decoder has to start over. [`Session::stream`] describes the new stream.
    Stream,
    Frame(Vec<u8>),
}

#[derive(Default)]
struct Sound {
    channels: u32,
    rate: u32,
    new_format: bool,
    data: VecDeque<u8>,
}

#[derive(Default)]
struct Shared {
    video: Waiting<Video>,
    sound: Waiting<Sound>,
    news: Waiting<VecDeque<String>>,
}

pub struct Session {
    shared: Arc<Shared>,
    client: Mutex<Option<Client>>,
    refresh: Mutex<Box<dyn Fn() + Send>>,
    keyboard: Mutex<Keyboard>,
}

impl Session {
    pub fn start(target: Target, options: Options) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let refresh: Arc<Mutex<Option<Box<dyn Fn() + Send>>>> = Arc::default();
        let (s, ask) = (shared.clone(), refresh.clone());
        let client = Client::start(target, options, move |e| match e {
            Event::Video { data, .. } => {
                let mut need = false;
                s.video.change(|v| need = v.push(data));
                if need {
                    if let Some(f) = &*ask.lock().unwrap() {
                        f();
                    }
                }
            }
            Event::Stream { hevc, parameter_sets } => s.video.change(|v| {
                v.hevc = hevc;
                v.parameter_sets = parameter_sets;
                v.new_stream = true;
                v.start();
            }),
            Event::Audio(d) => s.sound.change(|a| {
                if a.data.len() > MAX_SOUND {
                    a.data.clear();
                }
                a.data.extend(d);
            }),
            Event::AudioFormat { channels, rate } => s.sound.change(|a| {
                (a.channels, a.rate) = (channels, rate);
                a.new_format = true;
                a.data.clear();
            }),
            e => {
                if let Some(line) = describe(e) {
                    s.news.change(|n| n.push_back(line));
                }
            }
        })?;
        *refresh.lock().unwrap() = Some(Box::new(client.refresher()));
        Ok(Self {
            shared,
            refresh: Mutex::new(Box::new(client.refresher())),
            client: Mutex::new(Some(client)),
            keyboard: Mutex::default(),
        })
    }

    pub fn with_client<R>(&self, f: impl FnOnce(&Client) -> R) -> Option<R> {
        self.client.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(f)
    }

    /// Ends the session. Threads that wait for something from it return.
    pub fn stop(&self) {
        self.release_keys();
        let client = self.client.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(client);
        self.shared.video.close();
        self.shared.sound.close();
        self.shared.news.close();
    }

    pub fn next_video(&self, wait: Duration) -> Result<Option<Next>, Closed> {
        self.shared.video.wait(wait, Video::next)
    }

    /// Whether the stream is H.265, and its parameter sets.
    pub fn stream(&self) -> (bool, Vec<u8>) {
        let mut v = self.shared.video.lock();
        // Whoever reads this knows about the stream.
        v.0.new_stream = false;
        (v.0.hevc, v.0.parameter_sets.clone())
    }

    /// For a decoder that starts anew, such as after the app was in the background.
    pub fn restart_video(&self) {
        self.shared.video.change(Video::start);
        (self.refresh.lock().unwrap_or_else(|e| e.into_inner()))();
    }

    /// Fills `to` with sound. `Err(None)` means that the format changed, and `Err(Some(Closed))` the end.
    pub fn next_sound(&self, to: &mut [u8], wait: Duration) -> Result<usize, Option<Closed>> {
        let got = self.shared.sound.wait(wait, |a| {
            if std::mem::take(&mut a.new_format) {
                return Some(Err(None));
            }
            let n = a.data.len().min(to.len());
            for (t, d) in to.iter_mut().zip(a.data.drain(..n)) {
                *t = d;
            }
            (n > 0).then_some(Ok(n))
        });
        got.map_err(Some)?.unwrap_or(Ok(0))
    }

    pub fn sound_format(&self) -> (u32, u32) {
        let a = self.shared.sound.lock();
        (a.0.channels, a.0.rate)
    }

    pub fn next_news(&self, wait: Duration) -> Result<Option<String>, Closed> {
        self.shared.news.wait(wait, VecDeque::pop_front)
    }

    pub fn input(&self, e: InputEvent) {
        self.with_client(|c| c.input(e));
    }

    pub fn key(&self, key: u8, down: bool) {
        let e = self.keyboard.lock().unwrap().set(key, down);
        if let Some(e) = e {
            self.input(e);
        }
    }

    pub fn release_keys(&self) {
        let e = self.keyboard.lock().unwrap().release_all();
        if let Some(e) = e {
            self.input(e);
        }
    }

    /// Presses keys together, one after the other, then lets them all go.
    pub fn stroke(&self, modifiers: u8, key: u8) {
        self.release_keys();
        let mut held = 0;
        for bit in (0..8).map(|b| 1 << b).filter(|b| modifiers & b != 0) {
            held |= bit;
            self.input(InputEvent::Keys { modifiers: held, keys: [0; 6] });
        }
        if key != 0 {
            self.input(InputEvent::Keys { modifiers, keys: [key, 0, 0, 0, 0, 0] });
        }
        self.input(InputEvent::Keys { modifiers: 0, keys: [0; 6] });
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

/// News as a line of text: a word, then what goes with it after tabs.
fn describe(e: Event) -> Option<String> {
    Some(match e {
        Event::State(State::Connecting) => "connecting".into(),
        Event::State(State::Connected) => "connected".into(),
        Event::State(State::Reconnecting) => "reconnecting".into(),
        Event::State(State::PasscodeNeeded { wrong }) => format!("passcode\t{}", wrong as u8),
        Event::State(State::Failed(why)) => format!("failed\t{why}"),
        Event::Signal(on) => format!("signal\t{}", on as u8),
        Event::Bandwidth { level, why } => format!("bandwidth\t{}\t{why}", NAMES.get(level as usize).unwrap_or(&"unknown")),
        Event::Stats(s) => format!(
            "stats\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            s.frames, s.lost_frames, s.network_us, s.input_us, s.repeated_blocks, s.rebuilt_blocks, s.reconnects
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = &[0, 0, 0, 1, 0x65, 1];
    const OTHER: &[u8] = &[0, 0, 0, 1, 0x41, 2];

    #[test]
    fn a_new_decoder_gets_the_parameter_sets_and_a_keyframe_first() {
        let mut v = Video { parameter_sets: vec![0, 0, 0, 1, 0x68, 9], new_stream: true, ..Default::default() };
        v.start();
        assert!(!v.push(OTHER.into()));
        assert_eq!(v.next(), Some(Next::Stream));
        assert_eq!(v.next(), None);
        v.push(KEY.into());
        v.push(OTHER.into());
        assert_eq!(v.next(), Some(Next::Frame([&[0, 0, 0, 1, 0x68, 9], KEY].concat())));
        assert_eq!(v.next(), Some(Next::Frame(OTHER.into())));
    }

    #[test]
    fn a_backlog_is_dropped_up_to_the_next_keyframe() {
        let mut v = Video::default();
        for _ in 0..MAX_FRAMES {
            assert!(!v.push(OTHER.into()));
        }
        assert!(v.push(OTHER.into()));
        assert!(!v.push(OTHER.into()));
        assert_eq!(v.next(), None);
        v.push(KEY.into());
        assert_eq!(v.next(), Some(Next::Frame(KEY.into())));
    }

    #[test]
    fn waiting_ends_with_the_session() {
        let w = Arc::new(Waiting::<VecDeque<u8>>::default());
        assert_eq!(w.wait(Duration::from_millis(5), VecDeque::pop_front), Ok(None));
        let other = w.clone();
        let t = std::thread::spawn(move || other.wait(Duration::from_secs(20), VecDeque::pop_front));
        w.close();
        assert_eq!(t.join().unwrap(), Err(Closed));
    }
}

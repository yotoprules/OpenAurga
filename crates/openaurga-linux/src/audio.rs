//! Plays PCM with as little delay as arrival times allow.

use crate::log::log;
use crate::sdl_error;
use sdl3_sys::everything::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Sound collected before playing starts, to ride out uneven arrival.
const START_MS: usize = 30;
/// More than this means the sound lags behind the picture, so some is skipped.
const MAX_MS: usize = 110;

pub enum AudioMsg {
    Format { channels: u32, rate: u32 },
    Data(Vec<u8>),
}

pub fn start(muted: Arc<AtomicBool>) -> Sender<AudioMsg> {
    let (send, receive) = channel();
    thread::spawn(move || run(receive, muted));
    send
}

struct Output(*mut SDL_AudioStream);

impl Output {
    fn open(channels: u32, rate: u32) -> Result<Self, String> {
        let format = SDL_AudioSpec { format: SDL_AUDIO_S16LE, channels: channels as i32, freq: rate as i32 };
        let s = unsafe { SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &format, None, std::ptr::null_mut()) };
        if s.is_null() || !unsafe { SDL_ResumeAudioStreamDevice(s) } {
            return Err(sdl_error());
        }
        Ok(Self(s))
    }

    /// Bytes that haven't gone to the sound system yet.
    fn queued(&self) -> Result<usize, String> {
        usize::try_from(unsafe { SDL_GetAudioStreamQueued(self.0) }).map_err(|_| sdl_error())
    }

    fn put(&self, data: &[u8]) -> Result<(), String> {
        let done = unsafe { SDL_PutAudioStreamData(self.0, data.as_ptr().cast(), data.len() as i32) };
        if done { Ok(()) } else { Err(sdl_error()) }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        unsafe { SDL_DestroyAudioStream(self.0) }
    }
}

fn run(receive: Receiver<AudioMsg>, muted: Arc<AtomicBool>) {
    let mut format = (0u32, 0u32);
    let mut output: Option<Output> = None;
    let mut waiting: Vec<u8> = Vec::new();
    let mut playing = false;
    let mut retry_at = Instant::now();
    loop {
        let mut msg = match receive.recv_timeout(Duration::from_secs(5)) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => {
                // No session, or a silent one. Don't keep the sound hardware busy.
                output = None;
                playing = false;
                waiting.clear();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while let Some(m) = msg {
            match m {
                AudioMsg::Format { channels, rate } => {
                    if format != (channels, rate) {
                        log!("sound: {channels} channels at {rate} Hz");
                        format = (channels, rate);
                        output = None;
                        waiting.clear();
                        retry_at = Instant::now();
                    }
                }
                AudioMsg::Data(d) => waiting.extend(d),
            }
            msg = receive.try_recv().ok();
        }
        let (channels, rate) = format;
        if !(1..=8).contains(&channels) || !(8000..=192000).contains(&rate) || waiting.is_empty() {
            waiting.clear();
            continue;
        }
        if output.is_none() && Instant::now() >= retry_at {
            playing = false;
            match Output::open(channels, rate) {
                Ok(o) => output = Some(o),
                Err(e) => {
                    log!("sound: could not open the output: {e}");
                    retry_at = Instant::now() + Duration::from_secs(3);
                }
            }
        }
        let Some(o) = &output else {
            waiting.clear();
            continue;
        };
        let align = channels as usize * 2;
        let bytes = |ms| rate as usize * ms / 1000 * align;
        if let Err(e) = feed(o, &mut waiting, &mut playing, align, bytes, muted.load(Ordering::Relaxed)) {
            log!("sound: output stopped: {e}");
            output = None;
            retry_at = Instant::now() + Duration::from_millis(300);
        }
    }
}

fn feed(
    o: &Output,
    waiting: &mut Vec<u8>,
    playing: &mut bool,
    align: usize,
    bytes: impl Fn(usize) -> usize,
    muted: bool,
) -> Result<(), String> {
    let queued = o.queued()?;
    if queued == 0 {
        // It ran dry, so collect some again.
        *playing = false;
    }
    let total = queued + waiting.len();
    if !*playing && total < bytes(START_MS) {
        return Ok(());
    }
    if total > bytes(MAX_MS) {
        let skip = (total - bytes(START_MS)).min(waiting.len());
        waiting.drain(..skip / align * align);
    }
    let whole = waiting.len() / align * align;
    if muted {
        waiting[..whole].fill(0);
    }
    o.put(&waiting[..whole])?;
    waiting.drain(..whole);
    *playing = true;
    Ok(())
}

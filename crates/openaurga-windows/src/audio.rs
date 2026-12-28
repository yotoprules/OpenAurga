//! Plays PCM with as little delay as arrival times allow.

use crate::log::log;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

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

struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    capacity: usize,
    playing: bool,
}

impl Output {
    fn open(channels: u32, rate: u32) -> Result<Self> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient =
                devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            let align = channels * 2;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: channels as u16,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * align,
                nBlockAlign: align as u16,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // The size only sets a limit. The delay depends on how much is queued. Unit: 100 ns.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_500_000, 0, &format, None)?;
            Ok(Self { capacity: client.GetBufferSize()? as usize, render: client.GetService()?, client, playing: false })
        }
    }
}

fn run(receive: Receiver<AudioMsg>, muted: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let mut format = (0u32, 0u32);
    let mut output: Option<Output> = None;
    let mut queue: VecDeque<u8> = VecDeque::new();
    let mut retry_at = Instant::now();
    loop {
        let mut msg = match receive.recv_timeout(Duration::from_millis(5)) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while let Some(m) = msg {
            match m {
                AudioMsg::Format { channels, rate } => {
                    if format != (channels, rate) {
                        log!("sound: {channels} channels at {rate} Hz");
                        format = (channels, rate);
                        output = None;
                        queue.clear();
                        retry_at = Instant::now();
                    }
                }
                AudioMsg::Data(d) => queue.extend(d),
            }
            msg = receive.try_recv().ok();
        }
        let (channels, rate) = format;
        if !(1..=8).contains(&channels) || !(8000..=192000).contains(&rate) {
            queue.clear();
            continue;
        }
        if output.is_none() && Instant::now() >= retry_at {
            match Output::open(channels, rate) {
                Ok(o) => output = Some(o),
                Err(e) => {
                    log!("sound: could not open the output: {e}");
                    retry_at = Instant::now() + Duration::from_secs(3);
                }
            }
        }
        let align = channels as usize * 2;
        let Some(o) = &mut output else {
            queue.clear();
            continue;
        };
        if let Err(e) = feed(o, &mut queue, align, rate as usize, muted.load(Ordering::Relaxed)) {
            // Happens when headphones are unplugged, for example. Open the new default device.
            log!("sound: output stopped: {e}");
            output = None;
            retry_at = Instant::now() + Duration::from_millis(300);
        }
    }
}

fn feed(o: &mut Output, queue: &mut VecDeque<u8>, align: usize, rate: usize, muted: bool) -> Result<()> {
    unsafe {
        let padding = o.client.GetCurrentPadding()? as usize;
        let waiting = queue.len() / align;
        if o.playing && padding == 0 && waiting == 0 {
            o.client.Stop()?;
            o.playing = false;
        }
        if !o.playing && waiting + padding < rate * START_MS / 1000 {
            return Ok(());
        }
        if waiting + padding > rate * MAX_MS / 1000 {
            let skip = (waiting + padding - rate * START_MS / 1000).min(waiting);
            queue.drain(..skip * align);
        }
        let frames = (queue.len() / align).min(o.capacity - padding);
        if frames > 0 {
            let to = std::slice::from_raw_parts_mut(o.render.GetBuffer(frames as u32)?, frames * align);
            for (t, s) in to.iter_mut().zip(queue.drain(..frames * align)) {
                *t = if muted { 0 } else { s };
            }
            o.render.ReleaseBuffer(frames as u32, 0)?;
        }
        if !o.playing {
            o.client.Start()?;
            o.playing = true;
        }
        Ok(())
    }
}

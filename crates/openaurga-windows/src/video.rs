//! The thread that decodes and shows video.

use crate::decoder::Decoder;
use crate::log::log;
use crate::screen::Screen;
use openaurga_client::bars::{Area, BarFinder, Luma};
use openaurga_client::measure::{Measure, SendInput};
use openaurga_client::{is_keyframe, without_reordering};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub enum VideoMsg {
    /// A session began. The function asks the device for a keyframe.
    Session(Box<dyn Fn() + Send>),
    Stream { hevc: bool, parameter_sets: Vec<u8> },
    Frame { data: Vec<u8>, at: Instant },
    /// The window changed size.
    Redraw,
    Clear,
    /// Times how long input takes to show up. The second function gets the result.
    Measure(SendInput, Box<dyn FnOnce(String) + Send>),
}

/// Read by the window for the title and the mouse position.
#[derive(Default)]
pub struct Shared {
    pub width: AtomicU32,
    pub height: AtomicU32,
    /// Size of the part that shows the desktop.
    pub area_width: AtomicU32,
    pub area_height: AtomicU32,
    pub cut_bars: AtomicBool,
    pub tear: AtomicBool,
    pub on_processor: AtomicBool,
    /// Index into `SHAPES`.
    pub shape: AtomicU32,
    pub shown: AtomicU64,
    /// Longest time from a frame's arrival until it was handed to the display, since last read.
    pub worst_us: AtomicU32,
    pub total_us: AtomicU64,
    /// Frames the decoder has taken in but not given back yet.
    pub held: AtomicU32,
}

#[derive(Clone, Copy)]
struct Window(HWND);
unsafe impl Send for Window {}

pub fn start(window: HWND) -> (Sender<VideoMsg>, Arc<Shared>) {
    let (send, receive) = channel();
    let shared = Arc::new(Shared::default());
    let (window, s) = (Window(window), shared.clone());
    thread::Builder::new()
        .name("video".into())
        .spawn(move || {
            let window = window;
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                    log!("video: Media Foundation is missing: {e}");
                }
            }
            Video::new(window.0, s).run(receive);
        })
        .expect("could not start the video thread");
    (send, shared)
}

struct Video {
    window: HWND,
    shared: Arc<Shared>,
    screen: Option<Screen>,
    decoder: Option<Decoder>,
    refresh: Option<Box<dyn Fn() + Send>>,
    hevc: bool,
    parameter_sets: Vec<u8>,
    /// Parameter sets still have to go in front of the next frame.
    fresh: bool,
    gpu_failures: u32,
    recovery: Option<Recovery>,
    bars: BarFinder,
    area: Option<Area>,
    looked_at: Instant,
    looks: u32,
    extent: Area,
    /// Set if pictures can't be read back.
    blind: bool,
    measure: Option<Measure>,
    began: Instant,
}

/// After a failure, decoding resumes at a new keyframe.
struct Recovery {
    /// Don't spin if the graphics card stays unavailable.
    ask_at: Instant,
    asked: bool,
}

impl Video {
    fn new(window: HWND, shared: Arc<Shared>) -> Self {
        Self {
            window,
            shared,
            screen: None,
            decoder: None,
            refresh: None,
            hevc: false,
            parameter_sets: Vec::new(),
            fresh: true,
            gpu_failures: 0,
            recovery: None,
            bars: BarFinder::default(),
            area: None,
            looked_at: Instant::now(),
            looks: 0,
            extent: Area::default(),
            blind: false,
            measure: None,
            began: Instant::now(),
        }
    }

    fn run(mut self, receive: Receiver<VideoMsg>) {
        while let Ok(first) = receive.recv() {
            // Decode everything that is waiting, but only show the newest picture.
            let mut arrived = None;
            let mut draw = false;
            for m in std::iter::once(first).chain(receive.try_iter()) {
                match m {
                    VideoMsg::Session(f) => {
                        self.refresh = Some(f);
                        self.gpu_failures = 0;
                    }
                    VideoMsg::Stream { hevc, parameter_sets } => {
                        let hex: String = parameter_sets.iter().map(|b| format!("{b:02x}")).collect();
                        log!("video: parameter sets {hex}");
                        self.hevc = hevc;
                        self.parameter_sets = parameter_sets;
                        self.decoder = None;
                        self.recovery = None;
                        self.bars = BarFinder::default();
                        self.area = None;
                        self.fresh = true;
                    }
                    VideoMsg::Frame { data, at } => match self.decode(data) {
                        Ok(true) => arrived = Some(at),
                        Ok(false) => {}
                        Err(e) => self.start_over(&format!("decoding failed: {e}")),
                    },
                    VideoMsg::Redraw => draw = true,
                    VideoMsg::Measure(send, done) => self.measure = Some(Measure::new(send, done)),
                    VideoMsg::Clear => {
                        self.measure = None;
                        draw = true;
                        if let Some(s) = &mut self.screen {
                            s.clear();
                        }
                    }
                }
            }
            if arrived.is_none() && !draw {
                continue;
            }
            if arrived.is_some() {
                self.look();
            }
            let Some(screen) = &mut self.screen else { continue };
            if let Err(e) = screen.draw(self.shared.shape.load(Relaxed) as usize, self.shared.tear.load(Relaxed)) {
                self.screen = None;
                self.start_over(&format!("drawing failed: {e}"));
            } else if let Some(at) = arrived {
                let us = at.elapsed().as_micros() as u32;
                self.shared.shown.fetch_add(1, Relaxed);
                self.shared.worst_us.fetch_max(us, Relaxed);
                self.shared.total_us.fetch_add(us.into(), Relaxed);
            }
        }
    }

    /// Reads the new picture to find black bars, or the pointer while measuring.
    fn look(&mut self) {
        let Some(screen) = &mut self.screen else { return };
        let whole = Area {
            x: 0,
            y: 0,
            w: self.shared.width.load(Relaxed) as usize,
            h: self.shared.height.load(Relaxed) as usize,
        };
        if !self.shared.cut_bars.load(Relaxed) {
            self.area = None;
            self.bars = BarFinder::default();
        }
        let mut result = Ok(());
        if self.blind {
            self.measure = None;
        } else if let Some(m) = self.measure.as_mut().filter(|m| !m.starting()) {
            let area = self.area.unwrap_or(whole);
            result = screen.request_luma().and_then(|()| screen.read_luma(true, |l| m.look(l, area))).map(|done| {
                if done == Some(true) {
                    self.measure = None;
                }
            });
        } else if self.shared.cut_bars.load(Relaxed) && self.looked_at.elapsed() >= Duration::from_millis(100) {
            self.looked_at = Instant::now();
            // Reads the copy made last time, so this never waits for the graphics card.
            let bars = &mut self.bars;
            self.looks += 1;
            // Now and then, note where the picture really ends, in case the wrong bars were found.
            let check = self.looks % 50 == 20;
            let last = &mut self.extent;
            let look = |l: &Luma| {
                if check {
                    let e = l.extent();
                    if std::mem::replace(last, e) != e {
                        log!("video: lit area {e:?}");
                    }
                }
                bars.look(l)
            };
            result = screen.read_luma(false, look).and_then(|found| {
                if let Some(a) = found {
                    if self.area.replace(a) != Some(a) {
                        log!("video: desktop area {a:?}");
                    }
                }
                screen.request_luma()
            });
        }
        if let Err(e) = result {
            log!("video: can't read pictures back: {e}");
            self.blind = true;
        }
        let area = self.area.unwrap_or(whole);
        screen.set_area(area);
        self.shared.area_width.store(area.w as u32, Relaxed);
        self.shared.area_height.store(area.h as u32, Relaxed);
    }

    /// Returns whether there is a new picture to show.
    fn decode(&mut self, mut data: Vec<u8>) -> Result<bool> {
        if let Some(r) = &mut self.recovery {
            if !r.asked && Instant::now() >= r.ask_at {
                r.asked = true;
                if let Some(f) = &self.refresh {
                    f();
                }
            }
            if !r.asked || !is_keyframe(&data, self.hevc) {
                return Ok(false);
            }
            self.recovery = None;
        }
        if self.screen.is_none() {
            let s = Screen::new(self.window)?;
            log!("video: drawing with {}", s.adapter);
            self.screen = Some(s);
        }
        let screen = self.screen.as_mut().unwrap();
        if self.decoder.is_none() {
            let gpu = screen.manager.as_ref().filter(|_| self.gpu_failures < 2 && !self.shared.on_processor.load(Relaxed));
            let d = Decoder::new(self.hevc, gpu)?;
            log!(
                "video: decoding {} {}",
                if self.hevc { "H.265" } else { "H.264" },
                if d.on_gpu { "on the graphics card" } else { "on the processor" }
            );
            self.shared.held.store(0, Relaxed);
            self.decoder = Some(d);
        }
        if self.fresh {
            data.splice(0..0, self.parameter_sets.iter().copied());
            self.fresh = false;
        }
        if !self.hevc {
            if let Some(d) = without_reordering(&data) {
                data = d;
            }
        }
        self.shared.held.fetch_add(1, Relaxed);
        let (mut new, mut failed) = (false, None);
        let shared = &self.shared;
        self.decoder.as_mut().unwrap().decode(&data, self.began.elapsed().as_micros() as i64, &mut |p, l| {
            shared.held.store(shared.held.load(Relaxed).saturating_sub(1), Relaxed);
            match screen.load(&p, l) {
                Ok(()) => new = true,
                Err(e) => failed = Some(e),
            }
            if (shared.width.swap(l.visible.0, Relaxed), shared.height.swap(l.visible.1, Relaxed)) != l.visible {
                log!("video: {l:?}");
            }
        })?;
        failed.map_or(Ok(new), Err)
    }

    fn start_over(&mut self, why: &str) {
        log!("video: {why}");
        if self.decoder.take().is_some_and(|d| d.on_gpu) {
            self.gpu_failures += 1;
        }
        self.fresh = true;
        self.recovery = Some(Recovery { ask_at: Instant::now() + Duration::from_millis(100), asked: false });
    }
}

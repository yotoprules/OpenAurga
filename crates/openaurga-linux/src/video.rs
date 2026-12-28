//! The thread that decodes video.

use crate::decoder::{Decoder, Layout, Method, Picture};
use crate::log::log;
use openaurga_client::bars::{Area, BarFinder};
use openaurga_client::measure::{Measure, SendInput};
use openaurga_client::{is_keyframe, without_reordering};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub enum VideoMsg {
    /// A session began. The function asks the device for a keyframe.
    Session(Box<dyn Fn() + Send>),
    Stream { hevc: bool, parameter_sets: Vec<u8> },
    Frame { data: Vec<u8>, at: Instant },
    Clear,
    /// Times how long input takes to show up. The second function gets the result.
    Measure(SendInput, Box<dyn FnOnce(String) + Send>),
}

/// What the window should show next. A newer one replaces one that wasn't shown yet.
pub enum Show {
    Picture(Picture),
    Nothing,
}

#[derive(Default)]
pub struct Shared {
    pub next: Mutex<Option<Show>>,
    pub cut_bars: AtomicBool,
    pub on_processor: AtomicBool,
    /// Frames the decoder has taken in but not given back yet.
    pub held: AtomicU32,
    pub decoded: AtomicU64,
    /// Time spent decoding, including the way back from the graphics card.
    pub decode_us: AtomicU64,
}

/// `wake` tells the window that there is something new to show.
pub fn start(wake: impl Fn() + Send + 'static) -> (Sender<VideoMsg>, Arc<Shared>) {
    let (send, receive) = channel();
    let shared = Arc::new(Shared::default());
    let s = shared.clone();
    crate::decoder::start_log();
    thread::Builder::new()
        .name("video".into())
        .spawn(move || Video::new(s, Box::new(wake)).run(receive))
        .expect("could not start the video thread");
    (send, shared)
}

struct Video {
    shared: Arc<Shared>,
    wake: Box<dyn Fn()>,
    decoder: Option<Decoder>,
    /// What to decode with, best first. Those that turn out not to work are removed.
    methods: Vec<Method>,
    refresh: Option<Box<dyn Fn() + Send>>,
    hevc: bool,
    parameter_sets: Vec<u8>,
    /// Parameter sets still have to go in front of the next frame.
    fresh: bool,
    /// No picture has come out of this decoder yet.
    unproven: bool,
    failures: u32,
    recovery: Option<Recovery>,
    layout: Layout,
    bars: BarFinder,
    area: Option<Area>,
    looked_at: Instant,
    looks: u32,
    extent: Area,
    measure: Option<Measure>,
    began: Instant,
}

/// After a failure, decoding resumes at a new keyframe.
struct Recovery {
    /// Don't spin if decoding stays impossible.
    ask_at: Instant,
    asked: bool,
}

impl Video {
    fn new(shared: Arc<Shared>, wake: Box<dyn Fn()>) -> Self {
        Self {
            shared,
            wake,
            decoder: None,
            methods: Vec::new(),
            refresh: None,
            hevc: false,
            parameter_sets: Vec::new(),
            fresh: true,
            unproven: true,
            failures: 0,
            recovery: None,
            layout: Layout::default(),
            bars: BarFinder::default(),
            area: None,
            looked_at: Instant::now(),
            looks: 0,
            extent: Area::default(),
            measure: None,
            began: Instant::now(),
        }
    }

    fn show(&self, s: Show) {
        *self.shared.next.lock().unwrap() = Some(s);
        (self.wake)();
    }

    fn run(mut self, receive: Receiver<VideoMsg>) {
        while let Ok(first) = receive.recv() {
            // Decode everything that is waiting, but only show the newest picture.
            let mut newest = None;
            for m in std::iter::once(first).chain(receive.try_iter()) {
                match m {
                    VideoMsg::Session(f) => {
                        self.refresh = Some(f);
                        self.failures = 0;
                        self.decoder = None;
                        self.methods = Method::all();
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
                    VideoMsg::Frame { data, at } => match self.decode(data, at) {
                        Ok(Some(p)) => newest = Some(p),
                        Ok(None) => {}
                        Err(e) => self.start_over(&e),
                    },
                    VideoMsg::Measure(send, done) => self.measure = Some(Measure::new(send, done)),
                    VideoMsg::Clear => {
                        self.measure = None;
                        newest = None;
                        self.show(Show::Nothing);
                    }
                }
            }
            if let Some(mut p) = newest {
                self.look(&mut p);
                self.show(Show::Picture(p));
            }
        }
    }

    /// Reads the new picture to find black bars, or the pointer while measuring.
    fn look(&mut self, p: &mut Picture) {
        let cut = self.shared.cut_bars.load(Relaxed);
        if !cut {
            self.area = None;
            self.bars = BarFinder::default();
        }
        let area = self.area.unwrap_or(p.area);
        if let Some(m) = self.measure.as_mut().filter(|m| !m.starting()) {
            if m.look(&p.luma(), area) {
                self.measure = None;
            }
        } else if cut && self.looked_at.elapsed() >= Duration::from_millis(100) {
            self.looked_at = Instant::now();
            let luma = p.luma();
            self.looks += 1;
            // Now and then, note where the picture really ends, in case the wrong bars were found.
            if self.looks % 50 == 20 {
                let e = luma.extent();
                if std::mem::replace(&mut self.extent, e) != e {
                    log!("video: lit area {e:?}");
                }
            }
            let a = self.bars.look(&luma);
            if self.area.replace(a) != Some(a) {
                log!("video: desktop area {a:?}");
            }
        }
        p.area = self.area.unwrap_or(p.area);
    }

    /// Returns the new picture to show, if there is one.
    fn decode(&mut self, mut data: Vec<u8>, at: Instant) -> Result<Option<Picture>, String> {
        if let Some(r) = &mut self.recovery {
            if !r.asked && Instant::now() >= r.ask_at {
                r.asked = true;
                if let Some(f) = &self.refresh {
                    f();
                }
            }
            if !r.asked || !is_keyframe(&data, self.hevc) {
                return Ok(None);
            }
            self.recovery = None;
        }
        if self.decoder.is_none() {
            self.open()?;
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
        let shared = &self.shared;
        shared.held.fetch_add(1, Relaxed);
        let began = Instant::now();
        let mut new = None;
        self.decoder.as_mut().unwrap().decode(&data, self.began.elapsed().as_micros() as i64, at, &mut |p| {
            shared.held.store(shared.held.load(Relaxed).saturating_sub(1), Relaxed);
            shared.decoded.fetch_add(1, Relaxed);
            new = Some(p);
        })?;
        shared.decode_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        if let Some(p) = &new {
            if std::mem::take(&mut self.unproven) {
                if !p.on_gpu() && self.methods[0] != Method::Processor {
                    log!("video: {:?} can't decode this", self.methods[0]);
                    self.methods.remove(0);
                    if self.methods[0] != Method::Processor {
                        return Err("trying the next way to decode".into());
                    }
                }
                log!("video: decoding on the {}", if p.on_gpu() { "graphics card" } else { "processor" });
            }
            if self.layout != p.layout {
                self.layout = p.layout;
                log!("video: {:?}", p.layout);
            }
        }
        Ok(new)
    }

    fn open(&mut self) -> Result<(), String> {
        loop {
            let method = match self.methods.first() {
                Some(m) if !self.shared.on_processor.load(Relaxed) => m.clone(),
                _ => {
                    self.methods = vec![Method::Processor];
                    Method::Processor
                }
            };
            match Decoder::new(self.hevc, &method) {
                Ok(d) => {
                    log!("video: decoding {} with {method:?}", if self.hevc { "H.265" } else { "H.264" });
                    self.shared.held.store(0, Relaxed);
                    self.unproven = true;
                    self.decoder = Some(d);
                    return Ok(());
                }
                Err(e) if method == Method::Processor => return Err(e),
                Err(e) => {
                    log!("video: can't use {method:?}: {e}");
                    self.methods.remove(0);
                }
            }
        }
    }

    fn start_over(&mut self, why: &str) {
        log!("video: starting over: {why}");
        self.decoder = None;
        self.failures += 1;
        if self.failures >= 3 && self.methods.len() > 1 {
            self.methods.remove(0);
            self.failures = 0;
        }
        self.fresh = true;
        self.recovery = Some(Recovery { ask_at: Instant::now() + Duration::from_millis(100), asked: false });
    }
}

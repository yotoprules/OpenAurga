//! The window: the interface, the picture, keyboard, mouse and full screen.

use openaurga_text::{t, tf};
use crate::audio::{self, AudioMsg};
use crate::log::{self, log};
use crate::panel::{self, Panel};
use crate::screen::Screen;
use crate::video::{self, Shared, Show, VideoMsg};
use crate::{net, sdl_error, settings, text_of, window_size, update};
use egui_glow::glow::{self, HasContext};
use openaurga_client::bandwidth::NAMES;
use openaurga_client::discover::{discover, nearby, parse_place};
use openaurga_client::input::{InputEvent, Keyboard};
use openaurga_client::manage::Problem;
use openaurga_client::link::Link;
use openaurga_client::firmware;
use openaurga_client::{wake_computer, Client, Event, Options, State, Stats, Target};
use openaurga_ui::menu::{stroke, Choice, MouseMode, Now, CTRL_ALT_DEL, PRESS_TIME};
use openaurga_ui::settings::{SavedDevice, Settings};
use openaurga_ui::shape::{fit, shape};
use openaurga_ui::update::Going;
use openaurga_ui::{over, Action, Host, Screens};
use sdl3_sys::everything::*;
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::net::IpAddr;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TITLE: &str = "OpenAurga";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The name of the desktop entry, which the desktop uses to find the icon.
const APP_ID: &CStr = c"openaurga";
const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));
const ICON_SIZE: i32 = 128;

const NOTE_TIME: Duration = Duration::from_secs(4);
const SEARCH_TIME: Duration = Duration::from_secs(5);
/// While a device answers, only every so many turns of the timer search again.
const SEARCH_EVERY: u32 = 6;

const HID_ENTER: u8 = 0x28;
const HID_END: u8 = 0x4d;
const CTRL: u8 = 0x11;
const ALT: u8 = 0x44;

type Task = Box<dyn FnOnce(&mut App) + Send>;

/// Leaves work for the window's thread. Can be used from any thread.
#[derive(Clone)]
struct Poster {
    tasks: Sender<Task>,
    waker: Waker,
}

impl Poster {
    fn post(&self, task: impl FnOnce(&mut App) + Send + 'static) {
        let _ = self.tasks.send(Box::new(task));
        self.waker.wake();
    }
}

/// Ends the window thread's wait for events.
#[derive(Clone)]
struct Waker {
    event: u32,
    /// Set while a wake event is in the queue, so they don't pile up.
    pending: Arc<AtomicBool>,
}

impl Waker {
    fn wake(&self) {
        if !self.pending.swap(true, Relaxed) {
            let mut e = SDL_Event { r#type: self.event };
            if !unsafe { SDL_PushEvent(&mut e) } {
                self.pending.store(false, Relaxed);
            }
        }
    }
}

/// Keys that are pressed over and over.
struct Pressing {
    name: &'static str,
    keys: (u8, u8),
    down: bool,
    next: Instant,
}

/// A message or question over the picture.
struct Question {
    heading: &'static str,
    text: String,
    /// The word for going ahead, and what then happens.
    yes: Option<(&'static str, fn(&mut App))>,
}

struct App {
    window: *mut SDL_Window,
    wayland: bool,
    gl: Arc<glow::Context>,
    screen: Screen,
    panel: Panel,
    screens: Screens,
    /// The window has to be drawn again.
    stale: bool,
    video: Sender<VideoMsg>,
    audio: Sender<AudioMsg>,
    shared: Arc<Shared>,
    muted: Arc<AtomicBool>,
    client: Option<Client>,
    /// The device in the list that the session is with.
    device: usize,
    /// Counts sessions, so late events from an old one can be ignored.
    session: usize,
    options: Options,
    poster: Poster,
    tasks: Receiver<Task>,
    searching: bool,
    search_again: bool,
    ticks: u32,
    search_at: Instant,
    connected: bool,
    signal: bool,
    state: State,
    status: Status,
    /// Size of the pictures, before anything is cut off.
    sent: (u32, u32),
    keyboard: Keyboard,
    modifiers: u8,
    buttons: u8,
    position: (u16, u16),
    /// Parts of wheel steps and of relative movements that are still to be sent.
    wheel: f32,
    rest: (f32, f32),
    /// Whether the mouse sends movements instead of positions.
    relative: bool,
    /// Whether the pointer is held inside the picture for that.
    captured: bool,
    /// The right button went down with Ctrl, so letting it go opens the menu.
    menu_next: bool,
    /// Where the menu is open.
    menu: Option<egui::Pos2>,
    question: Option<Question>,
    full: bool,
    /// A message that goes away by itself.
    note: Option<(String, Instant)>,
    measuring: bool,
    pressing: Option<Pressing>,
    swap_interval: Option<i32>,
    closing: bool,
}

#[derive(Default)]
struct Status {
    /// Pictures handed to the display since the program started, and the time that took from their arrival.
    shown: u64,
    total_us: u64,
    worst_us: u64,
    shown_before: u64,
    seconds: u32,
    log_from: Marks,
}

#[derive(Default, Clone, Copy)]
struct Marks {
    stats: Stats,
    shown: u64,
    total_us: u64,
    decoded: u64,
    decode_us: u64,
}

pub fn run() -> Result<(), String> {
    unsafe {
        let hint = |name: *const _, value: &CStr| SDL_SetHint(name, value.as_ptr());
        SDL_SetAppMetadata(c"OpenAurga".as_ptr(), concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(), APP_ID.as_ptr());
        // SDL by itself still prefers X11 on many Wayland desktops, where the keys of the system and
        // sharp scaling only work in a Wayland window.
        let first = if needs_x11() { c"x11,wayland" } else { c"wayland,x11" };
        hint(SDL_HINT_VIDEO_DRIVER, first);
        hint(SDL_HINT_AUDIO_DEVICE_STREAM_ROLE, c"game");
        // Small steps, because the sound system adds at least one of them to the delay.
        hint(SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES, c"480");
        // The interface and the menu react to the click that also brings the window to the front.
        hint(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, c"1");
        // Alt+Tab belongs to the connected computer in full screen, and SDL would minimize the window for it.
        hint(SDL_HINT_ALLOW_ALT_TAB_WHILE_GRABBED, c"0");
        // The window stays where it is while the user works on another display.
        hint(SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS, c"0");
        hint(SDL_HINT_VIDEO_X11_NET_WM_BYPASS_COMPOSITOR, c"0");
        if !SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO) {
            // A computer without sound can still show the picture.
            log!("no sound: {}", sdl_error());
            if !SDL_Init(SDL_INIT_VIDEO) {
                return Err(sdl_error());
            }
        }
        let driver = text_of(SDL_GetCurrentVideoDriver());
        log!("window system {driver}, sound system {}", text_of(SDL_GetCurrentAudioDriver()));

        let settings = settings::load();
        log::turn(settings.log);
        let (window, gl) = open_window()?;
        let gl = Arc::new(gl);
        log!("drawing with {}, {}", gl.get_parameter_string(glow::RENDERER), gl.get_parameter_string(glow::VERSION));
        set_icon(window);

        let (tasks_to, tasks) = channel();
        let waker = Waker { event: SDL_RegisterEvents(1), pending: Arc::default() };
        let muted = Arc::new(AtomicBool::new(false));
        let video_waker = waker.clone();
        let (video, shared) = video::start(move || video_waker.wake());
        let wayland = driver == "wayland";
        let mut screens = Screens::new(settings, VERSION);
        // Wayland desktops never show parts of two pictures.
        screens.can_tear = !wayland;
        screens.locales = panel::locales();
        screens.use_language();
        log!("language: {} of {:?}", openaurga_text::current().code, screens.locales);
        screens.can_update = update::appimage().is_some();
        let mut app = App {
            window,
            wayland,
            screen: Screen::new(gl.clone())?,
            panel: Panel::new(window, gl.clone())?,
            gl,
            screens,
            stale: true,
            video,
            audio: audio::start(muted.clone()),
            shared,
            muted,
            client: None,
            device: 0,
            session: 0,
            options: Options { sound: true, input: true, quality: None },
            poster: Poster { tasks: tasks_to, waker },
            tasks,
            searching: false,
            search_again: false,
            ticks: 0,
            search_at: Instant::now() + SEARCH_TIME,
            connected: false,
            signal: true,
            state: State::Connecting,
            status: Status::default(),
            sent: (0, 0),
            keyboard: Keyboard::default(),
            modifiers: 0,
            buttons: 0,
            position: (0, 0),
            wheel: 0.0,
            rest: (0.0, 0.0),
            relative: false,
            captured: false,
            menu_next: false,
            menu: None,
            question: None,
            full: false,
            note: None,
            measuring: false,
            pressing: None,
            swap_interval: None,
            closing: false,
        };
        let poster = app.poster.clone();
        app.screens.set_host(Host { wake: Arc::new(move || poster.post(|app| app.stale = true)), log: log::line });
        app.apply_settings();
        app.limit_size();
        SDL_StartTextInput(window);
        app.search(true);
        if app.screens.settings.check_updates {
            app.check_update();
        }
        app.draw();
        SDL_ShowWindow(window);
        while !app.closing {
            app.turn();
        }
        SDL_HideWindow(window);
        app.let_pointer_go();
        app.end_session();
        log!("closed");
        // Without the usual cleaning up, which can take the graphics driver and the sound system a second.
        libc::_exit(0);
    }
}

/// GNOME leaves the title bar to the program. SDL draws it with a library that may be missing.
fn needs_x11() -> bool {
    let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_lowercase().contains("gnome"));
    let missing = || unsafe { libc::dlopen(c"libdecor-0.so.0".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) }.is_null();
    gnome && std::env::var_os("DISPLAY").is_some() && missing()
}

unsafe fn open_window() -> Result<(*mut SDL_Window, glow::Context), String> {
    let scale = SDL_GetDisplayContentScale(SDL_GetPrimaryDisplay()).max(1.0);
    let mut area = SDL_Rect::default();
    SDL_GetDisplayUsableBounds(SDL_GetPrimaryDisplay(), &mut area);
    // Where the desktop does the scaling itself, sizes are already in its units.
    let most = |size: f32, limit: i32| if limit > 0 { (size * scale).min(limit as f32) } else { size } as i32;
    let (w, h) = (most(1280.0, area.w), most(720.0, area.h));
    let flags = SDL_WINDOW_OPENGL | SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY | SDL_WINDOW_HIDDEN;
    let title = CString::new(TITLE).unwrap();
    let mut problem = String::new();
    for (profile, major, minor) in [(SDL_GL_CONTEXT_PROFILE_CORE, 3, 3), (SDL_GL_CONTEXT_PROFILE_ES, 3, 0)] {
        for (what, value) in [
            (SDL_GL_CONTEXT_PROFILE_MASK, profile.0 as i32),
            (SDL_GL_CONTEXT_MAJOR_VERSION, major),
            (SDL_GL_CONTEXT_MINOR_VERSION, minor),
            (SDL_GL_DOUBLEBUFFER, 1),
            (SDL_GL_DEPTH_SIZE, 0),
            (SDL_GL_ALPHA_SIZE, 0),
        ] {
            SDL_GL_SetAttribute(what, value);
        }
        let window = SDL_CreateWindow(title.as_ptr(), w, h, flags);
        if !window.is_null() {
            let context = SDL_GL_CreateContext(window);
            if !context.is_null() && SDL_GL_MakeCurrent(window, context) {
                let find = |name: &CStr| SDL_GL_GetProcAddress(name.as_ptr()).map_or(std::ptr::null(), |f| f as *const _);
                return Ok((window, glow::Context::from_loader_function_cstr(find)));
            }
        }
        problem = format!("no OpenGL {major}.{minor}: {}", sdl_error());
        log!("{problem}");
        SDL_DestroyWindow(window);
    }
    Err(problem)
}

unsafe fn set_icon(window: *mut SDL_Window) {
    let s = SDL_CreateSurfaceFrom(ICON_SIZE, ICON_SIZE, SDL_PIXELFORMAT_RGBA32, ICON.as_ptr() as *mut _, ICON_SIZE * 4);
    SDL_SetWindowIcon(window, s);
    SDL_DestroySurface(s);
}

fn open_address(address: &str) {
    if let Ok(a) = CString::new(address) {
        if !unsafe { SDL_OpenURL(a.as_ptr()) } {
            log!("could not open {address}: {}", sdl_error());
        }
    }
}

fn open_folder_of(file: &Path) {
    let folder = file.parent().unwrap_or(file).to_string_lossy();
    let escape = |b: u8| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        b => format!("%{b:02X}"),
    };
    open_address(&format!("file://{}", folder.bytes().map(escape).collect::<String>()));
}

impl App {
    /// Waits for something to happen and handles it.
    fn turn(&mut self) {
        let now = Instant::now();
        let mut next = self.search_at;
        let press = self.pressing.as_ref().map(|p| p.next);
        for at in [press, self.note.as_ref().map(|n| n.1), self.panel.again.filter(|_| self.panel_visible())].into_iter().flatten() {
            next = next.min(at);
        }
        let wait = if self.stale { Duration::ZERO } else { next.saturating_duration_since(now) };
        let mut e = SDL_Event::default();
        unsafe {
            if SDL_WaitEventTimeout(&mut e, wait.as_millis() as i32 + i32::from(!wait.is_zero())) {
                self.event(&e);
                while SDL_PollEvent(&mut e) {
                    self.event(&e);
                }
            }
        }
        while let Ok(task) = self.tasks.try_recv() {
            task(self);
        }

        let now = Instant::now();
        if now >= self.search_at {
            self.search_at = now + SEARCH_TIME;
            self.search_tick();
        }
        self.press(now);
        if self.note.as_ref().is_some_and(|n| now >= n.1) {
            self.note = None;
            self.stale = true;
        }
        if self.panel_visible() && self.panel.again.is_some_and(|t| now >= t) {
            self.stale = true;
        }
        let next = self.shared.next.lock().unwrap().take();
        let mut arrived = None;
        match next {
            Some(Show::Picture(p)) if self.connected => {
                self.screen.load(&p);
                self.sent = (p.layout.width, p.layout.height);
                arrived = Some(p.at);
            }
            Some(_) => {
                self.screen.area = None;
                self.stale = true;
            }
            None => {}
        }
        if self.stale || arrived.is_some() {
            self.draw();
        }
        if let Some(at) = arrived {
            let us = at.elapsed().as_micros() as u64;
            self.status.shown += 1;
            self.status.total_us += us;
            self.status.worst_us = self.status.worst_us.max(us);
        }
    }

    /// The interface or something over the picture is showing.
    fn panel_visible(&self) -> bool {
        !self.connected || self.menu.is_some() || self.question.is_some() || self.overlay_text().is_some()
    }

    /// The interface gets the mouse and keyboard, not the connected computer.
    fn panel_active(&self) -> bool {
        !self.connected || self.menu.is_some() || self.question.is_some()
    }

    fn draw(&mut self) {
        self.stale = false;
        // In a window, the desktop combines it with everything else, so waiting has no use there.
        let wait = !self.wayland && self.full && !self.screens.settings.tear;
        if self.swap_interval.replace(wait.into()) != Some(wait.into()) {
            unsafe { SDL_GL_SetSwapInterval(wait.into()) };
        }
        let size = window_size(self.window);
        if self.connected {
            self.screen.draw(self.screens.settings.shape, size);
            if self.panel_visible() {
                self.draw_over();
            }
        } else {
            unsafe {
                self.gl.disable(glow::SCISSOR_TEST);
                self.gl.viewport(0, 0, size.0 as i32, size.1 as i32);
                self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
                self.gl.clear(glow::COLOR_BUFFER_BIT);
            }
            let mut actions = Vec::new();
            let screens = &mut self.screens;
            self.panel.paint(|ui| actions.extend(screens.show(ui)));
            for a in actions {
                self.act(a);
            }
        }
        self.update_cursor();
        if !unsafe { SDL_GL_SwapWindow(self.window) } {
            log!("drawing failed: {}", sdl_error());
        }
    }

    /// Draws the menu, questions and messages over the picture.
    fn draw_over(&mut self) {
        let text = self.overlay_text();
        let theme = self.screens.settings.theme;
        let menu = self.menu.map(|at| (at, self.menu_state()));
        let question = &self.question;
        let (mut open, mut choice, mut answer) = (true, None, None);
        self.panel.paint(|ui| {
            let ctx = ui.ctx().clone();
            over::use_theme(&ctx, theme);
            if let Some(t) = &text {
                over::note(&ctx, t);
            }
            if let Some((at, now)) = &menu {
                choice = over::menu(&ctx, *at, now, &mut open).or(choice);
            }
            if let Some(q) = question {
                answer = over::ask(&ctx, q.heading, &q.text, q.yes.map(|y| y.0)).or(answer);
            }
        });
        if menu.is_some() && (!open || choice.is_some()) {
            self.menu = None;
            self.back_to_picture();
        }
        if let Some(c) = choice {
            self.choose(c);
        }
        if let Some(yes) = answer {
            let q = self.question.take();
            self.back_to_picture();
            if let Some((_, then)) = q.and_then(|q| q.yes).filter(|_| yes) {
                then(self);
            }
        }
    }

    /// The menu or a question closed.
    fn back_to_picture(&mut self) {
        self.panel.pointer_gone();
        self.update_grab();
        self.stale = true;
    }

    fn update_cursor(&self) {
        use egui::CursorIcon;
        let hidden = self.connected && !self.panel_active() && self.hides_pointer();
        let icon = match self.panel.cursor {
            _ if !self.panel_active() => SDL_SYSTEM_CURSOR_DEFAULT,
            CursorIcon::PointingHand => SDL_SYSTEM_CURSOR_POINTER,
            CursorIcon::Text => SDL_SYSTEM_CURSOR_TEXT,
            _ => SDL_SYSTEM_CURSOR_DEFAULT,
        };
        thread_local!(static MADE: std::cell::Cell<(SDL_SystemCursor, *mut SDL_Cursor)> = const { std::cell::Cell::new((SDL_SYSTEM_CURSOR_COUNT, null_mut())) });
        unsafe {
            let (made, old) = MADE.get();
            if made != icon {
                let new = SDL_CreateSystemCursor(icon);
                SDL_SetCursor(new);
                SDL_DestroyCursor(old);
                MADE.set((icon, new));
            }
            if hidden == SDL_CursorVisible() {
                if hidden { SDL_HideCursor() } else { SDL_ShowCursor() };
            }
        }
    }

    /// Runs `work` on another thread, then `done` with its result on this one.
    fn in_background<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let poster = self.poster.clone();
        std::thread::spawn(move || {
            let result = work();
            poster.post(move |app| done(app, result));
        });
    }

    /// Changes a setting and keeps it.
    fn set(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.screens.settings);
        self.apply_settings();
        self.save();
    }

    fn save(&self) {
        settings::save(&self.screens.settings);
    }

    fn saved_device(&self) -> SavedDevice {
        self.screens.settings.devices.get(self.device).cloned().unwrap_or_default()
    }

    fn act(&mut self, a: Action) {
        self.stale = true;
        match a {
            Action::Search => self.search(true),
            Action::Connect { device, passcode } => self.connect(device, passcode),
            Action::CancelConnect => {
                log!("connecting was cancelled");
                self.end_session();
            }
            Action::Changed => {
                self.apply_settings();
                self.save();
            }
            Action::Wake { device, mac } => {
                let Some(d) = self.screens.settings.devices.get(device).cloned() else { return };
                self.wake(d, mac);
            }
            Action::CheckFirmware => {
                self.in_background(net::newest_firmware, |app, result| {
                    log!("newest firmware: {result:?}");
                    app.screens.firmware_checked(result);
                    app.stale = true;
                });
            }
            Action::InstallFirmware { device, passcode } => self.install_firmware(device, passcode),
            Action::CheckUpdate => self.check_update(),
            Action::OpenUpdate(version) => open_address(&openaurga_ui::update::page(&version)),
            Action::InstallUpdate { version, going } => self.install_update(version, going),
            Action::OpenLog => {
                if let Some(p) = log::path() {
                    open_folder_of(&p);
                }
            }
        }
    }

    fn install_firmware(&mut self, device: usize, passcode: String) {
        let ip = self.screens.settings.devices.get(device).and_then(|d| d.ip.parse::<IpAddr>().ok());
        let poster = self.poster.clone();
        let work = move || {
            let ip = ip.ok_or(firmware::Failure::Before(Problem::Other(t("this AURGA's address isn't valid").into())))?;
            firmware::update(ip, &passcode, &net::fetch_large, &mut |step| {
                poster.post(|app| {
                    app.screens.firmware_step(step);
                    app.stale = true;
                });
            })
        };
        log!("installing firmware");
        self.in_background(work, |app, result| {
            log!("installing firmware: {result:?}");
            app.screens.firmware_done(result);
            app.stale = true;
            app.search(true);
        });
    }

    fn install_update(&mut self, version: String, going: Going) {
        log!("updating to {version}");
        let (poster, which) = (self.poster.clone(), going.clone());
        let work = move || {
            update::install(&version, &going, &mut |step| {
                let which = going.clone();
                poster.post(move |app| {
                    app.screens.update_step(&which, step);
                    app.stale = true;
                });
            })
        };
        self.in_background(work, move |app, result| {
            log!("updating: {result:?}");
            match result.and_then(|new| new.map(update::start).transpose()) {
                Ok(None) => {}
                // The new version is starting, so this one makes way for it.
                Ok(Some(())) => app.closing = true,
                Err(e) => {
                    app.screens.update_failed(&which, e);
                    app.stale = true;
                }
            }
        });
    }

    fn check_update(&mut self) {
        self.screens.update_check_started();
        self.in_background(
            || net::newest_release(VERSION),
            |app, result| {
                log!("newest version: {result:?}");
                app.screens.update_checked(result);
                app.stale = true;
            },
        );
    }

    /// Asks the AURGA to wake a computer, and tells the user where they are looking.
    fn wake(&self, d: SavedDevice, mac: Option<[u8; 6]>) {
        let work = move || {
            let ip: IpAddr = d.ip.parse().map_err(|_| t("its address isn't known").to_string())?;
            wake_computer(ip, &d.id, mac).map_err(|e| e.to_string())
        };
        self.in_background(work, |app, result: Result<(), String>| {
            log!("wake on LAN: {result:?}");
            let text = match result {
                Ok(()) => t("Asked your AURGA to wake the computer.").into(),
                Err(e) => tf!("Couldn't send the wake request: {reason}.", reason = e),
            };
            if app.connected {
                app.say(&text);
            } else {
                app.screens.notify(text);
                app.stale = true;
            }
        });
    }

    // Finding devices

    /// `shown` tells the user about it. Searches that run by themselves stay quiet.
    fn search(&mut self, shown: bool) {
        if shown {
            self.screens.search_started();
            self.stale = true;
        }
        if std::mem::replace(&mut self.searching, true) {
            // The addresses to search may have changed since that one began.
            self.search_again |= shown;
            return;
        }
        let settings = self.screens.settings.clone();
        let work = move || {
            let mut targets: Vec<IpAddr> = settings.devices.iter().filter_map(|d| d.ip.parse().ok()).collect();
            targets.extend(settings.places.iter().filter_map(|p| parse_place(p)).flatten());
            targets.extend(nearby());
            let mut seen = HashSet::new();
            targets.retain(|t| seen.insert(*t));
            let began = Instant::now();
            let found = Link::<()>::open().map(|l| discover(&l, &targets)).unwrap_or_default();
            if shown {
                let time = began.elapsed().as_secs_f64();
                log!("search: {} of {} addresses answered, {time:.1} s", found.len(), targets.len());
            }
            found
        };
        self.in_background(work, |app, found| {
            app.searching = false;
            app.stale = true;
            let again = std::mem::take(&mut app.search_again);
            if app.screens.search_done(found) {
                app.save();
            }
            if again {
                app.search(true);
            }
        });
    }

    fn search_tick(&mut self) {
        if self.client.is_some() || !self.has_focus() {
            return;
        }
        self.ticks += 1;
        if !self.screens.any_online() || self.ticks.is_multiple_of(SEARCH_EVERY) {
            self.search(false);
        }
    }

    fn has_focus(&self) -> bool {
        unsafe { SDL_GetWindowFlags(self.window) & SDL_WINDOW_INPUT_FOCUS != SDL_WindowFlags(0) }
    }

    // Sessions

    fn connect(&mut self, device: usize, passcode: String) {
        let Some(d) = self.screens.settings.devices.get(device).cloned() else { return };
        let version = self.screens.device_info(device).and_then(|i| i.reply.major_version());
        if version.is_some_and(|v| v < 2) {
            return self.screens.failed(t("This AURGA's firmware is too old for this program. Update it with the official app."));
        }
        let Ok(ip) = d.ip.parse() else { return self.screens.failed(t("This AURGA's address isn't valid.")) };
        self.end_session();
        let settings = &self.screens.settings;
        self.options = Options { sound: settings.sound, input: settings.input, quality: d.quality };
        self.relative = settings.relative_mouse;
        self.device = device;
        self.muted.store(!self.options.sound, Relaxed);
        self.signal = true;
        let session = self.session;
        let (video, sound, poster) = (self.video.clone(), self.audio.clone(), self.poster.clone());
        let target = Target { ip, id: Some(d.id).filter(|i| !i.is_empty()), passcode };
        let started = Client::start(target, self.options, move |e| match e {
            Event::Video { data, at } => drop(video.send(VideoMsg::Frame { data, at })),
            Event::Audio(d) => drop(sound.send(AudioMsg::Data(d))),
            Event::AudioFormat { channels, rate } => drop(sound.send(AudioMsg::Format { channels, rate })),
            Event::Stream { hevc, parameter_sets } => drop(video.send(VideoMsg::Stream { hevc, parameter_sets })),
            e => poster.post(move |app| {
                if session == app.session {
                    app.session_event(e);
                }
            }),
        });
        match started {
            Ok(c) => {
                let _ = self.video.send(VideoMsg::Session(Box::new(c.refresher())));
                self.client = Some(c);
                self.status.seconds = 0;
                self.status.shown_before = self.status.shown;
            }
            Err(e) => self.screens.failed(&tf!("Could not open a network connection: {reason}", reason = e)),
        }
    }

    fn end_session(&mut self) {
        self.client = None;
        self.session += 1;
    }

    fn session_event(&mut self, e: Event) {
        match e {
            Event::State(s) => self.state_changed(s),
            Event::Signal(on) => {
                log!("picture from the connected computer: {on}");
                self.signal = on;
                self.stale = true;
                if !on {
                    let _ = self.video.send(VideoMsg::Clear);
                }
            }
            Event::Stats(s) => self.show_stats(s),
            Event::Bandwidth { level, why } => log!("bandwidth: {} ({why})", NAMES.get(level as usize).unwrap_or(&"unknown")),
            _ => {}
        }
    }

    fn state_changed(&mut self, s: State) {
        log!("session: {s:?}");
        let before = self.connected;
        self.state = s.clone();
        self.stale = true;
        match s {
            State::Connecting | State::Reconnecting => {}
            State::Connected if before => {}
            State::Connected => {
                self.screens.connected();
                self.show_video(true);
                self.say(t("Ctrl + right-click opens the menu"));
                // The interface isn't drawn from here on, so keep what it had to pass on.
                self.save();
                if self.screens.settings.start_full {
                    self.set_full(true);
                }
            }
            State::PasscodeNeeded { wrong } => {
                self.disconnect();
                match before {
                    true => self.screens.failed(t("This AURGA's passcode has changed.")),
                    false => self.screens.passcode_needed(wrong),
                }
            }
            State::Failed(why) => {
                self.disconnect();
                self.screens.failed(&why);
            }
        }
    }

    fn disconnect(&mut self) {
        self.menu = None;
        self.question = None;
        self.let_pointer_go();
        self.release_keys();
        self.set_full(false);
        self.end_session();
        self.measuring = false;
        self.pressing = None;
        self.show_video(false);
        let _ = self.video.send(VideoMsg::Clear);
        self.search(false);
    }

    /// Switches between the interface and the picture.
    fn show_video(&mut self, on: bool) {
        if std::mem::replace(&mut self.connected, on) == on {
            return;
        }
        self.stale = true;
        self.note = None;
        self.sent = (0, 0);
        self.screen.area = None;
        self.panel.pointer_gone();
        self.limit_size();
        unsafe {
            // Typed text goes to the interface only. Watching isn't activity, so keep the display on.
            if on {
                SDL_StopTextInput(self.window);
                SDL_DisableScreenSaver();
            } else {
                SDL_StartTextInput(self.window);
                SDL_EnableScreenSaver();
                self.set_title(TITLE);
            }
        }
    }

    fn limit_size(&self) {
        // Of the two, only the interface scales by itself. The menu needs some room over the picture too.
        let (w, h) = if self.connected { (480.0, 360.0) } else { (780.0, 480.0) };
        unsafe {
            let scale = SDL_GetWindowDisplayScale(self.window) / SDL_GetWindowPixelDensity(self.window).max(0.1);
            let scale = if scale > 0.0 { scale } else { 1.0 };
            SDL_SetWindowMinimumSize(self.window, (w * scale) as i32, (h * scale) as i32);
        }
    }

    fn set_title(&self, text: &str) {
        if let Ok(t) = CString::new(text) {
            unsafe { SDL_SetWindowTitle(self.window, t.as_ptr()) };
        }
    }

    fn show_stats(&mut self, s: Stats) {
        let now = Marks {
            stats: s,
            shown: self.status.shown,
            total_us: self.status.total_us,
            decoded: self.shared.decoded.load(Relaxed),
            decode_us: self.shared.decode_us.load(Relaxed),
        };
        let st = &mut self.status;
        let fps = now.shown - st.shown_before;
        st.shown_before = now.shown;
        st.seconds += 1;
        if st.seconds == 1 {
            st.log_from = now;
            st.worst_us = 0;
        } else if st.seconds == 11 {
            let from = st.log_from;
            let a = from.stats;
            let ms = |us: u64, count: u64| us as f64 / 1000.0 / count.max(1) as f64;
            let count = now.shown - from.shown;
            log!(
                "10 s: received {} frames, showed {count}, arrival to display {:.1} ms average {:.1} ms worst, decoding {:.1} ms, held by decoder {}, frame transfer {:.1} ms, {}, lost {}, repeated blocks {}, rebuilt {}, reconnects {}, network {:.1} ms, input {:.1} ms",
                s.frames - a.frames,
                ms(now.total_us - from.total_us, count),
                ms(st.worst_us, 1),
                ms(now.decode_us - from.decode_us, now.decoded - from.decoded),
                self.shared.held.load(Relaxed),
                ms(s.transfer_us - a.transfer_us, s.frames - a.frames),
                s.arrival(&a, 10),
                s.lost_frames - a.lost_frames,
                s.repeated_blocks - a.repeated_blocks,
                s.rebuilt_blocks - a.rebuilt_blocks,
                s.reconnects - a.reconnects,
                ms(s.network_us.into(), 1),
                ms(s.input_us.into(), 1)
            );
            st.seconds = 1;
            st.worst_us = 0;
            st.log_from = now;
        }
        if self.connected {
            let (w, h) = self.sent;
            let name = self.saved_device().title().to_string();
            let network = s.network_us as f64 / 1000.0;
            self.set_title(&tf!("{name}   {w} x {h}, {fps} fps, network {ms} ms   (Ctrl + right-click for the menu)", name, w, h, fps, ms = network.round()));
        }
    }

    // The message shown over the picture

    /// Shows a message over the picture for a few seconds.
    fn say(&mut self, text: &str) {
        self.note = Some((text.into(), Instant::now() + NOTE_TIME));
        self.stale = true;
    }

    fn overlay_text(&self) -> Option<String> {
        let text = if !self.connected {
            return None;
        } else if self.state == State::Reconnecting {
            t("Connection lost. Reconnecting...")
        } else if let Some(p) = &self.pressing {
            return Some(tf!("Pressing {key} over and over. Press any key to stop.", key = t(p.name)));
        } else if !self.signal {
            t("No picture from the connected computer")
        } else if self.measuring {
            t("Measuring. Please don't touch the mouse.")
        } else if let Some((note, _)) = &self.note {
            note
        } else if self.relative && self.options.input && !self.captured {
            t("Click the picture to use the mouse in it")
        } else {
            return None;
        };
        Some(text.into())
    }

    // Full screen

    fn set_full(&mut self, on: bool) {
        if on == self.full || (on && !self.connected) {
            return;
        }
        if !unsafe { SDL_SetWindowFullscreen(self.window, on) } {
            return log!("could not change to or from full screen: {}", sdl_error());
        }
        self.full_changed(on);
    }

    /// Also called when the desktop changes it by itself.
    fn full_changed(&mut self, on: bool) {
        if std::mem::replace(&mut self.full, on) == on {
            return;
        }
        if on {
            self.say(t("Ctrl+Alt+Enter leaves full screen. Ctrl + right-click opens the menu."));
        } else {
            self.note = None;
        }
        self.stale = true;
        self.update_grab();
    }

    /// In full screen every key goes to the connected computer, including the Windows key and Alt+Tab.
    fn update_grab(&self) {
        let want = self.full && self.connected && !self.panel_active() && self.options.input;
        unsafe {
            if SDL_GetWindowKeyboardGrab(self.window) != want && !SDL_SetWindowKeyboardGrab(self.window, want) {
                log!("could not take over the system keys: {}", sdl_error());
            }
        }
    }

    // Keyboard and mouse

    fn event(&mut self, e: &SDL_Event) {
        let kind = e.event_type();
        if kind.0 == self.poster.waker.event {
            // Cleared before looking at what is new, so nothing that comes in now is missed.
            return self.poster.waker.pending.store(false, Relaxed);
        }
        match kind {
            // Closing now could break the device. The dialog says to keep the window open.
            SDL_EVENT_QUIT | SDL_EVENT_WINDOW_CLOSE_REQUESTED => self.closing = !self.screens.installing(),
            SDL_EVENT_WINDOW_EXPOSED
            | SDL_EVENT_WINDOW_RESIZED
            | SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED
            | SDL_EVENT_WINDOW_RESTORED
            | SDL_EVENT_SYSTEM_THEME_CHANGED => self.stale = true,
            SDL_EVENT_WINDOW_DISPLAY_SCALE_CHANGED => {
                self.limit_size();
                self.stale = true;
            }
            SDL_EVENT_WINDOW_ENTER_FULLSCREEN if self.connected => self.full_changed(true),
            SDL_EVENT_WINDOW_LEAVE_FULLSCREEN => self.full_changed(false),
            _ => {}
        }
        if self.panel_active() {
            self.stale |= self.panel.event(e);
        }
        if self.connected {
            self.picture_event(e, kind);
        }
    }

    fn picture_event(&mut self, e: &SDL_Event, kind: SDL_EventType) {
        if kind == SDL_EVENT_WINDOW_FOCUS_LOST {
            self.release_keys();
            self.let_pointer_go();
            self.menu_next = false;
            if std::mem::take(&mut self.buttons) != 0 {
                self.mouse(0);
            }
        }
        if self.panel_active() {
            return;
        }
        unsafe {
            match kind {
                SDL_EVENT_KEY_DOWN | SDL_EVENT_KEY_UP => {
                    // SDL numbers keys the way USB does, apart from some of its own after the last modifier.
                    if let Some(key) = u8::try_from(e.key.scancode.0).ok().filter(|k| (4..=0xe7).contains(k)) {
                        self.key(key, e.key.down);
                    }
                }
                SDL_EVENT_MOUSE_MOTION if self.captured => {
                    let (x, y) = (self.rest.0 + e.motion.xrel, self.rest.1 + e.motion.yrel);
                    self.rest = (x.fract(), y.fract());
                    if (x.trunc(), y.trunc()) != (0.0, 0.0) && !self.measuring {
                        self.input(InputEvent::MouseMove { buttons: self.buttons, dx: x as i32, dy: y as i32, wheel: 0 });
                    }
                }
                SDL_EVENT_MOUSE_MOTION => {
                    let before = self.position;
                    self.mouse_at(e.motion.x, e.motion.y);
                    if self.position != before {
                        self.mouse(0);
                    }
                }
                SDL_EVENT_MOUSE_BUTTON_DOWN | SDL_EVENT_MOUSE_BUTTON_UP => {
                    let bit = match e.button.button as i32 {
                        SDL_BUTTON_LEFT => 1,
                        SDL_BUTTON_RIGHT => 2,
                        SDL_BUTTON_MIDDLE => 4,
                        _ => return,
                    };
                    self.button(bit, e.button.down, e.button.x, e.button.y);
                }
                SDL_EVENT_MOUSE_WHEEL => {
                    // Touchpads send fractions of a step.
                    let total = self.wheel + e.wheel.y;
                    self.wheel = total.fract();
                    let steps = total.trunc().clamp(-127.0, 127.0) as i8;
                    if steps != 0 {
                        self.mouse(steps);
                    }
                }
                _ => {}
            }
        }
    }

    fn input(&mut self, e: InputEvent) {
        if let InputEvent::Keys { modifiers, .. } = e {
            self.modifiers = modifiers;
        }
        // The shortcuts and the menu still work when only watching, so the keys are followed up to here.
        if let Some(c) = self.client.as_ref().filter(|_| self.options.input) {
            c.input(e);
        }
    }

    fn key(&mut self, key: u8, down: bool) {
        if down {
            self.stop_pressing();
        }
        let m = self.modifiers;
        if down && m & CTRL != 0 && m & ALT != 0 && (key == HID_ENTER || key == HID_END) {
            if key == HID_ENTER {
                self.release_keys();
                self.set_full(!self.full);
            } else {
                self.send_keys(CTRL_ALT_DEL);
            }
            return;
        }
        if let Some(e) = self.keyboard.set(key, down) {
            self.input(e);
        }
    }

    /// Passes the settings on to whatever uses them.
    fn apply_settings(&mut self) {
        let s = &self.screens.settings;
        log::turn(s.log);
        self.shared.cut_bars.store(s.cut_bars, Relaxed);
        self.shared.on_processor.store(s.decode_on_processor, Relaxed);
        self.stale = true;
    }

    fn change_options(&mut self, f: impl FnOnce(&mut Options)) {
        f(&mut self.options);
        self.muted.store(!self.options.sound, Relaxed);
        if let Some(c) = &self.client {
            c.set_options(self.options);
        }
    }

    fn measure(&mut self) {
        let send = match &self.client {
            Some(c) if !self.measuring => Box::new(c.input_sender()),
            _ => return,
        };
        self.measuring = true;
        self.stale = true;
        let poster = self.poster.clone();
        let done = move |text: String| poster.post(|app| app.measure_done(text));
        let _ = self.video.send(VideoMsg::Measure(send, Box::new(done)));
    }

    fn measure_done(&mut self, text: String) {
        log!("delay: {}", text.replace('\n', " "));
        if std::mem::take(&mut self.measuring) {
            self.ask(Question { heading: t("Measure delay"), text, yes: None });
        }
    }

    fn ask(&mut self, q: Question) {
        self.release_keys();
        self.let_pointer_go();
        self.menu = None;
        self.question = Some(q);
        self.update_grab();
        self.stale = true;
    }

    /// Presses keys over and over, so that one press comes at the moment a starting computer looks for it.
    fn press(&mut self, now: Instant) {
        let Some(p) = self.pressing.as_mut().filter(|p| now >= p.next) else { return };
        p.next = now + PRESS_TIME;
        p.down = !p.down;
        let e = stroke(p.keys, p.down);
        self.input(e);
    }

    fn stop_pressing(&mut self) {
        if self.pressing.take().is_some() {
            self.input(stroke((0, 0), false));
            self.stale = true;
        }
    }

    /// Presses keys together, one after the other, then lets them all go.
    fn send_keys(&mut self, (modifiers, key): (u8, u8)) {
        self.stop_pressing();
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

    fn paste(&mut self) {
        let Some(text) = panel::clipboard() else { return self.say(t("There's no text on the clipboard.")) };
        self.stop_pressing();
        self.release_keys();
        let left_out = self.client.as_ref().map_or(0, |c| c.paste(&text));
        log!("pasted text, {left_out} characters left out");
        match left_out {
            0 => {}
            1 => self.say(t("The AURGA can't type 1 of the characters.")),
            n => self.say(&tf!("The AURGA can't type {n} of the characters.", n)),
        }
    }

    fn release_keys(&mut self) {
        if let Some(e) = self.keyboard.release_all() {
            self.input(e);
        }
    }

    fn mouse(&mut self, wheel: i8) {
        if self.measuring || (self.relative && !self.captured) {
            return;
        }
        if self.captured {
            return self.input(InputEvent::MouseMove { buttons: self.buttons, dx: 0, dy: 0, wheel });
        }
        let (x, y) = self.position;
        self.input(InputEvent::Mouse { buttons: self.buttons, x, y, wheel });
    }

    fn mouse_at(&mut self, x: f32, y: f32) {
        let Some(a) = self.screen.area else { return };
        let density = unsafe { SDL_GetWindowPixelDensity(self.window) };
        let (px, py) = (x * density, y * density);
        let picture = shape(self.screens.settings.shape as usize, (a.w as u32, a.h as u32));
        let (x, y, w, h) = fit(picture, window_size(self.window));
        let scale = |p: f32, size: f32| (p / (size - 1.0).max(1.0) * 32767.0).round().clamp(0.0, 32767.0) as u16;
        self.position = (scale(px - x, w), scale(py - y, h));
    }

    /// Keeps the pointer inside the picture, so it can't click on anything else while it's hidden.
    fn hold_pointer(&mut self) {
        if !unsafe { SDL_SetWindowRelativeMouseMode(self.window, true) } {
            log!("relative mouse mode doesn't work: {}", sdl_error());
            return self.say(t("This desktop doesn't support the relative mouse mode."));
        }
        self.rest = (0.0, 0.0);
        self.captured = true;
        self.stale = true;
    }

    fn let_pointer_go(&mut self) {
        if self.captured {
            // While still captured, so that the release goes out the same way as the press.
            if std::mem::take(&mut self.buttons) != 0 {
                self.mouse(0);
            }
            self.captured = false;
            self.note = None;
            self.stale = true;
            unsafe { SDL_SetWindowRelativeMouseMode(self.window, false) };
        }
    }

    /// The connected computer shows its own pointer, so a second one is only in the way.
    fn hides_pointer(&self) -> bool {
        self.captured || (self.options.input && !self.relative && !self.screens.settings.show_pointer)
    }

    fn button(&mut self, bit: u8, down: bool, x: f32, y: f32) {
        // Asks SDL too, for keyboards on which another key was made to act as Ctrl.
        if bit == 2 && down && (self.modifiers & CTRL != 0 || unsafe { SDL_GetModState() } & SDL_KMOD_CTRL != SDL_KMOD_NONE) {
            self.menu_next = true;
            return;
        }
        if bit == 2 && !down && std::mem::take(&mut self.menu_next) {
            return self.open_menu();
        }
        if down && self.relative && self.options.input && !self.captured {
            // This click only takes hold of the pointer.
            return self.hold_pointer();
        }
        if !self.captured {
            self.mouse_at(x, y);
        }
        let before = self.buttons;
        self.buttons = if down { before | bit } else { before & !bit };
        if self.buttons != before {
            self.mouse(0);
        }
    }

    // The menu for Ctrl+right-click

    fn open_menu(&mut self) {
        self.release_keys();
        self.let_pointer_go();
        let (mut x, mut y) = (0.0, 0.0);
        unsafe { SDL_GetMouseState(&mut x, &mut y) };
        self.panel.pointer_at(x, y);
        self.menu = Some(self.panel.place(x, y));
        self.update_grab();
        self.stale = true;
    }

    fn menu_state(&self) -> Now {
        let info = self.screens.device_info(self.device);
        let flags = info.and_then(|i| i.reply.get("flags")).and_then(|f| u32::from_str_radix(f, 16).ok()).unwrap_or(0);
        Now {
            full: self.full,
            sound: self.options.sound,
            mouse: match (self.options.input, self.relative) {
                (false, _) => MouseMode::Off,
                (_, true) => MouseMode::Relative,
                _ => MouseMode::Absolute,
            },
            quality: self.options.quality,
            pressing: self.pressing.is_some(),
            can_wake: flags & 4 != 0,
            can_tear: self.screens.can_tear,
            settings: self.screens.settings.clone(),
        }
    }

    fn choose(&mut self, c: Choice) {
        match c {
            Choice::Full => self.set_full(!self.full),
            Choice::Sound => self.change_options(|o| o.sound = !o.sound),
            Choice::Mouse(mode) => {
                self.stop_pressing();
                self.change_options(|o| o.input = mode != MouseMode::Off);
                self.relative = mode == MouseMode::Relative;
                self.update_grab();
                if self.relative {
                    self.hold_pointer();
                    if self.captured {
                        self.say(t("Ctrl + right-click frees the mouse"));
                    }
                }
            }
            Choice::Keys(k) => self.send_keys(k),
            Choice::Press(name, keys) => {
                self.release_keys();
                self.pressing = Some(Pressing { name, keys, down: false, next: Instant::now() });
            }
            Choice::StopPressing => self.stop_pressing(),
            Choice::Paste => self.paste(),
            Choice::Quality(q) => {
                self.change_options(|o| o.quality = Some(q));
                let device = self.device;
                self.set(|s| {
                    if let Some(d) = s.devices.get_mut(device) {
                        d.quality = Some(q);
                    }
                });
            }
            Choice::Shape(i) => self.set(|s| s.shape = i),
            Choice::Bars => self.set(|s| s.cut_bars = !s.cut_bars),
            Choice::Tear => self.set(|s| s.tear = !s.tear),
            Choice::Pointer => self.set(|s| s.show_pointer = !s.show_pointer),
            Choice::Measure => self.measure(),
            Choice::Wake => self.wake(self.saved_device(), None),
            Choice::Restart => self.ask(Question {
                heading: t("Restart AURGA"),
                text: t("Restart your AURGA? The picture stops for a while, then comes back by itself.").into(),
                yes: Some((t("Restart"), |app| {
                    log!("restarting the AURGA");
                    if let Some(c) = &app.client {
                        c.restart_device();
                    }
                })),
            }),
            Choice::Disconnect => {
                log!("disconnected by the user");
                self.disconnect();
            }
        }
    }
}

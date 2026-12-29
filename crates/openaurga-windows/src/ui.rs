//! The window: the interface, the video area, keyboard, mouse and full screen.

use openaurga_text::{right_to_left, t, tf};
use crate::audio::{self, AudioMsg};
use crate::log::{self, log};
use crate::menu::{self, Choice, MouseMode, Now};
use crate::panel::{self, Panel};
use crate::screen::client_size;
use crate::video::{self, Shared, VideoMsg};
use crate::{net, settings, update};
use openaurga_client::bandwidth::NAMES;
use openaurga_client::firmware;
use openaurga_client::manage::Problem;
use openaurga_client::discover::{discover, nearby, parse_place};
use openaurga_client::input::{InputEvent, Keyboard};
use openaurga_client::link::Link;
use openaurga_client::scancode::to_hid;
use openaurga_client::{wake_computer, Client, Event, Options, State, Stats, Target};
use openaurga_ui::settings::{SavedDevice, Settings};
use openaurga_ui::shape::{fit, shape};
use openaurga_ui::update::Going;
use openaurga_ui::{Action, Host, Screens};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::timeBeginPeriod;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TITLE: &str = "OpenAurga";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Runs what other threads left in [`App::posted`].
const WM_POSTED: u32 = WM_APP;
const WM_FULL: u32 = WM_APP + 1;

const TIMER_NOTE: usize = 1;
const TIMER_SEARCH: usize = 2;
const TIMER_PRESS: usize = 3;
/// While a device answers, only every so many turns of the timer search again.
const SEARCH_EVERY: u32 = 6;

const HID_ENTER: u8 = 0x28;
const HID_END: u8 = 0x4d;
const CTRL: u8 = 0x11;
const ALT: u8 = 0x44;

type Task = Box<dyn FnOnce(&'static App) + Send>;

thread_local!(static APP: OnceCell<&'static App> = const { OnceCell::new() });

/// Fields use cells with short borrows, because Windows calls back into this thread at any time.
struct App {
    main: HWND,
    video_window: HWND,
    panel_window: HWND,
    overlay: HWND,
    panel: RefCell<Panel>,
    font: Cell<HFONT>,
    video: Sender<VideoMsg>,
    audio: Sender<AudioMsg>,
    shared: Arc<Shared>,
    muted: Arc<AtomicBool>,
    client: RefCell<Option<Client>>,
    /// The device in the list that the session is with.
    device: Cell<usize>,
    /// Counts sessions, so late events from an old one can be ignored.
    session: Cell<usize>,
    options: Cell<Options>,
    posted: Arc<Mutex<Vec<Task>>>,
    searching: Cell<bool>,
    search_again: Cell<bool>,
    ticks: Cell<u32>,
    connected: Cell<bool>,
    signal: Cell<bool>,
    state: RefCell<State>,
    status: RefCell<Status>,
    keyboard: RefCell<Keyboard>,
    modifiers: Cell<u8>,
    buttons: Cell<u8>,
    position: Cell<(u16, u16)>,
    wheel: Cell<i32>,
    /// Whether the mouse sends movements instead of positions.
    relative: Cell<bool>,
    /// Whether the pointer is held inside the picture for that.
    captured: Cell<bool>,
    /// The last position from a mouse that only reports positions, such as over Remote Desktop.
    raw_from: Cell<Option<(i32, i32)>>,
    /// The right button went down with Ctrl, so letting it go opens the menu.
    menu_next: Cell<bool>,
    in_menu: Cell<bool>,
    full: Cell<Option<WINDOWPLACEMENT>>,
    hook: Cell<Option<HHOOK>>,
    /// Keys pressed while the hook was active, which Windows therefore never saw go down.
    hidden: RefCell<HashSet<u32>>,
    /// A message that goes away by itself.
    note: RefCell<String>,
    overlay_text: RefCell<String>,
    measuring: Cell<bool>,
    /// Keys that are pressed over and over, with their name, and whether they are down.
    pressing: Cell<Option<(&'static str, (u8, u8), bool)>>,
}

#[derive(Default)]
struct Status {
    last: Stats,
    shown: u64,
    seconds: u32,
    log_from: (Stats, u64, u64),
}

pub fn run() -> Result<()> {
    unsafe {
        // Without this, short waits on Windows can take 15 ms.
        timeBeginPeriod(1);
        let settings = settings::load();
        log::turn(settings.log);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        // The build script puts the icon in the program under this number.
        let icon = LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
        let black = HBRUSH(GetStockObject(BLACK_BRUSH).0);
        let class = |name, proc| WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name,
            hCursor: arrow,
            hIcon: icon,
            hbrBackground: black,
            ..Default::default()
        };
        RegisterClassW(&class(w!("OpenAurgaMain"), main_proc));
        RegisterClassW(&class(w!("OpenAurgaVideo"), video_proc));
        RegisterClassW(&class(w!("OpenAurgaPanel"), panel_proc));
        RegisterClassW(&class(w!("OpenAurgaOverlay"), overlay_proc));

        let window = |extra, class, title: &str, style, parent| {
            CreateWindowExW(
                extra,
                class,
                &HSTRING::from(title),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                parent,
                None,
                Some(instance),
                None,
            )
        };
        let plain = WINDOW_EX_STYLE(0);
        let main = window(plain, w!("OpenAurgaMain"), TITLE, WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, None)?;
        let video_window = window(plain, w!("OpenAurgaVideo"), "", WS_CHILD, Some(main))?;
        let panel_window = window(plain, w!("OpenAurgaPanel"), "", WS_CHILD | WS_VISIBLE, Some(main))?;
        let see_through = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let overlay = window(see_through, w!("OpenAurgaOverlay"), "", WS_POPUP, Some(main))?;
        SetLayeredWindowAttributes(overlay, COLORREF(0), 215, LWA_ALPHA)?;

        let muted = Arc::new(AtomicBool::new(false));
        let (video, shared) = video::start(video_window);
        let mut screens = Screens::new(settings, VERSION);
        screens.locales = panel::locales();
        screens.use_language();
        log!("language: {} of {:?}", openaurga_text::current().code, screens.locales);
        let app: &'static App = Box::leak(Box::new(App {
            main,
            video_window,
            panel_window,
            overlay,
            panel: RefCell::new(Panel::new(panel_window, screens)),
            font: Cell::default(),
            video,
            audio: audio::start(muted.clone()),
            shared,
            muted,
            client: RefCell::default(),
            device: Cell::new(0),
            session: Cell::new(0),
            options: Cell::new(Options { sound: true, input: true, quality: None }),
            posted: Arc::default(),
            searching: Cell::new(false),
            search_again: Cell::new(false),
            ticks: Cell::new(0),
            connected: Cell::new(false),
            signal: Cell::new(true),
            state: RefCell::new(State::Connecting),
            status: RefCell::default(),
            keyboard: RefCell::default(),
            modifiers: Cell::new(0),
            buttons: Cell::new(0),
            position: Cell::new((0, 0)),
            wheel: Cell::new(0),
            relative: Cell::new(false),
            captured: Cell::new(false),
            raw_from: Cell::new(None),
            menu_next: Cell::new(false),
            in_menu: Cell::new(false),
            full: Cell::new(None),
            hook: Cell::new(None),
            hidden: RefCell::default(),
            note: RefCell::default(),
            overlay_text: RefCell::default(),
            measuring: Cell::new(false),
            pressing: Cell::new(None),
        }));
        APP.with(|a| a.set(app).ok());
        let (posted, window) = (app.posted.clone(), main.0 as usize);
        let wake = Arc::new(move || post(&posted, window, |app| app.screens(|_| {})));
        app.screens(|s| s.set_host(Host { wake, log: log::line }));
        app.apply_settings();
        app.new_font();
        let mouse =
            RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RAWINPUTDEVICE_FLAGS(0), hwndTarget: video_window };
        if let Err(e) = RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) {
            log!("relative mouse mode won't work: {e}");
        }

        let dpi = app.dpi();
        let mut r = RECT { left: 0, top: 0, right: 1280 * dpi / 96, bottom: 720 * dpi / 96 };
        AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, false)?;
        let area = app.monitor(true);
        let (w, h) = ((r.right - r.left).min(area.right - area.left), (r.bottom - r.top).min(area.bottom - area.top));
        let (x, y) = ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2);
        SetWindowPos(main, None, x, y, w, h, SWP_NOZORDER)?;
        let _ = ShowWindow(main, SW_SHOWDEFAULT);
        app.layout();
        let _ = SetFocus(Some(panel_window));
        app.search(true);
        if app.panel.borrow().screens.settings.check_updates {
            app.check_update();
        }
        SetTimer(Some(main), TIMER_SEARCH, 5000, None);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            // The video area reads key codes itself and has no use for typed characters.
            if m.hwnd != video_window {
                let _ = TranslateMessage(&m);
            }
            DispatchMessageW(&m);
        }
        log!("closed");
        std::process::exit(0);
    }
}

fn set_title(window: HWND, text: &str) {
    unsafe {
        let _ = SetWindowTextW(window, &HSTRING::from(text));
    }
}

/// Leaves work for the window's thread. Can be used from any thread.
fn post(posted: &Mutex<Vec<Task>>, main: usize, task: impl FnOnce(&'static App) + Send + 'static) {
    posted.lock().unwrap().push(Box::new(task));
    unsafe {
        let _ = PostMessageW(Some(HWND(main as *mut _)), WM_POSTED, WPARAM(0), LPARAM(0));
    }
}

impl App {
    /// Runs `work` on another thread, then `done` with its result on this one.
    fn in_background<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&'static App, T) + Send + 'static,
    ) {
        let (posted, main) = (self.posted.clone(), self.main.0 as usize);
        std::thread::spawn(move || {
            let result = work();
            post(&posted, main, move |app| done(app, result));
        });
    }

    fn screens<T>(&self, f: impl FnOnce(&mut Screens) -> T) -> T {
        let mut panel = self.panel.borrow_mut();
        let result = f(&mut panel.screens);
        panel.redraw();
        result
    }

    /// Changes a setting and keeps it.
    fn set(&self, f: impl FnOnce(&mut Settings)) {
        self.screens(|s| f(&mut s.settings));
        self.apply_settings();
        self.save();
    }

    fn save(&self) {
        settings::save(&self.panel.borrow().screens.settings);
    }

    fn saved_device(&self) -> SavedDevice {
        self.panel.borrow().screens.settings.devices.get(self.device.get()).cloned().unwrap_or_default()
    }

    fn dpi(&self) -> i32 {
        unsafe { GetDpiForWindow(self.main).max(96) as i32 }
    }

    /// The screen this window is on, with or without the taskbar area removed.
    fn monitor(&self, work: bool) -> RECT {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(MonitorFromWindow(self.main, MONITOR_DEFAULTTONEAREST), &mut i);
        }
        if work { i.rcWork } else { i.rcMonitor }
    }

    fn new_font(&self) {
        unsafe {
            let font = CreateFontW(
                -10 * self.dpi() / 72,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old = self.font.replace(font);
            let _ = DeleteObject(old.into());
        }
    }

    fn layout(&self) {
        let (w, h) = client_size(self.main);
        let (w, h) = (w as i32, h as i32);
        unsafe {
            if self.connected.get() {
                let _ = MoveWindow(self.video_window, 0, 0, w, h, true);
                let _ = self.video.send(VideoMsg::Redraw);
                if self.captured.get() {
                    self.hold_pointer();
                }
            } else {
                let _ = MoveWindow(self.panel_window, 0, 0, w, h, true);
            }
        }
        self.place_overlay();
    }

    /// Draws the interface and does what the user asked for in it.
    fn paint_panel(&self) {
        let Ok(mut panel) = self.panel.try_borrow_mut() else { return };
        let actions = panel.paint();
        drop(panel);
        for a in actions {
            self.act(a);
        }
    }

    fn act(&self, a: Action) {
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
                let Some(d) = self.panel.borrow().screens.settings.devices.get(device).cloned() else { return };
                self.wake(d, mac);
            }
            Action::CheckFirmware => {
                self.in_background(net::newest_firmware, |app, result| {
                    log!("newest firmware: {result:?}");
                    app.screens(|s| s.firmware_checked(result));
                });
            }
            Action::InstallFirmware { device, passcode } => self.install_firmware(device, passcode),
            Action::CheckUpdate => self.check_update(),
            Action::OpenUpdate(version) => panel::open_page(&openaurga_ui::update::page(&version)),
            Action::InstallUpdate { version, going } => self.install_update(version, going),
            Action::OpenLog => {
                if let Some(p) = log::path() {
                    panel::open_folder_of(&p);
                }
            }
        }
    }

    fn install_firmware(&self, device: usize, passcode: String) {
        let ip = self.panel.borrow().screens.settings.devices.get(device).and_then(|d| d.ip.parse::<IpAddr>().ok());
        let (posted, main) = (self.posted.clone(), self.main.0 as usize);
        let work = move || {
            let ip = ip.ok_or(firmware::Failure::Before(Problem::Other(t("this AURGA's address isn't valid").into())))?;
            firmware::update(ip, &passcode, &net::fetch_large, &mut |step| {
                post(&posted, main, |app| app.screens(|s| s.firmware_step(step)));
            })
        };
        log!("installing firmware");
        self.in_background(work, |app, result| {
            log!("installing firmware: {result:?}");
            app.screens(|s| s.firmware_done(result));
            app.search(true);
        });
    }

    fn install_update(&self, version: String, going: Going) {
        log!("updating to {version}");
        let (posted, main, which) = (self.posted.clone(), self.main.0 as usize, going.clone());
        let work = move || {
            update::install(&version, &going, &mut |step| {
                let which = going.clone();
                post(&posted, main, move |app| app.screens(|s| s.update_step(&which, step)));
            })
        };
        self.in_background(work, move |app, result| {
            log!("updating: {result:?}");
            match result.and_then(|new| new.map(update::start).transpose()) {
                Ok(None) => {}
                Ok(Some(())) => unsafe {
                    // The new version is starting, so this one makes way for it.
                    let _ = ShowWindow(app.main, SW_HIDE);
                    PostQuitMessage(0);
                },
                Err(e) => app.screens(|s| s.update_failed(&which, e)),
            }
        });
    }

    fn check_update(&self) {
        self.screens(|s| s.update_check_started());
        self.in_background(
            || net::newest_release(VERSION),
            |app, result| {
                log!("newest version: {result:?}");
                app.screens(|s| s.update_checked(result));
            },
        );
    }

    /// Asks the AURGA to wake a computer, and tells the user where they are looking.
    fn wake(&self, d: SavedDevice, mac: Option<[u8; 6]>) {
        let work = move || {
            let ip: IpAddr = d.ip.parse().map_err(|_| t("its address isn't known").to_string())?;
            wake_computer(ip, &d.id, mac).map_err(|e| e.to_string())
        };
        self.in_background(work, |app, result: std::result::Result<(), String>| {
            log!("wake on LAN: {result:?}");
            let text = match result {
                Ok(()) => t("Asked your AURGA to wake the computer.").into(),
                Err(e) => tf!("Couldn't send the wake request: {reason}.", reason = e),
            };
            if app.connected.get() {
                app.say(&text);
            } else {
                app.screens(|s| s.notify(text));
            }
        });
    }

    // Finding devices

    /// `shown` tells the user about it. Searches that run by themselves stay quiet.
    fn search(&self, shown: bool) {
        if shown {
            self.screens(|s| s.search_started());
        }
        if self.searching.replace(true) {
            // The addresses to search may have changed since that one began.
            return self.search_again.set(self.search_again.get() || shown);
        }
        let settings = self.panel.borrow().screens.settings.clone();
        let work = move || {
            let mut targets: Vec<IpAddr> = settings.devices.iter().filter_map(|d| d.ip.parse().ok()).collect();
            targets.extend(settings.places.iter().filter_map(|p| parse_place(p)).flatten());
            targets.extend(nearby());
            let mut seen = HashSet::new();
            targets.retain(|t| seen.insert(*t));
            let began = std::time::Instant::now();
            let found = Link::<()>::open().map(|l| discover(&l, &targets)).unwrap_or_default();
            if shown {
                let time = began.elapsed().as_secs_f64();
                log!("search: {} of {} addresses answered, {time:.1} s", found.len(), targets.len());
            }
            found
        };
        self.in_background(work, |app, found| {
            app.searching.set(false);
            let again = app.search_again.replace(false);
            if app.screens(|s| s.search_done(found)) {
                app.save();
            }
            if again {
                app.search(true);
            }
        });
    }

    fn search_tick(&self) {
        if self.client.borrow().is_some() || unsafe { GetForegroundWindow() } != self.main {
            return;
        }
        self.ticks.set(self.ticks.get() + 1);
        if !self.panel.borrow().screens.any_online() || self.ticks.get().is_multiple_of(SEARCH_EVERY) {
            self.search(false);
        }
    }

    // Sessions

    fn connect(&self, device: usize, passcode: String) {
        let (d, version, settings) = {
            let screens = &self.panel.borrow().screens;
            let Some(d) = screens.settings.devices.get(device).cloned() else { return };
            let version = screens.device_info(device).and_then(|i| i.reply.major_version());
            (d, version, screens.settings.clone())
        };
        if version.is_some_and(|v| v < 2) {
            return self.screens(|s| s.failed(t("This AURGA's firmware is too old for this program. Update it with the official app.")));
        }
        let Ok(ip) = d.ip.parse() else { return self.screens(|s| s.failed(t("This AURGA's address isn't valid."))) };
        self.end_session();
        let options = Options { sound: settings.sound, input: settings.input, quality: d.quality };
        self.device.set(device);
        self.options.set(options);
        self.muted.store(!options.sound, Relaxed);
        self.relative.set(settings.relative_mouse);
        self.signal.set(true);
        let session = self.session.get();
        let (video, sound, posted, main) =
            (self.video.clone(), self.audio.clone(), self.posted.clone(), self.main.0 as usize);
        let target = Target { ip, id: Some(d.id).filter(|i| !i.is_empty()), passcode };
        let started = Client::start(target, options, move |e| {
            match e {
                Event::Video { data, at } => drop(video.send(VideoMsg::Frame { data, at })),
                Event::Audio(d) => drop(sound.send(AudioMsg::Data(d))),
                Event::AudioFormat { channels, rate } => drop(sound.send(AudioMsg::Format { channels, rate })),
                Event::Stream { hevc, parameter_sets } => {
                    drop(video.send(VideoMsg::Stream { hevc, parameter_sets }))
                }
                e => post(&posted, main, move |app| {
                    if session == app.session.get() {
                        app.session_event(e);
                    }
                }),
            }
        });
        match started {
            Ok(c) => {
                let _ = self.video.send(VideoMsg::Session(Box::new(c.refresher())));
                *self.client.borrow_mut() = Some(c);
                *self.status.borrow_mut() = Status { shown: self.shared.shown.load(Relaxed), ..Default::default() };
            }
            Err(e) => self.screens(|s| s.failed(&tf!("Could not open a network connection: {reason}", reason = e))),
        }
    }

    fn end_session(&self) {
        // Taken out first, because ending it waits for its thread.
        let old = self.client.borrow_mut().take();
        drop(old);
        self.session.set(self.session.get() + 1);
    }

    fn session_event(&self, e: Event) {
        match e {
            Event::State(s) => self.state_changed(s),
            Event::Signal(on) => {
                log!("picture from the connected computer: {on}");
                self.signal.set(on);
                if !on {
                    let _ = self.video.send(VideoMsg::Clear);
                }
                self.update_overlay();
            }
            Event::Stats(s) => self.show_stats(s),
            Event::Bandwidth { level, why } => log!("bandwidth: {} ({why})", NAMES.get(level as usize).unwrap_or(&"unknown")),
            _ => {}
        }
    }

    fn state_changed(&self, s: State) {
        log!("session: {s:?}");
        let before = self.connected.get();
        *self.state.borrow_mut() = s.clone();
        match s {
            State::Connecting | State::Reconnecting => {}
            State::Connected if before => {}
            State::Connected => {
                self.screens(|s| s.connected());
                self.show_video(true);
                self.say(t("Ctrl + right-click opens the menu"));
                // The interface isn't drawn from here on, so keep what it had to pass on.
                self.save();
                if self.panel.borrow().screens.settings.start_full {
                    self.set_full(true);
                }
            }
            State::PasscodeNeeded { wrong } => {
                self.disconnect();
                self.screens(|s| match before {
                    true => s.failed(t("This AURGA's passcode has changed.")),
                    false => s.passcode_needed(wrong),
                });
            }
            State::Failed(why) => {
                self.disconnect();
                self.screens(|s| s.failed(&why));
            }
        }
        self.update_overlay();
    }

    fn disconnect(&self) {
        if self.in_menu.get() {
            unsafe {
                let _ = EndMenu();
            }
        }
        self.let_pointer_go();
        self.set_full(false);
        self.end_session();
        self.measuring.set(false);
        self.pressing.set(None);
        self.show_video(false);
        let _ = self.video.send(VideoMsg::Clear);
        self.search(false);
    }

    /// Switches between the interface and the video area.
    fn show_video(&self, on: bool) {
        if self.connected.replace(on) == on {
            return;
        }
        unsafe {
            let (show, hide) =
                if on { (self.video_window, self.panel_window) } else { (self.panel_window, self.video_window) };
            // Sized first, so it doesn't show up in its old size.
            self.layout();
            let _ = ShowWindow(show, SW_SHOW);
            let _ = SetFocus(Some(show));
            let _ = ShowWindow(hide, SW_HIDE);
            if !on {
                set_title(self.main, TITLE);
            }
            // Watching isn't activity to Windows, so ask it to keep the display on.
            SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
        }
        self.update_overlay();
    }

    fn show_stats(&self, s: Stats) {
        let shown = self.shared.shown.load(Relaxed);
        let total = self.shared.total_us.load(Relaxed);
        let mut st = self.status.borrow_mut();
        let fps = shown - st.shown;
        st.shown = shown;
        st.last = s;
        st.seconds += 1;
        if st.seconds == 1 {
            st.log_from = (s, shown, total);
        } else if st.seconds == 11 {
            let (a, shown_before, total_before) = st.log_from;
            let count = shown - shown_before;
            log!(
                "10 s: received {} frames, showed {count}, arrival to display {:.1} ms average {:.1} ms worst, held by decoder {}, frame transfer {:.1} ms, {}, lost {}, repeated blocks {}, rebuilt {}, reconnects {}, network {:.1} ms, input {:.1} ms",
                s.frames - a.frames,
                (total - total_before) as f64 / 1000.0 / count.max(1) as f64,
                self.shared.worst_us.swap(0, Relaxed) as f64 / 1000.0,
                self.shared.held.load(Relaxed),
                (s.transfer_us - a.transfer_us) as f64 / 1000.0 / (s.frames - a.frames).max(1) as f64,
                s.arrival(&a, 10),
                s.lost_frames - a.lost_frames,
                s.repeated_blocks - a.repeated_blocks,
                s.rebuilt_blocks - a.rebuilt_blocks,
                s.reconnects - a.reconnects,
                s.network_us as f64 / 1000.0,
                s.input_us as f64 / 1000.0
            );
            st.seconds = 1;
            st.log_from = (s, shown, total);
        }
        drop(st);
        if !self.connected.get() {
            return;
        }
        let (w, h) = (self.shared.width.load(Relaxed), self.shared.height.load(Relaxed));
        let name = self.saved_device().title().to_string();
        let network = s.network_us as f64 / 1000.0;
        set_title(self.main, &tf!("{name}   {w} x {h}, {fps} fps, network {ms} ms   (Ctrl + right-click for the menu)", name, w, h, fps, ms = network.round()));
    }

    // The message shown over the picture

    /// Shows a message over the picture for a few seconds.
    fn say(&self, text: &str) {
        *self.note.borrow_mut() = text.into();
        unsafe {
            SetTimer(Some(self.main), TIMER_NOTE, 4000, None);
        }
        self.update_overlay();
    }

    fn update_overlay(&self) {
        let note = self.note.borrow().clone();
        let pressing = self.pressing.get().map(|p| tf!("Pressing {key} over and over. Press any key to stop.", key = t(p.0)));
        let text = if !self.connected.get() {
            ""
        } else if *self.state.borrow() == State::Reconnecting {
            t("Connection lost. Reconnecting...")
        } else if let Some(text) = &pressing {
            text
        } else if !self.signal.get() {
            t("No picture from the connected computer")
        } else if self.measuring.get() {
            t("Measuring. Please don't touch the mouse.")
        } else if !note.is_empty() {
            &note
        } else if self.relative.get() && self.options.get().input && !self.captured.get() {
            t("Click the picture to use the mouse in it")
        } else {
            ""
        };
        *self.overlay_text.borrow_mut() = text.into();
        self.place_overlay();
    }

    fn place_overlay(&self) {
        let shown = !self.overlay_text.borrow().is_empty() && unsafe { !IsIconic(self.main).as_bool() };
        unsafe {
            if !shown {
                let _ = ShowWindow(self.overlay, SW_HIDE);
                return;
            }
            let d = |v: i32| v * self.dpi() / 96;
            let mut at = POINT { x: (client_size(self.main).0 as i32 - d(460)) / 2, y: d(24) };
            let _ = ClientToScreen(self.main, &mut at);
            let _ = SetWindowPos(self.overlay, Some(HWND_TOP), at.x, at.y, d(460), d(44), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(Some(self.overlay), None, true);
        }
    }

    fn paint_overlay(&self) {
        unsafe {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(self.overlay, &mut p);
            SelectObject(dc, self.font.get().into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xffffff));
            let mut text: Vec<u16> = self.overlay_text.borrow().encode_utf16().collect();
            let (w, h) = client_size(self.overlay);
            let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | if right_to_left() { DT_RTLREADING } else { DRAW_TEXT_FORMAT(0) });
            let _ = EndPaint(self.overlay, &p);
        }
    }

    // Full screen

    fn set_full(&self, on: bool) {
        if on == self.full.get().is_some() || (on && !self.connected.get()) {
            return;
        }
        unsafe {
            if on {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(self.main, &mut p);
                self.full.set(Some(p));
                SetWindowLongPtrW(self.main, GWL_STYLE, (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN).0 as isize);
                let r = self.monitor(false);
                let _ = SetWindowPos(
                    self.main,
                    Some(HWND_TOP),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED,
                );
                self.say(t("Ctrl+Alt+Enter leaves full screen. Ctrl + right-click opens the menu."));
            } else {
                let p = self.full.take();
                SetWindowLongPtrW(self.main, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN).0 as isize);
                if let Some(p) = p {
                    let _ = SetWindowPlacement(self.main, &p);
                }
                let _ = SetWindowPos(self.main, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
                self.note.borrow_mut().clear();
            }
        }
        self.apply_settings();
        self.update_hook();
        self.layout();
        self.update_overlay();
    }

    /// In full screen every key goes to the connected computer, including the Windows key and Alt+Tab.
    fn update_hook(&self) {
        unsafe {
            let want = self.full.get().is_some()
                && !self.in_menu.get()
                && self.options.get().input
                && GetFocus() == self.video_window;
            match (want, self.hook.get()) {
                (true, None) => match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                    Ok(h) => self.hook.set(Some(h)),
                    Err(e) => log!("could not take over the system keys: {e}"),
                },
                (false, Some(h)) => {
                    let _ = UnhookWindowsHookEx(h);
                    self.hook.set(None);
                }
                _ => {}
            }
        }
    }

    // Keyboard and mouse

    fn input(&self, e: InputEvent) {
        if let InputEvent::Keys { modifiers, .. } = e {
            self.modifiers.set(modifiers);
        }
        // The shortcuts and the menu still work when only watching, so the keys are followed up to here.
        if !self.options.get().input {
            return;
        }
        if let Some(c) = &*self.client.borrow() {
            c.input(e);
        }
    }

    fn key(&self, code: u8, extended: bool, down: bool) {
        if down {
            self.stop_pressing();
        }
        let Some(key) = to_hid(code, extended) else { return };
        let m = self.modifiers.get();
        if down && m & CTRL != 0 && m & ALT != 0 && (key == HID_ENTER || key == HID_END) {
            if key == HID_ENTER {
                self.release_keys();
                // Changing the window from inside a keyboard hook would be too slow, so do it next.
                unsafe {
                    let _ = PostMessageW(Some(self.main), WM_FULL, WPARAM(0), LPARAM(0));
                }
            } else {
                self.send_keys(menu::CTRL_ALT_DEL);
            }
            return;
        }
        let e = self.keyboard.borrow_mut().set(key, down);
        if let Some(e) = e {
            self.input(e);
        }
    }

    /// Passes the settings on to whatever uses them.
    fn apply_settings(&self) {
        let Ok(panel) = self.panel.try_borrow() else { return };
        let s = &panel.screens.settings;
        log::turn(s.log);
        self.shared.shape.store(s.shape, Relaxed);
        self.shared.cut_bars.store(s.cut_bars, Relaxed);
        self.shared.on_processor.store(s.decode_on_processor, Relaxed);
        // In a window, Windows combines the picture with the desktop, so there is nothing to gain.
        self.shared.tear.store(s.tear && self.full.get().is_some(), Relaxed);
        let _ = self.video.send(VideoMsg::Redraw);
        let dark = panel.is_dark();
        drop(panel);
        panel::match_window(self.main, dark);
    }

    fn change_options(&self, f: impl FnOnce(&mut Options)) {
        let mut o = self.options.get();
        f(&mut o);
        self.options.set(o);
        self.muted.store(!o.sound, Relaxed);
        if let Some(c) = &*self.client.borrow() {
            c.set_options(o);
        }
    }

    fn measure(&self) {
        let send = match &*self.client.borrow() {
            Some(c) if !self.measuring.get() => Box::new(c.input_sender()),
            _ => return,
        };
        let (posted, main) = (self.posted.clone(), self.main.0 as usize);
        self.measuring.set(true);
        self.update_overlay();
        let _ = self
            .video
            .send(VideoMsg::Measure(send, Box::new(move |text| post(&posted, main, |app| app.measure_done(text)))));
    }

    fn measure_done(&self, text: String) {
        log!("delay: {}", text.replace('\n', " "));
        if !self.measuring.replace(false) {
            return;
        }
        self.update_overlay();
        self.ask(&text, t("Measure delay"), MB_OK | MB_ICONINFORMATION);
    }

    /// Shows a question or message. True for OK.
    fn ask(&self, text: &str, title: &str, style: MESSAGEBOX_STYLE) -> bool {
        let style = if right_to_left() { style | MB_RIGHT | MB_RTLREADING } else { style };
        unsafe { MessageBoxW(Some(self.main), &HSTRING::from(text), &HSTRING::from(title), style) == IDOK }
    }

    /// Presses keys over and over, so that one press comes at the moment a starting computer looks for it.
    fn press(&self) {
        let Some((name, keys, down)) = self.pressing.get() else {
            unsafe {
                let _ = KillTimer(Some(self.main), TIMER_PRESS);
            }
            return;
        };
        self.pressing.set(Some((name, keys, !down)));
        self.input(menu::stroke(keys, !down));
    }

    fn stop_pressing(&self) {
        if self.pressing.take().is_some() {
            self.input(menu::stroke((0, 0), false));
            self.update_overlay();
        }
    }

    /// Presses keys together, one after the other, then lets them all go.
    fn send_keys(&self, (modifiers, key): (u8, u8)) {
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

    fn paste(&self) {
        let Some(text) = panel::clipboard(self.main) else { return self.say(t("There's no text on the clipboard.")) };
        self.stop_pressing();
        self.release_keys();
        let left_out = self.client.borrow().as_ref().map_or(0, |c| c.paste(&text));
        log!("pasted text, {left_out} characters left out");
        match left_out {
            0 => {}
            1 => self.say(t("The AURGA can't type 1 of the characters.")),
            n => self.say(&tf!("The AURGA can't type {n} of the characters.", n)),
        }
    }

    fn release_keys(&self) {
        let e = self.keyboard.borrow_mut().release_all();
        if let Some(e) = e {
            self.input(e);
        }
    }

    fn mouse(&self, wheel: i8) {
        if self.measuring.get() || (self.relative.get() && !self.captured.get()) {
            return;
        }
        if self.captured.get() {
            return self.input(InputEvent::MouseMove { buttons: self.buttons.get(), dx: 0, dy: 0, wheel });
        }
        let (x, y) = self.position.get();
        self.input(InputEvent::Mouse { buttons: self.buttons.get(), x, y, wheel });
    }

    fn mouse_at(&self, l: LPARAM) {
        let (px, py) = ((l.0 & 0xffff) as i16 as f32, (l.0 >> 16 & 0xffff) as i16 as f32);
        let picture = (self.shared.area_width.load(Relaxed), self.shared.area_height.load(Relaxed));
        if picture.0 == 0 {
            return;
        }
        let (x, y, w, h) = fit(shape(self.shared.shape.load(Relaxed) as usize, picture), client_size(self.video_window));
        let scale = |p: f32, size: f32| (p / (size - 1.0).max(1.0) * 32767.0).round().clamp(0.0, 32767.0) as u16;
        self.position.set((scale(px - x, w), scale(py - y, h)));
    }

    /// Keeps the pointer inside the picture, so it can't click on anything else while it's hidden.
    fn hold_pointer(&self) {
        let (w, h) = client_size(self.video_window);
        let mut corner = POINT::default();
        unsafe {
            let _ = ClientToScreen(self.video_window, &mut corner);
            let r = RECT { left: corner.x, top: corner.y, right: corner.x + w as i32, bottom: corner.y + h as i32 };
            let _ = ClipCursor(Some(&r));
            SetCursor(None);
        }
        self.raw_from.set(None);
        self.captured.set(true);
    }

    fn let_pointer_go(&self) {
        if self.captured.get() {
            // While still captured, so that the release goes out the same way as the press.
            if self.buttons.replace(0) != 0 {
                self.mouse(0);
            }
            self.captured.set(false);
            self.note.borrow_mut().clear();
            unsafe {
                let _ = ClipCursor(None);
            }
            self.update_overlay();
        }
    }

    /// The connected computer shows its own pointer, so a second one is only in the way.
    fn hides_pointer(&self) -> bool {
        let shown = self.panel.try_borrow().is_ok_and(|p| p.screens.settings.show_pointer);
        self.captured.get() || (self.options.get().input && !self.relative.get() && !shown)
    }

    /// Movement of the mouse itself, for relative mode.
    unsafe fn raw_mouse(&self, l: LPARAM) {
        if !self.captured.get() || self.measuring.get() {
            return;
        }
        let mut raw = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let head = size_of::<RAWINPUTHEADER>() as u32;
        let to = Some((&raw mut raw).cast());
        if GetRawInputData(HRAWINPUT(l.0 as *mut _), RID_INPUT, to, &mut size, head) == u32::MAX
            || raw.header.dwType != RIM_TYPEMOUSE.0
        {
            return;
        }
        let m = raw.data.mouse;
        let (mut dx, mut dy) = (m.lLastX, m.lLastY);
        if m.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 != 0 {
            let screen = |i| GetSystemMetrics(i);
            let at = (dx * screen(SM_CXSCREEN) / 65535, dy * screen(SM_CYSCREEN) / 65535);
            let from = self.raw_from.replace(Some(at)).unwrap_or(at);
            (dx, dy) = (at.0 - from.0, at.1 - from.1);
        }
        if (dx, dy) != (0, 0) {
            self.input(InputEvent::MouseMove { buttons: self.buttons.get(), dx, dy, wheel: 0 });
        }
    }

    fn button(&self, bit: u8, down: bool, l: LPARAM) {
        if bit == 2 && down && self.modifiers.get() & CTRL != 0 {
            return self.menu_next.set(true);
        }
        if bit == 2 && !down && self.menu_next.replace(false) {
            return self.menu();
        }
        if down && self.relative.get() && self.options.get().input && !self.captured.get() {
            // This click only takes hold of the pointer.
            self.hold_pointer();
            return self.update_overlay();
        }
        self.mouse_at(l);
        let before = self.buttons.get();
        let now = if down { before | bit } else { before & !bit };
        self.buttons.set(now);
        unsafe {
            if down {
                let _ = SetFocus(Some(self.video_window));
                // Keeps a drag going when it leaves the window.
                SetCapture(self.video_window);
            } else if now == 0 {
                let _ = ReleaseCapture();
            }
        }
        if now != before {
            self.mouse(0);
        }
    }

    /// The menu for Ctrl+right-click.
    fn menu(&self) {
        self.release_keys();
        self.let_pointer_go();
        self.in_menu.set(true);
        self.update_hook();
        let o = self.options.get();
        let choice = {
            let now = {
                let screens = &self.panel.borrow().screens;
                let info = screens.device_info(self.device.get());
                let flags = info.and_then(|i| i.reply.get("flags")).and_then(|f| u32::from_str_radix(f, 16).ok()).unwrap_or(0);
                Now {
                    full: self.full.get().is_some(),
                    sound: o.sound,
                    mouse: match (o.input, self.relative.get()) {
                        (false, _) => MouseMode::Off,
                        (_, true) => MouseMode::Relative,
                        _ => MouseMode::Absolute,
                    },
                    quality: o.quality,
                    pressing: self.pressing.get().is_some(),
                    can_wake: flags & 4 != 0,
                    can_tear: screens.can_tear,
                    settings: screens.settings.clone(),
                }
            };
            menu::show(self.main, &now)
        };
        self.in_menu.set(false);
        self.update_hook();
        // The session can end while the menu is open.
        if let Some(c) = choice.filter(|_| self.connected.get()) {
            self.choose(c);
        }
    }

    fn choose(&self, c: Choice) {
        match c {
            Choice::Full => self.set_full(self.full.get().is_none()),
            Choice::Sound => self.change_options(|o| o.sound = !o.sound),
            Choice::Mouse(mode) => {
                self.stop_pressing();
                self.change_options(|o| o.input = mode != MouseMode::Off);
                self.relative.set(mode == MouseMode::Relative);
                self.update_hook();
                if mode == MouseMode::Relative {
                    self.hold_pointer();
                    self.say(t("Ctrl + right-click frees the mouse"));
                }
                self.update_overlay();
            }
            Choice::Keys(k) => self.send_keys(k),
            Choice::Press(name, keys) => {
                self.release_keys();
                self.pressing.set(Some((name, keys, false)));
                unsafe {
                    SetTimer(Some(self.main), TIMER_PRESS, menu::PRESS_TIME.as_millis() as u32, None);
                }
                self.update_overlay();
            }
            Choice::StopPressing => self.stop_pressing(),
            Choice::Paste => self.paste(),
            Choice::Quality(q) => {
                self.change_options(|o| o.quality = Some(q));
                let device = self.device.get();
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
            Choice::Restart => {
                let text = t("Restart your AURGA? The picture stops for a while, then comes back by itself.");
                if self.ask(text, t("Restart AURGA"), MB_OKCANCEL | MB_ICONQUESTION) {
                    log!("restarting the AURGA");
                    if let Some(c) = &*self.client.borrow() {
                        c.restart_device();
                    }
                }
            }
            Choice::Disconnect => {
                log!("disconnected by the user");
                self.disconnect();
            }
        }
    }
}

fn app() -> Option<&'static App> {
    APP.with(|a| a.get().copied())
}

unsafe extern "system" fn main_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(app) = app() else { return DefWindowProcW(window, msg, wp, lp) };
    match msg {
        WM_SIZE => app.layout(),
        WM_MOVE => app.place_overlay(),
        WM_SETFOCUS => {
            let _ = SetFocus(Some(if app.connected.get() { app.video_window } else { app.panel_window }));
        }
        WM_POSTED => {
            let tasks = std::mem::take(&mut *app.posted.lock().unwrap());
            for t in tasks {
                t(app);
            }
        }
        WM_FULL => app.set_full(app.full.get().is_none()),
        WM_TIMER => match wp.0 {
            TIMER_NOTE => {
                let _ = KillTimer(Some(window), TIMER_NOTE);
                app.note.borrow_mut().clear();
                app.update_overlay();
            }
            TIMER_SEARCH => app.search_tick(),
            TIMER_PRESS => app.press(),
            _ => {}
        },
        WM_SETTINGCHANGE => {
            if let Ok(mut p) = app.panel.try_borrow_mut() {
                p.theme_changed();
            }
            app.apply_settings();
        }
        WM_GETMINMAXINFO => {
            let d = |v: i32| v * app.dpi() / 96;
            let (w, h) = if app.connected.get() { (360, 240) } else { (780, 480) };
            (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: d(w), y: d(h) };
        }
        WM_DPICHANGED => {
            app.new_font();
            let r = *(lp.0 as *const RECT);
            if app.full.get().is_none() {
                let _ = SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER);
            }
            app.layout();
        }
        // Closing now could break the device. The dialog says to keep the window open.
        WM_CLOSE if app.panel.try_borrow().is_ok_and(|p| p.screens.installing()) => {}
        WM_CLOSE => {
            app.let_pointer_go();
            app.set_full(false);
            app.end_session();
            // The process ends right after, which also removes the window.
            let _ = ShowWindow(window, SW_HIDE);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe extern "system" fn video_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(app) = app() else { return DefWindowProcW(window, msg, wp, lp) };
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let vk = VIRTUAL_KEY(wp.0 as u16);
            if vk == VK_F4 && msg == WM_SYSKEYDOWN && app.modifiers.get() & CTRL == 0 {
                app.release_keys();
                let _ = PostMessageW(Some(app.main), WM_CLOSE, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            if vk == VK_CONTROL && down && fake_control(window, lp) {
                return LRESULT(0);
            }
            let (mut code, mut extended) = ((lp.0 >> 16 & 0xff) as u8, lp.0 >> 24 & 1 != 0);
            if code == 0 {
                (code, extended) = code_of(vk.0.into());
            }
            if vk == VK_SNAPSHOT && !down {
                // Windows only reports the release of Print Screen.
                app.key(code, extended, true);
            }
            app.key(code, extended, down);
        }
        WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR => {}
        WM_SETFOCUS => app.update_hook(),
        WM_KILLFOCUS => {
            app.release_keys();
            app.let_pointer_go();
            app.menu_next.set(false);
            if app.buttons.replace(0) != 0 {
                app.mouse(0);
            }
            app.update_hook();
        }
        WM_INPUT => {
            app.raw_mouse(lp);
            // Windows cleans up after raw input itself.
            return DefWindowProcW(window, msg, wp, lp);
        }
        WM_MOUSEMOVE if app.captured.get() => {}
        WM_MOUSEMOVE => {
            let before = app.position.get();
            app.mouse_at(lp);
            if app.position.get() != before {
                app.mouse(0);
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => app.button(1, msg == WM_LBUTTONDOWN, lp),
        WM_RBUTTONDOWN | WM_RBUTTONUP => app.button(2, msg == WM_RBUTTONDOWN, lp),
        WM_MBUTTONDOWN | WM_MBUTTONUP => app.button(4, msg == WM_MBUTTONDOWN, lp),
        WM_MOUSEWHEEL => {
            // Touchpads send fractions of a step.
            let total = app.wheel.get() + (wp.0 >> 16) as u16 as i16 as i32;
            let steps = (total / 120).clamp(-127, 127);
            app.wheel.set(total % 120);
            if steps != 0 {
                app.mouse(steps as i8);
            }
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT && app.hides_pointer() => {
            SetCursor(None);
            return LRESULT(1);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(Some(window), None);
            let _ = app.video.send(VideoMsg::Redraw);
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    LRESULT(0)
}

/// AltGr arrives as a made-up left Ctrl followed at once by right Alt. Only the Alt is real.
unsafe fn fake_control(window: HWND, l: LPARAM) -> bool {
    if l.0 >> 24 & 1 != 0 {
        return false;
    }
    let mut next = MSG::default();
    PeekMessageW(&mut next, Some(window), WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE).as_bool()
        && matches!(next.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        && next.wParam.0 as u16 == VK_MENU.0
        && next.lParam.0 >> 24 & 1 != 0
        && next.time == GetMessageTime() as u32
}

/// For keys from software such as the on-screen keyboard, which may lack a scan code.
fn code_of(vk: u32) -> (u8, bool) {
    let c = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
    (c as u8, c >> 8 == 0xe0)
}

unsafe extern "system" fn hook_proc(n: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(app) = app().filter(|_| n == HC_ACTION as i32) else { return CallNextHookEx(None, n, wp, lp) };
    let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
    let down = k.flags.0 & LLKHF_UP.0 == 0;
    // 0x21d marks the made-up Ctrl that comes with AltGr.
    if k.scanCode != 0x21d {
        let (code, extended) = match k.scanCode {
            0 => code_of(k.vkCode),
            c => (c as u8, k.flags.0 & LLKHF_EXTENDED.0 != 0),
        };
        app.key(code, extended, down);
    }
    if down {
        app.hidden.borrow_mut().insert(k.vkCode);
    } else if !app.hidden.borrow_mut().remove(&k.vkCode) {
        // Windows saw this key go down before full screen, so it must see it come up.
        return CallNextHookEx(None, n, wp, lp);
    }
    LRESULT(1)
}

unsafe extern "system" fn overlay_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match (app(), msg) {
        (Some(app), WM_PAINT) => app.paint_overlay(),
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe extern "system" fn panel_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(app) = app() else { return DefWindowProcW(window, msg, wp, lp) };
    if msg == WM_PAINT {
        app.paint_panel();
        return LRESULT(0);
    }
    // Drawing and focus changes can bring more messages in, which are safe to leave to Windows.
    let handled = app.panel.try_borrow_mut().ok().and_then(|mut p| p.message(msg, wp, lp));
    handled.unwrap_or_else(|| DefWindowProcW(window, msg, wp, lp))
}

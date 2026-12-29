//! Runs the interface in a window: turns Windows messages into its input and draws the result.

use crate::log::log;
use crate::painter::Painter;
use crate::screen::client_size;
use openaurga_ui::{look, Action, Screens};
use egui::{pos2, vec2, CursorIcon, Event, Key, Modifiers, MouseWheelUnit, OutputCommand, PointerButton, Rect, ViewportId};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient, ValidateRect};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TIMER_REPAINT: usize = 1;

pub struct Panel {
    pub screens: Screens,
    window: HWND,
    context: egui::Context,
    painter: Option<Painter>,
    events: Vec<Event>,
    began: Instant,
    cursor: CursorIcon,
    /// First half of a character that takes two messages.
    half: Option<u16>,
    dark_windows: bool,
    inside: bool,
}

impl Panel {
    pub fn new(window: HWND, screens: Screens) -> Self {
        let context = egui::Context::default();
        look::install(&context, Some(FONTS));
        Self {
            screens,
            window,
            context,
            painter: None,
            events: Vec::new(),
            began: Instant::now(),
            cursor: CursorIcon::Default,
            half: None,
            dark_windows: windows_is_dark(),
            inside: false,
        }
    }

    /// Whether the interface is dark now, going by the setting and by Windows.
    pub fn is_dark(&self) -> bool {
        match self.screens.settings.theme {
            openaurga_ui::settings::Theme::System => self.dark_windows,
            t => t == openaurga_ui::settings::Theme::Dark,
        }
    }

    pub fn theme_changed(&mut self) {
        self.dark_windows = windows_is_dark();
        self.redraw();
    }

    pub fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.window), None, false);
        }
    }

    fn scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.window) }.max(96) as f32 / 96.0
    }

    /// Draws one frame and returns what the user asked for.
    pub fn paint(&mut self) -> Vec<Action> {
        unsafe {
            let _ = ValidateRect(Some(self.window), None);
        }
        let scale = self.scale();
        let (w, h) = client_size(self.window);
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32) / scale)),
            time: Some(self.began.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            focused: unsafe { GetFocus() } == self.window,
            system_theme: Some(if self.dark_windows { egui::Theme::Dark } else { egui::Theme::Light }),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let mut actions = Vec::new();
        let screens = &mut self.screens;
        let mut out = self.context.run_ui(input, |ui| actions.extend(screens.show(ui)));
        let shapes = self.context.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        self.draw(&shapes, &out.textures_delta, out.pixels_per_point);
        out.textures_delta.clear();

        for c in std::mem::take(&mut out.platform_output.commands) {
            if let OutputCommand::CopyText(t) = c {
                set_clipboard(self.window, &t);
            }
        }
        self.cursor = out.platform_output.cursor_icon;
        let wait = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        unsafe {
            let _ = KillTimer(Some(self.window), TIMER_REPAINT);
            if wait.is_zero() {
                self.redraw();
            } else if wait < Duration::from_secs(3600) {
                SetTimer(Some(self.window), TIMER_REPAINT, wait.as_millis().max(10) as u32, None);
            }
        }
        actions
    }

    fn draw(&mut self, shapes: &[egui::ClippedPrimitive], textures: &egui::TexturesDelta, scale: f32) {
        if self.painter.is_none() {
            match Painter::new(self.window) {
                Ok(p) => self.painter = Some(p),
                Err(e) => return log!("interface: can't draw: {e}"),
            }
        }
        if let Err(e) = self.painter.as_mut().unwrap().paint(shapes, textures, scale) {
            log!("interface: drawing failed: {e}");
            self.painter = None;
            // The new painter needs the font picture again, which only a new context sends.
            self.context = egui::Context::default();
            look::install(&self.context, Some(FONTS));
            self.redraw();
        }
    }

    /// Handles a message. Returns `None` for ones it has no use for.
    pub fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let scale = self.scale();
        let at = |lp: LPARAM| pos2((lp.0 & 0xffff) as i16 as f32, (lp.0 >> 16 & 0xffff) as i16 as f32) / scale;
        match msg {
            WM_SIZE | WM_SETFOCUS | WM_KILLFOCUS => {
                if msg != WM_SIZE {
                    self.events.push(Event::WindowFocused(msg == WM_SETFOCUS));
                }
            }
            WM_TIMER if wp.0 == TIMER_REPAINT => unsafe {
                let _ = KillTimer(Some(self.window), TIMER_REPAINT);
            },
            WM_MOUSEMOVE => {
                if !std::mem::replace(&mut self.inside, true) {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.window,
                        dwHoverTime: 0,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut t) };
                }
                self.events.push(Event::PointerMoved(at(lp)));
            }
            0x02a3 /* WM_MOUSELEAVE */ => {
                self.inside = false;
                self.events.push(Event::PointerGone);
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP => {
                let left = !matches!(msg, WM_RBUTTONDOWN | WM_RBUTTONUP);
                let pressed = !matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP);
                unsafe {
                    if pressed {
                        let _ = SetFocus(Some(self.window));
                        SetCapture(self.window);
                    } else {
                        let _ = ReleaseCapture();
                    }
                }
                self.events.push(Event::PointerButton {
                    pos: at(lp),
                    button: if left { PointerButton::Primary } else { PointerButton::Secondary },
                    pressed,
                    modifiers: modifiers(),
                });
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: (lp.0 >> 16 & 0xffff) as i16 as i32 };
                unsafe {
                    let _ = ScreenToClient(self.window, &mut p);
                }
                self.events.push(Event::PointerMoved(pos2(p.x as f32, p.y as f32) / scale));
                self.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0.0, (wp.0 >> 16) as u16 as i16 as f32 / 120.0 * 1.5),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: modifiers(),
                });
            }
            WM_KEYDOWN | WM_KEYUP => self.key(VIRTUAL_KEY(wp.0 as u16), msg == WM_KEYDOWN, lp.0 >> 30 & 1 != 0),
            WM_CHAR => {
                let unit = wp.0 as u16;
                let units = match self.half.take() {
                    Some(first) => vec![first, unit],
                    None if (0xd800..0xdc00).contains(&unit) => {
                        self.half = Some(unit);
                        return Some(LRESULT(0));
                    }
                    None => vec![unit],
                };
                let text = String::from_utf16_lossy(&units);
                if !text.chars().any(char::is_control) {
                    self.events.push(Event::Text(text));
                }
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                let name = match self.cursor {
                    CursorIcon::PointingHand => IDC_HAND,
                    CursorIcon::Text => IDC_IBEAM,
                    _ => IDC_ARROW,
                };
                unsafe {
                    SetCursor(LoadCursorW(None, name).ok());
                }
                return Some(LRESULT(1));
            }
            0x0014 /* WM_ERASEBKGND */ => return Some(LRESULT(1)),
            0x0087 /* WM_GETDLGCODE */ => return Some(LRESULT(4)), // All keys, please.
            _ => return None,
        }
        self.redraw();
        Some(LRESULT(0))
    }

    fn key(&mut self, vk: VIRTUAL_KEY, pressed: bool, repeat: bool) {
        let modifiers = modifiers();
        if pressed && modifiers.ctrl && !modifiers.alt {
            match vk {
                VK_C => return self.events.push(Event::Copy),
                VK_X => return self.events.push(Event::Cut),
                VK_V => {
                    if let Some(t) = clipboard(self.window) {
                        self.events.push(Event::Paste(t.replace("\r\n", "\n")));
                    }
                    return;
                }
                _ => {}
            }
        }
        let key = match vk {
            VK_DOWN => Key::ArrowDown,
            VK_LEFT => Key::ArrowLeft,
            VK_RIGHT => Key::ArrowRight,
            VK_UP => Key::ArrowUp,
            VK_ESCAPE => Key::Escape,
            VK_TAB => Key::Tab,
            VK_BACK => Key::Backspace,
            VK_RETURN => Key::Enter,
            VK_SPACE => Key::Space,
            VK_DELETE => Key::Delete,
            VK_HOME => Key::Home,
            VK_END => Key::End,
            VK_PRIOR => Key::PageUp,
            VK_NEXT => Key::PageDown,
            VK_A => Key::A,
            VK_Y => Key::Y,
            VK_Z => Key::Z,
            _ => return,
        };
        self.events.push(Event::Key { key, physical_key: None, pressed, repeat, modifiers });
    }
}

fn modifiers() -> Modifiers {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0.into()) } < 0;
    let ctrl = down(VK_CONTROL);
    Modifiers { alt: down(VK_MENU), ctrl, shift: down(VK_SHIFT), mac_cmd: false, command: ctrl }
}

/// The languages the user has chosen in Windows, best first.
pub fn locales() -> Vec<String> {
    let (mut count, mut size) = (0, 0);
    unsafe {
        let _ = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size);
        let mut names = vec![0u16; size as usize];
        let _ = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(PWSTR(names.as_mut_ptr())), &mut size);
        names.split(|c| *c == 0).filter(|n| !n.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

const FONTS: look::SystemFonts = look::SystemFonts { usual: usual_fonts, find: font_for };

/// Reads one of Windows' own fonts, unless that was done before.
fn font(file: &str) -> Option<egui::FontData> {
    static READ: Mutex<Vec<(String, egui::FontData)>> = Mutex::new(Vec::new());
    let mut read = READ.lock().unwrap();
    if let Some((_, data)) = read.iter().find(|(name, _)| name == file) {
        return Some(data.clone());
    }
    let path = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts").join(file);
    let data = egui::FontData::from_owned(std::fs::read(path).ok()?);
    log!("interface: font {file}");
    read.push((file.into(), data.clone()));
    Some(data)
}

fn usual_fonts() -> Option<(egui::FontData, egui::FontData)> {
    if openaurga_text::right_to_left() {
        // Segoe UI has Arabic letters, which have to come from another font than these. See `look::use_fonts`.
        return Some((font("trebuc.ttf")?, font("trebucbd.ttf")?));
    }
    Some((font("segoeui.ttf")?, font("seguisb.ttf")?))
}

/// The fonts that Windows itself uses for characters that its usual one doesn't have.
fn font_for(c: char, bold: bool) -> Option<(String, egui::FontData)> {
    const CHINESE: [&str; 2] = ["msyh.ttc", "msyhbd.ttc"];
    const TAIWANESE: [&str; 2] = ["msjh.ttc", "msjhbd.ttc"];
    const JAPANESE: [&str; 2] = ["YuGothM.ttc", "YuGothB.ttc"];
    // The second one is for versions that keep both in one file, and the last one for old versions.
    const INDIAN: [[&str; 2]; 3] = [["Nirmala.ttf", "NirmalaB.ttf"], ["Nirmala.ttc", "Nirmala.ttc"], ["mangal.ttf", "mangalb.ttf"]];
    let files: &[[&str; 2]] = match (c, openaurga_text::current().code) {
        ('\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7ff}', _) => &[["malgun.ttf", "malgunbd.ttf"]],
        ('\u{900}'..='\u{97f}' | '\u{200c}'..='\u{200d}', _) => &INDIAN,
        ('\u{2e80}'.., "ja") => &[JAPANESE, CHINESE, TAIWANESE],
        ('\u{2e80}'.., "zh-Hant") => &[TAIWANESE, CHINESE, JAPANESE],
        ('\u{2e80}'.., _) => &[CHINESE, TAIWANESE, JAPANESE],
        _ => &[["segoeui.ttf", "seguisb.ttf"]],
    };
    files.iter().find_map(|f| Some((f[usize::from(bold)].to_string(), font(f[usize::from(bold)])?)))
}

fn windows_is_dark() -> bool {
    let (mut light, mut size) = (1u32, 4u32);
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        );
    }
    light == 0
}

/// The clipboard's text, if it holds any.
pub fn clipboard(window: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(window)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let at = GlobalLock(h) as *const u16;
            if at.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(at, GlobalSize(h) / 2);
            let text = String::from_utf16_lossy(units.split(|u| *u == 0).next().unwrap_or(&[]));
            let _ = GlobalUnlock(h);
            Some(text)
        });
        let _ = CloseClipboard();
        text.filter(|t| !t.is_empty())
    }
}

fn set_clipboard(window: HWND, text: &str) {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(window)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let to = GlobalLock(h) as *mut u16;
            if !to.is_null() {
                to.copy_from_nonoverlapping(units.as_ptr(), units.len());
                let _ = GlobalUnlock(h);
                // The clipboard owns the memory from here on.
                let _ = SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Has Windows draw the title bar and menus to match.
pub fn match_window(main: HWND, dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let p = look::palette(dark);
    let rgb = |c: egui::Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
    let set = |what, value: u32| unsafe {
        let _ = DwmSetWindowAttribute(main, what, (&raw const value).cast(), 4);
    };
    // Older versions of Windows ignore what they don't know.
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark.into());
    set(DWMWA_CAPTION_COLOR, rgb(p.side));
    set(DWMWA_TEXT_COLOR, rgb(p.text));
    dark_menus(dark);
}

/// Windows has no documented way to ask for dark menus. This one is widely used, and skipped if missing.
fn dark_menus(dark: bool) {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    unsafe {
        let Ok(library) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        // The numbered functions had other meanings before Windows 10 version 1903.
        if !newer_than_1903() {
            return;
        }
        let find = |n: usize| GetProcAddress(library, windows::core::PCSTR(n as *const u8));
        if let (Some(set), Some(flush)) = (find(SET_PREFERRED_APP_MODE), find(FLUSH_MENU_THEMES)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set(if dark { 2 } else { 3 });
            flush();
        }
    }
}

fn newer_than_1903() -> bool {
    let mut text = [0u16; 16];
    let mut size = size_of_val(&text) as u32;
    let path = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let read = unsafe {
        RegGetValueW(
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            path,
            w!("CurrentBuildNumber"),
            windows::Win32::System::Registry::RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let text = String::from_utf16_lossy(&text);
    read.is_ok() && text.trim_end_matches('\0').parse::<u32>().is_ok_and(|b| b >= 18362)
}

pub fn open_folder_of(file: &std::path::Path) {
    let arguments = windows::core::HSTRING::from(format!("/select,\"{}\"", file.display()));
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            &arguments,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Opens a web page in the user's browser.
pub fn open_page(address: &str) {
    let address = windows::core::HSTRING::from(address);
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &address, None, None, SW_SHOWNORMAL);
    }
}

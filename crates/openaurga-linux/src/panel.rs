//! Runs the interface: turns the window's events into its input and draws the result.

use crate::log::log;
use crate::{text_of, window_size};
use egui::{pos2, vec2, CursorIcon, Event, Key, Modifiers, MouseWheelUnit, OutputCommand, PointerButton, Rect, Ui, ViewportId};
use egui_glow::glow;
use openaurga_ui::look;
use sdl3_sys::everything::*;
use std::ffi::CString;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Panel {
    window: *mut SDL_Window,
    context: egui::Context,
    painter: egui_glow::Painter,
    events: Vec<Event>,
    began: Instant,
    pub cursor: CursorIcon,
    /// When the interface wants to be drawn again by itself, as for animations.
    pub again: Option<Instant>,
    modifiers: egui::Modifiers,
}

impl Panel {
    pub fn new(window: *mut SDL_Window, gl: Arc<glow::Context>) -> Result<Self, String> {
        let context = egui::Context::default();
        look::install(&context, system_fonts());
        let painter = egui_glow::Painter::new(gl, "", None, false).map_err(|e| e.to_string())?;
        Ok(Self {
            window,
            context,
            painter,
            events: Vec::new(),
            began: Instant::now(),
            cursor: CursorIcon::Default,
            again: None,
            modifiers: egui::Modifiers::NONE,
        })
    }

    /// Pixels to a point.
    fn scale(&self) -> f32 {
        let s = unsafe { SDL_GetWindowDisplayScale(self.window) };
        if s > 0.0 { s } else { 1.0 }
    }

    /// Turns a position from an event into the interface's own units.
    pub fn place(&self, x: f32, y: f32) -> egui::Pos2 {
        let density = unsafe { SDL_GetWindowPixelDensity(self.window) };
        pos2(x, y) * density / self.scale()
    }

    /// Draws one frame over what is in the window already.
    pub fn paint(&mut self, show: impl FnMut(&mut Ui)) {
        let scale = self.scale();
        let (w, h) = window_size(self.window);
        let dark = unsafe { SDL_GetSystemTheme() } == SDL_SYSTEM_THEME_DARK;
        // Any event makes the interface draw once more, so this one only goes in when needed.
        let modifiers = modifiers();
        if std::mem::replace(&mut self.modifiers, modifiers) != modifiers {
            self.events.insert(0, Event::ModifiersChanged(modifiers));
        }
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32) / scale)),
            time: Some(self.began.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            focused: unsafe { SDL_GetWindowFlags(self.window) } & SDL_WINDOW_INPUT_FOCUS != SDL_WindowFlags(0),
            system_theme: Some(if dark { egui::Theme::Dark } else { egui::Theme::Light }),
            max_texture_side: Some(self.painter.max_texture_side()),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let mut out = self.context.run_ui(input, show);
        let shapes = self.context.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        self.painter.paint_and_update_textures([w, h], out.pixels_per_point, &shapes, &mut out.textures_delta);
        for c in std::mem::take(&mut out.platform_output.commands) {
            if let OutputCommand::CopyText(t) = c {
                if let Ok(t) = CString::new(t) {
                    unsafe { SDL_SetClipboardText(t.as_ptr()) };
                }
            }
        }
        self.cursor = out.platform_output.cursor_icon;
        let wait = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        // At most about a hundred frames per second, because nothing here waits for the display.
        self.again = Instant::now().checked_add(wait.max(Duration::from_millis(10))).filter(|_| wait < Duration::from_secs(3600));
    }

    pub fn pointer_at(&mut self, x: f32, y: f32) {
        let p = self.place(x, y);
        self.events.push(Event::PointerMoved(p));
    }

    /// Forgets the pointer and held buttons, when the events go elsewhere from now on.
    pub fn pointer_gone(&mut self) {
        self.events.push(Event::PointerGone);
    }

    /// Takes in an event. Returns false for ones it has no use for.
    pub fn event(&mut self, e: &SDL_Event) -> bool {
        unsafe {
            match e.event_type() {
                SDL_EVENT_MOUSE_MOTION => self.pointer_at(e.motion.x, e.motion.y),
                SDL_EVENT_WINDOW_MOUSE_LEAVE => self.pointer_gone(),
                SDL_EVENT_MOUSE_BUTTON_DOWN | SDL_EVENT_MOUSE_BUTTON_UP => {
                    let button = match e.button.button as i32 {
                        SDL_BUTTON_LEFT => PointerButton::Primary,
                        SDL_BUTTON_RIGHT => PointerButton::Secondary,
                        _ => return false,
                    };
                    let pos = self.place(e.button.x, e.button.y);
                    self.events.push(Event::PointerButton { pos, button, pressed: e.button.down, modifiers: modifiers() });
                }
                SDL_EVENT_MOUSE_WHEEL => self.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(e.wheel.x, e.wheel.y) * 1.5,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: modifiers(),
                }),
                SDL_EVENT_KEY_DOWN | SDL_EVENT_KEY_UP => self.key(e.key.key, e.key.down, e.key.repeat),
                SDL_EVENT_TEXT_INPUT => {
                    let text = text_of(e.text.text);
                    if !text.chars().any(char::is_control) {
                        self.events.push(Event::Text(text));
                    }
                }
                SDL_EVENT_WINDOW_FOCUS_GAINED | SDL_EVENT_WINDOW_FOCUS_LOST => {
                    self.events.push(Event::WindowFocused(e.event_type() == SDL_EVENT_WINDOW_FOCUS_GAINED));
                }
                _ => return false,
            }
        }
        true
    }

    fn key(&mut self, code: SDL_Keycode, pressed: bool, repeat: bool) {
        let modifiers = modifiers();
        if pressed && modifiers.ctrl && !modifiers.alt {
            match code {
                SDLK_C => return self.events.push(Event::Copy),
                SDLK_X => return self.events.push(Event::Cut),
                SDLK_V => {
                    if let Some(t) = clipboard() {
                        self.events.push(Event::Paste(t.replace(['\r', '\n'], " ")));
                    }
                    return;
                }
                _ => {}
            }
        }
        let key = match code {
            SDLK_DOWN => Key::ArrowDown,
            SDLK_LEFT => Key::ArrowLeft,
            SDLK_RIGHT => Key::ArrowRight,
            SDLK_UP => Key::ArrowUp,
            SDLK_ESCAPE => Key::Escape,
            SDLK_TAB => Key::Tab,
            SDLK_BACKSPACE => Key::Backspace,
            SDLK_RETURN | SDLK_KP_ENTER => Key::Enter,
            SDLK_SPACE => Key::Space,
            SDLK_DELETE => Key::Delete,
            SDLK_HOME => Key::Home,
            SDLK_END => Key::End,
            SDLK_PAGEUP => Key::PageUp,
            SDLK_PAGEDOWN => Key::PageDown,
            SDLK_A => Key::A,
            SDLK_Y => Key::Y,
            SDLK_Z => Key::Z,
            _ => return,
        };
        self.events.push(Event::Key { key, physical_key: None, pressed, repeat, modifiers });
    }
}

fn modifiers() -> Modifiers {
    let m = unsafe { SDL_GetModState() };
    let on = |k: SDL_Keymod| m & k != SDL_KMOD_NONE;
    Modifiers { alt: on(SDL_KMOD_ALT), ctrl: on(SDL_KMOD_CTRL), shift: on(SDL_KMOD_SHIFT), mac_cmd: false, command: on(SDL_KMOD_CTRL) }
}

/// The clipboard's text, if it holds any.
pub fn clipboard() -> Option<String> {
    unsafe {
        let t = SDL_GetClipboardText();
        let text = text_of(t);
        SDL_free(t.cast());
        Some(text).filter(|t| !t.is_empty())
    }
}

/// The desktop's usual font, regular and semibold. The interface brings a font of its own otherwise.
fn system_fonts() -> Option<(Vec<u8>, Vec<u8>)> {
    let find = |weight: &str| {
        let out = std::process::Command::new("fc-match")
            .args(["-f", "%{variable}\n%{index}\n%{file}", &format!("sans-serif:weight={weight}")])
            .output()
            .ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        let mut lines = text.splitn(3, '\n');
        // Fonts that hold several weights in one file would only show their first one.
        let single = lines.next()? != "True" && lines.next()? == "0";
        let file = lines.next()?.to_string();
        (single && [".ttf", ".otf"].iter().any(|e| file.to_lowercase().ends_with(e))).then_some(file)
    };
    let (regular, bold) = (find("80")?, find("180")?);
    log!("interface: fonts {regular} and {bold}");
    Some((std::fs::read(regular).ok()?, std::fs::read(bold).ok()?))
}

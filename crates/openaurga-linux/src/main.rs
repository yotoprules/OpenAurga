#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod audio;
#[cfg(target_os = "linux")]
mod decoder;
#[cfg(target_os = "linux")]
mod log;
#[cfg(target_os = "linux")]
mod net;
#[cfg(target_os = "linux")]
mod panel;
#[cfg(target_os = "linux")]
mod screen;
#[cfg(target_os = "linux")]
mod settings;
#[cfg(target_os = "linux")]
mod update;
#[cfg(target_os = "linux")]
mod va;
#[cfg(target_os = "linux")]
mod video;

#[cfg(target_os = "linux")]
fn main() {
    if std::env::args().any(|a| a == "--version") {
        return println!("OpenAurga {}", env!("CARGO_PKG_VERSION"));
    }
    log::open();
    if let Err(e) = app::run() {
        log::line(&format!("could not start: {e}"));
        eprintln!("OpenAurga could not start: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
/// Copies text that SDL returned.
fn text_of(t: *const std::ffi::c_char) -> String {
    if t.is_null() {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(t) }.to_string_lossy().into()
}

#[cfg(target_os = "linux")]
fn sdl_error() -> String {
    text_of(sdl3_sys::everything::SDL_GetError())
}

/// In pixels.
#[cfg(target_os = "linux")]
fn window_size(window: *mut sdl3_sys::everything::SDL_Window) -> (u32, u32) {
    let (mut w, mut h) = (0, 0);
    unsafe { sdl3_sys::everything::SDL_GetWindowSizeInPixels(window, &mut w, &mut h) };
    (w.max(1) as u32, h.max(1) as u32)
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This program is for Linux.");
}

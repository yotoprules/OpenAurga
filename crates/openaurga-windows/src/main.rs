#![windows_subsystem = "windows"]

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod decoder;
#[cfg(windows)]
mod log;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod net;
#[cfg(windows)]
mod painter;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod video;

#[cfg(windows)]
fn main() {
    log::open();
    update::clean_up();
    if let Err(e) = ui::run() {
        log::line(&format!("could not start: {e}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This program is for Windows.");
}

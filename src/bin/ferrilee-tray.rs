#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, test))]
#[path = "../windows_ui/gesture.rs"]
mod gesture;

#[cfg(windows)]
#[path = "../windows_ui/mod.rs"]
mod windows_ui;

#[cfg(windows)]
fn main() {
    if let Err(error) = windows_ui::run() {
        windows_ui::show_error(&format!("Ferrilee could not start.\n\n{error}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Ferrilee tray requires Windows. Use the ferrilee CLI on this platform.");
    std::process::exit(1);
}

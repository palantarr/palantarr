//! The desktop entry point; the app is in the library (`run`), which the
//! phone builds enter through Tauri's mobile entry point instead.

// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    palantarr_desktop::run();
}

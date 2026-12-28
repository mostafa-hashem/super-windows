#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("Super Windows requires Windows.");

mod analyzer;
mod app_icons;
mod cleaner;
mod cleanup;
mod inventory;
mod repair;
mod strings;
mod ui;
mod win;

fn main() {
    ui::run();
}

//! Lumen Presenter — live presentation software for events and worship.
//!
//! Thread layout:
//! * UI / render thread (egui on wgpu) — operator UI, compositor, output windows
//! * store thread — SQLite saves, Bible import/loading
//! * audio thread — decoding + cpal real-time callback
//! * short-lived worker threads — Bible search
//!
//! Usage: `lumen_presenter [--screenshot <file.png>]`

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod audio;
mod bible;
mod compositor;
mod fonts;
mod gpu;
mod install;
mod media;
mod model;
mod ndi;
mod samples;
mod song_import;
mod ppt;
mod pptx;
mod propresenter;
mod store;
mod ui;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let mut screenshot: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => screenshot = args.next().map(PathBuf::from),
            // Started by Windows' "Installed apps" → Uninstall.
            "--uninstall" => {
                install::uninstall(store::default_db_path().parent().map(|p| p.to_path_buf()));
                return Ok(());
            }
            "--help" | "-h" => {
                println!("Usage: lumen_presenter [--screenshot <file.png>] [--uninstall]");
                return Ok(());
            }
            _ => {}
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lumen Presenter")
            .with_inner_size([1600.0, 900.0])
            .with_min_inner_size([1100.0, 650.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Lumen Presenter",
        options,
        Box::new(move |cc| Ok(Box::new(app::PresenterApp::new(cc, screenshot)))),
    )
}

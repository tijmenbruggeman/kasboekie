#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

use std::path::PathBuf;

use anyhow::{Context, Result};
use kasboekie::app::App;
use kasboekie::db::Db;

fn data_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("KASBOEK_DB") {
        return Ok(PathBuf::from(p));
    }
    let dirs = directories::ProjectDirs::from("nl", "Kasboekie", "Kasboekie")
        .context("no home folder found")?;
    Ok(dirs.data_dir().join("kasboek.sqlite"))
}

fn main() -> Result<()> {
    let path = data_path()?;
    let db = Db::open(&path)?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kasboek")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 600.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Kasboek",
        options,
        Box::new(move |cc| {
            kasboekie::ui::setup_style(&cc.egui_ctx);
            let mut app = App::new(db, path);
            // `kasboekie export.csv` (or "Open with") goes straight to the import preview.
            if let Some(file) = std::env::args_os().nth(1) {
                app.open_file(std::path::Path::new(&file));
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

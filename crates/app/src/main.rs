// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod at_table;
mod books;
mod browser;
mod campaign;
mod dice_panel;
mod fight;
mod learn;
mod life;
mod making;
mod market;
mod play;
mod print;
mod roster;
mod rules;
mod seat;
mod sheet;
mod store;
mod theme;
mod traits;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    // `chummer-rs file.chum5` opens a character right away.
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Chummer RS")
            .with_inner_size([1440.0, 940.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "chummer-rs",
        options,
        Box::new(|cc| {
            let mut app = app::App::new(&cc.egui_ctx, store::Prefs::load(), true);
            if let Some(file) = file {
                app.open_file(&file);
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod ui_tests;

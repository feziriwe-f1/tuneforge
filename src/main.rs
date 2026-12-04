#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bigfiles;
mod cleaner;
mod icons;
mod startup;
mod sys;
mod theme;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([1040.0, 680.0])
            .with_title("TuneForge — PC Optimizer")
            .with_app_id("tuneforge"),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "TuneForge",
        options,
        Box::new(|cc| Ok(Box::new(app::TuneForgeApp::new(cc)))),
    )
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autoclean;
mod bigfiles;
mod cleaner;
mod diskusage;
mod elevate;
mod icons;
mod optimize;
mod startup;
mod sys;
mod theme;
mod uninstaller;
mod updater;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--clean") {
        let rep = autoclean::clean_now();
        eprintln!(
            "autoclean: freed {} bytes, {} files, {} errors",
            rep.freed_bytes, rep.deleted_files, rep.errors
        );
        return Ok(());
    }
    if args.iter().any(|a| a == "--autoclean-enable") {
        return match autoclean::enable() {
            Ok(_) => {
                eprintln!("autoclean enabled");
                Ok(())
            }
            Err(e) => {
                eprintln!("autoclean enable failed: {e}");
                std::process::exit(1);
            }
        };
    }
    if args.iter().any(|a| a == "--autoclean-disable") {
        return match autoclean::disable() {
            Ok(_) => {
                eprintln!("autoclean disabled");
                Ok(())
            }
            Err(e) => {
                eprintln!("autoclean disable failed: {e}");
                std::process::exit(1);
            }
        };
    }

    let icon = eframe::egui::IconData {
        rgba: include_bytes!("../assets/icon_64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 820.0])
            .with_min_inner_size([1040.0, 700.0])
            .with_title("TuneForge — PC Optimizer")
            .with_app_id("tuneforge")
            .with_icon(std::sync::Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "TuneForge",
        options,
        Box::new(|cc| Ok(Box::new(app::TuneForgeApp::new(cc)))),
    )
}

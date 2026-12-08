#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

mod app;
mod autoclean;
mod bigfiles;
mod cleaner;
mod diskusage;
mod elevate;
mod icons;
mod optimize;
mod privacy;
mod report;
mod selfupdate;
mod settings;
mod shredder;
mod startup;
mod sys;
mod theme;
mod uninstaller;
mod updater;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--config-dir") {
        let Some(dir) = args
            .get(i + 1)
            .filter(|p| !p.is_empty() && !p.starts_with("--"))
        else {
            eprintln!("--config-dir: укажи папку настроек");
            std::process::exit(2);
        };
        settings::select_config_dir(PathBuf::from(dir));
    }
    if args.iter().any(|a| a == "--check-updates") {
        match selfupdate::check_latest() {
            Ok(r) => {
                println!(
                    "current={} latest={} newer={} installer={}",
                    selfupdate::current_version(),
                    r.tag,
                    selfupdate::is_newer(&r.tag, selfupdate::current_version()),
                    r.installer_name.as_deref().unwrap_or("-")
                );
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--download-update") {
        let result = (|| -> Result<PathBuf, String> {
            let release = selfupdate::check_latest()?;
            let progress = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let total = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            selfupdate::download_installer(&release, progress, total)
        })();
        match result {
            Ok(path) => println!(
                "downloaded={} size={}",
                path.display(),
                std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
            ),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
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

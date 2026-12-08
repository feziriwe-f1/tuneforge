//! Plain-text system report: a shareable snapshot of hardware, memory, disks
//! and the heaviest processes. No telemetry, the file is written locally.

use std::fmt::Write as _;
use std::path::PathBuf;

use sysinfo::{Disks, System};

pub fn save_report() -> Result<PathBuf, String> {
    let mut sys = System::new_all();
    // CPU usage needs two samples separated by time; otherwise a single
    // refresh reports meaningless values (e.g. 800% for one process).
    std::thread::sleep(std::time::Duration::from_millis(250));
    sys.refresh_all();

    let mut out = String::new();
    let _ = writeln!(out, "TuneForge — отчёт о системе");
    let _ = writeln!(out, "======================================");
    let _ = writeln!(out, "Устройство : {}", host());
    let _ = writeln!(
        out,
        "ОС         : {} {}",
        System::name().unwrap_or_else(|| "Windows".into()),
        System::os_version().unwrap_or_default()
    );
    let _ = writeln!(
        out,
        "Ядро       : {}",
        System::kernel_version().unwrap_or_else(|| "—".into())
    );
    let _ = writeln!(
        out,
        "CPU        : {} ({} ядер / {} потоков)",
        sys.cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_else(|| "—".into()),
        sys.physical_core_count().unwrap_or(0),
        sys.cpus().len()
    );
    let _ = writeln!(
        out,
        "Загрузка   : CPU {:.0}% · RAM {:.0}%",
        sys.global_cpu_usage(),
        if sys.total_memory() > 0 {
            sys.used_memory() as f64 / sys.total_memory() as f64 * 100.0
        } else {
            0.0
        }
    );
    let _ = writeln!(
        out,
        "Память     : {:.1} ГБ всего · {:.1} ГБ занято · {:.1} ГБ свободно",
        gb(sys.total_memory()),
        gb(sys.used_memory()),
        gb(sys.available_memory())
    );
    let _ = writeln!(out, "Файл подкачки: {:.1} ГБ", gb(sys.total_swap()));
    let _ = writeln!(out);

    let _ = writeln!(out, "Диски");
    let _ = writeln!(out, "--------------------------------------");
    for d in &Disks::new_with_refreshed_list() {
        let _ = writeln!(
            out,
            "{:<14} {:>7.1} ГБ свободно из {:>7.1} ГБ  ({})",
            d.mount_point().display(),
            gb(d.available_space()),
            gb(d.total_space()),
            d.name().to_string_lossy()
        );
    }
    let _ = writeln!(out);

    let mut procs: Vec<_> = sys.processes().values().collect();
    procs.sort_by(|a, b| b.memory().cmp(&a.memory()));
    let _ = writeln!(out, "Топ процессов по памяти");
    let _ = writeln!(out, "--------------------------------------");
    for p in procs.iter().take(15) {
        let _ = writeln!(
            out,
            "{:<32} {:>8} МБ  {:>5.1}% CPU",
            truncate(&p.name().to_string_lossy(), 32),
            p.memory() / 1024 / 1024,
            p.cpu_usage()
        );
    }

    let path = dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("TuneForge-report.txt");
    std::fs::write(&path, out).map_err(|e| format!("Не удалось сохранить отчёт: {e}"))?;
    Ok(path)
}

fn host() -> String {
    System::host_name().unwrap_or_else(|| "—".into())
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1024.0 / 1024.0 / 1024.0
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

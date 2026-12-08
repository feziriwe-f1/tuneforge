//! Plain-text system report: a shareable snapshot of hardware, memory, disks
//! and the heaviest processes. No telemetry, the file is written locally.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sysinfo::{Disks, System};

pub fn save_report() -> Result<PathBuf, String> {
    let mut sys = System::new_all();
    // CPU usage needs two samples separated by time; otherwise a single
    // refresh reports meaningless values (e.g. 800% for one process).
    std::thread::sleep(std::time::Duration::from_millis(250));
    sys.refresh_all();

    let disks = Disks::new_with_refreshed_list();
    let text = render(&sys, &disks);
    let path = report_path();
    write_report(&path, &text)?;
    Ok(path)
}

/// `TUNEFORGE_REPORT_PATH` overrides the destination (used by automation and
/// tests so a report never has to land in the user's Documents folder).
fn report_path() -> PathBuf {
    if let Some(p) = std::env::var_os("TUNEFORGE_REPORT_PATH").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("TuneForge-report.txt")
}

fn write_report(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("Не удалось сохранить отчёт: {e}"))
}

fn render(sys: &System, disks: &Disks) -> String {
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
    for d in disks {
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

    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_includes_every_section() {
        let mut sys = System::new_all();
        sys.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let text = render(&sys, &disks);
        for heading in [
            "TuneForge — отчёт о системе",
            "Устройство :",
            "ОС         :",
            "Ядро       :",
            "CPU        :",
            "Загрузка   :",
            "Память     :",
            "Файл подкачки:",
            "Диски",
            "Топ процессов по памяти",
        ] {
            assert!(
                text.contains(heading),
                "missing section {heading:?}:\n{text}"
            );
        }
        // Process lines never exceed the top-15 budget.
        let proc_rows = text
            .lines()
            .filter(|l| l.contains("МБ  ") && l.contains("% CPU"))
            .count();
        assert!(proc_rows <= 15, "report listed {proc_rows} processes");
    }

    #[test]
    fn write_report_roundtrips_and_reports_io_errors() {
        let dir = std::env::temp_dir().join(format!("tuneforge_report_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("report.txt");
        write_report(&path, "hello").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");

        let bad = dir.join("missing-subdir").join("report.txt");
        let err = write_report(&bad, "x").unwrap_err();
        assert!(err.contains("Не удалось сохранить"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_report_honors_the_override_path() {
        // The only end-to-end write goes to an explicit temp path, never to the
        // user's Documents folder.
        let path =
            std::env::temp_dir().join(format!("tuneforge_report_e2e_{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::env::set_var("TUNEFORGE_REPORT_PATH", &path);
        let result = save_report();
        std::env::remove_var("TUNEFORGE_REPORT_PATH");

        let written = result.expect("report written");
        assert_eq!(written, path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("TuneForge — отчёт о системе"));
        assert!(text.contains("Топ процессов"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn truncate_keeps_short_names_and_caps_long_ones() {
        assert_eq!(truncate("short.exe", 32), "short.exe");
        let long = "a".repeat(40);
        let cut = truncate(&long, 32);
        assert_eq!(cut.chars().count(), 32);
        assert!(cut.ends_with('…'));
        // Unicode is counted in chars, not bytes.
        let unicode = "я".repeat(40);
        assert_eq!(truncate(&unicode, 32).chars().count(), 32);
        assert_eq!(
            truncate("abcdefghijklmnopqrstuvwxyz012345", 32)
                .chars()
                .count(),
            32
        );
    }

    #[test]
    fn gb_converts_bytes() {
        assert_eq!(gb(0), 0.0);
        assert_eq!(gb(1024 * 1024 * 1024), 1.0);
        assert!((gb(1536 * 1024 * 1024) - 1.5).abs() < f64::EPSILON);
    }
}

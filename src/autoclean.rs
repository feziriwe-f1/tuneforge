//! Autoclean: daily headless cleanup via Windows Task Scheduler.
//!
//! `tuneforge.exe --clean` runs the default cleanup categories and exits —
//! this is what the scheduled task calls. The GUI exposes enable/disable,
//! "run now" and the last run summary.
use crate::cleaner::{self, CleanReport};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const TASK_NAME: &str = "TuneForge AutoClean";
const TASK_TIME: &str = "12:00";

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("TuneForge");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn xml_path() -> PathBuf {
    data_dir().join("autoclean.xml")
}

fn log_path() -> PathBuf {
    data_dir().join("clean.log")
}

/// True when the scheduled task exists for the current user.
pub fn is_enabled() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Create a per-user daily task at 12:00 that runs `<exe> --clean`.
/// No administrator rights required (LeastPrivilege + InteractiveToken).
pub fn enable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("exe path: {e}"))?;
    let exe = exe.to_string_lossy().to_string();
    let xml = build_task_xml(&exe);
    let path = xml_path();
    fs::write(&path, xml_bytes(&xml)).map_err(|e| format!("write xml: {e}"))?;
    let out = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            TASK_NAME,
            "/XML",
            &path.to_string_lossy(),
            "/F",
        ])
        .output()
        .map_err(|e| format!("schtasks: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Task Scheduler definition for `<exe> --clean`, with XML-escaped fields.
fn build_task_xml(exe: &str) -> String {
    let exe_xml = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>TuneForge: daily cleanup of safe junk to the Recycle Bin</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>2026-01-01T{TASK_TIME}:00</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT2H</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe_xml}</Command>
      <Arguments>--clean</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// Task Scheduler XML must be UTF-16LE with a BOM.
fn xml_bytes(xml: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

pub fn disable() -> Result<(), String> {
    let out = Command::new("schtasks")
        .args(["/Delete", "/TN", TASK_NAME, "/F"])
        .output()
        .map_err(|e| format!("schtasks: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Run the default cleanup categories, append the result to the log, return it.
pub fn clean_now() -> CleanReport {
    let mut total = CleanReport::default();
    for cat in cleaner::categories().iter().filter(|c| c.default_on) {
        let r = cleaner::clean_category(cat);
        total.deleted_files += r.deleted_files;
        total.freed_bytes += r.freed_bytes;
        total.errors += r.errors;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!(
        "{now}\t{}\t{}\t{}\n",
        total.freed_bytes, total.deleted_files, total.errors
    );
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = f.write_all(line.as_bytes());
    }
    total
}

#[derive(Clone, Copy)]
pub struct LastRun {
    pub secs: u64,
    pub bytes: u64,
    pub files: u64,
    pub errors: u64,
}

pub fn last_run() -> Option<LastRun> {
    let text = fs::read_to_string(log_path()).ok()?;
    parse_last_run(&text)
}

/// Newest well-formed line wins. A crash or a torn final write can leave a
/// partial last line; scanning backwards keeps the last real run visible
/// instead of hiding the whole history.
fn parse_last_run(text: &str) -> Option<LastRun> {
    text.lines().rev().find_map(|line| {
        let mut it = line.trim_end_matches('\r').split('\t');
        let secs = it.next()?.trim().parse().ok()?;
        let bytes = it.next()?.trim().parse().ok()?;
        let files = it.next()?.trim().parse().ok()?;
        let errors = it.next()?.trim().parse().ok()?;
        Some(LastRun {
            secs,
            bytes,
            files,
            errors,
        })
    })
}

pub fn human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{b:.0} Б")
    } else if b < KB * KB {
        format!("{:.1} КБ", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} МБ", b / KB / KB)
    } else {
        format!("{:.2} ГБ", b / KB / KB / KB)
    }
}

pub fn relative_age(secs: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(secs);
    relative_age_at(secs, now)
}

fn relative_age_at(secs: u64, now: u64) -> String {
    let age = now.saturating_sub(secs);
    if age < 60 {
        "только что".into()
    } else if age < 3600 {
        format!("{} мин назад", age / 60)
    } else if age < 86_400 {
        format!("{} ч назад", age / 3600)
    } else {
        format!("{} дн назад", age / 86_400)
    }
}

pub const SCHEDULE_LABEL: &str = "ежедневно в 12:00";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_xml_escapes_the_exe_path() {
        let xml = build_task_xml(r"C:\Program Files\A&B <Tools>\TuneForge.exe");
        assert!(xml.contains(
            "<Command>C:\\Program Files\\A&amp;B &lt;Tools&gt;\\TuneForge.exe</Command>"
        ));
        assert!(!xml.contains("A&B <Tools>"));
        assert!(xml.contains("<Arguments>--clean</Arguments>"));
        assert!(xml.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<StartBoundary>2026-01-01T12:00:00</StartBoundary>"));
        // The task body must not be able to inject extra XML elements.
        assert!(!xml.contains("</Task><Task"));
    }

    #[test]
    fn task_xml_uses_plain_path_verbatim() {
        let xml = build_task_xml(r"C:\Tools\TuneForge.exe");
        assert!(xml.contains(r"<Command>C:\Tools\TuneForge.exe</Command>"));
    }

    #[test]
    fn xml_bytes_are_utf16le_with_bom() {
        let xml = build_task_xml("TuneForge.exe");
        let bytes = xml_bytes(&xml);
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        assert_eq!(bytes.len() % 2, 0);
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), xml);
    }

    #[test]
    fn last_run_parses_the_line_clean_now_writes() {
        // Keep the formatter and the parser in sync (regression guard).
        let line = format!("{}\t{}\t{}\t{}\n", 1_700_000_000u64, 4096, 7, 2);
        let r = parse_last_run(&line).expect("parsed");
        assert_eq!(r.secs, 1_700_000_000);
        assert_eq!(r.bytes, 4096);
        assert_eq!(r.files, 7);
        assert_eq!(r.errors, 2);
    }

    #[test]
    fn last_run_uses_the_newest_valid_line() {
        let text = "100\t1\t2\t0\n200\t3\t4\t1\r\n";
        let r = parse_last_run(text).unwrap();
        assert_eq!((r.secs, r.bytes, r.files, r.errors), (200, 3, 4, 1));
    }

    #[test]
    fn last_run_falls_back_past_a_torn_tail() {
        let text = "100\t10\t1\t0\n200\t20\t2\t0\n201\t2";
        let r = parse_last_run(text).expect("previous run survives a torn line");
        assert_eq!(r.secs, 200);
        assert_eq!(r.bytes, 20);
    }

    #[test]
    fn last_run_rejects_garbage_and_empty_logs() {
        assert!(parse_last_run("").is_none());
        assert!(parse_last_run("not a log\n").is_none());
        assert!(parse_last_run("1\t2\t3\n").is_none()); // only three fields
        assert!(parse_last_run("a\tb\tc\td\n").is_none());
        assert!(parse_last_run("-1\t2\t3\t4\n").is_none()); // u64 rejects negatives
    }

    #[test]
    fn human_formats_each_size_bucket() {
        assert_eq!(human(0), "0 Б");
        assert_eq!(human(1023), "1023 Б");
        assert_eq!(human(1024), "1.0 КБ");
        assert_eq!(human(1536), "1.5 КБ");
        assert_eq!(human(1024 * 1024), "1.0 МБ");
        assert_eq!(human(1024 * 1024 * 1024), "1.00 ГБ");
    }

    #[test]
    fn relative_age_uses_the_right_unit() {
        let now = 10_000_000u64;
        assert_eq!(relative_age_at(now - 30, now), "только что");
        assert_eq!(relative_age_at(now - 90, now), "1 мин назад");
        assert_eq!(relative_age_at(now - 3700, now), "1 ч назад");
        assert_eq!(relative_age_at(now - 90_000, now), "1 дн назад");
        // A clock that jumped backwards must not underflow.
        assert_eq!(relative_age_at(now + 500, now), "только что");
    }

    #[test]
    fn schedule_label_matches_the_task_time() {
        assert!(SCHEDULE_LABEL.contains(TASK_TIME));
    }
}

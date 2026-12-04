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
    let exe_xml = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let xml = format!(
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
    );
    let path = xml_path();
    // Task Scheduler XML must be UTF-16LE with BOM.
    let mut bytes = vec![0xFF, 0xFE];
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, bytes).map_err(|e| format!("write xml: {e}"))?;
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
    let cancel = std::sync::atomic::AtomicBool::new(false);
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
    let _ = cancel; // reserved for future cancellation support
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
    let line = text.lines().last()?;
    let mut it = line.split('\t');
    let secs = it.next()?.parse().ok()?;
    let bytes = it.next()?.parse().ok()?;
    let files = it.next()?.parse().ok()?;
    let errors = it.next()?.parse().ok()?;
    Some(LastRun {
        secs,
        bytes,
        files,
        errors,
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

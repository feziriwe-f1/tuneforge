//! Installed-programs browser and uninstaller.
//!
//! CONTRACT (do not change signatures — UI depends on them):
//!   pub fn list_apps() -> Vec<InstalledApp>
//!   pub fn run_uninstall(app: &InstalledApp) -> Result<(), String>
//!   pub fn open_location(app: &InstalledApp)
//!
//! Reads the three Uninstall registry roots (HKCU, HKLM 64-bit, HKLM WOW6432Node),
//! skips system components, updates and entries without DisplayName.
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

use crate::elevate;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct InstalledApp {
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// InstallLocation if present and existing.
    pub install_location: Option<PathBuf>,
    /// Raw UninstallString (executed through cmd /C, no extra flags injected).
    pub uninstall_string: Option<String>,
    /// Installer-provided silent uninstall command, when available.
    pub quiet_uninstall_string: Option<String>,
    /// EstimatedSize converted from KB to bytes.
    pub size_bytes: Option<u64>,
    /// Raw InstallDate "YYYYMMDD" if present.
    pub install_date: Option<String>,
    /// "HKCU" | "HKLM" | "HKLM (x86)"
    pub scope: String,
}

/// Registry roots to scan: (hive, subkey path, scope label).
fn roots() -> [(RegKey, &'static str, &'static str); 3] {
    [
        (
            RegKey::predef(HKEY_CURRENT_USER),
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKCU",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKLM",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKLM (x86)",
        ),
    ]
}

/// Read a DWORD, falling back to a string-encoded number (some installers write REG_SZ).
fn value_u32(key: &RegKey, field: &str) -> Option<u32> {
    if let Ok(v) = key.get_value::<u32, _>(field) {
        return Some(v);
    }
    key.get_value::<String, _>(field)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
}

fn value_string(key: &RegKey, field: &str) -> Option<String> {
    key.get_value::<String, _>(field)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

/// Build one app from a single Uninstall subkey. Returns None for skipped entries.
fn read_app(key: &RegKey, scope: &str) -> Option<InstalledApp> {
    let name = key
        .get_value::<String, _>("DisplayName")
        .unwrap_or_default();
    let name = name.trim().to_string();
    if name.is_empty() {
        return None;
    }

    // System components and patches/updates are not user-facing programs.
    if value_u32(key, "SystemComponent") == Some(1) {
        return None;
    }
    if key
        .get_value::<String, _>("ParentKeyName")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        return None;
    }

    let install_location = value_string(key, "InstallLocation")
        .map(|s| s.trim().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir());

    let size_bytes = value_u32(key, "EstimatedSize").map(|kb| u64::from(kb) * 1024);

    Some(InstalledApp {
        name,
        version: key
            .get_value::<String, _>("DisplayVersion")
            .unwrap_or_default(),
        publisher: key.get_value::<String, _>("Publisher").unwrap_or_default(),
        install_location,
        uninstall_string: value_string(key, "UninstallString"),
        quiet_uninstall_string: value_string(key, "QuietUninstallString"),
        size_bytes,
        install_date: value_string(key, "InstallDate"),
        scope: scope.to_string(),
    })
}

/// Enumerate installed applications. Must never panic; unreadable entries are skipped.
pub fn list_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();

    for (hive, path, scope) in roots() {
        let Ok(key) = hive.open_subkey_with_flags(path, KEY_READ) else {
            continue;
        };
        for sub_name in key.enum_keys().flatten() {
            let Ok(sub) = key.open_subkey_with_flags(&sub_name, KEY_READ) else {
                continue;
            };
            if let Some(app) = read_app(&sub, scope) {
                apps.push(app);
            }
        }
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

/// Best command for removing this app: the installer's quiet command when it
/// exists (after the UI confirmation), otherwise the normal uninstall string.
pub fn uninstall_command(app: &InstalledApp) -> Option<String> {
    app.quiet_uninstall_string
        .clone()
        .or_else(|| app.uninstall_string.clone())
        .filter(|s| !s.trim().is_empty())
}

/// Whether the command is silent (no wizard) — used for the confirmation text.
pub fn is_silent(app: &InstalledApp) -> bool {
    app.quiet_uninstall_string.is_some()
}

/// Run the uninstaller in the background and report the real result.
pub fn spawn_uninstall(app: InstalledApp) -> Result<Receiver<Result<(), String>>, String> {
    let cmd = uninstall_command(&app)
        .ok_or_else(|| "У этой программы нет команды удаления".to_string())?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(run_command_wait(&cmd));
    });
    Ok(rx)
}

/// `cmd /C <command>` waits for GUI uninstallers and MSI dialogs too.
fn run_command_wait(cmd: &str) -> Result<(), String> {
    match run_cmd(cmd) {
        Ok(()) => Ok(()),
        Err(msg) if elevate::needs_admin(&msg) => {
            // Machine-wide uninstaller: retry through UAC.
            match elevate::run_elevated_wait("cmd.exe", &["/C", cmd]) {
                Ok(0) => Ok(()),
                Ok(code) => Err(format!("{msg} · с правами администратора: код {code}")),
                Err(e) => Err(format!("{msg} · {e}")),
            }
        }
        Err(msg) => Err(msg),
    }
}

fn run_cmd(cmd: &str) -> Result<(), String> {
    let out = Command::new("cmd")
        .args(["/C", cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Не удалось запустить деинсталлятор: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let detail = last_line(&stderr)
        .or_else(|| last_line(&stdout))
        .unwrap_or_else(|| "деинсталлятор завершился с ошибкой".to_string());
    Err(format!(
        "Код {}: {}",
        out.status.code().unwrap_or(-1),
        detail.chars().take(200).collect::<String>()
    ))
}

fn last_line(s: &str) -> Option<String> {
    s.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_wait_reports_exit_code() {
        assert!(run_cmd("exit 0").is_ok());
        let err = run_cmd("exit 7").unwrap_err();
        assert!(err.contains('7'), "{err}");
    }

    #[test]
    fn uninstall_command_prefers_quiet() {
        let mut app = InstalledApp {
            name: "Test".into(),
            version: String::new(),
            publisher: String::new(),
            install_location: None,
            uninstall_string: Some("unins.exe /gui".into()),
            quiet_uninstall_string: Some("unins.exe /S".into()),
            size_bytes: None,
            install_date: None,
            scope: "HKCU".into(),
        };
        assert_eq!(uninstall_command(&app).as_deref(), Some("unins.exe /S"));
        assert!(is_silent(&app));
        app.quiet_uninstall_string = None;
        assert_eq!(uninstall_command(&app).as_deref(), Some("unins.exe /gui"));
        assert!(!is_silent(&app));
    }
}

/// Open the install directory in Explorer if it exists.
pub fn open_location(app: &InstalledApp) {
    let Some(path) = app.install_location.as_ref() else {
        return;
    };
    if path.exists() {
        let _ = Command::new("explorer").arg(path).spawn();
    }
}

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

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

pub struct InstalledApp {
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// InstallLocation if present and existing.
    pub install_location: Option<PathBuf>,
    /// Raw UninstallString (executed through cmd /C, no extra flags injected).
    pub uninstall_string: Option<String>,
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

/// Spawn the UninstallString through `cmd /C`. Empty/missing command -> Err with a Russian message.
pub fn run_uninstall(app: &InstalledApp) -> Result<(), String> {
    let Some(cmd) = app
        .uninstall_string
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    else {
        return Err("У этой программы нет команды удаления".into());
    };

    Command::new("cmd")
        .args(["/C", cmd])
        .spawn()
        .map(|_child| ())
        .map_err(|e| format!("Не удалось запустить удаление: {e}"))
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

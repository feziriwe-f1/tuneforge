//! Persisted user settings (theme) and the per-user autostart entry.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
use winreg::RegKey;

use crate::theme::ThemeId;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "TuneForge";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: ThemeId,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeId::Aurora,
        }
    }
}

fn path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("TuneForge")
        .join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(settings: &Settings) {
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(path, text);
    }
}

/// Is TuneForge registered in HKCU\...\Run?
pub fn autostart_enabled() -> bool {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .ok();
    key.and_then(|k| k.get_value::<String, _>(RUN_VALUE).ok())
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(RUN_KEY)
        .map_err(|e| format!("Не удалось открыть автозагрузку: {e}"))?
        .0;
    if on {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь TuneForge: {e}"))?;
        let value = format!("\"{}\"", exe.display());
        key.set_value(RUN_VALUE, &value)
            .map_err(|e| format!("Не удалось включить автозапуск: {e}"))
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Не удалось выключить автозапуск: {e}")),
        }
    }
}

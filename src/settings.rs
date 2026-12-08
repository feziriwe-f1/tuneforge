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
            theme: ThemeId::default(),
        }
    }
}

static CONFIG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn select_config_dir(dir: PathBuf) {
    let _ = CONFIG_DIR.set(dir);
}

fn path() -> PathBuf {
    if let Some(dir) = CONFIG_DIR.get() {
        return dir.join("settings.json");
    }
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

pub fn save(settings: &Settings) -> std::io::Result<()> {
    save_at(&path(), settings)
}

fn save_at(path: &std::path::Path, settings: &Settings) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Нет папки для настроек"))?;
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, settings)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod design_tests {
    use super::*;
    #[test]
    fn settings_survive_replace_and_surface_io_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        for theme in [
            ThemeId::Classic,
            ThemeId::Aurora,
            ThemeId::Atelier,
            ThemeId::Alloy,
            ThemeId::Pulse,
            ThemeId::Ember,
            ThemeId::default(),
        ] {
            save_at(&p, &Settings { theme }).unwrap();
            assert_eq!(
                serde_json::from_slice::<Settings>(&std::fs::read(&p).unwrap())
                    .unwrap()
                    .theme,
                theme
            );
        }
        assert!(save_at(&p.join("not-a-directory"), &Settings::default()).is_err());
    }
    #[test]
    fn fresh_design_is_alloy_and_saved_designs_still_load() {
        assert_eq!(
            serde_json::to_value(Settings::default()).unwrap()["theme"],
            "Alloy"
        );
        for name in ["Classic", "Aurora", "Atelier", "Alloy", "Pulse", "Ember"] {
            let s: Settings = serde_json::from_value(serde_json::json!({"theme": name})).unwrap();
            assert_eq!(serde_json::to_value(s).unwrap()["theme"], name);
        }
        // A settings file written before the SVG designs existed.
        let legacy: Settings =
            serde_json::from_value(serde_json::json!({"theme": "Atelier"})).unwrap();
        assert_eq!(legacy.theme, ThemeId::Atelier);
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

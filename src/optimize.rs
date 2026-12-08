//! Windows performance tweaks: Game Mode, Game DVR, visual effects and power plan.
//!
//! Registry toggles are per-user (HKCU) and need no admin. The power plan is
//! changed through `powercfg` with a UAC prompt. Every tweak is reversible and
//! the UI spells out what is being changed.
use std::process::Command;

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
use winreg::RegKey;

use crate::elevate;

const GAME_BAR: &str = r"Software\Microsoft\GameBar";
const GAME_DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
const GAME_CONFIG: &str = r"Software\Microsoft\Windows\CurrentVersion\GameConfigStore";
const VISUAL_FX: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects";
const MOUSE: &str = r"Control Panel\Mouse";
const SYSTEM_RESTORE: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
const POWER_SCHEMES: &str = r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes";

pub const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

#[derive(Clone, Debug)]
pub struct PowerPlan {
    pub guid: String,
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GamePreset {
    System,
    Balanced,
    Max,
}

impl GamePreset {
    pub fn label(self) -> &'static str {
        match self {
            GamePreset::System => "Только система",
            GamePreset::Balanced => "Экономный",
            GamePreset::Max => "Максимальный",
        }
    }
    pub fn desc(self) -> &'static str {
        match self {
            GamePreset::System => {
                "Игровой режим, DVR/Game Bar и план питания — без закрытия программ"
            }
            GamePreset::Balanced => "Дополнительно закрывает браузеры, чтобы освободить память",
            GamePreset::Max => "Браузеры, мессенджеры и игровые лаунчеры — максимум свободной RAM",
        }
    }
    pub fn targets(self) -> &'static [&'static str] {
        match self {
            GamePreset::System => &[],
            GamePreset::Balanced => BROWSERS,
            GamePreset::Max => MAX_TARGETS,
        }
    }
}

const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "yandex.exe",
    "browser.exe",
    "chromium.exe",
    "arc.exe",
];

const MAX_TARGETS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "yandex.exe",
    "browser.exe",
    "chromium.exe",
    "arc.exe",
    "discord.exe",
    "telegram.exe",
    "whatsapp.exe",
    "spotify.exe",
    "slack.exe",
    "teams.exe",
    "ms-teams.exe",
    "steam.exe",
    "epicgameslauncher.exe",
    "battle.net.exe",
    "origin.exe",
    "eadesktop.exe",
    "curseforge.exe",
    "skype.exe",
];

#[derive(Clone)]
pub struct Closeable {
    pub name: String,
    pub memory: u64,
}

#[derive(Default)]
pub struct CloseReport {
    pub closed: Vec<String>,
    pub freed: u64,
    pub failed: Vec<String>,
}

/// Group currently running target processes by executable name.
pub fn find_closeable(preset: GamePreset) -> Vec<Closeable> {
    if preset.targets().is_empty() {
        return Vec::new();
    }
    let mut sys = sysinfo::System::new_all();
    sys.refresh_all();
    let me = std::process::id();
    let mut map: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    for (pid, p) in sys.processes() {
        if pid.as_u32() == me {
            continue;
        }
        let name = p.name().to_string_lossy().to_lowercase();
        if preset.targets().contains(&name.as_str()) {
            *map.entry(name).or_insert(0) += p.memory();
        }
    }
    let mut items: Vec<Closeable> = map
        .into_iter()
        .map(|(name, memory)| Closeable { name, memory })
        .collect();
    items.sort_by(|a, b| b.memory.cmp(&a.memory));
    items
}

/// Kill target processes; never touches TuneForge itself.
fn close_matching_owned(targets: &[String]) -> CloseReport {
    close_matching(targets)
}

fn close_matching<S: AsRef<str>>(targets: &[S]) -> CloseReport {
    let mut report = CloseReport::default();
    if targets.is_empty() {
        return report;
    }
    let mut sys = sysinfo::System::new_all();
    sys.refresh_all();
    let me = std::process::id();
    let mut closed = std::collections::HashSet::new();
    for (pid, p) in sys.processes() {
        if pid.as_u32() == me {
            continue;
        }
        let name = p.name().to_string_lossy().to_lowercase();
        if targets.iter().any(|t| t.as_ref() == name) {
            let mem = p.memory();
            if p.kill() {
                closed.insert(name);
                report.freed += mem;
            } else {
                report.failed.push(name);
            }
        }
    }
    report.closed = closed.into_iter().collect();
    report.closed.sort();
    report.failed.sort();
    report.failed.dedup();
    report
}

/// Apply system tweaks and optionally close background apps for the preset.
pub fn apply_game_mode(preset: GamePreset, close: bool) -> Result<String, String> {
    let names: Vec<String> = if close {
        preset.targets().iter().map(|s| (*s).to_string()).collect()
    } else {
        Vec::new()
    };
    apply_game_mode_selected(preset, &names)
}

/// Same as [`apply_game_mode`], but closes exactly the given executable names.
/// The confirmation dialog lets the user uncheck individual apps.
pub fn apply_game_mode_selected(
    preset: GamePreset,
    close_names: &[String],
) -> Result<String, String> {
    let mut notes: Vec<String> = Vec::new();
    notes.push(format!("Режим «{}»", preset.label()));
    set_game_mode(true).map_err(|e| format!("Игровой режим: {e}"))?;
    notes.push("Game Mode включён".to_string());
    set_game_dvr(false).map_err(|e| format!("Game DVR: {e}"))?;
    notes.push("DVR отключён".to_string());
    set_game_bar(false).map_err(|e| format!("Game Bar: {e}"))?;
    notes.push("Game Bar отключён".to_string());
    let high = active_plan()
        .map(|p| p.guid.eq_ignore_ascii_case(HIGH_PERFORMANCE))
        .unwrap_or(false);
    if !high {
        match set_plan(HIGH_PERFORMANCE) {
            Ok(()) => notes.push("план: высокая производительность".into()),
            Err(e) => notes.push(format!("план не изменён ({e})")),
        }
    }
    if !close_names.is_empty() {
        let rep = close_named(close_names);
        if !rep.closed.is_empty() {
            notes.push(format!(
                "закрыто: {} · {} RAM",
                rep.closed.join(", "),
                crate::theme::fmt_bytes(rep.freed)
            ));
        } else {
            notes.push("выбранные приложения не запущены".into());
        }
        if !rep.failed.is_empty() {
            notes.push(format!("не удалось закрыть: {}", rep.failed.join(", ")));
        }
    }
    Ok(notes.join(" · "))
}

fn close_named(names: &[String]) -> CloseReport {
    let targets: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    close_matching_owned(&targets)
}

fn read_dword(path: &str, field: &str) -> Option<u32> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?;
    key.get_value::<u32, _>(field).ok()
}

fn write_dword(path: &str, field: &str, value: u32) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(path)
        .map_err(|e| format!("Не удалось открыть реестр: {e}"))?
        .0;
    key.set_value(field, &value)
        .map_err(|e| format!("Не удалось записать {field}: {e}"))
}

fn read_string(path: &str, field: &str) -> Option<String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?;
    key.get_value::<String, _>(field).ok()
}

fn write_string(path: &str, field: &str, value: &str) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(path)
        .map_err(|e| format!("Не удалось открыть реестр: {e}"))?
        .0;
    key.set_value(field, &value)
        .map_err(|e| format!("Не удалось записать {field}: {e}"))
}

/// Machine-wide DWORD read (restore-point state).
fn read_hklm_dword(path: &str, field: &str) -> Option<u32> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?;
    key.get_value::<u32, _>(field).ok()
}

fn read_hklm_string(path: &str, field: &str) -> Option<String> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?;
    key.get_value::<String, _>(field).ok()
}

// ---------------- Game Mode ----------------

pub fn game_mode() -> Option<bool> {
    read_dword(GAME_BAR, "AutoGameModeEnabled").map(|v| v != 0)
}

pub fn set_game_mode(on: bool) -> Result<(), String> {
    write_dword(GAME_BAR, "AutoGameModeEnabled", u32::from(on))
}

// ---------------- Game DVR ----------------

pub fn game_dvr() -> Option<bool> {
    let a = read_dword(GAME_DVR, "AppCaptureEnabled");
    let b = read_dword(GAME_CONFIG, "GameDVR_Enabled");
    match (a, b) {
        (None, None) => None,
        _ => Some(a.unwrap_or(0) != 0 || b.unwrap_or(0) != 0),
    }
}

pub fn set_game_dvr(on: bool) -> Result<(), String> {
    let v = u32::from(on);
    write_dword(GAME_DVR, "AppCaptureEnabled", v)?;
    write_dword(GAME_CONFIG, "GameDVR_Enabled", v)?;
    Ok(())
}

// ---------------- Visual effects ----------------

/// true = "best performance" (animations off), false = let Windows decide.
pub fn best_performance() -> Option<bool> {
    read_dword(VISUAL_FX, "VisualFXSetting").map(|v| v == 2)
}

pub fn set_best_performance(on: bool) -> Result<(), String> {
    write_dword(VISUAL_FX, "VisualFXSetting", if on { 2 } else { 0 })
}

// ---------------- Power plan ----------------

/// Parse `powercfg /getactivescheme` output. The GUID is ASCII even though the
/// rest of the line is OEM-encoded, so the display name is mapped locally.
pub fn parse_plan(text: &str) -> Option<PowerPlan> {
    let chars: Vec<char> = text.chars().collect();
    let guid = chars.windows(36).find_map(|w| {
        let s: String = w.iter().collect();
        let parts: Vec<&str> = s.split('-').collect();
        if parts.len() == 5
            && [8, 4, 4, 4, 12]
                .iter()
                .zip(&parts)
                .all(|(n, p)| p.len() == *n)
        {
            Some(s)
        } else {
            None
        }
    })?;
    Some(PowerPlan {
        name: friendly_plan_name(&guid).to_string(),
        guid,
    })
}

fn friendly_plan_name(guid: &str) -> &'static str {
    if guid.eq_ignore_ascii_case(HIGH_PERFORMANCE) {
        "Высокая производительность"
    } else if guid.eq_ignore_ascii_case(BALANCED) {
        "Сбалансированная"
    } else if guid.eq_ignore_ascii_case("a1841308-3541-4fab-bc81-f71556f20b4a") {
        "Экономия энергии"
    } else {
        "Другой план"
    }
}

pub fn active_plan() -> Option<PowerPlan> {
    // Fast path: the active scheme GUID lives in the registry, so page refreshes
    // do not spawn powercfg every frame. Fall back to the command if absent.
    if let Some(guid) = read_hklm_string(POWER_SCHEMES, "ActivePowerScheme") {
        let guid = guid.trim().to_string();
        if guid.len() == 36 {
            return Some(PowerPlan {
                name: friendly_plan_name(&guid).to_string(),
                guid,
            });
        }
    }
    let out = Command::new("powercfg")
        .arg("/getactivescheme")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    parse_plan(&text)
}

pub fn set_plan(guid: &str) -> Result<(), String> {
    let code = elevate::run_elevated_wait("powercfg.exe", &["/setactive", guid])?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("powercfg завершился с кодом {code}"))
    }
}

// ---------------- Xbox Game Bar ----------------

pub fn game_bar() -> Option<bool> {
    read_dword(GAME_BAR, "UseNexusForGameBarEnabled").map(|v| v != 0)
}

pub fn set_game_bar(on: bool) -> Result<(), String> {
    write_dword(GAME_BAR, "UseNexusForGameBarEnabled", u32::from(on))
}

// ---------------- Mouse acceleration ----------------

/// true = Windows pointer acceleration on (default), false = raw 1:1 movement.
pub fn mouse_accel() -> Option<bool> {
    read_string(MOUSE, "MouseSpeed").map(|v| v.trim() != "0")
}

pub fn set_mouse_accel(on: bool) -> Result<(), String> {
    if on {
        write_string(MOUSE, "MouseSpeed", "1")?;
        write_string(MOUSE, "MouseThreshold1", "6")?;
        write_string(MOUSE, "MouseThreshold2", "10")?;
    } else {
        write_string(MOUSE, "MouseSpeed", "0")?;
        write_string(MOUSE, "MouseThreshold1", "0")?;
        write_string(MOUSE, "MouseThreshold2", "0")?;
    }
    Ok(())
}

// ---------------- System restore ----------------

/// Some(false) means System Protection is disabled for the system drive.
pub fn restore_enabled() -> Option<bool> {
    read_hklm_dword(SYSTEM_RESTORE, "DisableSR").map(|v| v == 0)
}

/// Create a restore point through PowerShell; Windows shows UAC.
pub fn create_restore_point() -> Result<String, String> {
    let script = "Checkpoint-Computer -Description 'TuneForge' -RestorePointType MODIFY_SETTINGS";
    let code = elevate::run_elevated_wait(
        "powershell.exe",
        &[
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ],
    )?;
    if code == 0 {
        Ok("точка восстановления создана".into())
    } else {
        Err(format!(
            "Checkpoint-Computer вернул код {code} (Windows ограничивает частоту точек — попробуй позже)"
        ))
    }
}

// ---------------- Profiles ----------------

/// Back to Windows defaults: Game Mode on, DVR on, Game Bar on, mouse accel on,
/// default visuals, balanced plan.
pub fn reset_defaults() -> Result<String, String> {
    set_game_mode(true)?;
    set_game_dvr(true)?;
    set_game_bar(true)?;
    set_mouse_accel(true)?;
    set_best_performance(false)?;
    match set_plan(BALANCED) {
        Ok(()) => Ok("настройки Windows восстановлены".into()),
        Err(e) => Ok(format!(
            "реестр восстановлен, план питания не изменён ({e})"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_russian_plan() {
        let text = "GUID схемы электропитания: 381b4222-f694-41f0-9685-ff5bb260df2e  (Сбалансированная)\r\n";
        let plan = parse_plan(text).expect("plan");
        assert_eq!(plan.guid, "381b4222-f694-41f0-9685-ff5bb260df2e");
        assert_eq!(plan.name, "Сбалансированная");
    }

    #[test]
    fn parses_english_plan() {
        let text =
            "Power Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (High performance)\r\n";
        let plan = parse_plan(text).expect("plan");
        assert_eq!(plan.guid, HIGH_PERFORMANCE);
        assert_eq!(plan.name, "Высокая производительность");
    }

    #[test]
    fn presets_have_expected_targets() {
        assert!(GamePreset::System.targets().is_empty());
        assert!(GamePreset::Balanced.targets().contains(&"chrome.exe"));
        assert!(!GamePreset::Balanced.targets().contains(&"discord.exe"));
        assert!(GamePreset::Max.targets().contains(&"discord.exe"));
        assert!(GamePreset::Max.targets().contains(&"chrome.exe"));
    }

    #[test]
    fn system_preset_never_closes_anything() {
        assert!(find_closeable(GamePreset::System).is_empty());
        let rep = close_matching(GamePreset::System.targets());
        assert!(rep.closed.is_empty());
        assert!(rep.failed.is_empty());
        assert_eq!(rep.freed, 0);
    }

    #[test]
    fn closes_matching_fake_process() {
        // Safe end-to-end check of the killer: use "arc.exe", which is not
        // part of this machine's normal workload, and skip if it is running.
        let mut sys = sysinfo::System::new_all();
        sys.refresh_all();
        if sys
            .processes()
            .values()
            .any(|p| p.name().to_string_lossy().eq_ignore_ascii_case("arc.exe"))
        {
            return;
        }
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let dir = std::env::temp_dir().join("tuneforge-kill-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let fake = dir.join("arc.exe");
        std::fs::copy(
            std::path::Path::new(&root).join("System32").join("cmd.exe"),
            &fake,
        )
        .expect("copy cmd.exe");
        let mut child = Command::new(&fake)
            .args(["/C", "ping", "-n", "30", "127.0.0.1"])
            .spawn()
            .expect("spawn fake arc.exe");
        std::thread::sleep(std::time::Duration::from_millis(400));
        let rep = close_matching(&["arc.exe"]);
        assert!(
            rep.closed.iter().any(|n| n == "arc.exe"),
            "expected arc.exe in closed list, got {:?}",
            rep.closed
        );
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Windows startup-entry manager (HKCU + HKLM Run keys).
//!
//! CONTRACT (do not change signatures — UI depends on them):
//!   pub fn list() -> Vec<StartupEntry>
//!   pub fn disable(entry: &StartupEntry) -> Result<(), String>
//!   pub fn enable(entry: &StartupEntry) -> Result<(), String>
//!
//! HKCU\...\Run is read/write: disabling moves the value into
//! HKCU\Software\TuneForge\DisabledStartup (command + original type),
//! enabling restores it. HKLM entries are read-only (admin required).

use std::io;

use winreg::enums::{
    RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ,
};
use winreg::{RegKey, RegValue};

const RUN_HKCU: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_HKLM: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_HKLM_WOW: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const BACKUP: &str = r"Software\TuneForge\DisabledStartup";
const VTYPE_PREFIX: &str = "@vtype:";

const LOC_HKCU: &str = "HKCU · Run";
const LOC_DISABLED: &str = "HKCU · Отключено";
const LOC_HKLM: &str = "HKLM · Run";
const LOC_HKLM_WOW: &str = "HKLM · Run (x86)";

#[derive(Clone, Debug)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    /// e.g. "HKCU · Run" or "HKLM · Run"
    pub location: String,
    pub enabled: bool,
    /// false for HKLM entries (need admin to modify)
    pub can_toggle: bool,
}

// ---------------------------------------------------------------- helpers

fn is_string_type(vtype: &RegType) -> bool {
    *vtype == REG_SZ || *vtype == REG_EXPAND_SZ
}

/// Decodes REG_SZ / REG_EXPAND_SZ bytes (UTF-16LE) and drops trailing NULs.
fn decode_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let mut text = String::from_utf16_lossy(&units);
    while text.ends_with('\0') {
        text.pop();
    }
    text
}

/// Encodes a string as UTF-16LE with the terminating NUL required by RegSetValueEx.
fn encode_utf16(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 0]);
    bytes
}

/// Turns an I/O/registry error into a human-readable Russian message.
fn reg_error(action: &str, err: &io::Error) -> String {
    match err.kind() {
        io::ErrorKind::PermissionDenied => {
            format!("Нужны права администратора: не удалось {action}")
        }
        io::ErrorKind::NotFound => {
            format!("Раздел или значение реестра не найдено: не удалось {action}")
        }
        _ => format!("Не удалось {action}: {err}"),
    }
}

fn location_rank(location: &str) -> u8 {
    match location {
        LOC_HKCU => 0,
        LOC_DISABLED => 1,
        LOC_HKLM => 2,
        _ => 3,
    }
}

fn collect_run(
    root: &RegKey,
    path: &str,
    location: &str,
    can_toggle: bool,
    out: &mut Vec<StartupEntry>,
) {
    // Missing/inaccessible keys are skipped silently: list() must never fail.
    let key = match root.open_subkey_with_flags(path, KEY_READ) {
        Ok(key) => key,
        Err(_) => return,
    };
    for item in key.enum_values() {
        let Ok((name, value)) = item else { continue };
        if name.is_empty() || !is_string_type(&value.vtype) {
            continue;
        }
        let command = decode_utf16(&value.bytes);
        if command.is_empty() {
            continue;
        }
        out.push(StartupEntry {
            name,
            command,
            location: location.to_string(),
            enabled: true,
            can_toggle,
        });
    }
}

fn collect_disabled(hkcu: &RegKey, out: &mut Vec<StartupEntry>) {
    let key = match hkcu.open_subkey_with_flags(BACKUP, KEY_READ) {
        Ok(key) => key,
        Err(_) => return,
    };
    for item in key.enum_values() {
        let Ok((name, value)) = item else { continue };
        if name.is_empty() || name.starts_with(VTYPE_PREFIX) || !is_string_type(&value.vtype) {
            continue;
        }
        let command = decode_utf16(&value.bytes);
        if command.is_empty() {
            continue;
        }
        out.push(StartupEntry {
            name,
            command,
            location: LOC_DISABLED.to_string(),
            enabled: false,
            can_toggle: true,
        });
    }
}

// ------------------------------------------------------------------- API

pub fn list() -> Vec<StartupEntry> {
    let mut entries: Vec<StartupEntry> = Vec::new();

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    collect_run(&hkcu, RUN_HKCU, LOC_HKCU, true, &mut entries);
    collect_disabled(&hkcu, &mut entries);

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    collect_run(&hklm, RUN_HKLM, LOC_HKLM, false, &mut entries);
    collect_run(&hklm, RUN_HKLM_WOW, LOC_HKLM_WOW, false, &mut entries);

    finalize_entries(entries)
}

/// Drop stale backups, then order by location and (case-insensitive) name.
///
/// A live HKCU value wins over a stale backup with the same name. Splitting
/// this out keeps the precedence/sort rules unit-testable without registry
/// writes.
fn finalize_entries(mut entries: Vec<StartupEntry>) -> Vec<StartupEntry> {
    let live: Vec<String> = entries
        .iter()
        .filter(|e| e.enabled && e.location == LOC_HKCU)
        .map(|e| e.name.to_lowercase())
        .collect();
    entries.retain(|e| e.enabled || !live.contains(&e.name.to_lowercase()));

    entries.sort_by(|a, b| {
        location_rank(&a.location)
            .cmp(&location_rank(&b.location))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    entries
}

pub fn disable(entry: &StartupEntry) -> Result<(), String> {
    if entry.location.starts_with("HKLM") {
        return Err("Нужны права администратора".into());
    }
    if !entry.can_toggle {
        return Err(format!("Запись «{}» нельзя изменить", entry.name));
    }
    if entry.location == LOC_DISABLED {
        return Ok(()); // already disabled — idempotent
    }
    if entry.location != LOC_HKCU {
        return Err(format!(
            "Неизвестное расположение записи: {}",
            entry.location
        ));
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let run = hkcu
        .open_subkey_with_flags(RUN_HKCU, KEY_READ | KEY_WRITE)
        .map_err(|e| reg_error("открыть раздел автозагрузки HKCU", &e))?;

    let raw = run.get_raw_value(&entry.name).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            format!("Запись «{}» не найдена в HKCU · Run", entry.name)
        } else {
            reg_error("прочитать запись автозагрузки", &e)
        }
    })?;
    if !is_string_type(&raw.vtype) {
        return Err(format!(
            "Запись «{}» имеет неподдерживаемый тип значения",
            entry.name
        ));
    }

    let command = decode_utf16(&raw.bytes);
    let vtype_label = if raw.vtype == REG_EXPAND_SZ {
        "expand"
    } else {
        "sz"
    };
    let marker = format!("{VTYPE_PREFIX}{}", entry.name);

    let (backup, _) = hkcu
        .create_subkey(BACKUP)
        .map_err(|e| reg_error("создать раздел резервных копий TuneForge", &e))?;

    // Store the command with its original type, plus a marker with the type name.
    backup
        .set_raw_value(
            &entry.name,
            &RegValue {
                bytes: encode_utf16(&command),
                vtype: raw.vtype.clone(),
            },
        )
        .map_err(|e| reg_error("сохранить резервную копию записи", &e))?;
    if let Err(e) = backup.set_raw_value(
        &marker,
        &RegValue {
            bytes: encode_utf16(vtype_label),
            vtype: REG_SZ,
        },
    ) {
        let _ = backup.delete_value(&entry.name);
        return Err(reg_error("сохранить тип резервной копии", &e));
    }

    if let Err(e) = run.delete_value(&entry.name) {
        // Roll the backup back so the two keys never disagree.
        let _ = backup.delete_value(&entry.name);
        let _ = backup.delete_value(&marker);
        return Err(reg_error("удалить запись из автозагрузки", &e));
    }

    Ok(())
}

pub fn enable(entry: &StartupEntry) -> Result<(), String> {
    if entry.location.starts_with("HKLM") {
        return Err("Нужны права администратора".into());
    }
    if !entry.can_toggle {
        return Err(format!("Запись «{}» нельзя изменить", entry.name));
    }
    if entry.location == LOC_HKCU {
        return Ok(()); // already enabled — idempotent
    }
    if entry.location != LOC_DISABLED {
        return Err(format!(
            "Неизвестное расположение записи: {}",
            entry.location
        ));
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let backup = hkcu
        .open_subkey_with_flags(BACKUP, KEY_READ | KEY_WRITE)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                format!("Резервная копия для «{}» не найдена", entry.name)
            } else {
                reg_error("открыть раздел резервных копий TuneForge", &e)
            }
        })?;

    let marker = format!("{VTYPE_PREFIX}{}", entry.name);
    let raw = backup.get_raw_value(&entry.name).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            format!("Резервная копия для «{}» не найдена", entry.name)
        } else {
            reg_error("прочитать резервную копию записи", &e)
        }
    })?;
    if !is_string_type(&raw.vtype) {
        return Err(format!(
            "Резервная копия «{}» повреждена: неподдерживаемый тип значения",
            entry.name
        ));
    }

    let command = decode_utf16(&raw.bytes);
    let vtype = match backup.get_value::<String, _>(&marker) {
        Ok(label) if label.eq_ignore_ascii_case("expand") => REG_EXPAND_SZ,
        Ok(_) => REG_SZ,
        Err(_) => {
            if raw.vtype == REG_EXPAND_SZ {
                REG_EXPAND_SZ
            } else {
                REG_SZ
            }
        }
    };

    let run = hkcu
        .open_subkey_with_flags(RUN_HKCU, KEY_READ | KEY_WRITE)
        .map_err(|e| reg_error("открыть раздел автозагрузки HKCU", &e))?;

    if run.get_raw_value(&entry.name).is_ok() {
        // The value was restored (or re-added) elsewhere: the backup is stale.
        let _ = backup.delete_value(&entry.name);
        let _ = backup.delete_value(&marker);
        return Err(format!(
            "Запись «{}» уже присутствует в HKCU · Run",
            entry.name
        ));
    }

    run.set_raw_value(
        &entry.name,
        &RegValue {
            bytes: encode_utf16(&command),
            vtype,
        },
    )
    .map_err(|e| reg_error("восстановить запись в автозагрузке", &e))?;

    if let Err(e) = backup.delete_value(&entry.name) {
        return Err(format!(
            "Запись «{}» включена, но резервную копию удалить не удалось: {e}",
            entry.name
        ));
    }
    let _ = backup.delete_value(&marker);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, location: &str, enabled: bool) -> StartupEntry {
        StartupEntry {
            name: name.into(),
            command: format!("C:\\Program Files\\{name}\\{name}.exe"),
            location: location.into(),
            enabled,
            can_toggle: !location.starts_with("HKLM"),
        }
    }

    #[test]
    fn utf16_roundtrip_preserves_unicode_and_terminates_with_nul() {
        for text in ["", "C:\\Apps\\Foo.exe", "Программа — тест", "emoji 🚀 app"] {
            let bytes = encode_utf16(text);
            assert_eq!(bytes.len(), (text.encode_utf16().count() + 1) * 2);
            assert_eq!(&bytes[bytes.len() - 2..], &[0, 0]);
            assert_eq!(decode_utf16(&bytes), text);
        }
    }

    #[test]
    fn decode_utf16_strips_trailing_nuls_and_ignores_a_dangling_byte() {
        let mut bytes = encode_utf16("hello");
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(decode_utf16(&bytes), "hello");
        // A truncated (odd-length) buffer must not panic.
        let odd = &encode_utf16("ab")[..3];
        assert_eq!(decode_utf16(odd), "a");
        assert_eq!(decode_utf16(&[]), "");
    }

    #[test]
    fn only_reg_sz_and_expand_sz_are_startup_commands() {
        for vt in [REG_SZ, REG_EXPAND_SZ] {
            assert!(is_string_type(&vt));
        }
        for vt in [
            RegType::REG_DWORD,
            RegType::REG_BINARY,
            RegType::REG_MULTI_SZ,
        ] {
            assert!(!is_string_type(&vt));
        }
    }

    #[test]
    fn locations_have_a_stable_order() {
        assert!(location_rank(LOC_HKCU) < location_rank(LOC_DISABLED));
        assert!(location_rank(LOC_DISABLED) < location_rank(LOC_HKLM));
        assert!(location_rank(LOC_HKLM) < location_rank(LOC_HKLM_WOW));
        assert!(location_rank(LOC_HKLM_WOW) <= location_rank("unknown"));
    }

    #[test]
    fn stale_disabled_backup_is_hidden_by_a_live_hkcu_entry() {
        let final_entries = finalize_entries(vec![
            entry("Foo", LOC_HKCU, true),
            entry("foo", LOC_DISABLED, false), // stale backup, different case
            entry("Bar", LOC_DISABLED, false),
            entry("Baz", LOC_HKLM, true),
        ]);
        let names: Vec<(&str, &str)> = final_entries
            .iter()
            .map(|e| (e.name.as_str(), e.location.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![("Foo", LOC_HKCU), ("Bar", LOC_DISABLED), ("Baz", LOC_HKLM),]
        );
    }

    #[test]
    fn finalize_sorts_case_insensitively_inside_a_location() {
        let final_entries = finalize_entries(vec![
            entry("zeta", LOC_HKCU, true),
            entry("Alpha", LOC_HKCU, true),
            entry("beta", LOC_HKCU, true),
        ]);
        let names: Vec<&str> = final_entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "beta", "zeta"]);
    }

    #[test]
    fn same_name_in_hklm_survives_an_hkcu_match() {
        // Only an HKCU backup is considered stale; HKLM is a separate location.
        let final_entries = finalize_entries(vec![
            entry("Foo", LOC_HKCU, true),
            entry("Foo", LOC_HKLM, true),
            entry("Foo", LOC_HKLM_WOW, true),
        ]);
        assert_eq!(final_entries.len(), 3);
    }

    #[test]
    fn readonly_contract_rejections_never_reach_the_registry() {
        // These return before any RegKey call, so no registry state changes.
        let hklm = entry("Foo", LOC_HKLM, true);
        assert!(disable(&hklm).is_err());
        assert!(enable(&hklm).is_err());

        let mut locked = entry("Bar", LOC_HKCU, true);
        locked.can_toggle = false;
        assert!(disable(&locked).is_err());

        let mut locked_backup = entry("Bar", LOC_DISABLED, false);
        locked_backup.can_toggle = false;
        assert!(enable(&locked_backup).is_err());
    }

    #[test]
    fn idempotent_toggles_are_noops() {
        assert!(disable(&entry("Foo", LOC_DISABLED, false)).is_ok());
        assert!(enable(&entry("Foo", LOC_HKCU, true)).is_ok());
        assert!(disable(&entry("Foo", "HKCU · Something else", true)).is_err());
        assert!(enable(&entry("Foo", "HKCU · Something else", true)).is_err());
    }

    #[test]
    fn registry_errors_are_translated() {
        let denied = reg_error("открыть", &io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(denied.contains("администратора"), "{denied}");
        let missing = reg_error("открыть", &io::Error::from(io::ErrorKind::NotFound));
        assert!(missing.contains("не найдено"), "{missing}");
        let other = reg_error("записать", &io::Error::from_raw_os_error(1234));
        assert!(other.contains("Не удалось записать"), "{other}");
    }

    #[test]
    fn list_never_panics_and_respects_the_readonly_contract() {
        // Read-only probe of the real Run keys: no writes.
        let entries = list();
        for e in &entries {
            assert!(!e.name.is_empty());
            assert!(!e.command.is_empty());
            if e.enabled {
                assert_ne!(e.location, LOC_DISABLED);
            }
            if e.location.starts_with("HKLM") {
                assert!(!e.can_toggle, "HKLM entries must be read-only");
            }
        }
        // Sorted by location rank, then case-insensitive name.
        for pair in entries.windows(2) {
            let a = location_rank(&pair[0].location);
            let b = location_rank(&pair[1].location);
            assert!(
                a < b || (a == b && pair[0].name.to_lowercase() <= pair[1].name.to_lowercase()),
                "entries out of order: {:?} then {:?}",
                pair[0],
                pair[1]
            );
        }
    }
}

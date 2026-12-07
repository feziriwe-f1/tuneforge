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

/// Split a Windows command line into the executable and its arguments.
///
/// Registry `UninstallString`s look like:
///   "C:\Program Files\App\unins000.exe" /SILENT
///   MsiExec.exe /X{GUID}
///   "C:\...\RunDll32.EXE" "C:\...\NVI2.DLL",UninstallPackage Name
/// We must not route these through `cmd /C`: Rust quotes arguments using
/// backslash escaping, which cmd.exe does not understand, so a quoted program
/// path makes cmd fail with exit code 1 before the uninstaller even starts.
pub fn split_command(cmd: &str) -> Result<(String, Vec<String>), String> {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return Err("Пустая команда удаления".into());
    }
    let (program, rest) = if let Some(rest) = cmd.strip_prefix('"') {
        match rest.find('"') {
            Some(end) => (rest[..end].to_string(), &rest[end + 1..]),
            None => return Err("Незакрытая кавычка в команде удаления".into()),
        }
    } else {
        let lower = cmd.to_lowercase();
        if let Some(pos) = lower.find(".exe") {
            let end = pos + 4;
            (cmd[..end].to_string(), &cmd[end..])
        } else {
            match cmd.split_once(char::is_whitespace) {
                Some((p, r)) => (p.to_string(), r),
                None => (cmd.to_string(), ""),
            }
        }
    };
    let program = expand_env(program.trim().trim_matches('"'));
    if program.is_empty() {
        return Err("Пустая команда удаления".into());
    }
    let args = parse_args(rest)
        .into_iter()
        .map(|a| expand_env(&a))
        .collect();
    Ok((program, args))
}

/// Windows command-line argument parser (quotes and backslashes).
fn parse_args(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            let mut n = 0;
            while i < chars.len() && chars[i] == '\\' {
                n += 1;
                i += 1;
            }
            if i < chars.len() && chars[i] == '"' {
                for _ in 0..n / 2 {
                    cur.push('\\');
                }
                if n % 2 == 0 {
                    in_quotes = !in_quotes;
                } else {
                    cur.push('"');
                }
                has = true;
                i += 1;
            } else {
                for _ in 0..n {
                    cur.push('\\');
                }
                has = true;
            }
        } else if c == '"' {
            in_quotes = !in_quotes;
            has = true;
            i += 1;
        } else if c.is_whitespace() && !in_quotes {
            if has {
                args.push(std::mem::take(&mut cur));
                has = false;
            }
            i += 1;
        } else {
            cur.push(c);
            has = true;
            i += 1;
        }
    }
    if has {
        args.push(cur);
    }
    args
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 1..].find('%') {
            let name = &rest[start + 1..start + 1 + end];
            match std::env::var(name) {
                Ok(v) => out.push_str(&v),
                Err(_) => {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
            }
            rest = &rest[start + 1 + end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

/// Run the uninstaller directly (no cmd wrapper) and wait for its exit code.
fn run_command_wait(cmd: &str) -> Result<(), String> {
    let (program, args) = split_command(cmd)?;
    match run_direct(&program, &args) {
        Ok(()) => Ok(()),
        Err(msg) if elevate::needs_admin(&msg) => {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            match elevate::run_elevated_wait(&program, &refs) {
                Ok(0) => Ok(()),
                Ok(code) => Err(format!("{msg} · с правами администратора: код {code}")),
                Err(e) => Err(format!("{msg} · {e}")),
            }
        }
        Err(msg) => Err(msg),
    }
}

fn run_direct(program: &str, args: &[String]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Не удалось запустить {program}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let code = out.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let detail = last_line(&stderr)
        .or_else(|| last_line(&stdout))
        .unwrap_or_default();
    Err(explain_failure(code, &detail))
}

fn explain_failure(code: i32, detail: &str) -> String {
    let base = match code {
        1 => "деинсталлятор отменил удаление — чаще всего программа ещё запущена; закрой её и повтори",
        5 | 740 => "нужны права администратора",
        1602 => "удаление отменено",
        1603 => "MSI: критическая ошибка 1603",
        1605 => "программа уже удалена",
        1618 => "уже выполняется другая установка",
        _ => "деинсталлятор завершился с ошибкой",
    };
    if detail.trim().is_empty() {
        format!("Код {code}: {base}")
    } else {
        format!(
            "Код {code}: {base} ({})",
            detail.chars().take(200).collect::<String>()
        )
    }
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
    fn splits_quoted_uninstaller_with_args() {
        let (program, args) =
            split_command(r#""C:\Program Files\BatteryHub\unins000.exe" /SILENT"#).unwrap();
        assert_eq!(program, r"C:\Program Files\BatteryHub\unins000.exe");
        assert_eq!(args, vec!["/SILENT"]);
    }

    #[test]
    fn splits_unquoted_path_with_spaces() {
        let (program, args) = split_command(r#"C:\Program Files\App\unins000.exe /S"#).unwrap();
        assert_eq!(program, r"C:\Program Files\App\unins000.exe");
        assert_eq!(args, vec!["/S"]);
    }

    #[test]
    fn splits_msi_and_quoted_arguments() {
        let (program, args) = split_command(r#"MsiExec.exe /X{ABC-123}"#).unwrap();
        assert_eq!(program, "MsiExec.exe");
        assert_eq!(args, vec!["/X{ABC-123}"]);

        let (program, args) = split_command(
            r#""C:\WINDOWS\SysWOW64\RunDll32.EXE" "C:\Program Files\X\NVI2.DLL",UninstallPackage Name"#,
        )
        .unwrap();
        assert_eq!(program, r"C:\WINDOWS\SysWOW64\RunDll32.EXE");
        assert_eq!(
            args,
            vec![r"C:\Program Files\X\NVI2.DLL,UninstallPackage", "Name"]
        );
    }

    #[test]
    fn direct_run_reports_exit_code() {
        let ok = run_direct("cmd.exe", &["/C".to_string(), "exit 0".to_string()]);
        assert!(ok.is_ok());

        let err = run_direct("cmd.exe", &["/C".to_string(), "exit 7".to_string()]).unwrap_err();
        assert!(err.contains('7'), "{err}");
    }

    #[test]
    fn spawn_quoted_exe_with_spaces_and_args() {
        // Reproduces the exact registry shape that used to fail through cmd /C:
        // "C:\...\dummy uninstall.exe" /C exit 0
        let dir = std::env::temp_dir().join(format!("tuneforge_unins_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("dummy uninstall.exe");
        std::fs::copy(r"C:\Windows\System32\cmd.exe", &exe).unwrap();

        let app = InstalledApp {
            name: "Dummy".into(),
            version: String::new(),
            publisher: String::new(),
            install_location: None,
            uninstall_string: None,
            quiet_uninstall_string: Some(format!("\"{}\" /C exit 0", exe.display())),
            size_bytes: None,
            install_date: None,
            scope: "HKCU".into(),
        };
        let rx = spawn_uninstall(app).expect("spawn");
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("uninstall result");
        assert!(result.is_ok(), "{result:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explains_inno_code_one_as_running_app() {
        let msg = explain_failure(1, "");
        assert!(msg.contains("запущена"), "{msg}");
    }

    #[test]
    fn expands_environment_variables() {
        std::env::set_var("TUNEFORGE_TEST_VAR", "hello");
        assert_eq!(expand_env("%TUNEFORGE_TEST_VAR%\\x"), "hello\\x");
        assert_eq!(expand_env("%NO_SUCH_VAR_12345%"), "%NO_SUCH_VAR_12345%");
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

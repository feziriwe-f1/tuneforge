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
///
/// Whitespace-only values are treated as absent so a bad registry entry falls
/// back to the normal uninstall string instead of silently disabling removal.
pub fn uninstall_command(app: &InstalledApp) -> Option<String> {
    [
        app.quiet_uninstall_string.as_deref(),
        app.uninstall_string.as_deref(),
    ]
    .into_iter()
    .flatten()
    .find(|s| !s.trim().is_empty())
    .map(str::to_string)
}

/// Whether the command is silent (no wizard) — used for the confirmation text.
pub fn is_silent(app: &InstalledApp) -> bool {
    app.quiet_uninstall_string
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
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

    /// Removes the directory even when an assertion panics.
    struct TempDir(PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn app(quiet: Option<&str>, normal: Option<&str>) -> InstalledApp {
        InstalledApp {
            name: "Test".into(),
            version: String::new(),
            publisher: String::new(),
            install_location: None,
            uninstall_string: normal.map(str::to_string),
            quiet_uninstall_string: quiet.map(str::to_string),
            size_bytes: None,
            install_date: None,
            scope: "HKCU".into(),
        }
    }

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
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let source = std::path::Path::new(&root).join("System32").join("cmd.exe");
        if !source.is_file() {
            return; // nothing safe to spawn with
        }
        let dir = std::env::temp_dir().join(format!("tuneforge_unins_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = TempDir(dir.clone());
        let exe = dir.join("dummy uninstall.exe");
        std::fs::copy(&source, &exe).unwrap();

        let rx = spawn_uninstall(app(Some(&format!("\"{}\" /C exit 0", exe.display())), None))
            .expect("spawn");
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("uninstall result");
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn split_command_rejects_empty_and_unterminated_commands() {
        assert!(split_command("").is_err());
        assert!(split_command("   ").is_err());
        assert!(split_command("\"C:\\unterminated").is_err());
    }

    #[test]
    fn split_command_handles_quoted_program_without_args() {
        let (program, args) = split_command(r#""C:\Program Files\App\unins000.exe""#).unwrap();
        assert_eq!(program, r"C:\Program Files\App\unins000.exe");
        assert!(args.is_empty());
    }

    #[test]
    fn split_command_finds_uppercase_exe_extension() {
        let (program, args) = split_command(r"C:\Apps\Foo\UNINS000.EXE /SILENT").unwrap();
        assert_eq!(program, r"C:\Apps\Foo\UNINS000.EXE");
        assert_eq!(args, vec!["/SILENT"]);
    }

    #[test]
    fn split_command_without_extension_splits_on_whitespace() {
        let (program, args) = split_command("MsiExec.exe /X{ABC-123}").unwrap();
        assert_eq!(program, "MsiExec.exe");
        assert_eq!(args, vec!["/X{ABC-123}"]);
        let (program, args) = split_command("customtool /quiet").unwrap();
        assert_eq!(program, "customtool");
        assert_eq!(args, vec!["/quiet"]);
    }

    #[test]
    fn split_command_expands_environment_variables() {
        std::env::set_var("TUNEFORGE_UNINS_DIR", r"C:\Tools");
        let (program, args) =
            split_command(r#""%TUNEFORGE_UNINS_DIR%\unins.exe" /D=%TUNEFORGE_UNINS_DIR%\out"#)
                .unwrap();
        assert_eq!(program, r"C:\Tools\unins.exe");
        assert_eq!(args, vec![r"/D=C:\Tools\out"]);
    }

    #[test]
    fn windows_argument_parser_handles_quotes_and_backslashes() {
        assert_eq!(parse_args("a b"), vec!["a", "b"]);
        assert_eq!(parse_args(r#"a "b c" d"#), vec!["a", "b c", "d"]);
        assert_eq!(parse_args(r#"a "" b"#), vec!["a", "", "b"]);
        // A single backslash before a quote escapes it (stays literal)…
        assert_eq!(parse_args(r#"\"x\""#), vec!["\"x\""]);
        // …while a doubled backslash leaves a trailing backslash and closes the quote.
        assert_eq!(parse_args(r#""C:\dir\\""#), vec![r"C:\dir\"]);
        assert_eq!(parse_args("   "), Vec::<String>::new());
    }

    #[test]
    fn expand_env_leaves_unknown_and_unclosed_variables_alone() {
        std::env::set_var("TUNEFORGE_A", "1");
        std::env::set_var("TUNEFORGE_B", "2");
        assert_eq!(expand_env("%TUNEFORGE_A%%TUNEFORGE_B%"), "12");
        assert_eq!(expand_env("%TUNEFORGE_A%x"), "1x");
        assert_eq!(expand_env("100%"), "100%");
        assert_eq!(expand_env("%UNCLOSED"), "%UNCLOSED");
        assert_eq!(expand_env("%%"), "%%");
        assert_eq!(expand_env(""), "");
    }

    #[test]
    fn explains_known_msi_and_permission_codes() {
        for code in [5, 740] {
            assert!(explain_failure(code, "").contains("администратора"));
        }
        assert!(explain_failure(1602, "").contains("отменено"));
        assert!(explain_failure(1603, "").contains("1603"));
        assert!(explain_failure(1605, "").contains("уже удалена"));
        assert!(explain_failure(1618, "").contains("другая установка"));

        let detailed = explain_failure(9, "  some detail  ");
        assert!(detailed.starts_with("Код 9:"), "{detailed}");
        assert!(detailed.contains("some detail"));
        // Detail is capped at 200 chars.
        let long = explain_failure(9, &"z".repeat(500));
        assert!(long.chars().count() < 260, "{}", long.chars().count());
    }

    #[test]
    fn last_line_skips_trailing_blank_lines() {
        assert_eq!(last_line("a\r\n\r\n  b  \n\n"), Some("b".into()));
        assert_eq!(last_line("\n \n"), None);
    }

    #[test]
    fn quiet_and_normal_commands_fall_back_correctly() {
        let mut a = app(Some("unins.exe /S"), Some("unins.exe /gui"));
        assert_eq!(uninstall_command(&a).as_deref(), Some("unins.exe /S"));
        assert!(is_silent(&a));

        // Whitespace-only quiet string must not shadow the real command.
        a.quiet_uninstall_string = Some("   ".into());
        assert_eq!(uninstall_command(&a).as_deref(), Some("unins.exe /gui"));
        assert!(!is_silent(&a));

        a.quiet_uninstall_string = Some(String::new());
        a.uninstall_string = Some(String::new());
        assert_eq!(uninstall_command(&a), None);
    }

    #[test]
    fn spawn_uninstall_rejects_apps_without_a_command() {
        assert!(spawn_uninstall(app(None, None)).is_err());
        assert!(spawn_uninstall(app(Some("  "), Some("\t"))).is_err());
    }

    #[test]
    fn spawn_uninstall_reports_a_missing_executable() {
        let rx = spawn_uninstall(app(
            Some(r#""C:\tuneforge-no-such-dir-1234\nope.exe" /S"#),
            None,
        ))
        .expect("spawn");
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("result");
        let err = result.unwrap_err();
        assert!(err.contains("Не удалось запустить"), "{err}");
    }

    #[test]
    fn list_apps_readonly_invariants() {
        // Read-only probe of the three Uninstall roots; no writes.
        let apps = list_apps();
        for a in &apps {
            assert!(!a.name.trim().is_empty());
            assert!(["HKCU", "HKLM", "HKLM (x86)"].contains(&a.scope.as_str()));
            if let Some(loc) = &a.install_location {
                assert!(
                    loc.is_dir(),
                    "install_location must exist: {}",
                    loc.display()
                );
            }
            if let Some(size) = a.size_bytes {
                assert_eq!(size % 1024, 0, "EstimatedSize (KB) must convert to bytes");
            }
        }
        // Sorted case-insensitively by name.
        for pair in apps.windows(2) {
            assert!(pair[0].name.to_lowercase() <= pair[1].name.to_lowercase());
        }
    }

    #[test]
    fn explains_inno_code_one_as_running_app() {
        let msg = explain_failure(1, "");
        assert!(msg.contains("запущена"), "{msg}");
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

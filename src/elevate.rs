//! UAC elevation helpers.
//!
//! Winget upgrades and some uninstallers need administrator rights. Instead of
//! failing with "access denied" we relaunch the exact executable through
//! `ShellExecuteExW(..., "runas")`, wait for it and return the exit code.
//! Windows shows the UAC prompt; if the user declines we surface a clear error.
#![cfg(windows)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Shell-quote one argument for `lpParameters`.
///
/// `lpParameters` is parsed with the `CommandLineToArgvW` rules, where a
/// backslash is literal unless it precedes a quote. Doubling the backslashes
/// that sit before a quote (including the closing one) is therefore required:
/// a path like `C:\Program Files\App\` must become `"C:\Program Files\App\\"`,
/// otherwise the trailing backslash escapes the closing quote and the argument
/// is corrupted. A bare backslash escape (`\"`) would also leave the closing
/// quote escaped, swallowing every following argument.
fn quote_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty() || arg.chars().any(|c| c.is_whitespace() || c == '"');
    if !needs_quotes {
        return arg.to_string();
    }

    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                // 2n+1 backslashes: n literal ones plus the escaped quote.
                out.extend(std::iter::repeat('\\').take(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat('\\').take(backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    // Backslashes before the closing quote must be doubled.
    out.extend(std::iter::repeat('\\').take(backslashes * 2));
    out.push('"');
    out
}

/// Run `exe` elevated and wait for it. Returns the child exit code.
/// `ERROR_CANCELLED` (UAC declined) becomes a readable message.
pub fn run_elevated_wait(exe: &str, args: &[&str]) -> Result<i32, String> {
    let params = args
        .iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ");
    let verb = wide("runas");
    let file = wide(exe);
    let params_w = if params.is_empty() {
        None
    } else {
        Some(wide(&params))
    };

    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params_w.as_ref().map(|p| p.as_ptr()).unwrap_or(ptr::null());
        info.nShow = SW_SHOWNORMAL;

        if ShellExecuteExW(&mut info) == 0 {
            let err = GetLastError();
            return Err(if err == ERROR_CANCELLED {
                "Запрос прав администратора отменён (UAC)".to_string()
            } else {
                format!("Не удалось запустить с правами администратора (код {err})")
            });
        }
        if info.hProcess.is_null() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code as i32)
    }
}

/// Heuristic: does this winget/uninstaller error mean "needs elevation"?
pub fn needs_admin(msg: &str) -> bool {
    let m = msg.to_lowercase();
    [
        "access is denied",
        "отказано в доступе",
        "administrator",
        "администратор",
        "elevation",
        "требуются права",
        "requires elevation",
        "0x80070005",
        "5 : access",
    ]
    .iter()
    .any(|needle| m.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_error_detection() {
        assert!(needs_admin("Access is denied."));
        assert!(needs_admin("требуются права администратора"));
        assert!(needs_admin("0x80070005"));
        assert!(!needs_admin("network timeout"));
    }

    #[test]
    fn quoting() {
        assert_eq!(quote_arg("winget"), "winget");
        assert_eq!(quote_arg("a b"), "\"a b\"");
        assert_eq!(quote_arg(""), "\"\"");
    }

    #[test]
    fn quoting_handles_trailing_backslash_without_escaping_the_close_quote() {
        // Classic CommandLineToArgvW pitfall: a directory argument that ends in
        // a backslash must double it, or it escapes the closing quote.
        assert_eq!(
            quote_arg(r"C:\Program Files\Some App\"),
            r#""C:\Program Files\Some App\\""#
        );
        // A plain path without whitespace stays unquoted.
        assert_eq!(quote_arg(r"C:\Windows\System32"), r"C:\Windows\System32");
    }

    #[test]
    fn quoting_escapes_embedded_quotes_with_backslashes() {
        assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
        // Backslashes directly before a quote are doubled first.
        assert_eq!(quote_arg("a\\\"b"), "\"a\\\\\\\"b\"");
    }

    #[test]
    fn quoting_treats_any_whitespace_as_a_separator() {
        assert_eq!(quote_arg("a\tb"), "\"a\tb\"");
        assert_eq!(quote_arg("a\nb"), "\"a\nb\"");
    }

    /// Parse a command line with the real Windows parser so the quoting rules
    /// are verified against the OS, not against our own expectations.
    #[cfg(windows)]
    fn parse_with_windows(s: &str) -> Vec<String> {
        use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
        use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
        let w = wide(s);
        unsafe {
            let mut argc = 0i32;
            let argv = CommandLineToArgvW(w.as_ptr(), &mut argc);
            assert!(!argv.is_null(), "CommandLineToArgvW failed");
            let mut out = Vec::new();
            for i in 0..argc as isize {
                let p = *argv.offset(i);
                let mut len = 0isize;
                while *p.offset(len) != 0 {
                    len += 1;
                }
                let units = std::slice::from_raw_parts(p, len as usize);
                out.push(String::from_utf16_lossy(units));
            }
            LocalFree(argv as HLOCAL);
            out
        }
    }

    #[test]
    #[cfg(windows)]
    fn quoted_arguments_roundtrip_through_commandlinetoargvw() {
        // argv[0] (the program) is prepended because the first token of a
        // command line is parsed with different quoting rules.
        let cases: &[&[&str]] = &[
            &[
                "powercfg.exe",
                "/setactive",
                "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
            ],
            &[r"C:\Program Files\Some App\", "/S"],
            &["a b", "a\tb", "a\nb", ""],
            &["C:\\dir\\", "x\"y", "trailing\\"],
            &["", " ", "\\", "\\\\", "a\\\\\"b"],
        ];
        for args in cases {
            let line = args
                .iter()
                .map(|a| quote_arg(a))
                .collect::<Vec<_>>()
                .join(" ");
            let parsed = parse_with_windows(&format!("prog.exe {line}"));
            let parsed = &parsed[1..];
            assert_eq!(parsed, *args, "round-trip failed for line {line:?}");
        }
    }

    #[test]
    fn admin_error_detection_is_not_overly_greedy() {
        assert!(!needs_admin(""));
        assert!(!needs_admin("download timed out"));
        assert!(!needs_admin("exit code 1603"));
        assert!(needs_admin("The requested operation requires elevation"));
        assert!(needs_admin("This installer requires administrator rights"));
    }
}

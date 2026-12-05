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
fn quote_arg(arg: &str) -> String {
    if arg.is_empty() || arg.contains(' ') || arg.contains('"') {
        format!("\"{}\"", arg.replace('"', "\\\""))
    } else {
        arg.to_string()
    }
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
    }
}

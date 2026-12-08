//! Privacy cleanup: recent documents, Explorer thumbnails, DNS cache and
//! clipboard. File deletion always goes through the Recycle Bin.

use std::path::{Path, PathBuf};
use std::process::Command;

use walkdir::WalkDir;

const ADVERTISING: &str = r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";
const CONTENT_DELIVERY: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const SUGGESTIONS: &[&str] = &[
    "SubscribedContent-338389Enabled",
    "SystemPaneSuggestionsEnabled",
    "SoftLandingEnabled",
];
const MAX_ERRORS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Recent,
    Thumbs,
    Dns,
    Clipboard,
}

impl Action {
    pub const ALL: [Action; 4] = [
        Action::Recent,
        Action::Thumbs,
        Action::Dns,
        Action::Clipboard,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Action::Recent => "Недавние документы",
            Action::Thumbs => "Эскизы проводника",
            Action::Dns => "Кэш DNS",
            Action::Clipboard => "Буфер обмена",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Action::Recent => "Список недавних файлов и папок в проводнике",
            Action::Thumbs => "Кэш миниатюр изображений и видео",
            Action::Dns => "Сброс соответствий доменов и IP-адресов",
            Action::Clipboard => "Скопированный текст, картинки и файлы",
        }
    }
}

#[derive(Default, Clone)]
pub struct Scan {
    pub recent_files: u64,
    pub recent_bytes: u64,
    pub thumb_files: u64,
    pub thumb_bytes: u64,
}

impl Scan {
    pub fn file_count(&self) -> u64 {
        self.recent_files + self.thumb_files
    }
    pub fn bytes(&self) -> u64 {
        self.recent_bytes + self.thumb_bytes
    }
}

#[derive(Default, Clone)]
pub struct Report {
    pub deleted_files: u64,
    pub freed_bytes: u64,
    pub errors: u64,
    pub notes: Vec<String>,
    pub error_sample: Vec<String>,
}

fn local_appdata() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::data_local_dir)
}

fn roaming_appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::data_dir)
}

fn recent_dir() -> Option<PathBuf> {
    Some(
        roaming_appdata()?
            .join("Microsoft")
            .join("Windows")
            .join("Recent"),
    )
}

fn explorer_dir() -> Option<PathBuf> {
    Some(
        local_appdata()?
            .join("Microsoft")
            .join("Windows")
            .join("Explorer"),
    )
}

fn is_thumbcache(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("thumbcache_") && n.ends_with(".db"))
}

/// Count recent items and thumbnail-cache files without touching them.
pub fn scan() -> Scan {
    let mut out = Scan::default();
    if let Some(dir) = recent_dir() {
        for entry in WalkDir::new(&dir)
            .max_depth(1)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() {
                if let Ok(md) = entry.metadata() {
                    out.recent_files += 1;
                    out.recent_bytes = out.recent_bytes.saturating_add(md.len());
                }
            }
        }
    }
    if let Some(dir) = explorer_dir() {
        for entry in WalkDir::new(&dir)
            .max_depth(1)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() && is_thumbcache(entry.path()) {
                if let Ok(md) = entry.metadata() {
                    out.thumb_files += 1;
                    out.thumb_bytes = out.thumb_bytes.saturating_add(md.len());
                }
            }
        }
    }
    out
}

fn trash_dir(root: Option<PathBuf>, accept: impl Fn(&Path) -> bool, rep: &mut Report) {
    let Some(root) = root else { return };
    for entry in WalkDir::new(root)
        .max_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() || !accept(entry.path()) {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        match trash::delete(entry.path()) {
            Ok(()) => {
                rep.deleted_files += 1;
                rep.freed_bytes = rep.freed_bytes.saturating_add(len);
            }
            Err(e) => {
                rep.errors += 1;
                if rep.error_sample.len() < MAX_ERRORS {
                    rep.error_sample
                        .push(format!("{}: {}", entry.path().display(), e));
                }
            }
        }
    }
}

/// Run selected privacy actions. Each file is moved to the Recycle Bin.
pub fn clean(actions: &[Action]) -> Report {
    let mut rep = Report::default();
    for action in actions {
        match action {
            Action::Recent => trash_dir(recent_dir(), |_| true, &mut rep),
            Action::Thumbs => trash_dir(explorer_dir(), is_thumbcache, &mut rep),
            Action::Dns => match flush_dns() {
                Ok(()) => rep.notes.push("кэш DNS сброшен".into()),
                Err(e) => {
                    rep.errors += 1;
                    rep.notes.push(format!("DNS: {e}"));
                }
            },
            Action::Clipboard => match clear_clipboard() {
                Ok(()) => rep.notes.push("буфер обмена очищен".into()),
                Err(e) => {
                    rep.errors += 1;
                    rep.notes.push(format!("Буфер: {e}"));
                }
            },
        }
    }
    rep
}

fn hidden(mut command: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn flush_dns() -> Result<(), String> {
    let out = hidden(Command::new("ipconfig"))
        .arg("/flushdns")
        .output()
        .map_err(|e| format!("не удалось запустить ipconfig: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    // Windows 11 requires elevation for the DNS cache; retry through UAC.
    let exe = std::env::var("SystemRoot")
        .map(|root| format!(r"{root}\System32\ipconfig.exe"))
        .unwrap_or_else(|_| "ipconfig.exe".to_string());
    match crate::elevate::run_elevated_wait(&exe, &["/flushdns"]) {
        Ok(0) => Ok(()),
        Ok(code) => Err(format!("ipconfig вернул код {code}")),
        Err(e) => Err(e),
    }
}

fn clear_clipboard() -> Result<(), String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
    for _ in 0..6 {
        // SAFETY: no window handle is required to own the clipboard.
        let opened = unsafe { OpenClipboard(std::ptr::null_mut()) };
        if opened != 0 {
            // SAFETY: clipboard is open and owned by this thread.
            let emptied = unsafe { EmptyClipboard() };
            // SAFETY: matching close for the successful OpenClipboard.
            unsafe { CloseClipboard() };
            return if emptied != 0 {
                Ok(())
            } else {
                Err("Windows не разрешила очистить буфер".into())
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    Err("буфер обмена занят другой программой".into())
}

fn read_dword(path: &str, field: &str) -> Option<u32> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?
        .get_value::<u32, _>(field)
        .ok()
}

fn write_dword(path: &str, field: &str, value: u32) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(path)
        .map_err(|e| format!("реестр: {e}"))?
        .0
        .set_value(field, &value)
        .map_err(|e| format!("реестр: {e}"))
}

/// Advertising ID is on by default; explicit 0 means disabled.
pub fn ads_disabled() -> bool {
    read_dword(ADVERTISING, "Enabled") == Some(0)
}

pub fn set_ads_disabled(off: bool) -> Result<(), String> {
    write_dword(ADVERTISING, "Enabled", u32::from(!off))
}

/// Start-menu suggestions/ads are on by default; all three values must be 0.
pub fn suggestions_disabled() -> bool {
    SUGGESTIONS
        .iter()
        .all(|name| read_dword(CONTENT_DELIVERY, name) == Some(0))
}

pub fn set_suggestions_disabled(off: bool) -> Result<(), String> {
    for name in SUGGESTIONS {
        write_dword(CONTENT_DELIVERY, name, u32::from(!off))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_actions_are_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for a in Action::ALL {
            assert!(seen.insert(a));
            assert!(!a.title().is_empty());
        }
        assert_eq!(seen.len(), 4);
    }

    #[test]
    fn thumbcache_filter_is_strict() {
        assert!(is_thumbcache(Path::new(
            r"C:\Users\x\AppData\Local\Microsoft\Windows\Explorer\thumbcache_256.db"
        )));
        assert!(!is_thumbcache(Path::new(
            r"C:\Users\x\AppData\Local\Microsoft\Windows\Explorer\iconcache_256.db"
        )));
        assert!(!is_thumbcache(Path::new("thumbcache_256.txt")));
    }

    #[test]
    fn trashes_files_in_a_directory() {
        let dir = std::env::temp_dir().join("tuneforge-privacy-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("recent.lnk");
        std::fs::write(&file, b"test").expect("write");
        let mut rep = Report::default();
        trash_dir(Some(dir.clone()), |_| true, &mut rep);
        assert_eq!(rep.deleted_files, 1);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

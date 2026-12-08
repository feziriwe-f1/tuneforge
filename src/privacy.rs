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

/// Recent documents are represented by `.lnk` shortcuts. Never recycle other
/// files that may live in `%APPDATA%\Microsoft\Windows\Recent` (desktop.ini,
/// shell metadata, or a user file someone saved there by accident).
fn is_recent_shortcut(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// Count recent items and thumbnail-cache files without touching them.
pub fn scan() -> Scan {
    scan_dirs(recent_dir(), explorer_dir())
}

fn scan_dirs(recent: Option<PathBuf>, explorer: Option<PathBuf>) -> Scan {
    let mut out = Scan::default();
    if let Some(dir) = recent {
        for entry in WalkDir::new(&dir)
            .max_depth(1)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() && is_recent_shortcut(entry.path()) {
                if let Ok(md) = entry.metadata() {
                    out.recent_files += 1;
                    out.recent_bytes = out.recent_bytes.saturating_add(md.len());
                }
            }
        }
    }
    if let Some(dir) = explorer {
        for entry in WalkDir::new(&dir)
            .max_depth(1)
            .follow_links(false)
            .follow_root_links(false)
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
        .follow_root_links(false)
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

fn trash_recent(recent: Option<PathBuf>, rep: &mut Report) {
    // Only shortcuts: the Recent folder may also hold desktop.ini or user files.
    trash_dir(recent, is_recent_shortcut, rep);
}

fn trash_thumbs(explorer: Option<PathBuf>, rep: &mut Report) {
    trash_dir(explorer, is_thumbcache, rep);
}

/// Run selected privacy actions. Each file is moved to the Recycle Bin.
pub fn clean(actions: &[Action]) -> Report {
    clean_with_dirs(actions, recent_dir(), explorer_dir())
}

/// Same as [`clean`], with explicit directories so the file scope can be
/// verified on disposable fixtures.
fn clean_with_dirs(
    actions: &[Action],
    recent: Option<PathBuf>,
    explorer: Option<PathBuf>,
) -> Report {
    let mut rep = Report::default();
    for action in actions {
        match action {
            Action::Recent => trash_recent(recent.clone(), &mut rep),
            Action::Thumbs => trash_thumbs(explorer.clone(), &mut rep),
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
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tuneforge_privacy_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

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
        let dir = temp_dir("trash");
        let file = dir.join("recent.lnk");
        std::fs::write(&file, b"test").expect("write");
        let mut rep = Report::default();
        trash_dir(Some(dir.clone()), |_| true, &mut rep);
        assert_eq!(rep.deleted_files, 1);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_cleanup_keeps_non_shortcuts() {
        let dir = temp_dir("recent_scope");
        let link = dir.join("report.lnk");
        let notes = dir.join("notes.txt");
        let ini = dir.join("desktop.ini");
        let url = dir.join("internet.url");
        std::fs::write(&link, b"shortcut").unwrap();
        std::fs::write(&notes, b"user data").unwrap();
        std::fs::write(&ini, b"[.ShellClassInfo]").unwrap();
        std::fs::write(&url, b"[InternetShortcut]").unwrap();

        let before = scan_dirs(Some(dir.clone()), None);
        assert_eq!(before.recent_files, 1, "only .lnk counts as recent");
        assert_eq!(before.recent_bytes, 8);

        let mut rep = Report::default();
        trash_recent(Some(dir.clone()), &mut rep);

        assert!(!link.exists(), "shortcut should be recycled");
        assert!(notes.exists(), "non-shortcut must not be recycled");
        assert!(
            ini.exists(),
            "desktop.ini must not be recycled from the Recent folder"
        );
        assert!(url.exists(), ".url is not a Recent shortcut");
        assert_eq!(rep.deleted_files, 1);
        let after = scan_dirs(Some(dir.clone()), None);
        assert_eq!(after.recent_files, 0, "scan count must match cleanup scope");

        // The production dispatch path must use the same scope: a second
        // shortcut added afterwards is recycled, the non-shortcuts stay.
        let second = dir.join("second.lnk");
        std::fs::write(&second, b"another").unwrap();
        let rep = clean_with_dirs(&[Action::Recent], Some(dir.clone()), None);
        assert_eq!(rep.deleted_files, 1);
        assert!(!second.exists());
        assert!(notes.exists());
        assert!(ini.exists());
        assert!(url.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_predicate_is_strict_about_extension() {
        assert!(is_recent_shortcut(Path::new("report.lnk")));
        assert!(is_recent_shortcut(Path::new("REPORT.LNK")));
        assert!(is_recent_shortcut(Path::new(
            r"C:\Users\x\AppData\Roaming\Microsoft\Windows\Recent\a.lnk"
        )));
        for path in [
            "notes.txt",
            "desktop.ini",
            "report.lnk.txt",
            "report",
            "report.lnk.bak",
            "shortcut.url",
        ] {
            assert!(!is_recent_shortcut(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn thumb_cleanup_trashes_only_thumbcache_files() {
        let dir = temp_dir("thumbs");
        let thumb = dir.join("thumbcache_256.db");
        let icon = dir.join("iconcache_256.db");
        let notes = dir.join("notes.txt");
        std::fs::write(&thumb, vec![0u8; 10]).unwrap();
        std::fs::write(&icon, vec![0u8; 20]).unwrap();
        std::fs::write(&notes, vec![0u8; 30]).unwrap();

        let scan = scan_dirs(None, Some(dir.clone()));
        assert_eq!(scan.thumb_files, 1);
        assert_eq!(scan.thumb_bytes, 10);

        let mut rep = Report::default();
        trash_thumbs(Some(dir.clone()), &mut rep);
        assert_eq!(rep.deleted_files, 1);

        let notes2 = dir.join("after-clean.txt");
        std::fs::write(&notes2, b"x").unwrap();
        let rep = clean_with_dirs(&[Action::Thumbs], None, Some(dir.clone()));
        assert_eq!(rep.deleted_files, 0, "only thumbcache files are in scope");
        assert!(notes2.exists());
        assert!(!thumb.exists());
        assert!(icon.exists(), "icon cache is out of scope");
        assert!(notes.exists(), "unrelated file is out of scope");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn linked_recent_root_is_not_traversed() {
        let root = temp_dir("linked_root");
        let outside = temp_dir("linked_root_outside");
        let shortcut = outside.join("secret.lnk");
        std::fs::write(&shortcut, b"do not touch").unwrap();
        let link = root.join("Recent");
        if std::os::windows::fs::symlink_dir(&outside, &link).is_err() {
            eprintln!("symlink creation unavailable; skipping linked-root assertion");
            let _ = std::fs::remove_dir_all(&root);
            let _ = std::fs::remove_dir_all(&outside);
            return;
        }

        let scan = scan_dirs(Some(link.clone()), None);
        assert_eq!(scan.recent_files, 0, "scan must not follow the linked root");
        let rep = clean_with_dirs(&[Action::Recent], Some(link), None);
        assert_eq!(
            rep.deleted_files, 0,
            "clean must not follow the linked root"
        );
        assert!(
            shortcut.exists(),
            "shortcut behind the link must be untouched"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }
}

//! Disk cleanup engine: categories of known-safe junk + scan + delete to Recycle Bin.
//!
//! CONTRACT (do not change signatures — UI depends on them):
//!   pub fn categories() -> Vec<Category>
//!   pub fn scan_category(cat: &Category, cancel: &AtomicBool) -> ScanResult
//!   pub fn clean_category(cat: &Category) -> CleanReport
//! Everything is moved to the Recycle Bin via `trash::delete` — never `fs::remove_file`.
//! Occupied files (browser caches, running installers) simply count as errors.

use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use walkdir::WalkDir;

/// Installers older than this are considered stale.
const OLD_INSTALLER_AGE_SECS: u64 = 30 * 24 * 60 * 60;
/// How many error strings a single CleanReport keeps for the UI.
const MAX_ERROR_SAMPLES: usize = 6;
/// Cancel is polled every N visited entries during a scan.
const CANCEL_EVERY: u64 = 500;

#[derive(Clone)]
pub struct Category {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub paths: Vec<PathBuf>,
    pub requires_admin: bool,
    pub default_on: bool,
}

#[derive(Default, Clone)]
pub struct ScanResult {
    pub bytes: u64,
    pub files: u64,
}

#[derive(Default, Clone)]
pub struct CleanReport {
    pub deleted_files: u64,
    pub freed_bytes: u64,
    pub errors: u64,
    pub error_sample: Vec<String>,
}

// ---------------------------------------------------------------- helpers

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn push_dir(paths: &mut Vec<PathBuf>, p: PathBuf) {
    // Refuse `..`/`.` segments: they make the root text and the directory it
    // really points at disagree, which is exactly how a "temp" path could
    // resolve to a profile root. Also refuse linked roots; WalkDir does not
    // descend into them, so adding one only creates misleading categories.
    if p.components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return;
    }
    if let Ok(md) = fs::symlink_metadata(&p) {
        if md.is_dir() && !md.file_type().is_symlink() {
            paths.push(p);
        }
    }
}

/// `%TEMP%` and `%WINDIR%` can be overridden. Only accept a dedicated,
/// temp-like directory: a broken environment must not turn "clean temp" into
/// "recycle the user profile". Skipping an unusual custom temp folder is a
/// safe false negative; deleting a profile is not.
fn is_safe_temp_root(p: &Path) -> bool {
    if !p.is_absolute() {
        return false;
    }
    let mut names: Vec<String> = Vec::new();
    for component in p.components() {
        match component {
            Component::Normal(name) => names.push(name.to_string_lossy().to_ascii_lowercase()),
            Component::Prefix(_) | Component::RootDir => {}
            // `..`/`.` make the checked path differ from the resolved path.
            _ => return false,
        }
    }
    let Some(last) = names.last() else {
        return false;
    };
    let temp_named = |s: &str| s == "temp" || s == "tmp";
    if names.len() == 1 {
        return temp_named(last);
    }
    // C:\Users\<name> is a profile root even if the account is called "Temp".
    if names.len() == 2 && names[0] == "users" {
        return false;
    }
    if temp_named(last) {
        return true;
    }
    // Per-session temp dirs can be nested below a temp component (…\Temp\2).
    names.iter().any(|n| temp_named(n))
}

/// WalkDir always follows the root path, even with `follow_links(false)`.
/// Refuse a root that is itself a link or not a real directory so a category
/// can never escape into the link target.
fn usable_root(root: &Path) -> bool {
    matches!(
        fs::symlink_metadata(root),
        Ok(md) if md.is_dir() && !md.file_type().is_symlink()
    )
}

/// Existing cache subdirectories of a Chromium profile (`Default`).
fn chromium_caches(profile: PathBuf) -> Vec<PathBuf> {
    ["Cache", "Code Cache", "GPUCache"]
        .iter()
        .map(|sub| profile.join(sub))
        .filter(|p| p.is_dir())
        .collect()
}

// ---------------------------------------------------------------- filters

#[derive(Clone, Copy)]
enum Filter {
    All,
    Thumbcache,
    OldInstallers,
}

impl Filter {
    fn accepts(self, path: &Path, md: &Metadata) -> bool {
        match self {
            Filter::All => true,
            Filter::Thumbcache => path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("thumbcache_") && n.ends_with(".db")),
            Filter::OldInstallers => {
                let installer = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("msi")
                });
                if !installer {
                    return false;
                }
                md.modified()
                    .ok()
                    .and_then(|t| SystemTime::now().duration_since(t).ok())
                    .is_some_and(|age| age.as_secs() > OLD_INSTALLER_AGE_SECS)
            }
        }
    }
}

fn filter_for(id: &str) -> Filter {
    match id {
        "thumb_cache" => Filter::Thumbcache,
        "old_installers" => Filter::OldInstallers,
        _ => Filter::All,
    }
}

// ---------------------------------------------------------------- categories

/// Category list shown in the UI (ids must stay stable).
pub fn categories() -> Vec<Category> {
    let local = env_path("LOCALAPPDATA");
    let win = env_path("WINDIR").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

    let mut user_temp = Vec::new();
    if let Some(t) = env_path("TEMP") {
        if is_safe_temp_root(&t) {
            push_dir(&mut user_temp, t);
        }
    }

    let mut windows_temp = Vec::new();
    let win_temp = win.join("Temp");
    if is_safe_temp_root(&win_temp) {
        push_dir(&mut windows_temp, win_temp);
    }

    let mut thumbs = Vec::new();
    if let Some(la) = &local {
        push_dir(
            &mut thumbs,
            la.join("Microsoft").join("Windows").join("Explorer"),
        );
    }

    let mut d3d = Vec::new();
    if let Some(la) = &local {
        push_dir(&mut d3d, la.join("D3DSCache"));
    }

    let chrome = local
        .as_ref()
        .map(|la| {
            chromium_caches(
                la.join("Google")
                    .join("Chrome")
                    .join("User Data")
                    .join("Default"),
            )
        })
        .unwrap_or_default();

    let edge = local
        .as_ref()
        .map(|la| {
            chromium_caches(
                la.join("Microsoft")
                    .join("Edge")
                    .join("User Data")
                    .join("Default"),
            )
        })
        .unwrap_or_default();

    let mut dumps = Vec::new();
    if let Some(la) = &local {
        push_dir(&mut dumps, la.join("CrashDumps"));
    }

    let mut updates = Vec::new();
    push_dir(
        &mut updates,
        win.join("SoftwareDistribution").join("Download"),
    );

    let mut installers = Vec::new();
    if let Some(home) = env_path("USERPROFILE").or_else(dirs::home_dir) {
        push_dir(&mut installers, home.join("Downloads"));
    }

    vec![
        Category {
            id: "user_temp",
            title: "Временные файлы",
            desc: "Кэши, логи и временные данные программ в папке %TEMP%.",
            paths: user_temp,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "windows_temp",
            title: "Temp Windows",
            desc: "Системная папка временных файлов; часть может быть занята службами.",
            paths: windows_temp,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "thumb_cache",
            title: "Кэш миниатюр",
            desc: "Эскизы изображений и видео, которые проводник создаёт заново.",
            paths: thumbs,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "d3d_cache",
            title: "Кэш шейдеров DirectX",
            desc: "Скомпилированные шейдеры; игры пересоздадут их при запуске.",
            paths: d3d,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "chrome_cache",
            title: "Кэш Chrome",
            desc: "Веб-кэш, кэш скриптов и GPU-кэш Google Chrome.",
            paths: chrome,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "edge_cache",
            title: "Кэш Edge",
            desc: "Веб-кэш, кэш скриптов и GPU-кэш Microsoft Edge.",
            paths: edge,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "crash_dumps",
            title: "Дампы сбоев",
            desc: "Дампы упавших приложений, сохранённые для диагностики.",
            paths: dumps,
            requires_admin: false,
            default_on: true,
        },
        Category {
            id: "windows_update",
            title: "Кэш обновлений Windows",
            desc: "Загруженные пакеты обновлений; нужны права администратора.",
            paths: updates,
            requires_admin: true,
            default_on: false,
        },
        Category {
            id: "old_installers",
            title: "Старые установщики",
            desc: "Файлы .exe и .msi в «Загрузках» старше 30 дней.",
            paths: installers,
            requires_admin: false,
            default_on: false,
        },
    ]
}

// ---------------------------------------------------------------- scan

pub fn scan_category(cat: &Category, cancel: &AtomicBool) -> ScanResult {
    let filter = filter_for(cat.id);
    let mut out = ScanResult::default();
    let mut visited: u64 = 0;

    if cancel.load(Ordering::Relaxed) {
        return out;
    }

    'roots: for root in &cat.paths {
        if !usable_root(root) {
            continue;
        }
        for entry in WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            visited += 1;
            if visited % CANCEL_EVERY == 0 && cancel.load(Ordering::Relaxed) {
                break 'roots;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(md) = entry.metadata() else { continue };
            if !filter.accepts(entry.path(), &md) {
                continue;
            }
            out.bytes = out.bytes.saturating_add(md.len());
            out.files += 1;
        }
    }

    out
}

// ---------------------------------------------------------------- clean

pub fn clean_category(cat: &Category) -> CleanReport {
    let filter = filter_for(cat.id);
    let mut rep = CleanReport::default();

    for root in &cat.paths {
        if !usable_root(root) {
            continue;
        }
        for entry in WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let md = match entry.metadata() {
                Ok(md) => md,
                Err(e) => {
                    rep.errors += 1;
                    push_error(&mut rep, path, &e);
                    continue;
                }
            };
            if !filter.accepts(path, &md) {
                continue;
            }
            let len = md.len();
            match trash::delete(path) {
                Ok(()) => {
                    rep.deleted_files += 1;
                    rep.freed_bytes = rep.freed_bytes.saturating_add(len);
                }
                Err(e) => {
                    rep.errors += 1;
                    push_error(&mut rep, path, &e);
                }
            }
        }
    }

    rep
}

fn push_error(rep: &mut CleanReport, path: &Path, err: &dyn std::fmt::Display) {
    if rep.error_sample.len() < MAX_ERROR_SAMPLES {
        rep.error_sample
            .push(format!("{}: {}", path.display(), err));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;

    fn temp_root(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tuneforge_cleaner_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(path: &Path, size: usize) {
        fs::write(path, vec![0u8; size]).unwrap();
    }

    fn category(id: &'static str, root: &Path) -> Category {
        Category {
            id,
            title: "test",
            desc: "test",
            paths: vec![root.to_path_buf()],
            requires_admin: false,
            default_on: false,
        }
    }

    fn set_old_mtime(path: &Path) {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        let old = SystemTime::now()
            .checked_sub(Duration::from_secs(OLD_INSTALLER_AGE_SECS + 3_600))
            .unwrap();
        file.set_times(fs::FileTimes::new().set_modified(old))
            .unwrap();
    }

    #[test]
    fn scan_counts_then_clean_trashes_only_source_files() {
        let root = temp_root("scan_clean");
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        write_file(&root.join("a.bin"), 1024);
        write_file(&root.join("b.bin"), 2048);
        write_file(&sub.join("c.bin"), 512);

        let cat = category("user_temp", &root);
        let cancel = AtomicBool::new(false);
        let scan = scan_category(&cat, &cancel);
        assert_eq!(scan.files, 3);
        assert_eq!(scan.bytes, 1024 + 2048 + 512);

        let rep = clean_category(&cat);
        assert_eq!(rep.deleted_files, 3, "errors: {:?}", rep.error_sample);
        assert_eq!(rep.freed_bytes, 1024 + 2048 + 512);
        assert_eq!(rep.errors, 0);
        assert!(!root.join("a.bin").exists());
        assert!(!root.join("b.bin").exists());
        assert!(!sub.join("c.bin").exists());
        // Only files are recycled; the directory skeleton is left alone.
        assert!(root.is_dir());
        assert!(sub.is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cancelled_scan_returns_empty_without_touching_files() {
        let root = temp_root("cancel");
        write_file(&root.join("keep.bin"), 64);
        let cat = category("user_temp", &root);
        let cancel = AtomicBool::new(true);

        let scan = scan_category(&cat, &cancel);
        assert_eq!(scan.files, 0);
        assert_eq!(scan.bytes, 0);
        assert!(root.join("keep.bin").exists(), "scan must be read-only");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn thumb_cache_filter_never_deletes_other_caches() {
        let root = temp_root("thumbs");
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        write_file(&root.join("thumbcache_256.db"), 10);
        write_file(&root.join("iconcache_256.db"), 20);
        write_file(&root.join("thumbcache_256.txt"), 30);
        write_file(&sub.join("thumbcache_32.db"), 40);

        let cat = category("thumb_cache", &root);
        let cancel = AtomicBool::new(false);
        let scan = scan_category(&cat, &cancel);
        assert_eq!(scan.files, 2);
        assert_eq!(scan.bytes, 50);

        let rep = clean_category(&cat);
        assert_eq!(rep.deleted_files, 2, "errors: {:?}", rep.error_sample);
        assert!(!root.join("thumbcache_256.db").exists());
        assert!(!sub.join("thumbcache_32.db").exists());
        assert!(root.join("iconcache_256.db").exists());
        assert!(root.join("thumbcache_256.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn old_installers_need_both_age_and_installer_extension() {
        let root = temp_root("installers");
        let old_exe = root.join("setup.exe");
        let old_msi = root.join("package.msi");
        let old_upper = root.join("GAME.EXE");
        let old_txt = root.join("notes.txt");
        let new_exe = root.join("fresh.exe");
        for path in [&old_exe, &old_msi, &old_upper, &old_txt] {
            write_file(path, 100);
            set_old_mtime(path);
        }
        write_file(&new_exe, 100);

        let cat = category("old_installers", &root);
        let cancel = AtomicBool::new(false);
        let scan = scan_category(&cat, &cancel);
        assert_eq!(scan.files, 3, "only old .exe/.msi may match");
        assert_eq!(scan.bytes, 300);

        let rep = clean_category(&cat);
        assert_eq!(rep.deleted_files, 3, "errors: {:?}", rep.error_sample);
        assert!(!old_exe.exists());
        assert!(!old_msi.exists());
        assert!(!old_upper.exists());
        assert!(old_txt.exists(), "non-installer must never be recycled");
        assert!(new_exe.exists(), "fresh installer must never be recycled");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn push_dir_rejects_ambiguous_or_linked_roots() {
        let root = temp_root("push");
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();

        let mut roots = Vec::new();
        push_dir(&mut roots, root.join("sub").join(".."));
        assert!(roots.is_empty(), "`..` must be rejected");
        push_dir(&mut roots, root.clone());
        assert_eq!(roots, vec![root.clone()], "plain directory is accepted");
        push_dir(&mut roots, root.join("missing"));
        assert_eq!(roots.len(), 1);
        write_file(&root.join("plain.txt"), 1);
        push_dir(&mut roots, root.join("plain.txt"));
        assert_eq!(roots.len(), 1, "files are not roots");

        #[cfg(windows)]
        {
            let link = root.join("linked");
            if std::os::windows::fs::symlink_dir(&sub, &link).is_ok() {
                push_dir(&mut roots, link);
                assert_eq!(roots.len(), 1, "linked roots must be refused");
            }
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn symlinked_category_root_is_never_walked() {
        let root = temp_root("symlink_root");
        let outside = temp_root("symlink_root_outside");
        write_file(&outside.join("secret.bin"), 64);
        let link = root.join("cache");
        if std::os::windows::fs::symlink_dir(&outside, &link).is_err() {
            eprintln!("symlink creation unavailable; skipping linked-root assertion");
            let _ = fs::remove_dir_all(&root);
            let _ = fs::remove_dir_all(&outside);
            return;
        }
        let cat = category("user_temp", &link);
        let scan = scan_category(&cat, &AtomicBool::new(false));
        assert_eq!(scan.files, 0, "scan must not traverse a linked root");
        let rep = clean_category(&cat);
        assert_eq!(
            rep.deleted_files, 0,
            "clean must not traverse a linked root"
        );
        assert!(
            outside.join("secret.bin").exists(),
            "data behind the link must be untouched"
        );
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[cfg(windows)]
    #[test]
    fn temp_root_guard_accepts_only_dedicated_temp_dirs() {
        let safe = [
            r"C:\Users\me\AppData\Local\Temp",
            r"C:\Windows\Temp",
            r"C:\Temp",
            r"D:\Temp",
            r"C:\Users\me\AppData\Local\Temp\2",
        ];
        for path in safe {
            assert!(is_safe_temp_root(Path::new(path)), "should accept {path}");
        }

        let unsafe_paths = [
            r"C:\",
            r"C:\Windows",
            r"C:\Users",
            r"C:\Users\me",
            r"C:\Users\Temp",
            r"C:\Users\me\Documents",
            r"C:\Users\me\AppData\Local",
            r"C:\Users\me\AppData\Local\TempBackup",
            r"C:\Users\me\AppData\Local\Temp\..\..",
            "Temp",
        ];
        for path in unsafe_paths {
            assert!(!is_safe_temp_root(Path::new(path)), "must reject {path}");
        }
    }

    #[test]
    fn category_temp_roots_always_pass_the_guard() {
        // Invariant, no deletion: every temp root exposed by categories() is
        // one the guard would accept.
        for cat in categories() {
            if cat.id == "user_temp" || cat.id == "windows_temp" {
                for path in &cat.paths {
                    assert!(
                        is_safe_temp_root(path),
                        "{} exposed unsafe root {}",
                        cat.id,
                        path.display()
                    );
                }
            }
        }
    }
}

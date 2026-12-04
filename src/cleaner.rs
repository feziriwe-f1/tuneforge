//! Disk cleanup engine: categories of known-safe junk + scan + delete to Recycle Bin.
//!
//! CONTRACT (do not change signatures — UI depends on them):
//!   pub fn categories() -> Vec<Category>
//!   pub fn scan_category(cat: &Category, cancel: &AtomicBool) -> ScanResult
//!   pub fn clean_category(cat: &Category) -> CleanReport
//! Everything is moved to the Recycle Bin via `trash::delete` — never `fs::remove_file`.
//! Occupied files (browser caches, running installers) simply count as errors.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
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
    if p.is_dir() {
        paths.push(p);
    }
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
        push_dir(&mut user_temp, t);
    }

    let mut windows_temp = Vec::new();
    push_dir(&mut windows_temp, win.join("Temp"));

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
        for entry in WalkDir::new(root)
            .follow_links(false)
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
        for entry in WalkDir::new(root)
            .follow_links(false)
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

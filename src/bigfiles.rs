//! Big-file discovery and duplicate finder.
//!
//! CONTRACT (do not change signatures — UI depends on them):
//!   pub fn scan_big_files(roots: &[PathBuf], min_size: u64, cancel: &AtomicBool,
//!                         progress: &(dyn Fn(u64) + Sync)) -> Vec<BigFile>
//!   pub fn find_duplicates(roots: &[PathBuf], min_size: u64, cancel: &AtomicBool,
//!                          progress: &(dyn Fn(u64) + Sync)) -> Vec<DupGroup>
//!   pub fn reveal_in_explorer(path: &Path)
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use walkdir::{DirEntry, WalkDir};

/// At most this many entries are returned to the UI.
const MAX_RESULTS: usize = 300;
/// Hashes are computed by streaming the file in 1 MiB chunks.
const HASH_CHUNK: usize = 1024 * 1024;

#[derive(Clone)]
pub struct BigFile {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Clone)]
pub struct DupGroup {
    pub size: u64,
    pub paths: Vec<PathBuf>,
}

/// Directory names that are never worth scanning for big files/duplicates.
/// Compared ASCII-case-insensitively (Windows paths are case-insensitive).
const SKIP_DIR_NAMES: &[&str] = &[
    "appdata",
    "windows",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "node_modules",
    "target",
    ".git",
];

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    let s = s.as_bytes();
    let prefix = prefix.as_bytes();
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// `OneDrive` and its variants (`OneDrive - Contoso`, ...). Skipping these
/// keeps the scan away from cloud placeholders that would be hydrated on read.
fn is_onedrive(name: &str) -> bool {
    starts_with_ignore_ascii_case(name, "onedrive")
}

fn should_skip_dir(name: &str) -> bool {
    is_onedrive(name) || SKIP_DIR_NAMES.iter().any(|s| name.eq_ignore_ascii_case(s))
}

/// WalkDir predicate: prune known-heavy directories, never follow links.
fn keep_entry(entry: &DirEntry) -> bool {
    if entry.file_type().is_dir() {
        return !should_skip_dir(&entry.file_name().to_string_lossy());
    }
    true
}

/// Walk every root and hand each regular file to `visit` with its size.
///
/// Returns `false` if the visit was interrupted by cancellation, `true`
/// otherwise. Symlinks are never followed; unreadable entries are skipped.
fn walk_files(
    roots: &[PathBuf],
    cancel: &AtomicBool,
    mut visit: impl FnMut(&Path, u64) -> bool,
) -> bool {
    for root in roots {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let walker = WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(keep_entry);

        for next in walker {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            let entry = match next {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            let file_type = entry.file_type();
            if file_type.is_symlink() || !file_type.is_file() {
                continue;
            }
            let size = match entry.metadata() {
                Ok(meta) => meta.len(),
                Err(_) => continue,
            };
            if !visit(entry.path(), size) {
                return false;
            }
        }
    }
    true
}

/// Hash a file with BLAKE3, streaming in 1 MiB chunks.
///
/// `total` is advanced by every chunk read and `progress` receives the new
/// cumulative total (matching the counter semantics used by `scan_big_files`).
/// Returns `None` on I/O errors or if cancellation was requested (the caller
/// distinguishes via `cancel`).
fn hash_file(
    path: &Path,
    buf: &mut [u8],
    cancel: &AtomicBool,
    total: &mut u64,
    progress: &(dyn Fn(u64) + Sync),
) -> Option<blake3::Hash> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        match file.read(buf) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                *total = total.saturating_add(n as u64);
                progress(*total);
            }
            Err(ref err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(hasher.finalize())
}

/// Reclaimable bytes: every extra copy beyond the first.
fn dup_score(group: &DupGroup) -> u128 {
    (group.size as u128) * (group.paths.len().saturating_sub(1) as u128)
}

pub fn scan_big_files(
    roots: &[PathBuf],
    min_size: u64,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64) + Sync),
) -> Vec<BigFile> {
    let mut files: Vec<BigFile> = Vec::new();
    let mut seen: u64 = 0;

    walk_files(roots, cancel, |path, size| {
        seen = seen.saturating_add(size);
        progress(seen);
        if size >= min_size {
            files.push(BigFile {
                path: path.to_path_buf(),
                size,
            });
        }
        true
    });

    // On cancellation we still return whatever was collected so far.
    files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    files.truncate(MAX_RESULTS);
    files
}

pub fn find_duplicates(
    roots: &[PathBuf],
    min_size: u64,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64) + Sync),
) -> Vec<DupGroup> {
    // Pass 1: bucket candidates by size (cheap; no file contents read).
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    walk_files(roots, cancel, |path, size| {
        if size >= min_size {
            by_size.entry(size).or_default().push(path.to_path_buf());
        }
        true
    });

    // Only sizes shared by at least two distinct files can be duplicates.
    let mut candidates: Vec<(u64, Vec<PathBuf>)> = by_size
        .into_iter()
        .filter_map(|(size, mut paths)| {
            paths.sort();
            paths.dedup();
            if paths.len() >= 2 {
                Some((size, paths))
            } else {
                None
            }
        })
        .collect();
    // Biggest files first: if the user cancels, the most valuable groups are
    // the ones already hashed.
    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    let mut groups: Vec<DupGroup> = Vec::new();
    let mut buf = vec![0u8; HASH_CHUNK];
    let mut hashed: u64 = 0;

    'sizes: for (size, paths) in candidates {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut by_hash: HashMap<blake3::Hash, Vec<PathBuf>> = HashMap::new();
        for path in paths {
            if cancel.load(Ordering::Relaxed) {
                break 'sizes;
            }
            match hash_file(&path, &mut buf, cancel, &mut hashed, progress) {
                Some(hash) => by_hash.entry(hash).or_default().push(path),
                None => {
                    if cancel.load(Ordering::Relaxed) {
                        break 'sizes;
                    }
                    // Unreadable file: ignore it, the rest may still match.
                }
            }
        }
        for (_, mut dup_paths) in by_hash {
            if dup_paths.len() >= 2 {
                dup_paths.sort();
                groups.push(DupGroup {
                    size,
                    paths: dup_paths,
                });
            }
        }
    }

    groups.sort_by(|a, b| {
        dup_score(b)
            .cmp(&dup_score(a))
            .then_with(|| b.size.cmp(&a.size))
    });
    groups.truncate(MAX_RESULTS);
    groups
}

pub fn reveal_in_explorer(path: &Path) {
    if !path.exists() {
        return;
    }
    #[cfg(windows)]
    {
        // Explorer's /select switch must be a single argument: "/select,C:\...".
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    fn temp_root(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tuneforge_test_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    }

    #[test]
    fn finds_large_files_sorted_desc() {
        let dir = temp_root("big");
        fs::write(dir.join("a.bin"), vec![7u8; 400 * 1024]).unwrap();
        fs::write(dir.join("sub").join("b.bin"), vec![7u8; 600 * 1024]).unwrap();
        fs::write(dir.join("small.txt"), b"hello").unwrap();

        let cancel = AtomicBool::new(false);
        let mut files = scan_big_files(&[dir.clone()], 100 * 1024, &cancel, &|_| {});
        files.retain(|f| f.path.starts_with(&dir));

        assert!(files.len() >= 2, "expected at least two big files");
        assert!(
            files[0].size >= files[1].size,
            "results must be sorted by size descending"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn detects_duplicate_contents_not_names() {
        let dir = temp_root("dup");
        let payload = vec![42u8; 300 * 1024];
        fs::write(dir.join("one.bin"), &payload).unwrap();
        fs::write(dir.join("sub").join("two-other-name.bin"), &payload).unwrap();
        // Same size, different content must NOT be reported as a duplicate.
        let mut other = payload.clone();
        other[0] = 1;
        fs::write(dir.join("three.bin"), &other).unwrap();

        let cancel = AtomicBool::new(false);
        let groups = find_duplicates(&[dir.clone()], 100 * 1024, &cancel, &|_| {});

        assert_eq!(groups.len(), 1, "exactly one duplicate pair expected");
        assert_eq!(groups[0].paths.len(), 2);
        assert!(groups[0].paths.iter().all(|p| p.starts_with(&dir)));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cancellation_returns_early_without_panicking() {
        let dir = temp_root("cancel");
        for i in 0..20 {
            fs::write(dir.join(format!("f{i}.bin")), vec![i as u8; 150 * 1024]).unwrap();
        }
        let cancel = AtomicBool::new(true);
        let files = scan_big_files(&[dir.clone()], 100 * 1024, &cancel, &|_| {});
        assert!(
            files.len() < 20,
            "cancelled scan must not return everything"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn scan_skips_pruned_directories() {
        let dir = temp_root("prune");
        fs::write(dir.join("keep.bin"), vec![1u8; 200 * 1024]).unwrap();
        for name in ["target", "node_modules", ".git", "OneDrive - Contoso"] {
            let sub = dir.join(name);
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("heavy.bin"), vec![2u8; 400 * 1024]).unwrap();
        }

        let cancel = AtomicBool::new(false);
        let files = scan_big_files(&[dir.clone()], 100 * 1024, &cancel, &|_| {});
        assert_eq!(
            files.len(),
            1,
            "{:?}",
            files.iter().map(|f| &f.path).collect::<Vec<_>>()
        );
        assert_eq!(files[0].path, dir.join("keep.bin"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn scan_respects_min_size_boundary() {
        let dir = temp_root("boundary");
        let exact = dir.join("exact.bin");
        fs::write(&exact, vec![3u8; 100 * 1024]).unwrap();
        fs::write(dir.join("below.bin"), vec![3u8; 100 * 1024 - 1]).unwrap();
        fs::write(dir.join("empty.bin"), b"").unwrap();
        fs::write(dir.join("big.bin"), vec![3u8; 200 * 1024]).unwrap();

        let cancel = AtomicBool::new(false);
        let files = scan_big_files(&[dir.clone()], 100 * 1024, &cancel, &|_| {});
        assert_eq!(files.len(), 2, "exactly-at-threshold must be included");
        assert!(files.iter().all(|f| f.size >= 100 * 1024));
        assert!(files.iter().any(|f| f.path == exact));
        assert_eq!(files[0].size, 200 * 1024, "sorted descending");
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn scan_skips_file_symlinks() {
        let dir = temp_root("symlink");
        let outside = temp_root("symlink_outside");
        let target = outside.join("far.bin");
        fs::write(&target, vec![4u8; 300 * 1024]).unwrap();
        let link = dir.join("linked.bin");
        if std::os::windows::fs::symlink_file(&target, &link).is_err() {
            eprintln!("symlink creation unavailable; skipping link assertion");
            let _ = fs::remove_dir_all(dir);
            let _ = fs::remove_dir_all(outside);
            return;
        }

        let cancel = AtomicBool::new(false);
        let files = scan_big_files(&[dir.clone()], 100 * 1024, &cancel, &|_| {});
        assert!(
            files.iter().all(|f| f.path != link),
            "a symlink must not be reported as the big file"
        );
        assert!(files.is_empty(), "target is outside the scanned root");
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn duplicates_hash_across_multiple_chunks() {
        let dir = temp_root("chunks");
        let payload = vec![5u8; 1536 * 1024]; // 1.5 MiB > HASH_CHUNK
        fs::write(dir.join("one.bin"), &payload).unwrap();
        fs::write(dir.join("sub").join("two.bin"), &payload).unwrap();
        let mut same_size_other = payload.clone();
        same_size_other[0] = 6;
        fs::write(dir.join("three.bin"), &same_size_other).unwrap();
        // Below the threshold: identical but never considered.
        fs::write(dir.join("small-a.bin"), vec![7u8; 1024]).unwrap();
        fs::write(dir.join("small-b.bin"), vec![7u8; 1024]).unwrap();

        let cancel = AtomicBool::new(false);
        let groups = find_duplicates(&[dir.clone()], 1024 * 1024, &cancel, &|_| {});
        assert_eq!(groups.len(), 1, "{:?}", groups.len());
        assert_eq!(groups[0].size, 1536 * 1024);
        assert_eq!(groups[0].paths.len(), 2);
        assert!(groups[0].paths.iter().all(|p| p.starts_with(&dir)));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn duplicate_scan_honours_pre_cancel() {
        let dir = temp_root("dup_cancel");
        let payload = vec![8u8; 1024 * 1024];
        fs::write(dir.join("a.bin"), &payload).unwrap();
        fs::write(dir.join("b.bin"), &payload).unwrap();

        let cancel = AtomicBool::new(true);
        let groups = find_duplicates(&[dir.clone()], 1024, &cancel, &|_| {});
        assert!(groups.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn duplicate_scan_cancels_from_progress_callback() {
        let dir = temp_root("dup_progress_cancel");
        let payload = vec![9u8; 2 * 1024 * 1024];
        fs::write(dir.join("a.bin"), &payload).unwrap();
        fs::write(dir.join("b.bin"), &payload).unwrap();

        let cancel = AtomicBool::new(false);
        let groups = find_duplicates(&[dir.clone()], 1024, &cancel, &|hashed| {
            if hashed > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(
            groups.is_empty(),
            "cancelling during the first hash must stop before a group forms"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn overlapping_roots_do_not_duplicate_paths() {
        let dir = temp_root("overlap");
        let payload = vec![10u8; 1024 * 1024];
        fs::write(dir.join("a.bin"), &payload).unwrap();
        fs::write(dir.join("b.bin"), &payload).unwrap();

        let cancel = AtomicBool::new(false);
        let groups = find_duplicates(&[dir.clone(), dir.clone()], 1024, &cancel, &|_| {});
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].paths.len(),
            2,
            "the same path visited via two roots must be deduplicated"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn big_file_scan_cancels_from_progress_callback() {
        let dir = temp_root("big_progress_cancel");
        for i in 0..20 {
            fs::write(dir.join(format!("f{i}.bin")), vec![i as u8; 150 * 1024]).unwrap();
        }
        let cancel = AtomicBool::new(false);
        let seen = AtomicU64::new(0);
        let files = scan_big_files(&[dir.clone()], 100 * 1024, &cancel, &|bytes| {
            seen.store(bytes, Ordering::Relaxed);
            if bytes > 3 * 150 * 1024 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(files.len() < 20, "cancelled walk must be partial");
        assert!(files.iter().all(|f| f.path.starts_with(&dir)));
        let _ = fs::remove_dir_all(dir);
    }
}

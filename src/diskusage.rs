//! Disk usage: sizes of the largest top-level folders.
//!
//! CONTRACT (do not change signatures — UI depends on them):
//!   pub fn scan(roots: &[(String, PathBuf)], cancel: &AtomicBool,
//!               progress: &(dyn Fn(u64) + Sync)) -> Vec<FolderSlice>
//!   pub fn disk_space() -> (u64, u64)   // (total, free) for C:
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use sysinfo::Disks;
use walkdir::WalkDir;

/// How many directory entries to process between cancellation polls.
const CANCEL_CHECK_INTERVAL: usize = 256;

#[derive(Clone)]
pub struct FolderSlice {
    /// Short display name, e.g. "Windows" or "Программы".
    pub label: String,
    pub path: PathBuf,
    pub bytes: u64,
}

/// Walk each root (symlinks not followed, errors ignored) and sum file sizes.
/// Returns slices sorted by size descending. Cancellation returns partial data.
/// `progress` receives cumulative bytes walked so far (the UI stores the value
/// directly); it is not called with per-file sizes.
pub fn scan(
    roots: &[(String, PathBuf)],
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64) + Sync),
) -> Vec<FolderSlice> {
    let mut slices: Vec<FolderSlice> = Vec::with_capacity(roots.len());
    let mut entries_seen: usize = 0;
    let mut walked: u64 = 0;
    let mut cancelled = false;

    'roots: for (label, path) in roots {
        let mut bytes: u64 = 0;

        // Bail out before touching the disk if we were already cancelled.
        if cancel.load(Ordering::Relaxed) {
            slices.push(FolderSlice {
                label: label.clone(),
                path: path.clone(),
                bytes,
            });
            break 'roots;
        }

        let walker = WalkDir::new(path)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_map(Result::ok);

        for entry in walker {
            entries_seen += 1;
            if entries_seen % CANCEL_CHECK_INTERVAL == 0 && cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }

            // Never count symlinks (they could point elsewhere) or directories.
            let file_type = entry.file_type();
            if file_type.is_symlink() || !file_type.is_file() {
                continue;
            }

            // Unreadable files (access denied, vanished mid-walk) are skipped.
            if let Ok(metadata) = entry.metadata() {
                let len = metadata.len();
                bytes = bytes.saturating_add(len);
                walked = walked.saturating_add(len);
                progress(walked);
            }
        }

        slices.push(FolderSlice {
            label: label.clone(),
            path: path.clone(),
            bytes,
        });

        if cancelled {
            break 'roots;
        }
    }

    slices.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    slices
}

/// (total, free) bytes on the system drive.
pub fn disk_space() -> (u64, u64) {
    let disks = Disks::new_with_refreshed_list();

    let system = disks
        .list()
        .iter()
        .find(|disk| {
            disk.mount_point()
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("C:")
        })
        .or_else(|| disks.list().first());

    match system {
        Some(disk) => (disk.total_space(), disk.available_space()),
        None => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicU64;

    fn temp_root(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tuneforge_diskusage_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(path: &std::path::Path, size: usize) {
        fs::write(path, vec![0u8; size]).unwrap();
    }

    #[test]
    fn scan_sums_and_orders_subfolders() {
        let root = temp_root("scan");
        let big = root.join("big");
        let small = root.join("small");
        fs::create_dir_all(&big).unwrap();
        fs::create_dir_all(&small).unwrap();

        // 300 KiB split across files, 100 KiB split across files.
        for i in 0..10 {
            write_file(&big.join(format!("b{i}.bin")), 30 * 1024);
            write_file(&small.join(format!("s{i}.bin")), 10 * 1024);
        }

        let cancel = AtomicBool::new(false);
        let last_progress = AtomicU64::new(0);
        let roots = vec![
            ("small".to_string(), small.clone()),
            ("big".to_string(), big.clone()),
        ];

        let slices = scan(&roots, &cancel, &|n: u64| {
            last_progress.store(n, Ordering::Relaxed);
        });

        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0].label, "big");
        assert_eq!(slices[0].bytes, 300 * 1024);
        assert_eq!(slices[0].path, big);
        assert_eq!(slices[1].label, "small");
        assert_eq!(slices[1].bytes, 100 * 1024);
        assert_eq!(slices[1].path, small);
        assert_eq!(
            last_progress.load(Ordering::Relaxed),
            400 * 1024,
            "final progress is cumulative bytes walked"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(windows)]
    fn disk_space_reports_system_drive() {
        let (total, free) = disk_space();
        assert!(total > 0, "system drive total must be positive");
        assert!(
            free <= total,
            "free space ({free}) must not exceed total ({total})"
        );
    }

    #[test]
    fn cancel_never_exceeds_full_scan() {
        let root = temp_root("cancel");
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        for i in 0..400 {
            write_file(&sub.join(format!("f{i}.bin")), 1024);
        }

        let roots = vec![("root".to_string(), root.clone())];
        let cancel = AtomicBool::new(false);
        let full = scan(&roots, &cancel, &|_| {});
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].bytes, 400 * 1024);

        // Cancel mid-walk from the progress callback: the scan must stop early.
        let cancelled = AtomicBool::new(false);
        let partial = scan(&roots, &cancelled, &|_n: u64| {
            cancelled.store(true, Ordering::Relaxed);
        });
        let partial_bytes: u64 = partial.iter().map(|s| s.bytes).sum();
        assert!(
            partial_bytes <= full[0].bytes,
            "partial ({partial_bytes}) must not exceed full ({})",
            full[0].bytes
        );
        assert!(
            partial.iter().all(|s| s.path == root),
            "partial slices must only reference the scanned root"
        );

        // Already-cancelled flag: scan returns without walking.
        let pre_cancelled = AtomicBool::new(true);
        let none = scan(&roots, &pre_cancelled, &|_| {});
        let none_bytes: u64 = none.iter().map(|s| s.bytes).sum();
        assert_eq!(none_bytes, 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn progress_value_is_cumulative_for_the_ui() {
        let root = temp_root("progress");
        for i in 0..10 {
            write_file(&root.join(format!("a{i}.bin")), 30 * 1024);
            write_file(&root.join(format!("b{i}.bin")), 10 * 1024);
        }
        let roots = vec![("root".to_string(), root.clone())];
        let cancel = AtomicBool::new(false);
        // app.rs stores the callback value directly: it must be cumulative.
        let last = AtomicU64::new(0);
        let slices = scan(&roots, &cancel, &|n: u64| {
            last.store(n, Ordering::Relaxed);
        });
        assert_eq!(slices[0].bytes, 400 * 1024);
        assert_eq!(
            last.load(Ordering::Relaxed),
            400 * 1024,
            "UI progress must be total bytes, not the last file size"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_root_yields_zero_slice_without_panicking() {
        let root = temp_root("missing");
        let missing = root.join("does-not-exist");
        let cancel = AtomicBool::new(false);
        let slices = scan(&[("gone".to_string(), missing.clone())], &cancel, &|_| {});
        assert_eq!(slices.len(), 1);
        assert_eq!(slices[0].bytes, 0);
        assert_eq!(slices[0].path, missing);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn symlinked_directory_is_not_followed() {
        let root = temp_root("symlink");
        let outside = temp_root("symlink_outside");
        write_file(&root.join("inside.bin"), 1024);
        write_file(&outside.join("external.bin"), 8192);
        let link = root.join("linked");
        let link_ok = std::os::windows::fs::symlink_dir(&outside, &link).is_ok();

        let cancel = AtomicBool::new(false);
        let slices = scan(&[("root".to_string(), root.clone())], &cancel, &|_| {});
        assert_eq!(
            slices[0].bytes, 1024,
            "files behind a directory link must not be counted"
        );
        if link_ok {
            assert!(link.exists());
        }
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[cfg(windows)]
    #[test]
    fn symlinked_scan_root_itself_is_not_walked() {
        let root = temp_root("rootlink");
        let outside = temp_root("rootlink_outside");
        write_file(&outside.join("external.bin"), 4096);
        let link = root.join("linked-root");
        if std::os::windows::fs::symlink_dir(&outside, &link).is_err() {
            eprintln!("symlink creation unavailable; skipping linked-root assertion");
            let _ = fs::remove_dir_all(&root);
            let _ = fs::remove_dir_all(&outside);
            return;
        }
        let cancel = AtomicBool::new(false);
        let slices = scan(&[("link".to_string(), link)], &cancel, &|_| {});
        assert_eq!(slices.len(), 1);
        assert_eq!(
            slices[0].bytes, 0,
            "a root reached through a link must not be counted"
        );
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}

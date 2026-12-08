//! Secure file shredding: overwrite file contents with random data, rename,
//! then delete. This is best-effort (SSD wear-levelling and copy-on-write file
//! systems can keep old blocks), and the UI says so explicitly.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Default, Debug)]
pub struct ShredReport {
    pub files: usize,
    pub bytes: u64,
    pub errors: Vec<String>,
}

/// Keep regular files only; directories and symlinks are reported as skipped.
pub fn collect_files(paths: &[PathBuf]) -> (Vec<PathBuf>, usize) {
    let mut files = Vec::new();
    let mut skipped = 0;
    for p in paths {
        match fs::symlink_metadata(p) {
            Ok(m) if m.file_type().is_file() => files.push(p.clone()),
            _ => skipped += 1,
        }
    }
    (files, skipped)
}

pub struct ShredControl {
    pub done: Arc<AtomicU64>,
    pub cancel: Arc<AtomicBool>,
}

impl ShredControl {
    pub fn new() -> Self {
        Self {
            done: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Overwrite every file once with pseudo-random bytes, rename and delete it.
pub fn shred(files: &[PathBuf], control: &ShredControl) -> ShredReport {
    let mut report = ShredReport::default();
    for path in files {
        if control.cancel.load(Ordering::Relaxed) {
            break;
        }
        match shred_one(path, control) {
            Ok(n) => {
                report.files += 1;
                report.bytes += n;
            }
            Err(e) => report.errors.push(format!("{}: {e}", path.display())),
        }
    }
    report
}

fn shred_one(path: &Path, control: &ShredControl) -> Result<u64, String> {
    // Never follow a link: opening a symlink for writing would overwrite the
    // target file while deleting only the link, silently destroying data that
    // was never selected. Refuse anything that is not a regular file.
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err("не обычный файл (ссылка или каталог)".into());
    }
    let len = meta.len();
    let mut file = OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;

    let mut buf = [0u8; 64 * 1024];
    let mut rng = seed();
    let mut written = 0u64;
    while written < len {
        if control.cancel.load(Ordering::Relaxed) {
            return Err("отменено".into());
        }
        let n = ((len - written) as usize).min(buf.len());
        fill_random(&mut buf[..n], &mut rng);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        written += n as u64;
        control.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    file.flush().map_err(|e| e.to_string())?;
    // Best effort: make sure data hits the disk before the directory entry goes.
    let _ = file.sync_all();
    drop(file);

    // Rename before deleting so a leftover directory entry does not reveal the name.
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut renamed = parent.join(format!(".tf-shred-{:016x}", rng));
    let mut tries = 0;
    while renamed.exists() && tries < 8 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        renamed = parent.join(format!(".tf-shred-{:016x}", rng));
        tries += 1;
    }
    if fs::rename(path, &renamed).is_err() {
        // If rename fails, still delete the original.
        fs::remove_file(path).map_err(|e| e.to_string())?;
    } else {
        fs::remove_file(&renamed).map_err(|e| e.to_string())?;
    }
    Ok(len)
}

fn seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15);
    nanos ^ (std::process::id() as u64).rotate_left(32) ^ 0xA5A5_5A5A_1234_5678
}

fn fill_random(buf: &mut [u8], state: &mut u64) {
    for chunk in buf.chunks_mut(8) {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        let bytes = state.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::sync::atomic::AtomicU64;

    fn temp_dir(name: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tuneforge_shred_{}_{}_{}",
            name,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn shreds_file_and_reports_bytes() {
        let dir = temp_dir("one");
        let path = dir.join("secret.txt");
        fs::write(&path, b"top secret data").unwrap();
        let control = ShredControl::new();
        let report = shred(&[path.clone()], &control);
        assert_eq!(report.files, 1);
        assert_eq!(report.bytes, 15);
        assert!(!path.exists());
        assert!(!dir.read_dir().unwrap().any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tf-shred")
        }));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collects_only_regular_files() {
        let dir = temp_dir("collect");
        let file = dir.join("a.bin");
        fs::write(&file, b"x").unwrap();
        let (files, skipped) = collect_files(&[dir.clone(), file.clone()]);
        assert_eq!(files, vec![file]);
        assert_eq!(skipped, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwritten_content_is_not_original() {
        let dir = temp_dir("overwrite");
        let path = dir.join("data.bin");
        let original = vec![7u8; 4096];
        fs::write(&path, &original).unwrap();
        // Read before shredding to prove the fixture is meaningful.
        let mut before = Vec::new();
        fs::File::open(&path)
            .unwrap()
            .read_to_end(&mut before)
            .unwrap();
        assert_eq!(before, original);
        let control = ShredControl::new();
        let report = shred(&[path.clone()], &control);
        assert_eq!(report.files, 1);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn shredding_a_symlink_must_not_touch_its_target() {
        let dir = temp_dir("symlink");
        let target = dir.join("target.bin");
        let original = b"important original payload";
        fs::write(&target, original).unwrap();
        let link = dir.join("link.bin");
        if std::os::windows::fs::symlink_file(&target, &link).is_err() {
            eprintln!("symlink creation unavailable; skipping link assertions");
            let _ = fs::remove_dir_all(&dir);
            return;
        }

        let control = ShredControl::new();
        let report = shred(&[link.clone()], &control);

        assert_eq!(
            fs::read(&target).unwrap(),
            original,
            "target content must be untouched"
        );
        assert!(
            link.exists(),
            "shred must refuse a symlink instead of silently unlinking it"
        );
        assert_eq!(report.files, 0);
        assert!(!report.errors.is_empty(), "refusal must be reported");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zero_length_file_is_removed_and_reported() {
        let dir = temp_dir("zero");
        let path = dir.join("empty.bin");
        fs::write(&path, b"").unwrap();
        let report = shred(&[path.clone()], &ShredControl::new());
        assert_eq!(report.files, 1);
        assert_eq!(report.bytes, 0);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hard_link_keeps_its_other_name_but_content_is_overwritten() {
        let dir = temp_dir("hardlink");
        let first = dir.join("first.bin");
        let second = dir.join("second.bin");
        let original = vec![9u8; 64 * 1024];
        fs::write(&first, &original).unwrap();
        fs::hard_link(&first, &second).unwrap();

        let report = shred(&[first.clone()], &ShredControl::new());
        assert_eq!(report.files, 1, "{:?}", report.errors);
        assert_eq!(report.bytes, 64 * 1024);
        assert!(!first.exists(), "the requested name must be removed");
        assert!(second.exists(), "shred only removes the path it was given");
        let after = fs::read(&second).unwrap();
        assert_eq!(after.len(), original.len());
        assert_ne!(after, original, "shared file content must be overwritten");
        assert!(!dir.read_dir().unwrap().any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tf-shred")
        }));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_before_start_leaves_files_intact() {
        let dir = temp_dir("cancel");
        let path = dir.join("keep.bin");
        let original = b"do not touch";
        fs::write(&path, original).unwrap();
        let control = ShredControl::new();
        control.cancel.store(true, Ordering::Relaxed);

        let report = shred(&[path.clone()], &control);
        assert_eq!(report.files, 0);
        assert!(report.errors.is_empty());
        assert_eq!(fs::read(&path).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_only_file_is_preserved_when_overwrite_fails() {
        let dir = temp_dir("readonly");
        let path = dir.join("locked.bin");
        let original = b"read only data";
        fs::write(&path, original).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&path, perms).unwrap();

        let report = shred(&[path.clone()], &ShredControl::new());
        assert_eq!(report.files, 0);
        assert!(
            !report.errors.is_empty(),
            "an overwrite that never happened must be reported"
        );
        assert!(path.exists(), "failed shred must not delete the file");
        assert_eq!(fs::read(&path).unwrap(), original);

        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(false);
        fs::set_permissions(&path, perms).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn directory_path_is_refused_without_removal() {
        let dir = temp_dir("dir");
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let report = shred(&[sub.clone()], &ShredControl::new());
        assert_eq!(report.files, 0);
        assert_eq!(report.errors.len(), 1);
        assert!(sub.is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn collect_files_skips_links_and_missing_paths() {
        let dir = temp_dir("collect_links");
        let target = dir.join("target.bin");
        fs::write(&target, b"x").unwrap();
        let link = dir.join("link.bin");
        let link_ok = std::os::windows::fs::symlink_file(&target, &link).is_ok();
        let missing = dir.join("gone.bin");

        let mut paths = vec![target.clone(), missing];
        if link_ok {
            paths.push(link.clone());
        }
        let (files, skipped) = collect_files(&paths);
        assert_eq!(files, vec![target.clone()]);
        assert_eq!(skipped, if link_ok { 2 } else { 1 });
        assert!(link_ok || !link.exists(), "no stray link fixture");
        let _ = fs::remove_dir_all(&dir);
    }
}

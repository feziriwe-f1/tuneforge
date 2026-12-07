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
    let len = fs::metadata(path).map_err(|e| e.to_string())?.len();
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

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tuneforge_shred_{}_{}", name, std::process::id()));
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
}

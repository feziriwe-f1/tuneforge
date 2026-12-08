//! Self-update from GitHub Releases over WinHTTP (no TLS crates needed).
//!
//! Checks `api.github.com/repos/<owner>/<repo>/releases/latest` for a newer
//! tag, then can download the `*Setup*.exe` asset with progress and launch it.
use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

const API_LATEST: &str = "https://api.github.com/repos/feziriwe-f1/tuneforge/releases/latest";
const USER_AGENT: &str = "TuneForge";

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub page_url: String,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// RAII wrapper for HINTERNET handles.
struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn split_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Поддерживается только HTTPS".to_string())?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host.is_empty() {
        return Err("Пустой хост в URL".into());
    }
    Ok((host.to_string(), path.to_string()))
}

/// GET a URL, streaming the body into `sink`. Returns (status, content_length).
fn http_get(
    url: &str,
    mut sink: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(u32, u64), String> {
    let (host, path) = split_url(url)?;
    let agent = wide(&format!("{USER_AGENT}/{}", current_version()));
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("WinHTTP: не удалось открыть сессию".into());
        }
        let host_w = wide(&host);
        let connect = Handle(WinHttpConnect(session.0, host_w.as_ptr(), 443, 0));
        if connect.0.is_null() {
            return Err("WinHTTP: не удалось подключиться".into());
        }
        let verb = wide("GET");
        let path_w = wide(&path);
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err("WinHTTP: не удалось создать запрос".into());
        }
        let headers = wide(&format!(
            "Accept: application/vnd.github+json\r\nUser-Agent: {USER_AGENT}\r\n"
        ));
        if WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, ptr::null(), 0, 0, 0) == 0 {
            return Err("WinHTTP: ошибка отправки запроса".into());
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err("WinHTTP: нет ответа (проверь интернет)".into());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut _ as *mut _,
            &mut status_len,
            ptr::null_mut(),
        );

        let mut total: u64 = 0;
        let mut len = std::mem::size_of::<u64>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut total as *mut _ as *mut _,
            &mut len,
            ptr::null_mut(),
        ) == 0
        {
            total = 0;
        }

        let mut buf = [0u8; 64 * 1024];
        loop {
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut _,
                buf.len() as u32,
                &mut read,
            ) == 0
            {
                return Err("WinHTTP: ошибка чтения ответа".into());
            }
            if read == 0 {
                break;
            }
            sink(&buf[..read as usize])?;
        }
        Ok((status, total))
    }
}

/// Parse the GitHub "latest release" JSON.
pub fn parse_release(json: &str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Некорректный JSON от GitHub: {e}"))?;
    let tag = v["tag_name"]
        .as_str()
        .ok_or_else(|| "В ответе GitHub нет tag_name".to_string())?
        .to_string();
    let page_url = v["html_url"].as_str().unwrap_or("").to_string();
    let name = v["name"].as_str().unwrap_or(&tag).to_string();
    let notes = v["body"].as_str().unwrap_or("").to_string();

    let mut installer_name = None;
    let mut installer_url = None;
    if let Some(assets) = v["assets"].as_array() {
        // Prefer the Inno Setup installer; fall back to any exe asset.
        for a in assets {
            let n = a["name"].as_str().unwrap_or("");
            let u = a["browser_download_url"].as_str().unwrap_or("");
            if n.to_lowercase().ends_with(".exe") && n.to_lowercase().contains("setup") {
                installer_name = Some(n.to_string());
                installer_url = Some(u.to_string());
                break;
            }
        }
        if installer_name.is_none() {
            for a in assets {
                let n = a["name"].as_str().unwrap_or("");
                let u = a["browser_download_url"].as_str().unwrap_or("");
                if n.to_lowercase().ends_with(".exe") {
                    installer_name = Some(n.to_string());
                    installer_url = Some(u.to_string());
                    break;
                }
            }
        }
    }

    Ok(ReleaseInfo {
        tag,
        name,
        notes,
        page_url,
        installer_name,
        installer_url,
    })
}

/// Fetch the latest release metadata.
pub fn check_latest() -> Result<ReleaseInfo, String> {
    let mut body = Vec::new();
    let (status, _) = http_get(API_LATEST, |chunk| {
        body.extend_from_slice(chunk);
        Ok(())
    })?;
    if status != 200 {
        return Err(format!(
            "GitHub вернул HTTP {status} (возможно, превышен лимит запросов)"
        ));
    }
    parse_release(&String::from_utf8_lossy(&body))
}

/// Compare dotted versions; tags may start with `v`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches(['v', 'V'])
            .split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    };
    let a = parse(latest);
    let b = parse(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// Download the release installer into the temp directory.
pub fn download_installer(
    release: &ReleaseInfo,
    progress: Arc<AtomicU64>,
    total_out: Arc<AtomicU64>,
) -> Result<PathBuf, String> {
    let url = release
        .installer_url
        .as_deref()
        .ok_or_else(|| "В релизе нет exe-файла".to_string())?;
    let dest = installer_dest(&release.tag);
    download_to(url, &dest, &progress, &total_out)?;
    Ok(dest)
}

/// Where an installer for `tag` is cached (`v` prefix stripped).
fn installer_dest(tag: &str) -> PathBuf {
    let tag = tag.trim_start_matches(['v', 'V']);
    std::env::temp_dir().join(format!("TuneForge-Setup-{tag}.exe"))
}

/// Stream `url` into `dest`. The file is deleted again on every error path so a
/// failed or interrupted download never leaves a truncated installer behind
/// (the next launch would otherwise see a "complete" file and run it).
fn download_to(
    url: &str,
    dest: &Path,
    progress: &AtomicU64,
    total_out: &AtomicU64,
) -> Result<(), String> {
    let mut file = File::create(dest).map_err(|e| format!("Не удалось создать файл: {e}"))?;
    let outcome = http_get(url, |chunk| {
        file.write_all(chunk)
            .map_err(|e| format!("Ошибка записи установщика: {e}"))?;
        progress.fetch_add(chunk.len() as u64, Ordering::Relaxed);
        Ok(())
    });
    drop(file); // close before deleting on Windows

    match outcome {
        Ok((200, total)) => {
            total_out.store(total, Ordering::Relaxed);
            Ok(())
        }
        Ok((status, _)) => {
            let _ = std::fs::remove_file(dest);
            Err(format!("При скачивании GitHub вернул HTTP {status}"))
        }
        Err(e) => {
            let _ = std::fs::remove_file(dest);
            Err(e)
        }
    }
}

/// Start the downloaded installer (Inno Setup wizard).
pub fn launch_installer(path: &Path) -> Result<(), String> {
    std::process::Command::new(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Не удалось запустить установщик: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.6.0", "0.5.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.5.0", "0.6.0"));
        assert!(!is_newer("v0.6.0", "0.6.0"));
        assert!(is_newer("1.0", "0.99.99"));
    }

    #[test]
    fn parses_release_and_prefers_setup_asset() {
        let json = r#"{
            "tag_name": "v0.6.0",
            "name": "TuneForge v0.6.0",
            "body": "notes",
            "html_url": "https://github.com/feziriwe-f1/tuneforge/releases/tag/v0.6.0",
            "assets": [
                {"name": "tuneforge.exe", "browser_download_url": "https://example/tuneforge.exe"},
                {"name": "TuneForge-Setup-0.6.0.exe", "browser_download_url": "https://example/setup.exe"}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.tag, "v0.6.0");
        assert_eq!(
            r.installer_name.as_deref(),
            Some("TuneForge-Setup-0.6.0.exe")
        );
        assert_eq!(
            r.installer_url.as_deref(),
            Some("https://example/setup.exe")
        );
    }

    #[test]
    fn urls_split() {
        let (h, p) = split_url("https://api.github.com/repos/x/y").unwrap();
        assert_eq!(h, "api.github.com");
        assert_eq!(p, "/repos/x/y");
        assert!(split_url("http://insecure").is_err());
    }

    #[test]
    fn version_ordering_edges() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0.0"));
        assert!(is_newer("1.0.0.1", "1.0.0"));
        assert!(!is_newer("1.0.0-beta", "1.0.0"));
        assert!(!is_newer("0.9", "0.9.0"));
        assert!(is_newer("2", "1.99.99"));
        // Empty/garbage tags must not panic or count as updates.
        assert!(!is_newer("", "1.0"));
    }

    #[test]
    fn release_parser_requires_a_tag() {
        assert!(parse_release("{}").is_err());
        assert!(parse_release("not json").is_err());
        assert!(parse_release(r#"{"tag_name": 5}"#).is_err());
    }

    #[test]
    fn release_parser_defaults_name_and_handles_missing_assets() {
        let r = parse_release(r#"{"tag_name":"v1.2.3","html_url":"u"}"#).unwrap();
        assert_eq!(r.name, "v1.2.3");
        assert_eq!(r.installer_name, None);
        assert_eq!(r.installer_url, None);
        assert_eq!(r.page_url, "u");
    }

    #[test]
    fn release_parser_falls_back_to_any_exe_asset() {
        let json = r#"{
            "tag_name": "v1.0.0",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://e/notes.txt"},
                {"name": "tuneforge.exe", "browser_download_url": "https://e/app.exe"}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.installer_name.as_deref(), Some("tuneforge.exe"));
        assert_eq!(r.installer_url.as_deref(), Some("https://e/app.exe"));
    }

    #[test]
    fn release_parser_prefers_the_setup_exe_in_any_case() {
        let json = r#"{
            "tag_name": "v1.0.0",
            "assets": [
                {"name": "APP.EXE", "browser_download_url": "https://e/app.exe"},
                {"name": "TuneForge-SETUP-1.0.0.EXE", "browser_download_url": "https://e/setup.exe"}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(
            r.installer_name.as_deref(),
            Some("TuneForge-SETUP-1.0.0.EXE")
        );
    }

    #[test]
    fn installer_dest_strips_the_v_prefix() {
        let a = installer_dest("v1.2.3");
        let b = installer_dest("1.2.3");
        assert_eq!(a, b);
        assert!(a.to_string_lossy().ends_with("TuneForge-Setup-1.2.3.exe"));
        assert!(installer_dest("V9.9")
            .to_string_lossy()
            .contains("Setup-9.9.exe"));
    }

    #[test]
    fn split_url_edges() {
        let (h, p) = split_url("https://host").unwrap();
        assert_eq!((h.as_str(), p.as_str()), ("host", "/"));
        let (h, p) = split_url("https://host/a/b?x=1").unwrap();
        assert_eq!(h, "host");
        assert_eq!(p, "/a/b?x=1");
        assert!(split_url("https:///nohost").is_err());
        assert!(split_url("ftp://host/x").is_err());
    }

    #[test]
    fn failed_download_removes_the_partial_file() {
        // If anything is already listening on local HTTPS, skip: the point is
        // the error path, and 127.0.0.1 refuses instantly in the normal case.
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 443));
        if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300))
            .is_ok()
        {
            return;
        }
        let dest = std::env::temp_dir().join(format!(
            "tuneforge_download_probe_{}.exe",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&dest);
        let progress = AtomicU64::new(0);
        let total = AtomicU64::new(0);
        let result = download_to("https://127.0.0.1/probe.exe", &dest, &progress, &total);
        assert!(
            result.is_err(),
            "download should fail without a local server"
        );
        assert!(
            !dest.exists(),
            "failed download must delete the partial installer at {}",
            dest.display()
        );
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn download_without_an_asset_fails_before_touching_disk() {
        let release = ReleaseInfo {
            tag: "v9.9.9-test-probe".into(),
            name: String::new(),
            notes: String::new(),
            page_url: String::new(),
            installer_name: None,
            installer_url: None,
        };
        let progress = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(0));
        let err = download_installer(&release, progress, total).unwrap_err();
        assert!(err.contains("exe"), "{err}");
        assert!(!installer_dest("v9.9.9-test-probe").exists());
    }
}

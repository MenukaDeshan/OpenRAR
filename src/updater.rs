use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::archive::{file_sha256, ProgressUpdate, TaskControl};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default GitHub repo (`owner/repo`) for auto-updates. Can be overridden at build time
/// with `OPENRAR_UPDATE_REPO=owner/repo` or at runtime in `Options -> Updates`.
pub const DEFAULT_UPDATE_REPO: &str = match option_env!("OPENRAR_UPDATE_REPO") {
    Some(v) => v,
    None => "MenukaDeshan/OpenRAR",
};

#[derive(Debug, Clone)]
pub struct UpdateSettings {
    pub auto_check: bool,
    pub repo: String,
    pub feed_url: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            auto_check: true,
            repo: DEFAULT_UPDATE_REPO.to_string(),
            feed_url: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub release_page: String,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate(String),
    Available(UpdateInfo),
    NotConfigured,
}

pub fn settings_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("OpenRAR").join("settings.ini")
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("OpenRAR")
            .join("settings.ini")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let base = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("openrar").join("settings.ini")
    }
}

pub fn load_settings() -> UpdateSettings {
    let mut cfg = UpdateSettings::default();
    let Ok(text) = fs::read_to_string(settings_path()) else {
        return cfg;
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "auto_check" => cfg.auto_check = val.eq_ignore_ascii_case("true") || val == "1",
                "repo" => {
                    if !val.is_empty() {
                        cfg.repo = val.to_string();
                    }
                }
                "feed_url" => cfg.feed_url = val.to_string(),
                _ => {}
            }
        }
    }
    cfg
}

pub fn save_settings(cfg: &UpdateSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let content = format!(
        "# OpenRAR Auto-Update Settings\nauto_check={}\nrepo={}\nfeed_url={}\n",
        cfg.auto_check,
        cfg.repo.trim(),
        cfg.feed_url.trim()
    );
    fs::write(&path, content).map_err(|e| e.to_string())
}

/// Compare two semantic versions (`0.3.0` vs `v0.3.1`). Returns true if `remote > current`.
pub fn is_newer_version(current: &str, remote: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.trim().trim_start_matches(['v', 'V']);
        let clean = clean.split('-').next().unwrap_or(clean);
        let mut parts = clean.split('.');
        let maj = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let min = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let pat = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        (maj, min, pat)
    };
    parse(remote) > parse(current)
}

/// Check GitHub Releases API or a custom `latest.json` feed for a newer OpenRAR version.
pub fn check_for_updates(cfg: &UpdateSettings) -> Result<UpdateCheckOutcome, String> {
    let url = if !cfg.feed_url.trim().is_empty() {
        cfg.feed_url.trim().to_string()
    } else if !cfg.repo.trim().is_empty() {
        let repo = cfg
            .repo
            .trim()
            .trim_start_matches("https://github.com/")
            .trim_start_matches("http://github.com/")
            .trim_matches('/');
        format!("https://api.github.com/repos/{repo}/releases/latest")
    } else {
        return Ok(UpdateCheckOutcome::NotConfigured);
    };

    let body = http_get_text(&url)?;
    let info = parse_update_payload(&body, &url)?;
    if is_newer_version(APP_VERSION, &info.version) {
        Ok(UpdateCheckOutcome::Available(info))
    } else {
        Ok(UpdateCheckOutcome::UpToDate(APP_VERSION.to_string()))
    }
}

/// Download the update installer into `%TEMP%\OpenRAR-Update-Setup.exe`, verify SHA-256 if available,
/// and return the downloaded installer path.
pub fn download_update<F>(
    info: &UpdateInfo,
    control: &TaskControl,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(ProgressUpdate),
{
    let asset_name = info
        .download_url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            format!(
                "OpenRAR-x64-{}-Setup.exe",
                info.version.trim_start_matches(['v', 'V'])
            )
        });
    let dest = std::env::temp_dir().join(asset_name);
    http_download_file(&info.download_url, &dest, control, &mut on_progress)?;

    // Optional SHA-256 verification
    let expected = if let Some(h) = &info.expected_sha256 {
        Some(h.trim().to_lowercase())
    } else if let Some(sum_url) = &info.sha256_url {
        http_get_text(sum_url).ok().and_then(|sums| {
            let fname = info
                .download_url
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_lowercase();
            sums.lines().find_map(|line| {
                let mut parts = line.split_whitespace();
                let hash = parts.next()?;
                let name = parts.next()?.trim_start_matches('*').to_lowercase();
                if hash.len() == 64 && (name == fname || name.ends_with("setup.exe")) {
                    Some(hash.to_lowercase())
                } else {
                    None
                }
            })
        })
    } else {
        None
    };

    if let Some(expected_hash) = expected {
        let actual = file_sha256(&dest).map_err(|e| format!("Checksum read failed: {e}"))?;
        if actual != expected_hash {
            let _ = fs::remove_file(&dest);
            return Err(format!(
                "Update checksum mismatch (expected {expected_hash}, got {actual})"
            ));
        }
    }

    Ok(dest)
}

/// Launch the downloaded platform update package (Setup.exe on Windows, DMG on macOS, package/folder on Linux).
pub fn launch_update_installer(downloaded: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let cur_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));

        Command::new(downloaded)
            .args(["--update", "--install-dir", &cur_dir.display().to_string()])
            .spawn()
            .map_err(|e| format!("Failed to launch update installer: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(downloaded)
            .spawn()
            .map_err(|e| format!("Failed to open macOS update disk image: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let target = downloaded.parent().unwrap_or(downloaded);
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open downloaded update folder: {e}"))?;
        Ok(())
    }
}

/// Parse either a GitHub Releases API JSON payload or a simple `latest.json` manifest.
pub fn parse_update_payload(json: &str, source_url: &str) -> Result<UpdateInfo, String> {
    let version = extract_json_string(json, "tag_name")
        .or_else(|| extract_json_string(json, "version"))
        .ok_or_else(|| "Update manifest is missing version/tag_name".to_string())?;

    let notes = extract_json_string(json, "body")
        .or_else(|| extract_json_string(json, "notes"))
        .unwrap_or_else(|| "Bug fixes and improvements.".into());

    let release_page = extract_json_string(json, "html_url")
        .unwrap_or_else(|| source_url.to_string());

    let expected_sha256 = extract_json_string(json, "sha256");

    // Look for direct `download_url` first (latest.json), else scan GitHub `browser_download_url` assets
    let mut download_url = extract_json_string(json, "download_url");
    let mut sha256_url = extract_json_string(json, "sha256_url");

    if download_url.is_none() {
        let urls = extract_all_json_strings(json, "browser_download_url");
        download_url = select_platform_asset(&urls, std::env::consts::OS);
        if sha256_url.is_none() {
            sha256_url = urls
                .iter()
                .find(|u| u.to_lowercase().contains("sha256"))
                .cloned();
        }
    }

    let download_url = download_url.ok_or_else(|| {
        format!(
            "Release {version} has no {} package asset attached.",
            std::env::consts::OS
        )
    })?;

    Ok(UpdateInfo {
        version,
        notes,
        download_url,
        sha256_url,
        expected_sha256,
        release_page,
    })
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    extract_all_json_strings(json, key).into_iter().next()
}

fn extract_all_json_strings(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let bytes = json.as_bytes();
    let mut results = Vec::new();
    let mut pos = 0usize;

    while let Some(found) = json[pos..].find(&needle) {
        let mut i = pos + found + needle.len();
        // Skip whitespace and colon
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            pos = i;
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'"' {
            pos = i;
            continue;
        }
        i += 1; // opening quote
        let mut out = String::new();
        while i < bytes.len() {
            let ch = json[i..].chars().next().unwrap();
            i += ch.len_utf8();
            if ch == '"' {
                break;
            }
            if ch == '\\' && i < bytes.len() {
                let esc = json[i..].chars().next().unwrap();
                i += esc.len_utf8();
                match esc {
                    'n' => out.push('\n'),
                    'r' => {}
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    other => out.push(other),
                }
            } else {
                out.push(ch);
            }
        }
        results.push(out);
        pos = i;
    }

    results
}

#[cfg(target_os = "windows")]
fn http_get_text(url: &str) -> Result<String, String> {
    let mut buf = Vec::new();
    winhttp_fetch(url, &TaskControl::new(), |chunk, _, _| {
        buf.extend_from_slice(chunk);
        Ok(())
    })?;
    String::from_utf8(buf).map_err(|e| format!("Invalid UTF-8 response: {e}"))
}

#[cfg(target_os = "windows")]
fn http_download_file<F>(
    url: &str,
    dest: &Path,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(ProgressUpdate),
{
    let mut file = File::create(dest).map_err(|e| format!("Cannot create file: {e}"))?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "installer.exe".into());

    winhttp_fetch(url, control, |chunk, downloaded, total| {
        file.write_all(chunk).map_err(|e| e.to_string())?;
        let tot = total.max(downloaded).max(1) as usize;
        on_progress(ProgressUpdate {
            done: (downloaded as usize).min(tot),
            total: tot,
            current: name.clone(),
        });
        Ok(())
    })
}

#[cfg(target_os = "windows")]
fn winhttp_fetch<F>(url: &str, control: &TaskControl, mut on_chunk: F) -> Result<(), String>
where
    F: FnMut(&[u8], u64, u64) -> Result<(), String>,
{
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE,
    };
    use windows_core::{PCWSTR, PWSTR};

    let to_wide = |s: &str| -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    };

    let url_wide = to_wide(url);
    let mut host_buf = vec![0u16; 512];
    let mut path_buf = vec![0u16; 2048];
    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&url_wide[..url_wide.len() - 1], 0, &mut comps)
            .map_err(|e| format!("Invalid update URL: {e}"))?;

        let host_len = comps.dwHostNameLength as usize;
        let path_len = comps.dwUrlPathLength as usize;
        host_buf.truncate(host_len);
        host_buf.push(0);
        path_buf.truncate(path_len);
        path_buf.push(0);

        let ua = to_wide(&format!("OpenRAR/{APP_VERSION}"));
        let session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }

        let conn = WinHttpConnect(session, PCWSTR(host_buf.as_ptr()), comps.nPort, 0);
        if conn.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("Failed to connect to update server".into());
        }

        let get = to_wide("GET");
        let flags = if comps.nScheme.0 == 2 {
            WINHTTP_FLAG_SECURE
        } else {
            windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let req = WinHttpOpenRequest(
            conn,
            PCWSTR(get.as_ptr()),
            PCWSTR(path_buf.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            core::ptr::null(),
            flags,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".into());
        }

        let accept = if url.contains("api.github.com") {
            "Accept: application/vnd.github+json\r\n"
        } else {
            "Accept: */*\r\n"
        };
        let headers = to_wide(accept);
        let send_res = WinHttpSendRequest(
            req,
            Some(&headers[..headers.len() - 1]),
            None,
            0,
            0,
            0,
        );
        if let Err(e) = send_res {
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("Network request failed: {e}"));
        }

        if let Err(e) = WinHttpReceiveResponse(req, core::ptr::null_mut()) {
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("No response from update server: {e}"));
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32) as *mut _),
            &mut status_len,
            core::ptr::null_mut(),
        );
        if status < 200 || status >= 300 {
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("Update server returned HTTP {status}"));
        }

        let mut content_len: u32 = 0;
        let mut cl_size = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut content_len as *mut u32) as *mut _),
            &mut cl_size,
            core::ptr::null_mut(),
        );
        let total = content_len as u64;
        let mut downloaded = 0u64;
        let mut chunk_buf = vec![0u8; 32 * 1024];

        let mut loop_err: Option<String> = None;
        loop {
            if let Err(e) = control.check() {
                loop_err = Some(e.to_string());
                break;
            }
            let mut avail: u32 = 0;
            if let Err(e) = WinHttpQueryDataAvailable(req, &mut avail) {
                loop_err = Some(format!("Read error: {e}"));
                break;
            }
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(chunk_buf.len());
            let mut read = 0u32;
            if let Err(e) = WinHttpReadData(
                req,
                chunk_buf.as_mut_ptr() as *mut _,
                want as u32,
                &mut read,
            ) {
                loop_err = Some(format!("Read error: {e}"));
                break;
            }
            if read == 0 {
                break;
            }
            downloaded += read as u64;
            if let Err(e) = on_chunk(&chunk_buf[..read as usize], downloaded, total) {
                loop_err = Some(e);
                break;
            }
        }

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);

        if let Some(e) = loop_err {
            return Err(e);
        }
    }

    Ok(())
}

pub fn select_platform_asset(urls: &[String], os: &str) -> Option<String> {
    match os {
        "windows" => urls
            .iter()
            .find(|u| {
                let l = u.to_lowercase();
                l.ends_with(".exe") && l.contains("setup")
            })
            .or_else(|| urls.iter().find(|u| u.to_lowercase().ends_with(".exe")))
            .cloned(),
        "macos" => urls
            .iter()
            .find(|u| {
                let l = u.to_lowercase();
                l.ends_with(".dmg") && l.contains("universal")
            })
            .or_else(|| urls.iter().find(|u| u.to_lowercase().ends_with(".dmg")))
            .or_else(|| {
                urls.iter().find(|u| {
                    let l = u.to_lowercase();
                    l.contains("macos") && l.ends_with(".tar.gz")
                })
            })
            .cloned(),
        "linux" => urls
            .iter()
            .find(|u| {
                let l = u.to_lowercase();
                l.ends_with(".deb")
            })
            .or_else(|| {
                urls.iter().find(|u| {
                    let l = u.to_lowercase();
                    l.contains("linux") && l.ends_with(".tar.gz")
                })
            })
            .cloned(),
        _ => None,
    }
}

#[cfg(not(target_os = "windows"))]
fn http_get_text(url: &str) -> Result<String, String> {
    let accept = if url.contains("api.github.com") {
        "Accept: application/vnd.github+json"
    } else {
        "Accept: */*"
    };
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "-A",
            &format!("OpenRAR/{APP_VERSION}"),
            "-H",
            accept,
            url,
        ])
        .output()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("HTTP request failed (curl exit {})", out.status)
        } else {
            err
        });
    }
    String::from_utf8(out.stdout).map_err(|e| format!("Invalid UTF-8 response: {e}"))
}

#[cfg(not(target_os = "windows"))]
fn http_download_file<F>(
    url: &str,
    dest: &Path,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(ProgressUpdate),
{
    if control.is_cancelled() {
        return Err("Download cancelled".into());
    }
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "update-package".into());
    on_progress(ProgressUpdate {
        done: 0,
        total: 100,
        current: name.clone(),
    });
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "-A",
            &format!("OpenRAR/{APP_VERSION}"),
            "-o",
            &dest.display().to_string(),
            url,
        ])
        .output()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_file(dest);
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("Download failed (curl exit {})", out.status)
        } else {
            err
        });
    }
    on_progress(ProgressUpdate {
        done: 100,
        total: 100,
        current: name,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.3.0", "v0.3.1"));
        assert!(is_newer_version("0.3.0", "0.4.0"));
        assert!(is_newer_version("0.3.0", "1.0.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.0", "0.2.9"));
    }

    #[test]
    fn parses_github_release_json() {
        let sample = r#"{
            "tag_name": "v0.4.0",
            "html_url": "https://github.com/test/OpenRAR/releases/tag/v0.4.0",
            "body": "Added Win11 menu\nFaster 7z",
            "assets": [
                { "browser_download_url": "https://github.com/test/OpenRAR/releases/download/v0.4.0/SHA256SUMS.txt" },
                { "browser_download_url": "https://github.com/test/OpenRAR/releases/download/v0.4.0/OpenRAR-x64-0.4.0-Setup.exe" }
            ]
        }"#;
        let info = parse_update_payload(sample, "").unwrap();
        assert_eq!(info.version, "v0.4.0");
        assert!(info.download_url.ends_with("OpenRAR-x64-0.4.0-Setup.exe"));
        assert!(info.sha256_url.unwrap().ends_with("SHA256SUMS.txt"));
        assert!(info.notes.contains("Added Win11 menu"));
    }

    #[test]
    fn default_repo_is_configured() {
        let cfg = UpdateSettings::default();
        assert!(cfg.auto_check);
        assert_eq!(cfg.repo, "MenukaDeshan/OpenRAR");
    }

    #[test]
    fn selects_platform_specific_release_assets() {
        let assets = vec![
            "https://github.com/MenukaDeshan/OpenRAR/releases/download/v0.4.0/OpenRAR-x64-0.4.0-Setup.exe".to_string(),
            "https://github.com/MenukaDeshan/OpenRAR/releases/download/v0.4.0/OpenRAR-macOS-universal-0.4.0.dmg".to_string(),
            "https://github.com/MenukaDeshan/OpenRAR/releases/download/v0.4.0/OpenRAR-linux-x64-0.4.0.deb".to_string(),
            "https://github.com/MenukaDeshan/OpenRAR/releases/download/v0.4.0/OpenRAR-linux-x64-0.4.0.tar.gz".to_string(),
        ];
        assert!(select_platform_asset(&assets, "windows").unwrap().ends_with("-Setup.exe"));
        assert!(select_platform_asset(&assets, "macos").unwrap().ends_with(".dmg"));
        assert!(select_platform_asset(&assets, "linux").unwrap().ends_with(".deb"));
    }

    #[test]
    #[ignore]
    fn live_github_update_check_works() {
        let cfg = load_settings();
        assert_eq!(cfg.repo, "MenukaDeshan/OpenRAR");
        let outcome = check_for_updates(&cfg).expect("live WinHTTP check should succeed");
        match outcome {
            UpdateCheckOutcome::UpToDate(v) => println!("LIVE_CHECK_OK: UpToDate({v})"),
            UpdateCheckOutcome::Available(info) => {
                println!("LIVE_CHECK_OK: Available({}) -> {}", info.version, info.download_url);
            }
            UpdateCheckOutcome::NotConfigured => panic!("unexpected NotConfigured"),
        }
    }
}

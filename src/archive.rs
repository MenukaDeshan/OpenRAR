use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use sevenz_rust2::{ArchiveEntry as SevenZEntry, ArchiveReader, ArchiveWriter, Password};
use sha2::{Digest, Sha256};
use thiserror::Error;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::format::{
    format_dos_datetime, format_nt_filetime, format_unix_timestamp, normalize_entry_path,
};

/// Cooperative pause/cancel handle shared between the UI progress dialog and worker threads.
#[derive(Debug, Default, Clone)]
pub struct TaskControl {
    pub paused: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
}

impl TaskControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn toggle_pause(&self) {
        let prev = self.paused.load(Ordering::Relaxed);
        self.paused.store(!prev, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn check(&self) -> Result<(), ArchiveError> {
        while self.paused.load(Ordering::Relaxed) {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(ArchiveError::Cancelled);
            }
            thread::sleep(Duration::from_millis(60));
        }
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(ArchiveError::Cancelled);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Rar,
    Zip,
    SevenZ,
    Tar,
    TarGz,
    Gz,
}

impl ArchiveFormat {
    pub fn detect(path: &Path) -> Option<Self> {
        let lower = path.file_name()?.to_string_lossy().to_lowercase();
        if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            return Some(Self::TarGz);
        }
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .as_deref()
        {
            Some("rar") => Some(Self::Rar),
            Some("zip") => Some(Self::Zip),
            Some("7z") => Some(Self::SevenZ),
            Some("tar") => Some(Self::Tar),
            Some("gz") => Some(Self::Gz),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rar => "RAR",
            Self::Zip => "ZIP",
            Self::SevenZ => "7Z",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::Gz => "GZ",
        }
    }

    pub fn supported_extensions() -> &'static [&'static str] {
        &["rar", "zip", "7z", "tar", "tgz", "gz"]
    }
}

/// Clean human-readable file type description for the Type column.
pub fn file_type_label(name: &str, is_dir: bool) -> String {
    if is_dir {
        return "Folder".to_string();
    }
    let path = Path::new(name);
    if let Some(fmt) = ArchiveFormat::detect(path) {
        return format!("{} Archive", fmt.label());
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .as_deref()
    {
        Some("pdf") => "PDF Document".into(),
        Some("doc" | "docx") => "Word Document".into(),
        Some("xls" | "xlsx") => "Excel Workbook".into(),
        Some("csv") => "CSV File".into(),
        Some("txt") => "TXT Document".into(),
        Some("md") => "Markdown File".into(),
        Some("rs") => "Rust Source".into(),
        Some("js") => "JavaScript File".into(),
        Some("ts" | "tsx") => "TypeScript File".into(),
        Some("json") => "JSON File".into(),
        Some("toml") => "TOML Config".into(),
        Some("yaml" | "yml") => "YAML Config".into(),
        Some("html" | "htm") => "HTML Document".into(),
        Some("css" | "scss") => "Stylesheet".into(),
        Some("py") => "Python Script".into(),
        Some("exe") => "Application".into(),
        Some("png") => "PNG Image".into(),
        Some("jpg" | "jpeg") => "JPEG Image".into(),
        Some("svg") => "SVG Image".into(),
        Some("webp") => "WebP Image".into(),
        Some(ext) => format!("{} File", ext.to_uppercase()),
        None => "File".into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateFormat {
    Zip,
    SevenZ,
    TarGz,
    Tar,
}

impl CreateFormat {
    pub const ALL: &'static [CreateFormat] = &[
        CreateFormat::Zip,
        CreateFormat::SevenZ,
        CreateFormat::TarGz,
        CreateFormat::Tar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::SevenZ => "7Z",
            Self::TarGz => "TAR.GZ",
            Self::Tar => "TAR",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::TarGz => "tar.gz",
            Self::Tar => "tar",
        }
    }

    pub fn from_output_path(path: &Path) -> Option<Self> {
        let lower = path.file_name()?.to_string_lossy().to_lowercase();
        if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            return Some(Self::TarGz);
        }
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .as_deref()
        {
            Some("zip") => Some(Self::Zip),
            Some("7z") => Some(Self::SevenZ),
            Some("tar") => Some(Self::Tar),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionLevel {
    Store,
    Fast,
    Normal,
    Best,
}

impl CompressionLevel {
    pub const ALL: &'static [CompressionLevel] = &[
        CompressionLevel::Store,
        CompressionLevel::Fast,
        CompressionLevel::Normal,
        CompressionLevel::Best,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Store => "Store",
            Self::Fast => "Fast",
            Self::Normal => "Normal",
            Self::Best => "Best",
        }
    }

    fn to_flate2(self) -> Compression {
        match self {
            Self::Store => Compression::none(),
            Self::Fast => Compression::fast(),
            Self::Normal => Compression::default(),
            Self::Best => Compression::best(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub packed_size: Option<u64>,
    pub modified: Option<String>,
    pub encrypted: bool,
}

#[derive(Debug, Clone)]
pub struct ArchiveInfo {
    pub path: PathBuf,
    pub format: ArchiveFormat,
    pub file_size: u64,
    pub entries: Vec<ArchiveEntry>,
    pub has_encrypted: bool,
}

impl ArchiveInfo {
    pub fn total_unpacked(&self) -> u64 {
        self.entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum()
    }

    pub fn file_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.is_dir).count()
    }

    pub fn folder_count(&self) -> usize {
        let mut folders = HashSet::new();
        for e in &self.entries {
            if e.is_dir {
                folders.insert(e.path.clone());
            } else if let Some(pos) = e.path.rfind('/') {
                folders.insert(e.path[..pos].to_string());
            }
        }
        folders.len()
    }
}

#[derive(Debug, Clone)]
pub struct ProgressUpdate {
    pub done: usize,
    pub total: usize,
    pub current: String,
}

#[derive(Debug, Clone)]
pub struct ExtractReport {
    pub files_extracted: usize,
    pub bytes_extracted: u64,
    pub destination: PathBuf,
}

#[derive(Debug, Clone)]
pub struct TestReport {
    pub files_verified: usize,
    pub bytes_verified: u64,
}

#[derive(Debug, Clone)]
pub struct CreateReport {
    pub files_added: usize,
    pub archive_size: u64,
    pub output_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct RepairReport {
    pub entries_recovered: usize,
    pub entries_skipped: usize,
    pub output_path: PathBuf,
}

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("Unsupported archive format: {0}")]
    UnsupportedFormat(String),
    #[error("This archive is password-protected")]
    PasswordRequired,
    #[error("Incorrect password")]
    InvalidPassword,
    #[error("Operation cancelled")]
    Cancelled,
    #[error("Blocked unsafe path in archive: {0}")]
    UnsafePath(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Message(String),
}

/// Safely join an archive entry path onto a destination directory, preventing Zip-Slip / path traversal.
pub fn safe_join(dest: &Path, entry_path: &str) -> Result<PathBuf, ArchiveError> {
    let normalized = entry_path.replace('\\', "/");
    let mut out = dest.to_path_buf();
    let mut has_component = false;

    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.contains(':') {
                    return Err(ArchiveError::UnsafePath(entry_path.to_string()));
                }
                out.push(part);
                has_component = true;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::UnsafePath(entry_path.to_string()));
            }
        }
    }

    if !has_component {
        return Err(ArchiveError::UnsafePath(entry_path.to_string()));
    }
    Ok(out)
}

fn entry_matches_selection(entry_path: &str, selected: Option<&HashSet<String>>) -> bool {
    let Some(set) = selected else {
        return true;
    };
    if set.is_empty() {
        return true;
    }
    if set.contains(entry_path) {
        return true;
    }
    set.iter().any(|sel| {
        let prefix = sel.trim_end_matches('/');
        entry_path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn map_unrar_err(err: unrar::error::UnrarError, has_password: bool) -> ArchiveError {
    use unrar::error::Code;
    match err.code {
        Code::MissingPassword => ArchiveError::PasswordRequired,
        Code::BadPassword => {
            if has_password {
                ArchiveError::InvalidPassword
            } else {
                ArchiveError::PasswordRequired
            }
        }
        _ => ArchiveError::Message(err.to_string()),
    }
}

fn map_sevenz_err(err: sevenz_rust2::Error, has_password: bool) -> ArchiveError {
    match err {
        sevenz_rust2::Error::PasswordRequired => ArchiveError::PasswordRequired,
        sevenz_rust2::Error::MaybeBadPassword(_) => {
            if has_password {
                ArchiveError::InvalidPassword
            } else {
                ArchiveError::PasswordRequired
            }
        }
        other => ArchiveError::Message(other.to_string()),
    }
}

/// Compute lowercase hex SHA-256 digest of a file on disk.
pub fn file_sha256(path: &Path) -> Result<String, ArchiveError> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Inspect an archive and return its normalized metadata and entry listing.
pub fn inspect_archive(path: &Path, password: Option<&str>) -> Result<ArchiveInfo, ArchiveError> {
    let format = ArchiveFormat::detect(path).ok_or_else(|| {
        ArchiveError::UnsupportedFormat(path.display().to_string())
    })?;
    let file_size = fs::metadata(path)?.len();

    let entries = match format {
        ArchiveFormat::Rar => inspect_rar(path, password)?,
        ArchiveFormat::Zip => inspect_zip(path)?,
        ArchiveFormat::SevenZ => inspect_7z(path, password)?,
        ArchiveFormat::Tar => inspect_tar(path)?,
        ArchiveFormat::TarGz => inspect_targz(path)?,
        ArchiveFormat::Gz => inspect_gz(path, file_size)?,
    };

    let has_encrypted = entries.iter().any(|e| e.encrypted);
    Ok(ArchiveInfo {
        path: path.to_path_buf(),
        format,
        file_size,
        entries,
        has_encrypted,
    })
}

fn inspect_rar(path: &Path, password: Option<&str>) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let has_pw = password.is_some_and(|p| !p.is_empty());
    let archive = match password {
        Some(pw) if !pw.is_empty() => unrar::Archive::with_password(path, pw),
        _ => unrar::Archive::new(path),
    };

    let mut cursor = archive
        .open_for_listing()
        .map_err(|e| map_unrar_err(e, has_pw))?;
    let mut entries = Vec::new();

    while let Some(header_cursor) = cursor
        .read_header()
        .map_err(|e| map_unrar_err(e, has_pw))?
    {
        let h = header_cursor.entry();
        let norm = normalize_entry_path(&h.filename.to_string_lossy());
        if !norm.is_empty() {
            entries.push(ArchiveEntry {
                path: norm,
                is_dir: h.is_directory(),
                size: h.unpacked_size,
                packed_size: None,
                modified: format_dos_datetime(h.file_time),
                encrypted: h.is_encrypted(),
            });
        }
        cursor = header_cursor
            .skip()
            .map_err(|e| map_unrar_err(e, has_pw))?;
    }

    Ok(entries)
}

fn inspect_zip(path: &Path) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|e| ArchiveError::Message(e.to_string()))?;
    let mut entries = Vec::with_capacity(archive.len());

    for i in 0..archive.len() {
        let f = archive
            .by_index_raw(i)
            .map_err(|e| ArchiveError::Message(e.to_string()))?;
        let raw_name = f
            .name()
            .map_err(|e| ArchiveError::Message(e.to_string()))?
            .into_owned();
        let is_dir = f.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');
        let norm = normalize_entry_path(&raw_name);
        if norm.is_empty() {
            continue;
        }
        let modified = f.last_modified().map(|dt| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute()
            )
        });
        entries.push(ArchiveEntry {
            path: norm,
            is_dir,
            size: f.size(),
            packed_size: Some(f.compressed_size()),
            modified,
            encrypted: f.encrypted(),
        });
    }

    Ok(entries)
}

fn inspect_7z(path: &Path, password: Option<&str>) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let has_pw = password.is_some_and(|p| !p.is_empty());
    let pw = match password {
        Some(p) if !p.is_empty() => Password::from(p),
        _ => Password::empty(),
    };
    let reader = ArchiveReader::open(path, pw).map_err(|e| map_sevenz_err(e, has_pw))?;
    let mut entries = Vec::new();

    for e in &reader.archive().files {
        let norm = normalize_entry_path(&e.name);
        if norm.is_empty() {
            continue;
        }
        let modified = if e.has_last_modified_date {
            format_nt_filetime(u64::from(e.last_modified_date))
        } else {
            None
        };
        entries.push(ArchiveEntry {
            path: norm,
            is_dir: e.is_directory,
            size: e.size,
            packed_size: if e.compressed_size > 0 {
                Some(e.compressed_size)
            } else {
                None
            },
            modified,
            encrypted: false,
        });
    }

    Ok(entries)
}

fn inspect_tar_reader<R: Read>(reader: R) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let mut archive = tar::Archive::new(reader);
    let mut entries = Vec::new();

    for item in archive.entries()? {
        let entry = item?;
        let raw_path = entry.path()?.to_string_lossy().to_string();
        let norm = normalize_entry_path(&raw_path);
        if norm.is_empty() {
            continue;
        }
        let is_dir = entry.header().entry_type().is_dir();
        let size = entry.header().size().unwrap_or(0);
        let modified = entry
            .header()
            .mtime()
            .ok()
            .and_then(|m| format_unix_timestamp(m as i64));
        entries.push(ArchiveEntry {
            path: norm,
            is_dir,
            size,
            packed_size: None,
            modified,
            encrypted: false,
        });
    }

    Ok(entries)
}

fn inspect_tar(path: &Path) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    inspect_tar_reader(File::open(path)?)
}

fn inspect_targz(path: &Path) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    inspect_tar_reader(GzDecoder::new(File::open(path)?))
}

fn gz_inner_filename(path: &Path) -> String {
    if let Ok(f) = File::open(path) {
        let dec = GzDecoder::new(f);
        if let Some(hdr) = dec.header() {
            if let Some(name) = hdr.filename() {
                let s = String::from_utf8_lossy(name).trim().to_string();
                if !s.is_empty() {
                    return normalize_entry_path(&s);
                }
            }
        }
    }
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "extracted.bin".to_string())
}

fn inspect_gz(path: &Path, file_size: u64) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let name = gz_inner_filename(path);
    let mut dec = GzDecoder::new(File::open(path)?);
    let mut size = 0u64;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = dec.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
    }
    Ok(vec![ArchiveEntry {
        path: name,
        is_dir: false,
        size,
        packed_size: Some(file_size),
        modified: None,
        encrypted: false,
    }])
}

/// Read up to `max_bytes` from a single file inside an archive (used by the built-in Quick Viewer).
pub fn read_entry_bytes(
    path: &Path,
    entry_path: &str,
    password: Option<&str>,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), ArchiveError> {
    let format = ArchiveFormat::detect(path).ok_or_else(|| {
        ArchiveError::UnsupportedFormat(path.display().to_string())
    })?;
    let target = normalize_entry_path(entry_path);

    let read_capped = |r: &mut dyn Read| -> io::Result<(Vec<u8>, bool)> {
        let mut buf = Vec::new();
        r.take((max_bytes as u64) + 1).read_to_end(&mut buf)?;
        let truncated = buf.len() > max_bytes;
        if truncated {
            buf.truncate(max_bytes);
        }
        Ok((buf, truncated))
    };

    match format {
        ArchiveFormat::Rar => {
            let has_pw = password.is_some_and(|p| !p.is_empty());
            let archive = match password {
                Some(pw) if !pw.is_empty() => unrar::Archive::with_password(path, pw),
                _ => unrar::Archive::new(path),
            };
            let mut cursor = archive
                .open_for_processing()
                .map_err(|e| map_unrar_err(e, has_pw))?;
            while let Some(hc) = cursor.read_header().map_err(|e| map_unrar_err(e, has_pw))? {
                let norm = normalize_entry_path(&hc.entry().filename.to_string_lossy());
                if norm == target && hc.entry().is_file() {
                    let (mut data, _) = hc.read().map_err(|e| map_unrar_err(e, has_pw))?;
                    let truncated = data.len() > max_bytes;
                    if truncated {
                        data.truncate(max_bytes);
                    }
                    return Ok((data, truncated));
                }
                cursor = hc.skip().map_err(|e| map_unrar_err(e, has_pw))?;
            }
            Err(ArchiveError::Message(format!("Entry not found: {target}")))
        }
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(File::open(path)?)
                .map_err(|e| ArchiveError::Message(e.to_string()))?;
            for i in 0..archive.len() {
                let name_matches = {
                    let raw = archive
                        .by_index_raw(i)
                        .map_err(|e| ArchiveError::Message(e.to_string()))?;
                    let raw_name = raw
                        .name()
                        .map_err(|e| ArchiveError::Message(e.to_string()))?
                        .into_owned();
                    normalize_entry_path(&raw_name) == target
                };
                if !name_matches {
                    continue;
                }
                let mut f = match password {
                    Some(pw) if !pw.is_empty() => archive
                        .by_index_decrypt(i, pw.as_bytes())
                        .map_err(|e| match e {
                            zip::result::ZipError::InvalidPassword => ArchiveError::InvalidPassword,
                            other => ArchiveError::Message(other.to_string()),
                        })?,
                    _ => archive.by_index(i).map_err(|e| match e {
                        zip::result::ZipError::InvalidPassword => ArchiveError::PasswordRequired,
                        zip::result::ZipError::UnsupportedArchive(msg)
                            if msg.to_lowercase().contains("password") =>
                        {
                            ArchiveError::PasswordRequired
                        }
                        other => ArchiveError::Message(other.to_string()),
                    })?,
                };
                return Ok(read_capped(&mut f)?);
            }
            Err(ArchiveError::Message(format!("Entry not found: {target}")))
        }
        ArchiveFormat::SevenZ => {
            let has_pw = password.is_some_and(|p| !p.is_empty());
            let pw = match password {
                Some(p) if !p.is_empty() => Password::from(p),
                _ => Password::empty(),
            };
            let mut reader = ArchiveReader::open(path, pw).map_err(|e| map_sevenz_err(e, has_pw))?;
            let mut found: Option<(Vec<u8>, bool)> = None;
            reader
                .for_each_entries(|entry, r| {
                    if normalize_entry_path(&entry.name) == target && !entry.is_directory {
                        let (buf, trunc) = read_capped(r)?;
                        found = Some((buf, trunc));
                        return Ok(false);
                    }
                    if !entry.is_directory {
                        let _ = io::copy(r, &mut io::sink());
                    }
                    Ok(true)
                })
                .map_err(|e| map_sevenz_err(e, has_pw))?;
            found.ok_or_else(|| ArchiveError::Message(format!("Entry not found: {target}")))
        }
        ArchiveFormat::Tar => read_tar_entry(File::open(path)?, &target, max_bytes),
        ArchiveFormat::TarGz => {
            read_tar_entry(GzDecoder::new(File::open(path)?), &target, max_bytes)
        }
        ArchiveFormat::Gz => {
            let mut dec = GzDecoder::new(File::open(path)?);
            Ok(read_capped(&mut dec)?)
        }
    }
}

fn read_tar_entry<R: Read>(
    reader: R,
    target: &str,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), ArchiveError> {
    let mut archive = tar::Archive::new(reader);
    for item in archive.entries()? {
        let entry = item?;
        let norm = normalize_entry_path(&entry.path()?.to_string_lossy());
        if norm == target {
            let mut buf = Vec::new();
            entry.take((max_bytes as u64) + 1).read_to_end(&mut buf)?;
            let truncated = buf.len() > max_bytes;
            if truncated {
                buf.truncate(max_bytes);
            }
            return Ok((buf, truncated));
        }
    }
    Err(ArchiveError::Message(format!("Entry not found: {target}")))
}

/// Extract an entire archive or a subset of selected entries into `dest`.
pub fn extract_archive<F>(
    path: &Path,
    dest: &Path,
    selected: Option<&HashSet<String>>,
    password: Option<&str>,
    overwrite: bool,
    on_progress: F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    extract_archive_with_control(
        path,
        dest,
        selected,
        password,
        overwrite,
        &TaskControl::new(),
        on_progress,
    )
}

/// Extract an archive with cooperative pause/cancel support.
pub fn extract_archive_with_control<F>(
    path: &Path,
    dest: &Path,
    selected: Option<&HashSet<String>>,
    password: Option<&str>,
    overwrite: bool,
    control: &TaskControl,
    mut on_progress: F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let format = ArchiveFormat::detect(path).ok_or_else(|| {
        ArchiveError::UnsupportedFormat(path.display().to_string())
    })?;
    fs::create_dir_all(dest)?;

    match format {
        ArchiveFormat::Rar => {
            extract_rar(path, dest, selected, password, overwrite, control, &mut on_progress)
        }
        ArchiveFormat::Zip => {
            extract_zip(path, dest, selected, password, overwrite, control, &mut on_progress)
        }
        ArchiveFormat::SevenZ => {
            extract_7z(path, dest, selected, password, overwrite, control, &mut on_progress)
        }
        ArchiveFormat::Tar => extract_tar_reader(
            File::open(path)?,
            dest,
            selected,
            overwrite,
            control,
            &mut on_progress,
        ),
        ArchiveFormat::TarGz => extract_tar_reader(
            GzDecoder::new(File::open(path)?),
            dest,
            selected,
            overwrite,
            control,
            &mut on_progress,
        ),
        ArchiveFormat::Gz => extract_gz(path, dest, overwrite, control, &mut on_progress),
    }
}

fn extract_rar<F>(
    path: &Path,
    dest: &Path,
    selected: Option<&HashSet<String>>,
    password: Option<&str>,
    overwrite: bool,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let has_pw = password.is_some_and(|p| !p.is_empty());
    let total = inspect_rar(path, password)?.len().max(1);

    let archive = match password {
        Some(pw) if !pw.is_empty() => unrar::Archive::with_password(path, pw),
        _ => unrar::Archive::new(path),
    };
    let mut cursor = archive
        .open_for_processing()
        .map_err(|e| map_unrar_err(e, has_pw))?;

    let mut done = 0usize;
    let mut files_extracted = 0usize;
    let mut bytes_extracted = 0u64;

    while let Some(header_cursor) = cursor
        .read_header()
        .map_err(|e| map_unrar_err(e, has_pw))?
    {
        control.check()?;
        let norm = normalize_entry_path(&header_cursor.entry().filename.to_string_lossy());
        let is_dir = header_cursor.entry().is_directory();
        let unpacked = header_cursor.entry().unpacked_size;
        done += 1;
        on_progress(ProgressUpdate {
            done,
            total,
            current: norm.clone(),
        });

        if norm.is_empty() || !entry_matches_selection(&norm, selected) {
            cursor = header_cursor
                .skip()
                .map_err(|e| map_unrar_err(e, has_pw))?;
            continue;
        }

        let target = safe_join(dest, &norm)?;
        if is_dir {
            fs::create_dir_all(&target)?;
            cursor = header_cursor
                .skip()
                .map_err(|e| map_unrar_err(e, has_pw))?;
        } else if target.exists() && !overwrite {
            cursor = header_cursor
                .skip()
                .map_err(|e| map_unrar_err(e, has_pw))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            cursor = header_cursor
                .extract_to(&target)
                .map_err(|e| map_unrar_err(e, has_pw))?;
            files_extracted += 1;
            bytes_extracted += unpacked;
        }
    }

    Ok(ExtractReport {
        files_extracted,
        bytes_extracted,
        destination: dest.to_path_buf(),
    })
}

fn extract_zip<F>(
    path: &Path,
    dest: &Path,
    selected: Option<&HashSet<String>>,
    password: Option<&str>,
    overwrite: bool,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|e| ArchiveError::Message(e.to_string()))?;
    let total = archive.len().max(1);

    let mut files_extracted = 0usize;
    let mut bytes_extracted = 0u64;

    for i in 0..archive.len() {
        control.check()?;
        let mut entry = match password {
            Some(pw) if !pw.is_empty() => archive
                .by_index_decrypt(i, pw.as_bytes())
                .map_err(|e| match e {
                    zip::result::ZipError::InvalidPassword => ArchiveError::InvalidPassword,
                    other => ArchiveError::Message(other.to_string()),
                })?,
            _ => archive.by_index(i).map_err(|e| match e {
                zip::result::ZipError::UnsupportedArchive(msg)
                    if msg.to_lowercase().contains("password") =>
                {
                    ArchiveError::PasswordRequired
                }
                zip::result::ZipError::InvalidPassword => ArchiveError::PasswordRequired,
                other => ArchiveError::Message(other.to_string()),
            })?,
        };

        let raw_name = entry
            .name()
            .map_err(|e| ArchiveError::Message(e.to_string()))?
            .into_owned();
        let is_dir = entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');
        let norm = normalize_entry_path(&raw_name);
        on_progress(ProgressUpdate {
            done: i + 1,
            total,
            current: norm.clone(),
        });

        if norm.is_empty() || !entry_matches_selection(&norm, selected) {
            continue;
        }

        let target = safe_join(dest, &norm)?;
        if is_dir {
            fs::create_dir_all(&target)?;
            continue;
        }
        if target.exists() && !overwrite {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        let copied = io::copy(&mut entry, &mut out)?;
        files_extracted += 1;
        bytes_extracted += copied;
    }

    Ok(ExtractReport {
        files_extracted,
        bytes_extracted,
        destination: dest.to_path_buf(),
    })
}

fn extract_7z<F>(
    path: &Path,
    dest: &Path,
    selected: Option<&HashSet<String>>,
    password: Option<&str>,
    overwrite: bool,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let has_pw = password.is_some_and(|p| !p.is_empty());
    let pw = match password {
        Some(p) if !p.is_empty() => Password::from(p),
        _ => Password::empty(),
    };
    let mut reader = ArchiveReader::open(path, pw).map_err(|e| map_sevenz_err(e, has_pw))?;
    let total = reader.archive().files.len().max(1);

    let mut done = 0usize;
    let mut files_extracted = 0usize;
    let mut bytes_extracted = 0u64;
    let mut custom_err: Option<ArchiveError> = None;

    let res = reader.for_each_entries(|entry, r| {
        if let Err(e) = control.check() {
            custom_err = Some(e);
            return Ok(false);
        }
        done += 1;
        let norm = normalize_entry_path(&entry.name);
        on_progress(ProgressUpdate {
            done,
            total,
            current: norm.clone(),
        });

        if norm.is_empty() || !entry_matches_selection(&norm, selected) {
            if !entry.is_directory {
                let _ = io::copy(r, &mut io::sink());
            }
            return Ok(true);
        }

        let target = match safe_join(dest, &norm) {
            Ok(t) => t,
            Err(e) => {
                custom_err = Some(e);
                return Ok(false);
            }
        };

        if entry.is_directory {
            if let Err(e) = fs::create_dir_all(&target) {
                custom_err = Some(ArchiveError::Io(e));
                return Ok(false);
            }
            return Ok(true);
        }

        if target.exists() && !overwrite {
            let _ = io::copy(r, &mut io::sink());
            return Ok(true);
        }

        if let Some(parent) = target.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                custom_err = Some(ArchiveError::Io(e));
                return Ok(false);
            }
        }
        match File::create(&target).and_then(|mut out| io::copy(r, &mut out)) {
            Ok(copied) => {
                files_extracted += 1;
                bytes_extracted += copied;
                Ok(true)
            }
            Err(e) => {
                custom_err = Some(ArchiveError::Io(e));
                Ok(false)
            }
        }
    });

    if let Some(err) = custom_err {
        return Err(err);
    }
    res.map_err(|e| map_sevenz_err(e, has_pw))?;

    Ok(ExtractReport {
        files_extracted,
        bytes_extracted,
        destination: dest.to_path_buf(),
    })
}

fn extract_tar_reader<R: Read, F>(
    reader: R,
    dest: &Path,
    selected: Option<&HashSet<String>>,
    overwrite: bool,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let mut archive = tar::Archive::new(reader);
    let mut done = 0usize;
    let mut files_extracted = 0usize;
    let mut bytes_extracted = 0u64;

    for item in archive.entries()? {
        control.check()?;
        let mut entry = item?;
        let raw_path = entry.path()?.to_string_lossy().to_string();
        let norm = normalize_entry_path(&raw_path);
        let is_dir = entry.header().entry_type().is_dir();
        done += 1;
        on_progress(ProgressUpdate {
            done,
            total: done,
            current: norm.clone(),
        });

        if norm.is_empty() || !entry_matches_selection(&norm, selected) {
            continue;
        }
        let target = safe_join(dest, &norm)?;
        if is_dir {
            fs::create_dir_all(&target)?;
            continue;
        }
        if target.exists() && !overwrite {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        let copied = io::copy(&mut entry, &mut out)?;
        files_extracted += 1;
        bytes_extracted += copied;
    }

    Ok(ExtractReport {
        files_extracted,
        bytes_extracted,
        destination: dest.to_path_buf(),
    })
}

fn extract_gz<F>(
    path: &Path,
    dest: &Path,
    overwrite: bool,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<ExtractReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    control.check()?;
    let name = gz_inner_filename(path);
    on_progress(ProgressUpdate {
        done: 1,
        total: 1,
        current: name.clone(),
    });
    let target = safe_join(dest, &name)?;
    if target.exists() && !overwrite {
        return Ok(ExtractReport {
            files_extracted: 0,
            bytes_extracted: 0,
            destination: dest.to_path_buf(),
        });
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut dec = GzDecoder::new(File::open(path)?);
    let mut out = File::create(&target)?;
    let copied = io::copy(&mut dec, &mut out)?;
    Ok(ExtractReport {
        files_extracted: 1,
        bytes_extracted: copied,
        destination: dest.to_path_buf(),
    })
}

/// Test archive integrity by decompressing all entries without writing to disk.
pub fn test_archive<F>(
    path: &Path,
    password: Option<&str>,
    on_progress: F,
) -> Result<TestReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    test_archive_with_control(path, password, &TaskControl::new(), on_progress)
}

pub fn test_archive_with_control<F>(
    path: &Path,
    password: Option<&str>,
    control: &TaskControl,
    mut on_progress: F,
) -> Result<TestReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let format = ArchiveFormat::detect(path).ok_or_else(|| {
        ArchiveError::UnsupportedFormat(path.display().to_string())
    })?;

    match format {
        ArchiveFormat::Rar => {
            let has_pw = password.is_some_and(|p| !p.is_empty());
            let total = inspect_rar(path, password)?.len().max(1);
            let archive = match password {
                Some(pw) if !pw.is_empty() => unrar::Archive::with_password(path, pw),
                _ => unrar::Archive::new(path),
            };
            let mut cursor = archive
                .open_for_processing()
                .map_err(|e| map_unrar_err(e, has_pw))?;
            let mut done = 0usize;
            let mut files_verified = 0usize;
            let mut bytes_verified = 0u64;

            while let Some(hc) = cursor.read_header().map_err(|e| map_unrar_err(e, has_pw))? {
                control.check()?;
                let norm = normalize_entry_path(&hc.entry().filename.to_string_lossy());
                let is_file = hc.entry().is_file();
                let size = hc.entry().unpacked_size;
                done += 1;
                on_progress(ProgressUpdate {
                    done,
                    total,
                    current: norm,
                });
                cursor = hc.test().map_err(|e| map_unrar_err(e, has_pw))?;
                if is_file {
                    files_verified += 1;
                    bytes_verified += size;
                }
            }
            Ok(TestReport {
                files_verified,
                bytes_verified,
            })
        }
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(File::open(path)?)
                .map_err(|e| ArchiveError::Message(e.to_string()))?;
            let total = archive.len().max(1);
            let mut files_verified = 0usize;
            let mut bytes_verified = 0u64;

            for i in 0..archive.len() {
                control.check()?;
                let mut f = match password {
                    Some(pw) if !pw.is_empty() => archive
                        .by_index_decrypt(i, pw.as_bytes())
                        .map_err(|e| match e {
                            zip::result::ZipError::InvalidPassword => ArchiveError::InvalidPassword,
                            other => ArchiveError::Message(other.to_string()),
                        })?,
                    _ => archive.by_index(i).map_err(|e| match e {
                        zip::result::ZipError::InvalidPassword => ArchiveError::PasswordRequired,
                        zip::result::ZipError::UnsupportedArchive(msg)
                            if msg.to_lowercase().contains("password") =>
                        {
                            ArchiveError::PasswordRequired
                        }
                        other => ArchiveError::Message(other.to_string()),
                    })?,
                };
                let raw_name = f
                    .name()
                    .map_err(|e| ArchiveError::Message(e.to_string()))?
                    .into_owned();
                let name = normalize_entry_path(&raw_name);
                let is_dir = f.is_dir();
                on_progress(ProgressUpdate {
                    done: i + 1,
                    total,
                    current: name,
                });
                if !is_dir {
                    let copied = io::copy(&mut f, &mut io::sink())?;
                    files_verified += 1;
                    bytes_verified += copied;
                }
            }
            Ok(TestReport {
                files_verified,
                bytes_verified,
            })
        }
        ArchiveFormat::SevenZ => {
            let has_pw = password.is_some_and(|p| !p.is_empty());
            let pw = match password {
                Some(p) if !p.is_empty() => Password::from(p),
                _ => Password::empty(),
            };
            let mut reader = ArchiveReader::open(path, pw).map_err(|e| map_sevenz_err(e, has_pw))?;
            let total = reader.archive().files.len().max(1);
            let mut done = 0usize;
            let mut files_verified = 0usize;
            let mut bytes_verified = 0u64;
            let mut cancel_err = None;

            reader
                .for_each_entries(|entry, r| {
                    if let Err(e) = control.check() {
                        cancel_err = Some(e);
                        return Ok(false);
                    }
                    done += 1;
                    on_progress(ProgressUpdate {
                        done,
                        total,
                        current: normalize_entry_path(&entry.name),
                    });
                    if !entry.is_directory {
                        let copied = io::copy(r, &mut io::sink())?;
                        files_verified += 1;
                        bytes_verified += copied;
                    }
                    Ok(true)
                })
                .map_err(|e| map_sevenz_err(e, has_pw))?;
            if let Some(e) = cancel_err {
                return Err(e);
            }

            Ok(TestReport {
                files_verified,
                bytes_verified,
            })
        }
        ArchiveFormat::Tar => test_tar_reader(File::open(path)?, control, &mut on_progress),
        ArchiveFormat::TarGz => {
            test_tar_reader(GzDecoder::new(File::open(path)?), control, &mut on_progress)
        }
        ArchiveFormat::Gz => {
            control.check()?;
            let name = gz_inner_filename(path);
            on_progress(ProgressUpdate {
                done: 1,
                total: 1,
                current: name,
            });
            let mut dec = GzDecoder::new(File::open(path)?);
            let copied = io::copy(&mut dec, &mut io::sink())?;
            Ok(TestReport {
                files_verified: 1,
                bytes_verified: copied,
            })
        }
    }
}

fn test_tar_reader<R: Read, F>(
    reader: R,
    control: &TaskControl,
    on_progress: &mut F,
) -> Result<TestReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let mut archive = tar::Archive::new(reader);
    let mut done = 0usize;
    let mut files_verified = 0usize;
    let mut bytes_verified = 0u64;
    for item in archive.entries()? {
        control.check()?;
        let mut entry = item?;
        let name = normalize_entry_path(&entry.path()?.to_string_lossy());
        let is_dir = entry.header().entry_type().is_dir();
        done += 1;
        on_progress(ProgressUpdate {
            done,
            total: done,
            current: name,
        });
        if !is_dir {
            let copied = io::copy(&mut entry, &mut io::sink())?;
            files_verified += 1;
            bytes_verified += copied;
        }
    }
    Ok(TestReport {
        files_verified,
        bytes_verified,
    })
}

struct SourceItem {
    disk_path: PathBuf,
    archive_name: String,
    is_dir: bool,
}

fn collect_sources(sources: &[PathBuf]) -> Result<Vec<SourceItem>, ArchiveError> {
    let mut items = Vec::new();
    for src in sources {
        if !src.exists() {
            return Err(ArchiveError::Message(format!(
                "Source not found: {}",
                src.display()
            )));
        }
        let base_parent = src.parent().unwrap_or_else(|| Path::new(""));
        if src.is_file() {
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .ok_or_else(|| ArchiveError::Message("Invalid source filename".into()))?;
            items.push(SourceItem {
                disk_path: src.clone(),
                archive_name: normalize_entry_path(&name),
                is_dir: false,
            });
        } else {
            for entry in WalkDir::new(src).into_iter() {
                let entry = entry.map_err(|e| ArchiveError::Message(e.to_string()))?;
                let p = entry.path();
                let rel = p.strip_prefix(base_parent).unwrap_or(p);
                let norm = normalize_entry_path(&rel.to_string_lossy());
                if norm.is_empty() {
                    continue;
                }
                items.push(SourceItem {
                    disk_path: p.to_path_buf(),
                    archive_name: norm,
                    is_dir: entry.file_type().is_dir(),
                });
            }
        }
    }
    if items.is_empty() {
        return Err(ArchiveError::Message("No files selected to archive".into()));
    }
    Ok(items)
}

/// Create a new archive in ZIP, 7Z, TAR.GZ, or TAR format.
pub fn create_archive<F>(
    sources: &[PathBuf],
    output: &Path,
    format: CreateFormat,
    level: CompressionLevel,
    on_progress: F,
) -> Result<CreateReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    create_archive_with_control(sources, output, format, level, &TaskControl::new(), on_progress)
}

pub fn create_archive_with_control<F>(
    sources: &[PathBuf],
    output: &Path,
    format: CreateFormat,
    level: CompressionLevel,
    control: &TaskControl,
    mut on_progress: F,
) -> Result<CreateReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    let items = collect_sources(sources)?;
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let total = items.len().max(1);
    let mut files_added = 0usize;

    match format {
        CreateFormat::Zip => {
            let file = File::create(output)?;
            let mut writer = ZipWriter::new(file);
            let options = match level {
                CompressionLevel::Store => {
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
                }
                CompressionLevel::Fast => SimpleFileOptions::default()
                    .compression_method(CompressionMethod::Deflated)
                    .compression_level(Some(1)),
                CompressionLevel::Normal => SimpleFileOptions::default()
                    .compression_method(CompressionMethod::Deflated)
                    .compression_level(Some(6)),
                CompressionLevel::Best => SimpleFileOptions::default()
                    .compression_method(CompressionMethod::Deflated)
                    .compression_level(Some(9)),
            };

            for (idx, item) in items.iter().enumerate() {
                control.check()?;
                on_progress(ProgressUpdate {
                    done: idx + 1,
                    total,
                    current: item.archive_name.clone(),
                });
                if item.is_dir {
                    let dir_name = format!("{}/", item.archive_name.trim_end_matches('/'));
                    writer
                        .add_directory(dir_name, options)
                        .map_err(|e| ArchiveError::Message(e.to_string()))?;
                } else {
                    writer
                        .start_file(&item.archive_name, options)
                        .map_err(|e| ArchiveError::Message(e.to_string()))?;
                    let mut f = File::open(&item.disk_path)?;
                    io::copy(&mut f, &mut writer)?;
                    files_added += 1;
                }
            }
            writer
                .finish()
                .map_err(|e| ArchiveError::Message(e.to_string()))?;
        }
        CreateFormat::SevenZ => {
            let mut writer = ArchiveWriter::create(output)
                .map_err(|e| ArchiveError::Message(e.to_string()))?;
            for (idx, item) in items.iter().enumerate() {
                control.check()?;
                on_progress(ProgressUpdate {
                    done: idx + 1,
                    total,
                    current: item.archive_name.clone(),
                });
                let entry = SevenZEntry::from_path(&item.disk_path, item.archive_name.clone());
                if item.is_dir {
                    writer
                        .push_archive_entry::<File>(entry, None)
                        .map_err(|e| ArchiveError::Message(e.to_string()))?;
                } else {
                    let f = File::open(&item.disk_path)?;
                    writer
                        .push_archive_entry(entry, Some(f))
                        .map_err(|e| ArchiveError::Message(e.to_string()))?;
                    files_added += 1;
                }
            }
            writer.finish()?;
        }
        CreateFormat::Tar => {
            let file = File::create(output)?;
            let mut builder = tar::Builder::new(file);
            for (idx, item) in items.iter().enumerate() {
                control.check()?;
                on_progress(ProgressUpdate {
                    done: idx + 1,
                    total,
                    current: item.archive_name.clone(),
                });
                if item.is_dir {
                    builder.append_dir(&item.archive_name, &item.disk_path)?;
                } else {
                    builder.append_path_with_name(&item.disk_path, &item.archive_name)?;
                    files_added += 1;
                }
            }
            builder.finish()?;
        }
        CreateFormat::TarGz => {
            let file = File::create(output)?;
            let encoder = GzEncoder::new(file, level.to_flate2());
            let mut builder = tar::Builder::new(encoder);
            for (idx, item) in items.iter().enumerate() {
                control.check()?;
                on_progress(ProgressUpdate {
                    done: idx + 1,
                    total,
                    current: item.archive_name.clone(),
                });
                if item.is_dir {
                    builder.append_dir(&item.archive_name, &item.disk_path)?;
                } else {
                    builder.append_path_with_name(&item.disk_path, &item.archive_name)?;
                    files_added += 1;
                }
            }
            let encoder = builder.into_inner()?;
            encoder.finish()?.flush()?;
        }
    }

    let archive_size = fs::metadata(output)?.len();
    Ok(CreateReport {
        files_added,
        archive_size,
        output_path: output.to_path_buf(),
    })
}

/// Remove selected entries from a `.zip` archive via safe atomic rewrite.
pub fn delete_zip_entries(path: &Path, targets: &HashSet<String>) -> Result<usize, ArchiveError> {
    if ArchiveFormat::detect(path) != Some(ArchiveFormat::Zip) {
        return Err(ArchiveError::Message(
            "In-archive deletion is currently supported for ZIP archives.".into(),
        ));
    }
    let tmp_path = path.with_extension("zip.openrar_tmp");
    let mut removed = 0usize;

    {
        let mut src = ZipArchive::new(File::open(path)?)
            .map_err(|e| ArchiveError::Message(e.to_string()))?;
        let mut dst = ZipWriter::new(File::create(&tmp_path)?);

        for i in 0..src.len() {
            let raw = src
                .by_index_raw(i)
                .map_err(|e| ArchiveError::Message(e.to_string()))?;
            let raw_name = raw
                .name()
                .map_err(|e| ArchiveError::Message(e.to_string()))?
                .into_owned();
            let norm = normalize_entry_path(&raw_name);
            if entry_matches_selection(&norm, Some(targets)) {
                removed += 1;
                continue;
            }
            dst.raw_copy_file(raw)
                .map_err(|e| ArchiveError::Message(e.to_string()))?;
        }
        dst.finish()
            .map_err(|e| ArchiveError::Message(e.to_string()))?;
    }

    fs::rename(&tmp_path, path)?;
    Ok(removed)
}

/// Attempt to rebuild a ZIP archive by salvaging every readable entry into `output`.
pub fn repair_zip<F>(
    path: &Path,
    output: &Path,
    control: &TaskControl,
    mut on_progress: F,
) -> Result<RepairReport, ArchiveError>
where
    F: FnMut(ProgressUpdate),
{
    if ArchiveFormat::detect(path) != Some(ArchiveFormat::Zip) {
        return Err(ArchiveError::Message(
            "Archive rebuild is supported for ZIP files; use Test to check RAR/7Z/TAR integrity."
                .into(),
        ));
    }
    let mut src = ZipArchive::new(File::open(path)?)
        .map_err(|e| ArchiveError::Message(format!("Cannot read ZIP directory: {e}")))?;
    let total = src.len().max(1);
    let mut dst = ZipWriter::new(File::create(output)?);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut recovered = 0usize;
    let mut skipped = 0usize;

    for i in 0..src.len() {
        control.check()?;
        let label = src
            .by_index_raw(i)
            .ok()
            .and_then(|f| f.name().ok().map(|s| s.into_owned()))
            .unwrap_or_else(|| format!("entry #{i}"));
        on_progress(ProgressUpdate {
            done: i + 1,
            total,
            current: label.clone(),
        });

        match src.by_index(i) {
            Ok(mut entry) => {
                let raw_name = match entry.name() {
                    Ok(n) => n.into_owned(),
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                if entry.is_dir() {
                    if dst.add_directory(&raw_name, opts).is_ok() {
                        recovered += 1;
                    } else {
                        skipped += 1;
                    }
                } else {
                    let mut buf = Vec::new();
                    if entry.read_to_end(&mut buf).is_ok()
                        && dst.start_file(&raw_name, opts).is_ok()
                        && dst.write_all(&buf).is_ok()
                    {
                        recovered += 1;
                    } else {
                        skipped += 1;
                    }
                }
            }
            Err(_) => {
                skipped += 1;
            }
        }
    }

    dst.finish()
        .map_err(|e| ArchiveError::Message(e.to_string()))?;
    Ok(RepairReport {
        entries_recovered: recovered,
        entries_skipped: skipped,
        output_path: output.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn safe_join_blocks_traversal() {
        let base = Path::new("C:/extract");
        assert!(safe_join(base, "docs/readme.txt").is_ok());
        assert!(safe_join(base, "../evil.txt").is_err());
        assert!(safe_join(base, "a/../../evil.txt").is_err());
        assert!(safe_join(base, "/etc/passwd").is_err());
        assert!(safe_join(base, "C:/Windows/win.ini").is_err());
    }

    #[test]
    fn roundtrip_zip_7z_targz_tar() {
        let dir = tempdir().unwrap();
        let src_dir = dir.path().join("sample");
        fs::create_dir_all(src_dir.join("nested")).unwrap();
        fs::write(src_dir.join("hello.txt"), b"OpenRAR minimal Rust archive manager").unwrap();
        fs::write(src_dir.join("nested").join("data.bin"), vec![42u8; 4096]).unwrap();

        for (fmt, filename) in [
            (CreateFormat::Zip, "out.zip"),
            (CreateFormat::SevenZ, "out.7z"),
            (CreateFormat::TarGz, "out.tar.gz"),
            (CreateFormat::Tar, "out.tar"),
        ] {
            let archive_path = dir.path().join(filename);
            let created = create_archive(
                &[src_dir.clone()],
                &archive_path,
                fmt,
                CompressionLevel::Normal,
                |_| {},
            )
            .unwrap();
            assert_eq!(created.files_added, 2);

            let info = inspect_archive(&archive_path, None).unwrap();
            assert_eq!(info.file_count(), 2);

            let (preview, truncated) =
                read_entry_bytes(&archive_path, "sample/hello.txt", None, 1024).unwrap();
            assert!(!truncated);
            assert_eq!(preview, b"OpenRAR minimal Rust archive manager");

            let tested = test_archive(&archive_path, None, |_| {}).unwrap();
            assert_eq!(tested.files_verified, 2);

            let out_dir = dir.path().join(format!("extracted_{filename}"));
            let extracted =
                extract_archive(&archive_path, &out_dir, None, None, true, |_| {}).unwrap();
            assert_eq!(extracted.files_extracted, 2);
            assert_eq!(
                fs::read_to_string(out_dir.join("sample/hello.txt")).unwrap(),
                "OpenRAR minimal Rust archive manager"
            );

            let partial_dir = dir.path().join(format!("partial_{filename}"));
            let mut sel = HashSet::new();
            sel.insert("sample/hello.txt".to_string());
            let partial =
                extract_archive(&archive_path, &partial_dir, Some(&sel), None, true, |_| {})
                    .unwrap();
            assert_eq!(partial.files_extracted, 1);
            assert!(partial_dir.join("sample/hello.txt").exists());
            assert!(!partial_dir.join("sample/nested/data.bin").exists());
        }
    }

    #[test]
    fn zip_delete_repair_and_sha256() {
        let dir = tempdir().unwrap();
        let f1 = dir.path().join("a.txt");
        let f2 = dir.path().join("b.txt");
        fs::write(&f1, b"alpha").unwrap();
        fs::write(&f2, b"beta").unwrap();

        let zip_path = dir.path().join("pack.zip");
        create_archive(
            &[f1, f2],
            &zip_path,
            CreateFormat::Zip,
            CompressionLevel::Normal,
            |_| {},
        )
        .unwrap();

        let digest = file_sha256(&zip_path).unwrap();
        assert_eq!(digest.len(), 64);

        let rebuilt = dir.path().join("rebuilt_pack.zip");
        let rep = repair_zip(&zip_path, &rebuilt, &TaskControl::new(), |_| {}).unwrap();
        assert_eq!(rep.entries_recovered, 2);
        assert_eq!(rep.entries_skipped, 0);

        let mut del = HashSet::new();
        del.insert("a.txt".to_string());
        let removed = delete_zip_entries(&zip_path, &del).unwrap();
        assert_eq!(removed, 1);

        let info = inspect_archive(&zip_path, None).unwrap();
        assert_eq!(info.file_count(), 1);
        assert_eq!(info.entries[0].path, "b.txt");
    }
}

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

/// Format a byte count into a compact, readable string (e.g. `1.4 MB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Format compression savings percentage (e.g. `64%`).
pub fn format_savings(unpacked: u64, packed: Option<u64>) -> String {
    match packed {
        Some(p) if unpacked > 0 && p <= unpacked => {
            let saved = ((unpacked - p) as f64 / unpacked as f64) * 100.0;
            format!("{saved:.0}%")
        }
        Some(p) if unpacked > 0 && p > unpacked => "0%".to_string(),
        _ => "—".to_string(),
    }
}

/// Decode MS-DOS packed date/time (used by RAR headers) into `YYYY-MM-DD HH:MM`.
pub fn format_dos_datetime(dos: u32) -> Option<String> {
    if dos == 0 {
        return None;
    }
    let time_part = (dos & 0xFFFF) as u16;
    let date_part = ((dos >> 16) & 0xFFFF) as u16;

    let year = ((date_part >> 9) & 0x7F) as i32 + 1980;
    let month = ((date_part >> 5) & 0x0F) as u32;
    let day = (date_part & 0x1F) as u32;

    let hour = ((time_part >> 11) & 0x1F) as u32;
    let min = ((time_part >> 5) & 0x3F) as u32;
    let sec = ((time_part & 0x1F) * 2) as u32;

    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let time = NaiveTime::from_hms_opt(hour, min, sec.min(59))?;
    let dt = NaiveDateTime::new(date, time);
    Some(dt.format("%Y-%m-%d %H:%M").to_string())
}

/// Format Unix timestamp seconds into local `YYYY-MM-DD HH:MM`.
pub fn format_unix_timestamp(secs: i64) -> Option<String> {
    if secs <= 0 {
        return None;
    }
    let dt: DateTime<Local> = Local.timestamp_opt(secs, 0).single()?;
    Some(dt.format("%Y-%m-%d %H:%M").to_string())
}

/// Format Windows FILETIME (100ns ticks since 1601-01-01, used by 7z) into local `YYYY-MM-DD HH:MM`.
pub fn format_nt_filetime(ticks: u64) -> Option<String> {
    const WINDOWS_EPOCH_DIFF_SECS: u64 = 11_644_473_600;
    let secs = ticks / 10_000_000;
    if secs <= WINDOWS_EPOCH_DIFF_SECS {
        return None;
    }
    let unix = (secs - WINDOWS_EPOCH_DIFF_SECS) as i64;
    format_unix_timestamp(unix)
}

/// Normalize an archive entry path to clean forward-slash relative form.
pub fn normalize_entry_path(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim_start_matches("./").trim_matches('/');
    trimmed.to_string()
}
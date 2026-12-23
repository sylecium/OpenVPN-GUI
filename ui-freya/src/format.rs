use chrono::{DateTime, Local};

use crate::prefs::{self, tr, Lang};

/// Custom display name, else the file name without `.ovpn`.
pub fn profile_label(path: &str, display_name: Option<&str>) -> String {
    if let Some(name) = display_name.map(str::trim).filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    let trimmed = path.trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    match name.len().checked_sub(5) {
        Some(cut) if name.as_bytes()[cut..].eq_ignore_ascii_case(b".ovpn") => {
            name[..cut].to_string()
        }
        _ => name.to_string(),
    }
}

fn scaled(mut value: f64, units: &[&str], decimals: impl Fn(f64) -> usize) -> String {
    let mut unit = 0;
    while value >= 1024. && unit < units.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    let precision = if unit == 0 { 0 } else { decimals(value) };
    let mut number = format!("{value:.precision$}");
    if number.contains('.') {
        number.truncate(number.trim_end_matches('0').trim_end_matches('.').len());
    }
    format!("{number} {}", units[unit])
}

pub fn bitrate(bytes_per_sec: f64) -> String {
    scaled(bytes_per_sec, &["B/s", "KB/s", "MB/s", "GB/s"], |v| {
        usize::from(v < 10.)
    })
}

pub fn bytes(count: u64) -> String {
    scaled(count as f64, &["B", "KB", "MB", "GB", "TB"], |v| {
        if v < 10. {
            2
        } else {
            usize::from(v < 100.)
        }
    })
}

fn local(ts_unix_ms: u64, format: &str) -> String {
    DateTime::from_timestamp_millis(ts_unix_ms as i64).map_or_else(String::new, |time| {
        time.with_timezone(&Local).format(format).to_string()
    })
}

pub fn time(ts_unix_ms: u64) -> String {
    local(
        ts_unix_ms,
        match prefs::lang() {
            Lang::En => "%-I:%M:%S %p",
            Lang::Fr => "%H:%M:%S",
        },
    )
}

pub fn date_time(ts_unix_ms: u64) -> String {
    local(
        ts_unix_ms,
        match prefs::lang() {
            Lang::En => "%-m/%-d/%Y, %-I:%M:%S %p",
            Lang::Fr => "%d/%m/%Y %H:%M:%S",
        },
    )
}

pub fn history_event(event: &str) -> &str {
    match event {
        "connect_requested" => tr("Connection requested", "Connexion demandée"),
        "connect_failed" => tr("Connection failed", "Échec de connexion"),
        "disconnect_requested" => tr("Disconnection requested", "Déconnexion demandée"),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::{bitrate, bytes, profile_label};

    #[test]
    fn labels_and_sizes_match_the_web_ui() {
        assert_eq!(profile_label("/a/Work.OVPN", None), "Work");
        assert_eq!(profile_label("/a/b.conf", Some("  ")), "b.conf");
        assert_eq!(profile_label("/a/b.ovpn", Some("Home")), "Home");
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(20 * 1024 * 1024), "20 MB");
        assert_eq!(bitrate(500.4), "500 B/s");
        assert_eq!(bitrate(2048.), "2 KB/s");
    }
}

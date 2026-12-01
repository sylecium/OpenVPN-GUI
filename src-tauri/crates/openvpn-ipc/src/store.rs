use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentProfile {
    pub path: String,
    pub last_used_unix_ms: u64,
    /// Display label in the application only (file path remains unchanged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub ts_unix_ms: u64,
    pub event: String,
    pub profile_path: Option<String>,
    pub details: Option<String>,
}

pub fn remove_recent_profile(profile_path: String) -> Result<(), String> {
    let path = recent_profiles_path();
    let mut current = read_json_file::<Vec<RecentProfile>>(&path)?;
    current.retain(|item| item.path != profile_path);
    write_json_file(&path, &current)
}

pub fn recent_profiles() -> Result<Vec<RecentProfile>, String> {
    read_json_file::<Vec<RecentProfile>>(&recent_profiles_path())
}

pub fn reorder_recent_profiles(ordered_paths: Vec<String>) -> Result<(), String> {
    let path = recent_profiles_path();
    let current = read_json_file::<Vec<RecentProfile>>(&path)?;
    if ordered_paths.len() != current.len() {
        return Err("invalid reordering: inconsistent number of profiles".to_string());
    }
    let mut map: HashMap<String, RecentProfile> = current
        .into_iter()
        .map(|entry| (entry.path.clone(), entry))
        .collect();
    if map.len() != ordered_paths.len() {
        return Err("invalid reordering: duplicates in saved list".to_string());
    }
    let mut reordered = Vec::with_capacity(ordered_paths.len());
    for path_entry in ordered_paths {
        let Some(entry) = map.remove(&path_entry) else {
            return Err(format!(
                "invalid reordering: unknown profile ({path_entry})"
            ));
        };
        reordered.push(entry);
    }
    if !map.is_empty() {
        return Err("invalid reordering: incomplete order".to_string());
    }
    write_json_file(&path, &reordered)
}

pub fn upsert_recent_profile(profile_path: String) -> Result<(), String> {
    let path = recent_profiles_path();
    let mut current = read_json_file::<Vec<RecentProfile>>(&path)?;
    let now = now_unix_ms();

    if let Some(entry) = current.iter_mut().find(|item| item.path == profile_path) {
        entry.last_used_unix_ms = now;
    } else {
        current.push(RecentProfile {
            path: profile_path,
            last_used_unix_ms: now,
            display_name: None,
            group: None,
        });
    }
    if current.len() > 20 {
        current.sort_by(|a, b| b.last_used_unix_ms.cmp(&a.last_used_unix_ms));
        current.truncate(20);
    }
    write_json_file(&path, &current)
}

pub fn history_entries() -> Result<Vec<HistoryEntry>, String> {
    read_json_file::<Vec<HistoryEntry>>(&history_path()).map(|mut entries| {
        entries.sort_by(|a, b| b.ts_unix_ms.cmp(&a.ts_unix_ms));
        entries
    })
}

pub fn history_clear() -> Result<(), String> {
    let path = history_path();
    write_json_file(&path, &Vec::<HistoryEntry>::new())
}

pub fn set_profile_metadata(
    profile_path: String,
    display_name: Option<String>,
    group: Option<String>,
) -> Result<(), String> {
    let normalized_display = display_name.and_then(|s| {
        let t = s.trim().to_owned();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    });
    let normalized_group = group.and_then(|s| {
        let t = s.trim().to_owned();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    });
    let path = recent_profiles_path();
    let mut current = read_json_file::<Vec<RecentProfile>>(&path)?;
    let Some(entry) = current.iter_mut().find(|item| item.path == profile_path) else {
        return Err("profile not in recent list".to_string());
    };
    entry.display_name = normalized_display;
    entry.group = normalized_group;
    write_json_file(&path, &current)
}

pub fn rename_profile_file(old_path: String, new_path: String) -> Result<String, String> {
    let old_path = old_path.trim().to_string();
    let new_path_raw = new_path.trim().to_string();
    if old_path.is_empty() || new_path_raw.is_empty() {
        return Err("invalid paths".to_string());
    }

    let old_buf = PathBuf::from(&old_path);
    let mut new_buf = PathBuf::from(&new_path_raw);

    // A bare file name stays in the same directory.
    if !new_buf.is_absolute() {
        if let Some(parent) = old_buf.parent() {
            if !parent.as_os_str().is_empty() {
                new_buf = parent.join(new_buf);
            }
        }
    }

    let new_path = new_buf.to_string_lossy().to_string();

    if old_path == new_path {
        return Ok(new_path);
    }

    let path = recent_profiles_path();
    let mut current = read_json_file::<Vec<RecentProfile>>(&path)?;
    if !current.iter().any(|item| item.path == old_path) {
        return Err("profile not in recent list".to_string());
    }

    if !old_buf.is_file() {
        return Err("source file not found or not accessible".to_string());
    }
    if new_buf.exists() {
        return Err("a file already exists at this destination".to_string());
    }
    if let Some(parent) = new_buf.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("cannot create target folder: {e}"))?;
        }
    }
    fs::rename(&old_buf, &new_buf).map_err(|e| format!("cannot rename file: {e}"))?;

    let Some(entry) = current.iter_mut().find(|item| item.path == old_path) else {
        return Err("recent list inconsistency after rename".to_string());
    };
    entry.path = new_path.clone();
    write_json_file(&path, &current)?;
    Ok(new_path)
}

pub fn append_history_event(
    event: String,
    profile_path: Option<String>,
    details: Option<String>,
) -> Result<(), String> {
    let path = history_path();
    let mut entries = read_json_file::<Vec<HistoryEntry>>(&path)?;
    entries.push(HistoryEntry {
        ts_unix_ms: now_unix_ms(),
        event,
        profile_path,
        details,
    });
    if entries.len() > 200 {
        let overflow = entries.len() - 200;
        entries.drain(0..overflow);
    }
    write_json_file(&path, &entries)
}

/// Catalog path, else display name, else file name. Zero or several matches is an error.
pub fn resolve_profile<'a>(
    profiles: &'a [RecentProfile],
    id: &str,
) -> Result<&'a RecentProfile, String> {
    let id = id.trim();
    if id.is_empty() {
        return Err("empty profile id".to_string());
    }

    let path_hits: Vec<_> = profiles.iter().filter(|item| item.path == id).collect();
    if path_hits.len() == 1 {
        return Ok(path_hits[0]);
    }
    if path_hits.len() > 1 {
        return Err(format!("ambiguous profile: {id}"));
    }

    let label_hits: Vec<_> = profiles
        .iter()
        .filter(|item| item.display_name.as_deref() == Some(id))
        .collect();
    if label_hits.len() == 1 {
        return Ok(label_hits[0]);
    }
    if label_hits.len() > 1 {
        return Err(format!("ambiguous profile: {id}"));
    }

    let file_hits: Vec<_> = profiles
        .iter()
        .filter(|item| {
            Path::new(&item.path)
                .file_name()
                .and_then(|name| name.to_str())
                == Some(id)
        })
        .collect();
    if file_hits.len() == 1 {
        return Ok(file_hits[0]);
    }
    if file_hits.len() > 1 {
        return Err(format!("ambiguous profile: {id}"));
    }
    Err(format!("profile not found: {id}"))
}

fn config_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME is undefined".to_string())?;
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(home).join(".config"));
    let dir = base.join("openvpn-gui");
    fs::create_dir_all(&dir).map_err(|error| format!("cannot create config directory: {error}"))?;
    Ok(dir)
}

fn recent_profiles_path() -> PathBuf {
    config_dir()
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
        .join("recent.json")
}

fn history_path() -> PathBuf {
    config_dir()
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
        .join("history.json")
}

fn read_json_file<T>(path: &PathBuf) -> Result<T, String>
where
    T: serde::de::DeserializeOwned + Default,
{
    if !path.exists() {
        return Ok(T::default());
    }
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_str::<T>(&raw)
        .map_err(|error| format!("invalid json {}: {error}", path.display()))
}

fn write_json_file<T: Serialize>(path: &PathBuf, value: &T) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(value)
        .map_err(|error| format!("cannot serialize {}: {error}", path.display()))?;
    fs::write(path, raw).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u64, |value| {
            u64::try_from(value.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::{resolve_profile, RecentProfile};

    fn sample() -> Vec<RecentProfile> {
        vec![
            RecentProfile {
                path: "/vpn/work.ovpn".to_string(),
                last_used_unix_ms: 1,
                display_name: Some("Work".to_string()),
                group: Some("office".to_string()),
            },
            RecentProfile {
                path: "/vpn/home.ovpn".to_string(),
                last_used_unix_ms: 2,
                display_name: None,
                group: None,
            },
            RecentProfile {
                path: "/other/work.ovpn".to_string(),
                last_used_unix_ms: 3,
                display_name: Some("Other".to_string()),
                group: None,
            },
            RecentProfile {
                path: "/vpn/a.ovpn".to_string(),
                last_used_unix_ms: 4,
                display_name: Some("Same".to_string()),
                group: None,
            },
            RecentProfile {
                path: "/vpn/b.ovpn".to_string(),
                last_used_unix_ms: 5,
                display_name: Some("Same".to_string()),
                group: None,
            },
        ]
    }

    #[test]
    fn resolves_path_then_label_then_filename() {
        let profiles = sample();
        assert_eq!(
            resolve_profile(&profiles, "/vpn/work.ovpn").unwrap().path,
            "/vpn/work.ovpn"
        );
        assert_eq!(
            resolve_profile(&profiles, "Work").unwrap().path,
            "/vpn/work.ovpn"
        );
        assert_eq!(
            resolve_profile(&profiles, "home.ovpn").unwrap().path,
            "/vpn/home.ovpn"
        );
        assert!(resolve_profile(&profiles, "work.ovpn").is_err());
        assert!(resolve_profile(&profiles, "Same").is_err());
        assert!(resolve_profile(&profiles, "missing").is_err());
        assert!(resolve_profile(&profiles, "  ").is_err());
    }
}

//! One-time import of what the web interface kept in the `localStorage` of its web view.
//! It runs while `settings.json` does not exist, and only reads the old database.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::prefs::{Lang, Mode, Prefs};

const GROUP_PREFIX: &str = "openvpn-gui:group:collapsed:";

fn database() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))?;
    Some(data.join("openvpn-gui/localstorage/tauri_localhost_0.localstorage"))
}

/// Reads the whole table from a private copy: SQLite writes next to a database it opens
/// in WAL mode, and the original must stay untouched.
fn read(database: &Path) -> Result<HashMap<String, String>, String> {
    let copy = tempfile::tempdir().map_err(|e| e.to_string())?;
    let target = copy.path().join("copy.sqlite");
    std::fs::copy(database, &target).map_err(|e| e.to_string())?;
    let mut wal = database.as_os_str().to_owned();
    wal.push("-wal");
    if Path::new(&wal).exists() {
        std::fs::copy(&wal, copy.path().join("copy.sqlite-wal")).map_err(|e| e.to_string())?;
    }
    let connection = Connection::open(&target).map_err(|e| e.to_string())?;
    let mut statement = connection
        .prepare("SELECT key, value FROM ItemTable")
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|e| e.to_string())?;
    rows.map(|row| {
        let (key, value) = row.map_err(|e| e.to_string())?;
        let units: Vec<u16> = value
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        Ok((key, String::from_utf16_lossy(&units)))
    })
    .collect()
}

fn write(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    let raw = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, raw)
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn import(database: &Path, config: &Path) -> Result<(), String> {
    let settings = config.join("settings.json");
    if settings.exists() || !database.exists() {
        return Ok(());
    }
    let items = read(database)?;
    let json = |key: &str| {
        items
            .get(key)
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
    };

    // Files the new interface already wrote are newer than the old storage.
    let mut collapsed: Vec<&str> = items
        .iter()
        .filter(|(_, value)| *value == "1")
        .filter_map(|(key, _)| key.strip_prefix(GROUP_PREFIX))
        .collect();
    collapsed.sort_unstable();
    let groups = config.join("collapsed-groups.json");
    if !collapsed.is_empty() && !groups.exists() {
        write(&groups, &collapsed)?;
    }
    let traffic = config.join("session-traffic.json");
    if let Some(base) = json("openvpn-gui:session-traffic-base") {
        if !traffic.exists() {
            write(&traffic, &base)?;
        }
    }

    // Written last: it marks the import as done.
    let options = json("openvpn-gui-settings").unwrap_or_default();
    let prefs = Prefs {
        auto_connect: options["autoConnect"].as_bool().unwrap_or(false),
        show_profile_badges: options["showProfileBadges"].as_bool().unwrap_or(false),
        theme: items
            .get("openvpn-gui-theme")
            .and_then(|v| match v.as_str() {
                "dark" => Some(Mode::Dark),
                "light" => Some(Mode::Light),
                _ => None,
            }),
        language: items.get("app-lang").and_then(|v| match v.as_str() {
            "en" => Some(Lang::En),
            "fr" => Some(Lang::Fr),
            _ => None,
        }),
        last_used_profile: items.get("last-used-profile").cloned(),
    };
    write(&settings, &prefs)
}

/// Must run before the first read of the preferences.
pub fn run() {
    let (Some(database), Ok(config)) = (database(), openvpn_ipc::store::config_dir()) else {
        return;
    };
    if let Err(error) = import(&database, &config) {
        eprintln!("cannot import the settings of the previous interface: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rusqlite::Connection;

    use super::import;
    use crate::prefs::{Lang, Mode, Prefs};

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// The layout of WebKitGTK. The connection stays open so that the rows stay in the WAL.
    fn fake_storage(path: &Path, rows: &[(&str, &str)]) -> Connection {
        let db = Connection::open(path).unwrap();
        db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))
            .unwrap();
        db.execute_batch(
            "PRAGMA wal_autocheckpoint=0;
             CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE,
                                     value BLOB NOT NULL ON CONFLICT FAIL);",
        )
        .unwrap();
        for (key, value) in rows {
            db.execute("INSERT INTO ItemTable VALUES (?1, ?2)", (key, utf16(value)))
                .unwrap();
        }
        db
    }

    #[test]
    fn imports_once_without_touching_the_old_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tauri_localhost_0.localstorage");
        let _db = fake_storage(
            &path,
            &[
                (
                    "openvpn-gui-settings",
                    r#"{"autoConnect":true,"showProfileBadges":true}"#,
                ),
                ("last-used-profile", "/home/é/vpn/bureau.ovpn"),
                ("openvpn-gui-theme", "light"),
                ("app-lang", "fr"),
                ("openvpn-gui:group:collapsed:Travail", "1"),
                (
                    "openvpn-gui:session-traffic-base",
                    r#"{"profilePath":"/a.ovpn","rx":10,"tx":20}"#,
                ),
            ],
        );
        let wal = path.with_file_name("tauri_localhost_0.localstorage-wal");
        let before = (std::fs::read(&path).unwrap(), std::fs::read(&wal).unwrap());

        let config = dir.path().join("config");
        std::fs::create_dir(&config).unwrap();
        import(&path, &config).unwrap();

        let read = |name: &str| std::fs::read_to_string(config.join(name)).unwrap();
        let prefs: Prefs = serde_json::from_str(&read("settings.json")).unwrap();
        assert!(prefs.auto_connect && prefs.show_profile_badges);
        assert!(prefs.theme == Some(Mode::Light) && prefs.language == Some(Lang::Fr));
        assert_eq!(
            prefs.last_used_profile.as_deref(),
            Some("/home/é/vpn/bureau.ovpn")
        );
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&read("collapsed-groups.json")).unwrap(),
            ["Travail"]
        );
        assert!(read("session-traffic.json").contains("\"profilePath\": \"/a.ovpn\""));
        assert_eq!(
            before,
            (std::fs::read(&path).unwrap(), std::fs::read(&wal).unwrap())
        );

        std::fs::write(config.join("settings.json"), "{}").unwrap();
        import(&path, &config).unwrap();
        assert_eq!(read("settings.json"), "{}", "never imported twice");
    }

    #[test]
    fn missing_or_broken_storage_leaves_no_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        import(&path, dir.path()).unwrap();
        std::fs::write(&path, "not a database").unwrap();
        assert!(import(&path, dir.path()).is_err());
        assert!(!dir.path().join("settings.json").exists());
    }
}

//! Preferences, saved in `settings.json` of the configuration directory, and the two languages.
//! The interface and the worker both write them, hence the lock.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Fr,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Dark,
    Light,
}

/// Absent theme and language follow the system, until the user picks one.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub auto_connect: bool,
    pub show_profile_badges: bool,
    pub theme: Option<Mode>,
    pub language: Option<Lang>,
    /// Last profile seen connected: the one auto-connect starts.
    pub last_used_profile: Option<String>,
}

static PREFS: LazyLock<Mutex<Prefs>> = LazyLock::new(|| {
    Mutex::new(
        path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default(),
    )
});

fn path() -> Option<PathBuf> {
    openvpn_ipc::store::config_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

fn lock() -> MutexGuard<'static, Prefs> {
    PREFS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn get() -> Prefs {
    lock().clone()
}

/// Applies `change` and saves it. The change holds for this run even if saving fails.
pub fn update(change: impl FnOnce(&mut Prefs)) -> Result<(), String> {
    let mut prefs = lock();
    let mut next = prefs.clone();
    change(&mut next);
    if next == *prefs {
        return Ok(());
    }
    *prefs = next;
    let path = path().ok_or("cannot find the config directory")?;
    let raw = serde_json::to_vec_pretty(&*prefs).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, raw)
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

pub fn lang() -> Lang {
    static SYSTEM: LazyLock<Lang> = LazyLock::new(|| {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty());
        if locale.is_some_and(|value| value.starts_with("fr")) {
            Lang::Fr
        } else {
            Lang::En
        }
    });
    let saved = lock().language;
    saved.unwrap_or_else(|| *SYSTEM)
}

/// The text of the current language; both come from `src/i18n/index.ts`.
pub fn tr(en: &'static str, fr: &'static str) -> &'static str {
    match lang() {
        Lang::En => en,
        Lang::Fr => fr,
    }
}

/// The window system does not report a theme on Linux: ask what GTK would use.
fn system_dark() -> bool {
    if let Ok(theme) = std::env::var("GTK_THEME") {
        return theme.to_lowercase().ends_with("dark");
    }
    let setting = |key: &str| {
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", key])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).to_lowercase())
            .unwrap_or_default()
    };
    setting("color-scheme").contains("prefer-dark")
        || setting("gtk-theme")
            .trim_end()
            .trim_end_matches('\'')
            .ends_with("-dark")
}

pub fn mode() -> Mode {
    static SYSTEM: LazyLock<Mode> = LazyLock::new(|| {
        if system_dark() {
            Mode::Dark
        } else {
            Mode::Light
        }
    });
    let saved = lock().theme;
    saved.unwrap_or_else(|| *SYSTEM)
}

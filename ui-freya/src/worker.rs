//! The only thread that talks to the daemon and to the disk. The interface sends it
//! [`Request`]s and receives [`Snapshot`]s, so it never blocks.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openvpn_ipc::client::send_command;
use openvpn_ipc::{session, store, Command, LogLevel, ResponsePayload, VpnStatus};

use crate::prefs::{self, tr};
use crate::traffic::{self, Meter, Traffic};
use crate::{format, ovpn};

const MAX_LOG_LINES: usize = 500;
const HISTORY_PREVIEW: usize = 14;

pub enum Request {
    Connect(String),
    Disconnect,
    Refresh,
    ClearLogs,
    ClearHistory,
    ToggleGroup(String),
    Feedback(&'static str, bool),
    /// Progress reported by a helper thread of the interface.
    Say(String),
    /// Failure reported by a helper thread of the interface.
    Error(String),
    Import(Vec<PathBuf>),
    Remove(String),
    Edit {
        original: String,
        path: String,
        display_name: String,
        group: String,
    },
    /// New order of the sidebar, with the profile whose folder changed, if any.
    Reorder {
        paths: Vec<String>,
        moved: Option<(String, Option<String>)>,
    },
}

#[derive(Clone, PartialEq)]
pub struct Profile {
    pub path: String,
    pub label: String,
    pub display_name: Option<String>,
    pub group: Option<String>,
    pub remote: Option<String>,
    pub protocol: Option<&'static str>,
    pub cipher: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct HistoryLine {
    pub ts: u64,
    pub event: String,
    pub body: String,
}

#[derive(Clone)]
pub struct Snapshot {
    pub status: VpnStatus,
    /// Profile the daemon is running, whatever is selected in the interface.
    pub active: Option<String>,
    pub profiles: Arc<Vec<Profile>>,
    /// Folders folded in the sidebar.
    pub collapsed: Vec<String>,
    /// Profile path and server address read from the OpenVPN logs.
    pub log_remote: Option<(String, String)>,
    pub traffic: Option<Traffic>,
    pub logs: Arc<VecDeque<String>>,
    pub history: Arc<Vec<HistoryLine>>,
    pub feedback: String,
    pub feedback_error: bool,
    /// Connect and disconnect requests completed so far.
    pub done: u64,
    /// Profile to select, numbered so that each request is applied once.
    pub select: (u64, String),
    /// Edits completed so far, and whether the last one succeeded.
    pub edited: (u64, bool),
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            status: VpnStatus::Idle,
            active: None,
            profiles: Arc::default(),
            collapsed: Vec::new(),
            log_remote: None,
            traffic: None,
            logs: Arc::default(),
            history: Arc::default(),
            feedback: String::new(),
            feedback_error: false,
            done: 0,
            select: (0, String::new()),
            edited: (0, false),
        }
    }
}

fn collapsed_path() -> Option<PathBuf> {
    store::config_dir()
        .ok()
        .map(|dir| dir.join("collapsed-groups.json"))
}

#[derive(Default)]
struct Worker {
    snap: Snapshot,
    logs_cursor: usize,
    meter: Meter,
}

impl Worker {
    fn say(&mut self, message: impl Into<String>, is_error: bool) {
        self.snap.feedback = message.into();
        self.snap.feedback_error = is_error;
    }

    fn profiles(&mut self) {
        match store::recent_profiles() {
            Ok(recent) => {
                let profiles = recent.into_iter().map(|p| {
                    // An unreadable file leaves the remote and the badges empty.
                    let content = std::fs::read_to_string(p.path.trim()).ok();
                    let content = content.as_deref();
                    Profile {
                        label: format::profile_label(&p.path, p.display_name.as_deref()),
                        display_name: p.display_name,
                        group: p.group.filter(|g| !g.is_empty()),
                        remote: content.and_then(ovpn::remote),
                        protocol: content.map(ovpn::protocol),
                        cipher: content.and_then(ovpn::cipher).map(str::to_string),
                        path: p.path,
                    }
                });
                self.snap.profiles = Arc::new(profiles.collect());
            }
            Err(error) => self.say(error, true),
        }
    }

    fn select(&mut self, path: String) {
        self.snap.select = (self.snap.select.0 + 1, path);
    }

    /// Saves the files to the list and selects the first one.
    fn import(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        let paths: Vec<String> = paths
            .into_iter()
            .map(|path| {
                path.into_os_string()
                    .into_string()
                    .map_err(|raw| format!("path is not valid UTF-8: {}", raw.to_string_lossy()))
            })
            .collect::<Result<_, _>>()?;
        let Some(first) = paths.first().cloned() else {
            return Ok(());
        };
        let count = paths.len();
        // Sequential: each upsert rewrites the whole catalog file.
        for path in paths {
            store::upsert_recent_profile(path)?;
        }
        self.profiles();
        self.select(first);
        if count == 1 {
            self.say(
                tr("Profile saved to list", "Profil enregistré dans la liste"),
                false,
            );
        } else {
            self.say(
                format!(
                    "{}{count}",
                    tr(
                        "Profiles saved to list: ",
                        "Profils enregistrés dans la liste : "
                    )
                ),
                false,
            );
        }
        Ok(())
    }

    fn edit(
        &mut self,
        original: String,
        path: String,
        display_name: String,
        group: String,
    ) -> Result<(), String> {
        let after = if path == original {
            original
        } else {
            store::rename_profile_file(original, path)?
        };
        store::set_profile_metadata(after.clone(), Some(display_name), Some(group))?;
        self.select(after);
        self.say(tr("Changes saved.", "Modifications enregistrées."), false);
        Ok(())
    }

    fn history(&mut self) {
        match store::history_entries() {
            Ok(entries) => {
                let lines = entries.into_iter().take(HISTORY_PREVIEW).map(|item| {
                    let body: Vec<String> = [item.profile_path, item.details]
                        .into_iter()
                        .flatten()
                        .filter(|part| !part.is_empty())
                        .collect();
                    HistoryLine {
                        ts: item.ts_unix_ms,
                        event: item.event,
                        body: body.join(" · "),
                    }
                });
                self.snap.history = Arc::new(lines.collect());
            }
            Err(error) => self.say(error, true),
        }
    }

    fn status(&mut self) {
        match session::status() {
            Ok(status) => {
                // The session changed profile (possibly from the CLI).
                if status.active_profile != self.snap.active {
                    self.meter.restart();
                }
                self.snap.status = status.status;
                self.snap.active = status.active_profile;
                if status.status == VpnStatus::Connected {
                    self.remember_profile();
                }
                if status.status != VpnStatus::Connected {
                    self.snap.log_remote = None;
                }
                self.traffic();
            }
            Err(error) => self.say(error, true),
        }
    }

    /// Saved for auto-connect.
    fn remember_profile(&mut self) {
        let Some(active) = self.snap.active.clone() else {
            return;
        };
        if let Err(error) = prefs::update(|p| p.last_used_profile = Some(active)) {
            self.say(error, true);
        }
    }

    /// At startup only, and silent like the web interface: the next poll shows the session.
    fn auto_connect(&self) {
        let prefs = prefs::get();
        let Some(last) = prefs.last_used_profile.filter(|_| prefs.auto_connect) else {
            return;
        };
        if self.snap.status != VpnStatus::Idle {
            return;
        }
        // On its own thread: clicks are served while the daemon answers.
        std::thread::spawn(move || {
            if let Err(error) = session::connect(last) {
                eprintln!("auto-connect failed: {error}");
            }
        });
    }

    fn traffic(&mut self) {
        if self.snap.status != VpnStatus::Connected {
            self.meter.end_session();
            self.snap.traffic = None;
            return;
        }
        self.snap.traffic = traffic::read().ok().map(|counters| {
            self.meter
                .sample(self.snap.active.as_deref(), Instant::now(), counters)
        });
    }

    fn logs(&mut self) {
        let command = Command::GetLogs {
            since: self.logs_cursor,
            limit: 80,
        };
        match send_command(command) {
            Ok(ResponsePayload::Logs {
                entries,
                next_cursor,
            }) => {
                self.logs_cursor = next_cursor;
                if entries.is_empty() {
                    return;
                }
                let lines = Arc::make_mut(&mut self.snap.logs);
                for entry in entries {
                    if let (Some(endpoint), Some(active)) =
                        (ovpn::remote_from_log(&entry.message), &self.snap.active)
                    {
                        self.snap.log_remote = Some((active.clone(), endpoint.to_string()));
                    }
                    let level = match entry.level {
                        LogLevel::Info => "INFO",
                        LogLevel::Warn => "WARN",
                        LogLevel::Error => "ERROR",
                    };
                    lines.push_back(format!(
                        "[{}] {level} {}",
                        format::time(entry.ts_unix_ms),
                        entry.message
                    ));
                }
                let excess = lines.len().saturating_sub(MAX_LOG_LINES);
                lines.drain(..excess);
            }
            Ok(ResponsePayload::Error { message }) => self.say(message, true),
            Ok(_) => self.say("invalid daemon response", true),
            Err(error) => self.say(error, true),
        }
    }

    fn handle(&mut self, request: Request) {
        match request {
            Request::Connect(path) => {
                match session::connect(path) {
                    Ok(message) => {
                        self.say(message, false);
                        self.meter.forget_sample();
                        self.profiles();
                        self.history();
                    }
                    Err(error) => self.say(error, true),
                }
                self.status();
                self.snap.done += 1;
            }
            Request::Disconnect => {
                match session::disconnect() {
                    Ok(message) => {
                        self.say(message, false);
                        self.meter.forget_sample();
                        self.history();
                        self.status();
                    }
                    Err(error) => self.say(error, true),
                }
                self.snap.done += 1;
            }
            Request::Refresh => {
                self.status();
                self.logs();
                self.history();
                self.profiles();
            }
            Request::ClearLogs => {
                self.snap.logs = Arc::default();
                self.say(
                    tr("Logs view cleared", "Affichage des journaux effacé"),
                    false,
                );
            }
            Request::ClearHistory => match store::history_clear() {
                Ok(()) => {
                    self.say(tr("History cleared", "Historique effacé"), false);
                    self.history();
                }
                Err(error) => self.say(error, true),
            },
            Request::ToggleGroup(name) => {
                match self.snap.collapsed.iter().position(|g| *g == name) {
                    Some(index) => {
                        self.snap.collapsed.remove(index);
                    }
                    None => self.snap.collapsed.push(name),
                }
                // Best effort: only the folding is lost.
                if let (Some(path), Ok(raw)) =
                    (collapsed_path(), serde_json::to_vec(&self.snap.collapsed))
                {
                    let _ = std::fs::write(path, raw);
                }
            }
            Request::Feedback(message, is_error) => self.say(message, is_error),
            Request::Error(message) => self.say(message, true),
            Request::Say(message) => self.say(message, false),
            Request::Import(paths) => {
                if let Err(error) = self.import(paths) {
                    self.profiles();
                    self.say(error, true);
                }
            }
            Request::Remove(path) => match store::remove_recent_profile(path) {
                Ok(()) => {
                    self.say(
                        tr("Profile removed from list", "Profil retiré de la liste"),
                        false,
                    );
                    self.profiles();
                    self.status();
                }
                Err(error) => self.say(error, true),
            },
            Request::Edit {
                original,
                path,
                display_name,
                group,
            } => {
                let result = self.edit(original, path, display_name, group);
                // Also after a failure: the file may have been renamed before it.
                self.profiles();
                self.snap.edited = (self.snap.edited.0 + 1, result.is_ok());
                if let Err(error) = result {
                    self.say(error, true);
                }
            }
            Request::Reorder { paths, moved } => {
                let result = match moved {
                    Some((path, group)) => {
                        let display_name = self
                            .snap
                            .profiles
                            .iter()
                            .find(|p| p.path == path)
                            .and_then(|p| p.display_name.clone());
                        store::set_profile_metadata(path, display_name, group)
                    }
                    None => Ok(()),
                }
                .and_then(|()| store::reorder_recent_profiles(paths));
                self.profiles();
                if let Err(error) = result {
                    self.say(error, true);
                }
            }
        }
    }

    fn poll_delay(&self) -> Duration {
        Duration::from_millis(match self.snap.status {
            VpnStatus::Connected => 3000,
            VpnStatus::Connecting => 1500,
            VpnStatus::Error => 5000,
            VpnStatus::Idle => 8000,
        })
    }
}

/// Runs until the interface drops its sender.
pub fn run(requests: Receiver<Request>, mut publish: impl FnMut(Snapshot)) {
    let mut worker = Worker::default();
    worker.snap.collapsed = collapsed_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default();
    // Published first, so that a slow daemon does not hide the list.
    worker.profiles();
    worker.history();
    publish(worker.snap.clone());
    worker.status();
    worker.logs();
    publish(worker.snap.clone());
    worker.auto_connect();

    let mut next_poll = Instant::now() + worker.poll_delay();
    loop {
        match requests.recv_timeout(next_poll.saturating_duration_since(Instant::now())) {
            Ok(request) => worker.handle(request),
            Err(RecvTimeoutError::Timeout) => {
                worker.status();
                if worker.snap.status == VpnStatus::Connected {
                    worker.logs();
                }
                next_poll = Instant::now() + worker.poll_delay();
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // A new status may call for a shorter delay than the one pending.
        next_poll = next_poll.min(Instant::now() + worker.poll_delay());
        publish(worker.snap.clone());
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    use openvpn_ipc::{
        Command, LogEntry, LogLevel, RequestEnvelope, ResponseEnvelope, ResponsePayload, VpnStatus,
    };

    use super::{Request, Worker};

    fn fake_daemon(listener: UnixListener, seen: Arc<Mutex<Vec<String>>>) {
        let mut active: Option<String> = None;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let request: RequestEnvelope = serde_json::from_str(&line).unwrap();
            let payload = match request.command {
                Command::Connect { profile_path } => {
                    seen.lock().unwrap().push(format!("connect {profile_path}"));
                    if profile_path.ends_with("bad.ovpn") {
                        ResponsePayload::Error {
                            message: "refused".into(),
                        }
                    } else {
                        active = Some(profile_path);
                        ResponsePayload::Ack {
                            message: "connecting".into(),
                        }
                    }
                }
                Command::Disconnect => {
                    seen.lock().unwrap().push("disconnect".into());
                    active = None;
                    ResponsePayload::Ack {
                        message: "stopped".into(),
                    }
                }
                Command::Status => ResponsePayload::Status {
                    status: if active.is_some() {
                        VpnStatus::Connected
                    } else {
                        VpnStatus::Idle
                    },
                    active_profile: active.clone(),
                },
                Command::GetLogs { since, .. } => ResponsePayload::Logs {
                    entries: (since..600)
                        .map(|i| LogEntry {
                            ts_unix_ms: 0,
                            level: LogLevel::Info,
                            message: format!("line {i} [AF_INET]192.0.2.7:443"),
                        })
                        .collect(),
                    next_cursor: 600,
                },
            };
            let response = ResponseEnvelope {
                request_id: request.request_id,
                payload,
            };
            writeln!(stream, "{}", serde_json::to_string(&response).unwrap()).unwrap();
        }
    }

    // The only test touching the socket and the config directory, both process-wide.
    #[test]
    fn connect_switch_and_disconnect_against_a_fake_daemon() {
        let dir = std::env::temp_dir().join(format!("openvpn-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        let socket = dir.join("daemon.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        openvpn_ipc::client::set_socket_path(socket);
        crate::prefs::update(|p| p.language = Some(crate::prefs::Lang::En)).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let daemon_seen = seen.clone();
        std::thread::spawn(move || fake_daemon(listener, daemon_seen));

        let mut worker = Worker::default();
        worker.handle(Request::Connect("/vpn/a.ovpn".into()));
        assert_eq!(worker.snap.status, VpnStatus::Connected);
        assert_eq!(worker.snap.active.as_deref(), Some("/vpn/a.ovpn"));
        assert_eq!(worker.snap.profiles.len(), 1);
        assert_eq!(worker.snap.history[0].event, "connect_requested");
        let saved = || std::fs::read_to_string(dir.join("openvpn-gui/settings.json")).unwrap();
        assert!(saved().contains("\"lastUsedProfile\": \"/vpn/a.ovpn\""));
        assert!(worker.snap.traffic.is_some());

        worker.handle(Request::Refresh);
        assert_eq!(worker.snap.logs.len(), 500);
        assert!(worker.snap.logs[0].ends_with("line 100 [AF_INET]192.0.2.7:443"));
        assert_eq!(
            worker.snap.log_remote,
            Some(("/vpn/a.ovpn".into(), "192.0.2.7:443".into()))
        );
        worker.handle(Request::ClearLogs);
        worker.handle(Request::Refresh);
        assert!(
            worker.snap.logs.is_empty(),
            "cleared lines must not come back"
        );

        // Switching sends a plain connect, without disconnecting first.
        worker.handle(Request::Connect("/vpn/b.ovpn".into()));
        assert_eq!(worker.snap.active.as_deref(), Some("/vpn/b.ovpn"));

        worker.handle(Request::Connect("/vpn/bad.ovpn".into()));
        assert!(worker.snap.feedback_error);
        assert_eq!(worker.snap.active.as_deref(), Some("/vpn/b.ovpn"));
        assert_eq!(
            worker.snap.profiles.len(),
            2,
            "a refused profile is not saved"
        );

        worker.handle(Request::Disconnect);
        assert_eq!(worker.snap.status, VpnStatus::Idle);
        assert!(worker.snap.traffic.is_none() && worker.snap.log_remote.is_none());
        // Events of the same millisecond keep their file order: do not rely on the first one.
        assert!(worker
            .snap
            .history
            .iter()
            .any(|h| h.event == "disconnect_requested"));

        // Auto-connect: only when asked for and idle.
        let count = || seen.lock().unwrap().len();
        let before = count();
        worker.auto_connect();
        crate::prefs::update(|p| p.auto_connect = true).unwrap();
        worker.snap.status = VpnStatus::Connected;
        worker.auto_connect();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(count(), before);
        worker.snap.status = VpnStatus::Idle;
        worker.auto_connect();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(seen.lock().unwrap().pop().unwrap(), "connect /vpn/b.ovpn");
        assert_eq!(worker.snap.done, 4);
        assert_eq!(
            *seen.lock().unwrap(),
            [
                "connect /vpn/a.ovpn",
                "connect /vpn/b.ovpn",
                "connect /vpn/bad.ovpn",
                "disconnect"
            ]
        );

        worker.handle(Request::ClearHistory);
        assert!(worker.snap.history.is_empty());

        // List management, on files of the temporary directory only.
        let file = |name: &str| dir.join(name).to_str().unwrap().to_string();
        std::fs::write(file("one.ovpn"), "remote one.example").unwrap();
        std::fs::write(file("two.ovpn"), "remote two.example").unwrap();
        worker.handle(Request::Import(vec![
            file("one.ovpn").into(),
            file("two.ovpn").into(),
        ]));
        assert_eq!(worker.snap.feedback, "Profiles saved to list: 2");
        assert_eq!(worker.snap.select.1, file("one.ovpn"));
        assert_eq!(worker.snap.profiles.len(), 4);

        let edit = |worker: &mut Worker, original: String, path: &str| {
            worker.handle(Request::Edit {
                original,
                path: path.into(),
                display_name: " One ".into(),
                group: "Work".into(),
            });
        };
        edit(&mut worker, file("one.ovpn"), "two.ovpn");
        assert_eq!(worker.snap.edited, (1, false), "never overwrites a file");
        assert_eq!(
            std::fs::read_to_string(file("two.ovpn")).unwrap(),
            "remote two.example"
        );
        edit(&mut worker, file("one.ovpn"), "moved.ovpn");
        assert_eq!(worker.snap.edited, (2, true));
        assert_eq!(worker.snap.select.1, file("moved.ovpn"));
        assert!(!dir.join("one.ovpn").exists() && dir.join("moved.ovpn").exists());
        let moved = &worker.snap.profiles[2];
        assert_eq!(
            (moved.label.as_str(), moved.group.as_deref()),
            ("One", Some("Work"))
        );

        let mut paths: Vec<String> = worker
            .snap
            .profiles
            .iter()
            .map(|p| p.path.clone())
            .collect();
        paths.reverse();
        worker.handle(Request::Reorder {
            paths: paths.clone(),
            moved: Some((file("moved.ovpn"), None)),
        });
        assert_eq!(
            worker
                .snap
                .profiles
                .iter()
                .map(|p| p.path.clone())
                .collect::<Vec<_>>(),
            paths
        );
        let moved = &worker.snap.profiles[1];
        assert_eq!(
            (moved.label.as_str(), moved.group.as_deref()),
            ("One", None)
        );

        worker.handle(Request::Remove(file("two.ovpn")));
        assert_eq!(worker.snap.profiles.len(), 3);
        assert!(dir.join("two.ovpn").exists(), "removing keeps the file");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

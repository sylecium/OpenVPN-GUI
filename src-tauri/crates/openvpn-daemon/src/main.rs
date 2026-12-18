use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openvpn_ipc::{
    Command, LogEntry, LogLevel, RequestEnvelope, ResponseEnvelope, ResponsePayload, VpnStatus,
    DEFAULT_SOCKET_PATH,
};
use serde::Deserialize;

const DEFAULT_CONFIG_PATH: &str = "/etc/openvpn-gui/daemon.toml";
const DEFAULT_MAX_LOGS: usize = 400;

#[derive(Debug, Clone)]
struct DaemonConfig {
    socket_path: String,
    allowed_uid: u32,
    max_logs: usize,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            socket_path: DEFAULT_SOCKET_PATH.to_string(),
            allowed_uid: 1000,
            max_logs: DEFAULT_MAX_LOGS,
        }
    }
}

#[derive(Debug, Deserialize)]
struct DaemonConfigFile {
    socket_path: Option<String>,
    allowed_uid: Option<u32>,
    max_logs: Option<usize>,
}

#[derive(Debug)]
struct DaemonState {
    status: VpnStatus,
    /// `Some` for the whole lifetime of a session, from the connect request to the cleanup.
    active_profile: Option<String>,
    /// UUID of the NetworkManager connection imported for the current session.
    connection_uuid: Option<String>,
    logs: Vec<LogEntry>,
    /// Entries trimmed from the front of `logs`; log cursors count them.
    dropped_logs: usize,
    requested_disconnect: bool,
}

impl DaemonState {
    fn new() -> Self {
        Self {
            status: VpnStatus::Idle,
            active_profile: None,
            connection_uuid: None,
            logs: Vec::new(),
            dropped_logs: 0,
            requested_disconnect: false,
        }
    }
}

fn main() {
    let config = load_config(DEFAULT_CONFIG_PATH);
    if let Err(error) = run(config) {
        eprintln!("daemon error: {error}");
        std::process::exit(1);
    }
}

fn run(config: DaemonConfig) -> Result<(), String> {
    ensure_socket_dir(&config.socket_path)?;
    if Path::new(&config.socket_path).exists() {
        fs::remove_file(&config.socket_path)
            .map_err(|error| format!("cannot remove stale socket: {error}"))?;
    }

    let listener = UnixListener::bind(&config.socket_path)
        .map_err(|error| format!("cannot bind socket {}: {error}", config.socket_path))?;
    // World-writable socket: any local user can open a connection; only
    // `allowed_uid` is accepted after `SO_PEERCRED` (see handle_connection).
    // Without this, root:root + 0660 blocks the desktop user (EACCES).
    fs::set_permissions(&config.socket_path, fs::Permissions::from_mode(0o666))
        .map_err(|error| format!("cannot set socket permissions: {error}"))?;

    let state = Arc::new(Mutex::new(DaemonState::new()));
    let config = Arc::new(config);

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let config_ref = Arc::clone(&config);
                let state_ref = Arc::clone(&state);
                thread::spawn(move || {
                    let _ = handle_connection(stream, config_ref, state_ref);
                });
            }
            Err(error) => {
                eprintln!("incoming connection failed: {error}");
            }
        }
    }

    Ok(())
}

fn ensure_socket_dir(socket_path: &str) -> Result<(), String> {
    let parent = Path::new(socket_path)
        .parent()
        .ok_or_else(|| "invalid socket path".to_string())?;
    if !parent.exists() {
        fs::create_dir_all(parent).map_err(|error| format!("cannot create socket dir: {error}"))?;
    }
    // Directory traversable by everyone; access control is done via SO_PEERCRED
    // (allowed_uid). Without this, a pre-existing 0750 directory (or aggressive umask) causes
    // EACCES upon connection for the desktop user.
    fs::set_permissions(parent, fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("cannot set socket directory permissions: {error}"))?;
    Ok(())
}

fn handle_connection(
    mut stream: UnixStream,
    config: Arc<DaemonConfig>,
    state: Arc<Mutex<DaemonState>>,
) -> Result<(), String> {
    let peer_uid = extract_peer_uid(&stream)?;
    let request = read_request(&mut stream)?;

    if peer_uid != config.allowed_uid {
        let response = ResponseEnvelope {
            request_id: request.request_id,
            payload: ResponsePayload::Error {
                message: format!("unauthorized uid {peer_uid}"),
            },
        };
        write_response(&mut stream, &response)?;
        return Ok(());
    }

    let payload = match request.command {
        Command::Connect { profile_path } => connect_vpn(&profile_path, &config, &state),
        Command::Disconnect => disconnect_vpn(&state),
        Command::Status => status_payload(&state),
        Command::GetLogs { since, limit } => logs_payload(&state, since, limit),
    };

    let response = ResponseEnvelope {
        request_id: request.request_id.clone(),
        payload,
    };
    write_response(&mut stream, &response)?;
    let _ = stream.shutdown(Shutdown::Both);
    Ok(())
}

fn read_request(stream: &mut UnixStream) -> Result<RequestEnvelope, String> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|error| format!("cannot read request: {error}"))?;
    if line.trim().is_empty() {
        return Err("empty request".to_string());
    }
    let request: RequestEnvelope = serde_json::from_str(line.trim())
        .map_err(|error| format!("invalid request: {error}"))?;
    Ok(request)
}

fn write_response(stream: &mut UnixStream, response: &ResponseEnvelope) -> Result<(), String> {
    let encoded = serde_json::to_string(response)
        .map_err(|error| format!("cannot serialize response: {error}"))?;
    stream
        .write_all(format!("{encoded}\n").as_bytes())
        .map_err(|error| format!("cannot send response: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("cannot flush response: {error}"))
}

/// Runs `nmcli` with a fixed locale so its output can be parsed.
fn nmcli(args: &[&str]) -> Result<String, String> {
    let output = ProcessCommand::new("nmcli")
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .map_err(|error| format!("cannot run nmcli: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "nmcli {} failed: {}",
            args.iter().take(2).copied().collect::<Vec<_>>().join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Extracts the UUID from `Connection 'name' (uuid) successfully added.`
fn parse_imported_uuid(output: &str) -> Option<String> {
    output
        .split('(')
        .skip(1)
        .filter_map(|part| part.split(')').next())
        .find(|candidate| {
            candidate.len() == 36
                && candidate
                    .char_indices()
                    .all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) == (c == '-') && (c == '-' || c.is_ascii_hexdigit()))
        })
        .map(str::to_string)
}

/// True when the profile itself asks for a full tunnel.
fn profile_redirects_gateway(profile: &str) -> bool {
    profile
        .lines()
        .any(|line| line.split_whitespace().next() == Some("redirect-gateway"))
}

fn connection_is_active(uuid: &str) -> bool {
    nmcli(&["-g", "GENERAL.STATE", "connection", "show", "uuid", uuid])
        .is_ok_and(|state| state.trim() == "activated")
}

fn connect_vpn(
    profile_path: &str,
    config: &DaemonConfig,
    state: &Arc<Mutex<DaemonState>>,
) -> ResponsePayload {
    match fs::metadata(profile_path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => {
            return ResponsePayload::Error {
                message: format!("profile path is not a regular file: {profile_path}"),
            };
        }
        Err(error) => {
            return ResponsePayload::Error {
                message: format!("cannot access profile ({profile_path}): {error}"),
            };
        }
    }

    // Connecting to another profile replaces the current session.
    let switching = state.lock().is_ok_and(|guard| {
        guard
            .active_profile
            .as_deref()
            .is_some_and(|active| active != profile_path)
    });
    if switching {
        if let error @ ResponsePayload::Error { .. } = disconnect_vpn(state) {
            return error;
        }
    }

    {
        let mut guard = match state.lock() {
            Ok(guard) => guard,
            Err(_) => {
                return ResponsePayload::Error {
                    message: "daemon lock poisoned".to_string(),
                }
            }
        };
        if guard.active_profile.is_some() {
            return ResponsePayload::Error {
                message: "a vpn session is already running".to_string(),
            };
        }
        guard.status = VpnStatus::Connecting;
        guard.active_profile = Some(profile_path.to_string());
        guard.connection_uuid = None;
        guard.requested_disconnect = false;
    }

    let state_ref = Arc::clone(state);
    let profile = profile_path.to_string();
    let max_logs = config.max_logs;
    thread::spawn(move || run_session(&profile, &state_ref, max_logs));

    ResponsePayload::Ack {
        message: "connection started".to_string(),
    }
}

/// Imports the profile into NetworkManager (so GNOME lists it as a VPN), activates it,
/// then follows it until it goes down. The temporary connection is deleted afterwards.
fn run_session(profile_path: &str, state: &Arc<Mutex<DaemonState>>, max_logs: usize) {
    // Started before the activation so the first lines of nm-openvpn are not missed.
    let mut journal = spawn_journal_follower(state, max_logs);

    let result = activate_and_follow(profile_path, state, max_logs);
    if let Err(message) = &result {
        log_line(state, max_logs, LogLevel::Error, message.clone());
    }

    let uuid = state.lock().ok().and_then(|mut guard| guard.connection_uuid.take());
    if let Some(uuid) = uuid {
        if let Err(error) = nmcli(&["connection", "delete", "uuid", &uuid]) {
            log_line(state, max_logs, LogLevel::Warn, error);
        }
    }
    if let Some(child) = journal.as_mut() {
        let _ = child.kill();
        let _ = child.wait();
    }

    if let Ok(mut guard) = state.lock() {
        guard.status = if result.is_ok() || guard.requested_disconnect {
            VpnStatus::Idle
        } else {
            VpnStatus::Error
        };
        guard.requested_disconnect = false;
        guard.active_profile = None;
    }
}

fn activate_and_follow(
    profile_path: &str,
    state: &Arc<Mutex<DaemonState>>,
    max_logs: usize,
) -> Result<(), String> {
    let imported = nmcli(&["connection", "import", "type", "openvpn", "file", profile_path])?;
    let uuid = parse_imported_uuid(&imported)
        .ok_or_else(|| format!("cannot read connection uuid from: {}", imported.trim()))?;
    {
        let mut guard = state.lock().map_err(|_| "daemon lock poisoned".to_string())?;
        guard.connection_uuid = Some(uuid.clone());
        if guard.requested_disconnect {
            return Ok(());
        }
    }

    // NetworkManager makes a VPN the default route unless told otherwise, whereas a bare
    // openvpn only does it when the profile asks for it with `redirect-gateway`.
    // shortcut: a redirect-gateway pushed by the server alone is ignored, add it to the profile.
    let full_tunnel = fs::read_to_string(profile_path)
        .map_err(|error| format!("cannot read profile ({profile_path}): {error}"))
        .map(|text| profile_redirects_gateway(&text))?;
    if !full_tunnel {
        nmcli(&[
            "connection", "modify", "uuid", &uuid,
            "ipv4.never-default", "yes", "ipv6.never-default", "yes",
        ])?;
    }

    // Blocks until the connection is activated, fails, or is cancelled by `disconnect`.
    nmcli(&["connection", "up", "uuid", &uuid])?;
    if let Ok(mut guard) = state.lock() {
        guard.status = VpnStatus::Connected;
    }

    while connection_is_active(&uuid) {
        thread::sleep(Duration::from_secs(1));
    }
    log_line(
        state,
        max_logs,
        LogLevel::Info,
        "connection deactivated".to_string(),
    );
    Ok(())
}

/// Follows the openvpn output of NetworkManager's plugin, which only exists in the journal.
fn spawn_journal_follower(state: &Arc<Mutex<DaemonState>>, max_logs: usize) -> Option<Child> {
    let spawned = ProcessCommand::new("journalctl")
        .args(["--follow", "--lines=0", "--output=cat", "--identifier=nm-openvpn"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        Ok(mut child) => {
            if let Some(pipe) = child.stdout.take() {
                let state_ref = Arc::clone(state);
                thread::spawn(move || stream_logs(pipe, state_ref, max_logs));
            }
            Some(child)
        }
        Err(error) => {
            log_line(
                state,
                max_logs,
                LogLevel::Warn,
                format!("openvpn logs unavailable (journalctl): {error}"),
            );
            None
        }
    }
}

fn disconnect_vpn(state: &Arc<Mutex<DaemonState>>) -> ResponsePayload {
    let uuid = match state.lock() {
        Ok(mut guard) if guard.active_profile.is_some() => {
            guard.requested_disconnect = true;
            guard.connection_uuid.clone()
        }
        Ok(_) => {
            return ResponsePayload::Ack {
                message: "no active connection".to_string(),
            }
        }
        Err(_) => {
            return ResponsePayload::Error {
                message: "daemon lock poisoned".to_string(),
            }
        }
    };

    if let Some(uuid) = uuid {
        if let Err(message) = nmcli(&["connection", "down", "uuid", &uuid]) {
            return ResponsePayload::Error { message };
        }
    }

    // Wait for the session thread to clean up, so a following connect is not refused.
    for _ in 0..50 {
        let finished = state
            .lock()
            .map_or(true, |guard| guard.active_profile.is_none());
        if finished {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    ResponsePayload::Ack {
        message: "disconnected".to_string(),
    }
}

fn status_payload(state: &Arc<Mutex<DaemonState>>) -> ResponsePayload {
    match state.lock() {
        Ok(guard) => ResponsePayload::Status {
            status: guard.status,
            active_profile: guard.active_profile.clone(),
        },
        Err(_) => ResponsePayload::Error {
            message: "cannot acquire status lock".to_string(),
        },
    }
}

fn logs_payload(state: &Arc<Mutex<DaemonState>>, since: usize, limit: usize) -> ResponsePayload {
    match state.lock() {
        Ok(guard) => {
            let start = since.saturating_sub(guard.dropped_logs).min(guard.logs.len());
            let max = if limit == 0 { 200 } else { limit };
            let end = start.saturating_add(max).min(guard.logs.len());
            let entries = guard.logs[start..end].to_vec();
            ResponsePayload::Logs {
                entries,
                next_cursor: guard.dropped_logs + end,
            }
        }
        Err(_) => ResponsePayload::Error {
            message: "cannot acquire logs lock".to_string(),
        },
    }
}

fn stream_logs<R: std::io::Read>(reader: R, state: Arc<Mutex<DaemonState>>, max_logs: usize) {
    let mut buffered = BufReader::new(reader);
    let mut line = String::new();
    loop {
        line.clear();
        match buffered.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = line.trim_end().to_string();
                if !text.is_empty() {
                    log_line(&state, max_logs, LogLevel::Info, text);
                }
            }
        }
    }
}

fn log_line(state: &Arc<Mutex<DaemonState>>, max_logs: usize, level: LogLevel, message: String) {
    if let Ok(mut guard) = state.lock() {
        push_log(&mut guard, max_logs, level, message);
    }
}

fn push_log(state: &mut DaemonState, max_logs: usize, level: LogLevel, message: String) {
    let ts_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u64, |value| u64::try_from(value.as_millis()).unwrap_or(u64::MAX));
    state.logs.push(LogEntry {
        ts_unix_ms,
        level,
        message,
    });
    if state.logs.len() > max_logs {
        let overflow = state.logs.len() - max_logs;
        state.logs.drain(0..overflow);
        state.dropped_logs += overflow;
    }
}

fn extract_peer_uid(stream: &UnixStream) -> Result<u32, String> {
    let fd = stream.as_raw_fd();
    let mut cred: libc::ucred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut size,
        )
    };
    if result != 0 {
        return Err("cannot read peer credentials".to_string());
    }
    Ok(cred.uid)
}

fn load_config(path: &str) -> DaemonConfig {
    let mut config = DaemonConfig::default();
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(file) = toml::from_str::<DaemonConfigFile>(&raw) {
            if let Some(socket_path) = file.socket_path {
                config.socket_path = socket_path;
            }
            if let Some(allowed_uid) = file.allowed_uid {
                config.allowed_uid = allowed_uid;
            }
            if let Some(max_logs) = file.max_logs {
                config.max_logs = max_logs.max(50);
            }
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::{
        log_line, logs_payload, parse_imported_uuid, profile_redirects_gateway, DaemonState,
    };
    use openvpn_ipc::{LogLevel, ResponsePayload};
    use std::sync::{Arc, Mutex};

    #[test]
    fn log_cursor_keeps_advancing_once_the_buffer_is_full() {
        let state = Arc::new(Mutex::new(DaemonState::new()));
        let push = |text: &str| log_line(&state, 2, LogLevel::Info, text.to_string());
        let read = |since| match logs_payload(&state, since, 0) {
            ResponsePayload::Logs { entries, next_cursor } => (
                entries.into_iter().map(|e| e.message).collect::<Vec<_>>(),
                next_cursor,
            ),
            other => panic!("unexpected payload: {other:?}"),
        };

        push("a");
        push("b");
        let (_, cursor) = read(0);
        push("c");
        assert_eq!(read(cursor), (vec!["c".to_string()], 3));
        assert_eq!(read(3), (vec![], 3));
    }

    #[test]
    fn full_tunnel_only_when_the_profile_redirects_the_gateway() {
        assert!(profile_redirects_gateway("client\nredirect-gateway def1\n"));
        assert!(!profile_redirects_gateway("client\n# redirect-gateway def1\nroute 10.0.0.0\n"));
    }

    #[test]
    fn uuid_is_read_from_import_output() {
        let out = "Connection 'work' (715c6cd0-224b-4267-a76f-8e028c902aaf) successfully added.\n";
        assert_eq!(
            parse_imported_uuid(out).as_deref(),
            Some("715c6cd0-224b-4267-a76f-8e028c902aaf")
        );
    }

    #[test]
    fn uuid_ignores_other_parentheses() {
        assert_eq!(parse_imported_uuid("Connection 'a (b)' added"), None);
    }
}

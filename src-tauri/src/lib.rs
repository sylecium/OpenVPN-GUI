use std::fs;

use openvpn_ipc::client::send_command;
use openvpn_ipc::store::{HistoryEntry, RecentProfile};
use openvpn_ipc::{Command, LogEntry, ResponsePayload, VpnStatus};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VpnStatusResponse {
    status: VpnStatus,
    active_profile: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LogsResponse {
    entries: Vec<LogEntry>,
    next_cursor: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VpnIfaceTraffic {
    iface: String,
    rx_bytes: u64,
    tx_bytes: u64,
}

#[tauri::command]
fn vpn_connect(profile_path: String) -> Result<String, String> {
    openvpn_ipc::session::connect(profile_path)
}

#[tauri::command]
fn vpn_disconnect() -> Result<String, String> {
    openvpn_ipc::session::disconnect()
}

#[tauri::command]
fn vpn_status() -> Result<VpnStatusResponse, String> {
    let status = openvpn_ipc::session::status()?;
    Ok(VpnStatusResponse {
        status: status.status,
        active_profile: status.active_profile,
    })
}

#[tauri::command]
fn vpn_logs(since: usize, limit: usize) -> Result<LogsResponse, String> {
    let response = send_command(Command::GetLogs { since, limit })?;
    match response {
        ResponsePayload::Logs {
            entries,
            next_cursor,
        } => Ok(LogsResponse {
            entries,
            next_cursor,
        }),
        ResponsePayload::Error { message } => Err(message),
        _ => Err("invalid daemon response".to_string()),
    }
}

#[tauri::command]
fn vpn_iface_traffic() -> Result<VpnIfaceTraffic, String> {
    parse_tun_tap_traffic()
}

/// First `remote` directive of the profile (host:port ; port 1194 if omitted, like OpenVPN default).
#[tauri::command]
fn ovpn_remote_hint(profile_path: String) -> Result<String, String> {
    let path = profile_path.trim();
    if path.is_empty() {
        return Err("empty path".to_string());
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("cannot read profile: {e}"))?;
    parse_ovpn_remote_display(&raw).ok_or_else(|| "no remote directive in file".to_string())
}

#[derive(Debug, Serialize)]
struct OvpnProfileMeta {
    protocol: &'static str,
    cipher: Option<String>,
}

/// What the profile declares; the server may still negotiate another cipher.
#[tauri::command]
fn ovpn_profile_meta(profile_path: String) -> Result<OvpnProfileMeta, String> {
    let raw = fs::read_to_string(profile_path.trim())
        .map_err(|e| format!("cannot read profile: {e}"))?;
    Ok(OvpnProfileMeta {
        protocol: parse_ovpn_protocol(&raw),
        cipher: parse_ovpn_cipher(&raw).map(str::to_string),
    })
}

/// Arguments of the first `name` directive that has at least `min_args` of them.
fn ovpn_directive<'a>(content: &'a str, name: &str, min_args: usize) -> Option<Vec<&'a str>> {
    content.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        if parts.next()? != name {
            return None;
        }
        let args: Vec<&str> = parts.collect();
        (args.len() >= min_args).then_some(args)
    })
}

/// Preferred entry of `data-ciphers`, else the legacy `cipher` directive.
fn parse_ovpn_cipher(content: &str) -> Option<&str> {
    ovpn_directive(content, "data-ciphers", 1)
        .or_else(|| ovpn_directive(content, "cipher", 1))?[0]
        .split(':')
        .next()
}

/// Protocol of the first `remote` line, else of `proto`, else OpenVPN's default (UDP).
fn parse_ovpn_protocol(content: &str) -> &'static str {
    let proto = ovpn_directive(content, "remote", 1)
        .and_then(|args| args.get(2).copied())
        .filter(|arg| arg.starts_with("tcp") || arg.starts_with("udp"))
        .or_else(|| ovpn_directive(content, "proto", 1).map(|args| args[0]));
    match proto {
        Some(value) if value.starts_with("tcp") => "TCP",
        _ => "UDP",
    }
}

#[cfg(test)]
mod ovpn_parse_tests {
    use super::{parse_ovpn_cipher, parse_ovpn_protocol, parse_ovpn_remote_display};

    #[test]
    fn data_ciphers_wins_over_legacy_cipher() {
        let s = "cipher AES-256-CBC\ndata-ciphers AES-128-GCM:AES-256-GCM\n";
        assert_eq!(parse_ovpn_cipher(s), Some("AES-128-GCM"));
        assert_eq!(parse_ovpn_cipher("cipher AES-256-CBC\n"), Some("AES-256-CBC"));
        assert_eq!(parse_ovpn_cipher("# cipher AES-256-CBC\nclient\n"), None);
    }

    #[test]
    fn protocol_comes_from_remote_then_proto_then_default() {
        assert_eq!(parse_ovpn_protocol("proto udp\nremote host 443 tcp-client\n"), "TCP");
        assert_eq!(parse_ovpn_protocol("proto tcp\nremote host 443\n"), "TCP");
        assert_eq!(parse_ovpn_protocol("# proto tcp\nremote host\n"), "UDP");
    }

    #[test]
    fn parses_remote_host_port() {
        let s = "client\nremote 10.0.0.1 443\n";
        assert_eq!(
            parse_ovpn_remote_display(s).as_deref(),
            Some("10.0.0.1:443")
        );
    }

    #[test]
    fn defaults_port_when_omitted() {
        let s = "remote vpn.example.com\n";
        assert_eq!(
            parse_ovpn_remote_display(s).as_deref(),
            Some("vpn.example.com:1194")
        );
    }
}

fn parse_ovpn_remote_display(content: &str) -> Option<String> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let keyword = parts.next()?;
        if !keyword.eq_ignore_ascii_case("remote") {
            continue;
        }
        let host = parts.next()?;
        let port: u16 = parts
            .next()
            .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
            .and_then(|t| t.parse().ok())
            .unwrap_or(1194);
        return Some(format!("{host}:{port}"));
    }
    None
}

#[tauri::command]
fn remove_recent_profile(profile_path: String) -> Result<(), String> {
    openvpn_ipc::store::remove_recent_profile(profile_path)
}

#[tauri::command]
fn recent_profiles() -> Result<Vec<RecentProfile>, String> {
    openvpn_ipc::store::recent_profiles()
}

#[tauri::command]
fn reorder_recent_profiles(ordered_paths: Vec<String>) -> Result<(), String> {
    openvpn_ipc::store::reorder_recent_profiles(ordered_paths)
}

#[tauri::command]
fn upsert_recent_profile(profile_path: String) -> Result<(), String> {
    openvpn_ipc::store::upsert_recent_profile(profile_path)
}

#[tauri::command]
fn history_entries() -> Result<Vec<HistoryEntry>, String> {
    openvpn_ipc::store::history_entries()
}

#[tauri::command]
fn history_clear() -> Result<(), String> {
    openvpn_ipc::store::history_clear()
}

#[tauri::command]
fn set_profile_metadata(
    profile_path: String,
    display_name: Option<String>,
    group: Option<String>,
) -> Result<(), String> {
    openvpn_ipc::store::set_profile_metadata(profile_path, display_name, group)
}

#[tauri::command]
fn rename_profile_file(old_path: String, new_path: String) -> Result<String, String> {
    openvpn_ipc::store::rename_profile_file(old_path, new_path)
}

fn parse_tun_tap_traffic() -> Result<VpnIfaceTraffic, String> {
    #[cfg(target_os = "linux")]
    {
        let raw = fs::read_to_string("/proc/net/dev")
            .map_err(|error| format!("cannot read /proc/net/dev: {error}"))?;

        let mut candidates: Vec<(String, u64, u64)> = Vec::new();
        for line in raw.lines().skip(2) {
            let line = line.trim();
            let Some((iface_part, rest)) = line.split_once(':') else {
                continue;
            };
            let iface = iface_part.trim();
            if !(iface.contains("tun") || iface.contains("tap")) {
                continue;
            }
            let fields: Vec<&str> = rest.split_whitespace().collect();
            if fields.len() < 9 {
                continue;
            }
            let rx_bytes = fields[0].parse::<u64>().map_err(|e| e.to_string())?;
            let tx_bytes = fields[8].parse::<u64>().map_err(|e| e.to_string())?;
            candidates.push((iface.to_string(), rx_bytes, tx_bytes));
        }

        candidates.sort_by(|a, b| {
            let rank = |name: &str| {
                if name.starts_with("tun") {
                    0
                } else if name.starts_with("tap") {
                    1
                } else {
                    2
                }
            };
            rank(&a.0).cmp(&rank(&b.0)).then(a.0.cmp(&b.0))
        });

        if let Some((iface, rx_bytes, tx_bytes)) = candidates.into_iter().next() {
            return Ok(VpnIfaceTraffic {
                iface,
                rx_bytes,
                tx_bytes,
            });
        }

        return Ok(VpnIfaceTraffic {
            iface: "—".to_string(),
            rx_bytes: 0,
            tx_bytes: 0,
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(VpnIfaceTraffic {
            iface: "—".to_string(),
            rx_bytes: 0,
            tx_bytes: 0,
        })
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            vpn_connect,
            vpn_disconnect,
            vpn_status,
            vpn_logs,
            vpn_iface_traffic,
            ovpn_remote_hint,
            ovpn_profile_meta,
            recent_profiles,
            reorder_recent_profiles,
            upsert_recent_profile,
            remove_recent_profile,
            history_entries,
            history_clear,
            set_profile_metadata,
            rename_profile_file
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

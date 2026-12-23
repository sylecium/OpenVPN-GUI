//! What a `.ovpn` file declares, and the server address OpenVPN logs.

/// Arguments of the first `name` directive that has at least `min_args` of them.
fn directive<'a>(content: &'a str, name: &str, min_args: usize) -> Option<Vec<&'a str>> {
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
/// The server may still negotiate another one.
pub fn cipher(content: &str) -> Option<&str> {
    directive(content, "data-ciphers", 1).or_else(|| directive(content, "cipher", 1))?[0]
        .split(':')
        .next()
}

/// Protocol of the first `remote` line, else of `proto`, else OpenVPN's default (UDP).
pub fn protocol(content: &str) -> &'static str {
    let proto = directive(content, "remote", 1)
        .and_then(|args| args.get(2).copied())
        .filter(|arg| arg.starts_with("tcp") || arg.starts_with("udp"))
        .or_else(|| directive(content, "proto", 1).map(|args| args[0]));
    match proto {
        Some(value) if value.starts_with("tcp") => "TCP",
        _ => "UDP",
    }
}

/// First `remote` directive as host:port (port 1194 if omitted, like OpenVPN).
pub fn remote(content: &str) -> Option<String> {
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
            .filter(|t| t.chars().all(|c| c.is_ascii_digit()))
            .and_then(|t| t.parse().ok())
            .unwrap_or(1194);
        return Some(format!("{host}:{port}"));
    }
    None
}

/// Resolved endpoint in a log line, e.g. `[AF_INET]31.39.28.59:1194`.
pub fn remote_from_log(message: &str) -> Option<&str> {
    ["[AF_INET]", "[AF_INET6]"].iter().find_map(|tag| {
        let rest = &message[message.find(tag)? + tag.len()..];
        let end = rest
            .find(|c: char| c.is_whitespace() || c == ']' || c == ',')
            .unwrap_or(rest.len());
        (end > 0).then(|| &rest[..end])
    })
}

#[cfg(test)]
mod tests {
    use super::{cipher, protocol, remote, remote_from_log};

    #[test]
    fn data_ciphers_wins_over_legacy_cipher() {
        let s = "cipher AES-256-CBC\ndata-ciphers AES-128-GCM:AES-256-GCM\n";
        assert_eq!(cipher(s), Some("AES-128-GCM"));
        assert_eq!(cipher("cipher AES-256-CBC\n"), Some("AES-256-CBC"));
        assert_eq!(cipher("# cipher AES-256-CBC\nclient\n"), None);
    }

    #[test]
    fn protocol_comes_from_remote_then_proto_then_default() {
        assert_eq!(protocol("proto udp\nremote host 443 tcp-client\n"), "TCP");
        assert_eq!(protocol("proto tcp\nremote host 443\n"), "TCP");
        assert_eq!(protocol("# proto tcp\nremote host\n"), "UDP");
    }

    #[test]
    fn parses_remote_host_port() {
        assert_eq!(
            remote("client\nremote 10.0.0.1 443\n").as_deref(),
            Some("10.0.0.1:443")
        );
        assert_eq!(
            remote("remote vpn.example.com\n").as_deref(),
            Some("vpn.example.com:1194")
        );
    }

    #[test]
    fn extracts_endpoint_from_log_line() {
        let line = "Preserving recently used remote address: [AF_INET]31.39.28.59:1194";
        assert_eq!(remote_from_log(line), Some("31.39.28.59:1194"));
        assert_eq!(
            remote_from_log("link remote: [AF_INET6]2001:db8::1, x"),
            Some("2001:db8::1")
        );
        assert_eq!(remote_from_log("no address"), None);
    }
}

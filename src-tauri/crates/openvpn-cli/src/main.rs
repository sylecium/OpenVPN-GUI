use std::env;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, ExitCode, Output};

use openvpn_ipc::store::{self, RecentProfile};
use openvpn_ipc::VpnStatus;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        print_help();
        return ExitCode::from(2);
    };
    let rest: Vec<String> = args.collect();
    let result = match command.as_str() {
        "list" => cmd_list(rest),
        "add" => cmd_add(rest),
        "import-gate" => cmd_import_gate(rest),
        "remove" => cmd_remove(rest),
        "rename" => cmd_rename(rest),
        "label" => cmd_label(rest),
        "connect" => cmd_connect(rest),
        "disconnect" => cmd_disconnect(rest),
        "status" => cmd_status(rest),
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command: {other}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}

fn print_help() {
    println!(
        "\
Usage: openvpn-cli <command> [args]

Commands:
  list
  add <file>...
  import-gate <workzone> <gate>
  remove <id>
  rename <id> <new-path>
  label <id> [--name <text>] [--group <text>]
  connect <id-or-path>
  disconnect
  status

<id> is a catalog path, a display name, or a file name.
An empty --name or --group clears that field.
import-gate downloads the profile of a LADE VPN gate (needs the lade CLI).
Profiles are stored in the same catalog as the GUI."
    );
}

fn cmd_list(args: Vec<String>) -> Result<(), String> {
    reject_extra("list", &args)?;
    for profile in store::recent_profiles()? {
        let label = profile.display_name.unwrap_or_default();
        let group = profile.group.unwrap_or_default();
        println!("{}\t{}\t{}", profile.path, label, group);
    }
    Ok(())
}

fn cmd_add(args: Vec<String>) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: openvpn-cli add <file>...".to_string());
    }
    // Every file is checked before the first one is saved.
    let paths = args
        .iter()
        .map(|raw| canonical_file(raw))
        .collect::<Result<Vec<_>, _>>()?;
    for path in paths {
        store::upsert_recent_profile(path.clone())?;
        println!("{path}");
    }
    Ok(())
}

fn cmd_import_gate(args: Vec<String>) -> Result<(), String> {
    let [workzone, gate] = args.as_slice() else {
        return Err("usage: openvpn-cli import-gate <workzone> <gate>".to_string());
    };
    let dir = store::config_dir()?.join("gates");
    fs::create_dir_all(&dir).map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    // The downloaded profiles embed a private key.
    restrict(&dir, 0o700)?;

    let file = dir.join(gate_file_name(workzone, gate));
    // Downloaded aside, so a failure keeps the previous profile.
    let partial = file.with_extension("part");
    let output = run_lade(
        &["gate", "vpn", "ovpn", gate, "-w", workzone, "-d"],
        &partial,
    )?;
    if !output.status.success() || !fs::metadata(&partial).is_ok_and(|meta| meta.len() > 0) {
        let _ = fs::remove_file(&partial);
        return Err(format!(
            "lade could not download the gate profile: {}{}",
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    restrict(&partial, 0o600)?;
    fs::rename(&partial, &file).map_err(|error| format!("cannot save profile: {error}"))?;

    let path = file
        .into_os_string()
        .into_string()
        .map_err(|_| "profile path is not valid unicode".to_string())?;
    // A label or group changed by the user survives a new download.
    let is_new = !store::recent_profiles()?.iter().any(|item| item.path == path);
    store::upsert_recent_profile(path.clone())?;
    if is_new {
        store::set_profile_metadata(path.clone(), Some(gate.clone()), Some(workzone.clone()))?;
    }
    println!("{path}");
    Ok(())
}

fn gate_file_name(workzone: &str, gate: &str) -> String {
    let clean = |raw: &str| {
        raw.trim_matches('/')
            .replace(|c: char| !c.is_alphanumeric() && c != '-' && c != '.', "-")
    };
    format!("{}_{}.ovpn", clean(workzone), clean(gate))
}

fn restrict(path: &Path, mode: u32) -> Result<(), String> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|error| format!("cannot set permissions on {}: {error}", path.display()))
}

/// Runs the lade CLI from the PATH, or from its usual location outside of it.
fn run_lade(args: &[&str], destination: &Path) -> Result<Output, String> {
    for binary in ["lade", "/etc/lade/lade"] {
        match Command::new(binary).args(args).arg(destination).output() {
            Ok(output) => return Ok(output),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("cannot run {binary}: {error}")),
        }
    }
    Err("lade CLI not found".to_string())
}

fn cmd_remove(args: Vec<String>) -> Result<(), String> {
    let id = one("remove <id>", args)?;
    let profile = resolve(&id)?;
    store::remove_recent_profile(profile.path.clone())?;
    println!("{}", profile.path);
    Ok(())
}

fn cmd_rename(args: Vec<String>) -> Result<(), String> {
    if args.len() != 2 {
        return Err("usage: openvpn-cli rename <id> <new-path>".to_string());
    }
    let profile = resolve(&args[0])?;
    let new_path = store::rename_profile_file(profile.path, args[1].clone())?;
    println!("{new_path}");
    Ok(())
}

fn cmd_label(args: Vec<String>) -> Result<(), String> {
    let mut iter = args.into_iter();
    let Some(id) = iter.next() else {
        return Err("usage: openvpn-cli label <id> [--name <text>] [--group <text>]".to_string());
    };
    let mut name: Option<String> = None;
    let mut group: Option<String> = None;
    let mut name_set = false;
    let mut group_set = false;
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--name" => {
                name = Some(iter.next().ok_or("missing value for --name")?);
                name_set = true;
            }
            "--group" => {
                group = Some(iter.next().ok_or("missing value for --group")?);
                group_set = true;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if !name_set && !group_set {
        return Err("label requires --name and/or --group".to_string());
    }
    let profile = resolve(&id)?;
    let display_name = if name_set {
        name
    } else {
        profile.display_name.clone()
    };
    let group_value = if group_set {
        group
    } else {
        profile.group.clone()
    };
    store::set_profile_metadata(profile.path.clone(), display_name, group_value)?;
    println!("{}", profile.path);
    Ok(())
}

fn cmd_connect(args: Vec<String>) -> Result<(), String> {
    let raw = one("connect <id-or-path>", args)?;
    let path = if Path::new(raw.trim()).is_file() {
        canonical_file(&raw)?
    } else {
        resolve(&raw)?.path
    };
    let message = openvpn_ipc::session::connect(path)?;
    println!("{message}");
    Ok(())
}

fn cmd_disconnect(args: Vec<String>) -> Result<(), String> {
    reject_extra("disconnect", &args)?;
    let message = openvpn_ipc::session::disconnect()?;
    println!("{message}");
    Ok(())
}

fn cmd_status(args: Vec<String>) -> Result<(), String> {
    reject_extra("status", &args)?;
    let status = openvpn_ipc::session::status()?;
    let label = match status.status {
        VpnStatus::Idle => "idle",
        VpnStatus::Connecting => "connecting",
        VpnStatus::Connected => "connected",
        VpnStatus::Error => "error",
    };
    match status.active_profile {
        Some(path) => println!("{label}\t{path}"),
        None => println!("{label}"),
    }
    Ok(())
}

fn resolve(id: &str) -> Result<RecentProfile, String> {
    let profiles = store::recent_profiles()?;
    store::resolve_profile(&profiles, id).cloned()
}

fn canonical_file(raw: &str) -> Result<String, String> {
    let path = Path::new(raw.trim());
    if !path.is_file() {
        return Err(format!("profile file not found: {}", raw.trim()));
    }
    let absolute =
        fs::canonicalize(path).map_err(|error| format!("cannot resolve path: {error}"))?;
    absolute
        .into_os_string()
        .into_string()
        .map_err(|_| "profile path is not valid unicode".to_string())
}

fn one(usage: &str, args: Vec<String>) -> Result<String, String> {
    if args.len() != 1 {
        return Err(format!("usage: openvpn-cli {usage}"));
    }
    Ok(args.into_iter().next().expect("len checked"))
}

fn reject_extra(command: &str, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!("usage: openvpn-cli {command}"))
    }
}

#[cfg(test)]
mod tests {
    use super::gate_file_name;

    #[test]
    fn gate_file_name_stays_inside_the_directory() {
        assert_eq!(gate_file_name("/pool/scn/wz-01", "gate si_1"), "pool-scn-wz-01_gate-si-1.ovpn");
        assert!(!gate_file_name("..", "../../x").contains('/'));
    }
}

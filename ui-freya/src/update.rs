//! Self-update, compatible with the releases made for `tauri-plugin-updater` 2.14:
//! same `latest.json`, same platform keys, same minisign signature, same installer.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;

/// The endpoint and the public key of the releases.
const CONFIG: &str = include_str!("../../src-tauri/tauri.conf.json");

/// Read before an update replaces the binary: Linux then reports it as deleted.
pub static EXE: LazyLock<PathBuf> =
    LazyLock::new(|| std::env::current_exe().unwrap_or_else(|_| "/usr/bin/openvpn-gui".into()));

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bundle {
    Deb,
    Rpm,
}

impl Bundle {
    fn name(self) -> &'static str {
        match self {
            Bundle::Deb => "deb",
            Bundle::Rpm => "rpm",
        }
    }
}

/// Each package writes its kind next to the binary it installs.
fn bundle_of(exe: &Path) -> Option<Bundle> {
    let marker = exe
        .parent()?
        .parent()?
        .join("share/openvpn-gui/bundle-type");
    match std::fs::read_to_string(marker).ok()?.trim() {
        "deb" => Some(Bundle::Deb),
        "rpm" => Some(Bundle::Rpm),
        _ => None,
    }
}

struct Source {
    url: String,
    pubkey: String,
}

fn source() -> Source {
    let config: serde_json::Value =
        serde_json::from_str(CONFIG).expect("tauri.conf.json is valid JSON");
    let updater = &config["plugins"]["updater"];
    let value = |v: &serde_json::Value| v.as_str().expect("updater settings").to_string();
    #[allow(unused_mut)]
    let mut source = Source {
        url: value(&updater["endpoints"][0]),
        pubkey: value(&updater["pubkey"]),
    };
    // Debug builds only: a release build trusts nothing but the key above.
    #[cfg(debug_assertions)]
    {
        if let Ok(url) = std::env::var("OPENVPN_GUI_UPDATE_URL") {
            source.url = url;
        }
        if let Ok(pubkey) = std::env::var("OPENVPN_GUI_UPDATE_PUBKEY") {
            source.pubkey = pubkey;
        }
    }
    source
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    platforms: HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

pub struct Release {
    pub version: String,
    url: String,
    signature: String,
}

/// The release of `manifest`, if it is newer than `current`.
fn select(
    manifest: &[u8],
    current: &str,
    bundle: Option<Bundle>,
) -> Result<Option<Release>, String> {
    let mut manifest: Manifest = serde_json::from_slice(manifest).map_err(|e| e.to_string())?;
    let parse = |v: &str| Version::parse(v.trim_start_matches('v')).map_err(|e| e.to_string());
    let version = parse(&manifest.version)?;
    if version <= parse(current)? {
        return Ok(None);
    }
    let base = format!("linux-{}", std::env::consts::ARCH);
    let platform = bundle
        .and_then(|b| manifest.platforms.remove(&format!("{base}-{}", b.name())))
        .or_else(|| manifest.platforms.remove(&base))
        .ok_or_else(|| format!("no package for {base} in the update manifest"))?;
    Ok(Some(Release {
        version: version.to_string(),
        url: platform.url,
        signature: platform.signature,
    }))
}

fn get(url: &str, accept: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent(concat!("openvpn-gui/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    agent
        .get(url)
        .header("Accept", accept)
        .call()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn check() -> Result<Option<Release>, String> {
    let body = get(&source().url, "application/json")?
        .body_mut()
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    select(&body, env!("CARGO_PKG_VERSION"), bundle_of(&EXE))
}

/// Downloads the package and verifies it. `progress` gets the bytes received and expected.
pub fn download(
    release: &Release,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let response = get(&release.url, "application/octet-stream")?;
    let body = response.into_body();
    let total = body.content_length();
    let mut reader = body.into_reader();
    let mut bytes = Vec::new();
    let mut chunk = [0; 64 * 1024];
    loop {
        let read = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        progress(bytes.len() as u64, total);
    }
    verify(
        &bytes,
        &release.signature,
        &source().pubkey,
        &release.version,
    )?;
    Ok(bytes)
}

/// `signature` and `pubkey` are base64 minisign files, as `tauri signer` writes them.
fn verify(bytes: &[u8], signature: &str, pubkey: &str, version: &str) -> Result<(), String> {
    let decode = |text: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(|e| e.to_string())
            .and_then(|raw| String::from_utf8(raw).map_err(|e| e.to_string()))
    };
    let pubkey = PublicKey::decode(&decode(pubkey)?).map_err(|e| e.to_string())?;
    let signature = Signature::decode(&decode(signature)?).map_err(|e| e.to_string())?;
    pubkey
        .verify(bytes, &signature, true)
        .map_err(|e| e.to_string())?;
    // The manifest is not signed: without this, it could announce an old package as new.
    // Signatures without a version are accepted, as the plugin does by default.
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    match signed {
        Some(signed) if signed.trim_start_matches('v') != version => Err(format!(
            "the package is signed for version {signed}, not {version}"
        )),
        _ => Ok(()),
    }
}

/// Installs the package with the same commands and fallbacks as the plugin.
pub fn install(bytes: &[u8]) -> Result<(), String> {
    let bundle = bundle_of(&EXE).ok_or("not installed from a .deb or .rpm package")?;
    let (command, argument, magic): (_, _, &[u8]) = match bundle {
        Bundle::Deb => ("dpkg", "-i", b"!<arch>\ndebian-binary"),
        Bundle::Rpm => ("rpm", "-U", b"\xed\xab\xee\xdb"),
    };
    if !bytes.starts_with(magic) {
        return Err(format!("the update is not a .{} package", bundle.name()));
    }

    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")));
    let locations = [
        Some(std::env::temp_dir()),
        cache,
        EXE.parent().map(Path::to_path_buf),
    ];
    for location in locations.into_iter().flatten() {
        let Ok(dir) = tempfile::Builder::new()
            .prefix(&format!("openvpn_gui_{}_update", bundle.name()))
            .tempdir_in(location)
        else {
            continue;
        };
        let package = dir.path().join(format!("package.{}", bundle.name()));
        if std::fs::write(&package, bytes).is_ok() {
            return install_as_root(command, argument, &package);
        }
    }
    Err("cannot write the package to a temporary directory".into())
}

fn install_as_root(command: &str, argument: &str, package: &Path) -> Result<(), String> {
    let run = |program: &str| {
        Command::new(program)
            .args([command, argument])
            .arg(package)
            .status()
    };
    // 1. Graphical authentication of polkit.
    if run("pkexec").is_ok_and(|status| status.success()) {
        return Ok(());
    }
    // 2. A password dialog, then sudo.
    if let Some(password) = ask_password() {
        let mut child = Command::new("sudo")
            .args(["-S", command, argument])
            .arg(package)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            writeln!(stdin, "{password}").map_err(|e| e.to_string())?;
        }
        if child.wait().map_err(|e| e.to_string())?.success() {
            return Ok(());
        }
    }
    // 3. sudo in the terminal the application was started from.
    match run("sudo") {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("installation failed: {status}")),
        Err(error) => Err(error.to_string()),
    }
}

fn ask_password() -> Option<String> {
    let dialogs: [(&str, &[&str]); 2] = [
        (
            "zenity",
            &[
                "--password",
                "--title=Authentication Required",
                "--text=Enter your password to install the update:",
            ],
        ),
        (
            "kdialog",
            &["--password", "Enter your password to install the update:"],
        ),
    ];
    dialogs.iter().find_map(|(program, args)| {
        let output = Command::new(program).args(*args).output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
    })
}

/// Starts the freshly installed binary and leaves.
pub fn relaunch() -> ! {
    if let Err(error) = Command::new(&*EXE)
        .args(std::env::args_os().skip(1))
        .spawn()
    {
        eprintln!("cannot restart after the update: {error}");
    }
    std::process::exit(0)
}

#[cfg(test)]
mod tests {
    use super::{bundle_of, select, source, verify, Bundle};

    // Signed with a throwaway key: `tauri signer sign -f key [--app-version 9.9.9] file`.
    const PUBKEY: &str = include_str!("../testdata/test.pub");
    const DATA: &[u8] = include_bytes!("../testdata/signed.bin");
    const VERSIONED: &str = include_str!("../testdata/versioned.sig");
    const UNVERSIONED: &str = include_str!("../testdata/unversioned.sig");

    #[test]
    fn signature_must_match_the_data_the_key_and_the_announced_version() {
        let pubkey = PUBKEY.trim();
        verify(DATA, VERSIONED.trim(), pubkey, "9.9.9").unwrap();
        verify(DATA, UNVERSIONED.trim(), pubkey, "1.0.0").unwrap();
        assert!(verify(DATA, VERSIONED.trim(), pubkey, "9.9.10").is_err());
        assert!(verify(b"tampered", VERSIONED.trim(), pubkey, "9.9.9").is_err());
        assert!(
            verify(DATA, VERSIONED.trim(), &source_of_the_releases(), "9.9.9").is_err(),
            "the release key must refuse another signer"
        );
    }

    fn source_of_the_releases() -> String {
        let source = source();
        assert!(source.url.starts_with("https://"));
        source.pubkey
    }

    #[test]
    fn selects_a_newer_release_for_the_installed_bundle() {
        let manifest = br#"{"version":"v0.5.1","platforms":{
            "linux-x86_64":{"url":"any","signature":"s"},
            "linux-x86_64-deb":{"url":"deb","signature":"s"}}}"#;
        let url = |current, bundle| {
            select(manifest, current, bundle)
                .unwrap()
                .map(|release| release.url)
        };
        assert_eq!(url("0.5.0", Some(Bundle::Deb)).as_deref(), Some("deb"));
        assert_eq!(url("0.5.0", Some(Bundle::Rpm)).as_deref(), Some("any"));
        assert_eq!(url("0.5.0", None).as_deref(), Some("any"));
        assert_eq!(url("0.5.1", Some(Bundle::Deb)), None);
        assert_eq!(url("0.6.0", Some(Bundle::Deb)), None);
    }

    #[test]
    fn bundle_comes_from_the_marker_next_to_the_binary() {
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join("usr/bin/openvpn-gui");
        assert_eq!(bundle_of(&exe), None);
        std::fs::create_dir_all(root.path().join("usr/share/openvpn-gui")).unwrap();
        std::fs::write(
            root.path().join("usr/share/openvpn-gui/bundle-type"),
            "rpm\n",
        )
        .unwrap();
        assert_eq!(bundle_of(&exe), Some(Bundle::Rpm));
    }
}

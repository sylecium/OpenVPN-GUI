#!/usr/bin/env bash
# Builds the .deb and .rpm of the Freya interface, without root, in ui-freya/target/packages/.
# Same name, paths, maintainer scripts, daemon and CLI as the Tauri packages.
# Needs a Debian or Ubuntu x86_64 build host and cargo-generate-rpm (or CARGO_GENERATE_RPM).
# Optional: OPENVPN_GUI_BIN (prebuilt interface), OPENVPN_GUI_VERSION, OPENVPN_GUI_OUT.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${OPENVPN_GUI_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/ui-freya/Cargo.toml" | head -1)}"
OUT="${OPENVPN_GUI_OUT:-$ROOT/ui-freya/target/packages}"
RPM_TOOL="${CARGO_GENERATE_RPM:-cargo-generate-rpm}"
command -v "$RPM_TOOL" >/dev/null || { echo "Error: cargo-generate-rpm not found." >&2; exit 1; }

UI_BIN="${OPENVPN_GUI_BIN:-}"
if [[ -z "$UI_BIN" ]]; then
  cargo build --release --locked --manifest-path "$ROOT/ui-freya/Cargo.toml" --target-dir "$ROOT/ui-freya/target"
  UI_BIN="$ROOT/ui-freya/target/release/openvpn-gui"
fi
cargo build --release --locked --manifest-path "$ROOT/src-tauri/Cargo.toml" --target-dir "$ROOT/src-tauri/target" \
  -p openvpn-daemon -p openvpn-cli

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# The files go to their own tree: both packages are made from it.
R="$WORK/root"
umask 022
install -Dm755 "$UI_BIN" "$R/usr/bin/openvpn-gui"
install -Dm755 "$ROOT/src-tauri/target/release/openvpn-cli" "$R/usr/bin/openvpn-cli"
install -Dm755 "$ROOT/src-tauri/target/release/openvpn-daemon" "$R/usr/sbin/openvpn-gui-daemon"
install -Dm644 "$ROOT/systemd/openvpn-gui-daemon.service" "$R/etc/systemd/system/openvpn-gui-daemon.service"
install -Dm755 "$ROOT/packaging/detect-allowed-uid.sh" "$R/usr/share/openvpn-gui/detect-allowed-uid.sh"
ICONS="$R/usr/share/icons/hicolor"
install -Dm644 "$ROOT/src-tauri/icons/32x32.png" "$ICONS/32x32/apps/openvpn-gui.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128.png" "$ICONS/128x128/apps/openvpn-gui.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128@2x.png" "$ICONS/256x256@2/apps/openvpn-gui.png"
install -Dm644 /dev/stdin "$R/usr/share/applications/openvpn-gui.desktop" <<'D'
[Desktop Entry]
Categories=
Comment=OpenVPN profile UI
Exec=openvpn-gui
StartupWMClass=openvpn-gui
Icon=openvpn-gui
Name=openvpn-gui
Terminal=false
Type=Application
D

# winit loads libxkbcommon-x11 under X11 and the 0.4.4 dependencies do not bring it, so that
# `dpkg -i` may not require it: copies are shipped, loaded only when the system has none.
for lib in libxkbcommon.so.0:libxkbcommon0 libxcb-xkb.so.1:libxcb-xkb1 libxkbcommon-x11.so.0:libxkbcommon-x11-0; do
  name="${lib%:*}" package="${lib#*:}"
  path="$(PATH="$PATH:/usr/sbin:/sbin" ldconfig -p | awk -v n="$name" '$1 == n && /x86-64/ && !found { print $NF; found = 1 }')"
  [[ -n "$path" ]] || { echo "Error: $name not found, install $package." >&2; exit 1; }
  install -Dm644 "$path" "$R/usr/lib/openvpn-gui/$name"
  install -Dm644 "/usr/share/doc/$package/copyright" "$R/usr/share/doc/openvpn-gui/copyright.$package"
done

# Oldest glibc able to load what is shipped: without it an update would install, then not start.
GLIBC="$(grep -aohr 'GLIBC_[0-9][0-9.]*' "$R/usr/bin" "$R/usr/sbin" "$R/usr/lib" | cut -d_ -f2 | sort -uV | tail -1)"
[[ -n "$GLIBC" ]] || { echo "Error: no glibc version found in the binaries." >&2; exit 1; }

mkdir -p "$OUT"
# The marker tells the updater which package to fetch.
BUNDLE="$R/usr/share/openvpn-gui/bundle-type"

echo rpm > "$BUNDLE"
mkdir -p "$WORK/rpm/src"
: > "$WORK/rpm/src/main.rs"
cp "$ROOT"/packaging/rpm/{post,preun,postun} "$WORK/rpm/"
{
  cat <<D
[package]
name = "openvpn-gui"
version = "$VERSION"
edition = "2021"
license = "MIT"
description = "OpenVPN profile UI"

[package.metadata.generate-rpm]
release = "1"
auto-req = "disabled"
post_install_script = "post"
pre_uninstall_script = "preun"
post_uninstall_script = "postun"
assets = [
D
  (cd "$R" && find usr etc -type f | sort | while read -r file; do
    echo "  { source = \"$R/$file\", dest = \"/$file\", mode = \"$(stat -c %a "$file")\" },"
  done)
  echo "]"
  echo
  echo "[package.metadata.generate-rpm.requires]"
  for requirement in openvpn NetworkManager-openvpn fontconfig freetype libglvnd-egl libglvnd-glx \
    libstdc++ libX11 libX11-xcb libxcb libXi libXrender libXfixes libxkbcommon libwayland-client \
    libwayland-egl dbus-libs; do
    echo "\"$requirement\" = \"*\""
  done
  echo "glibc = \">= $GLIBC\""
} > "$WORK/rpm/Cargo.toml"
(cd "$WORK/rpm" && "$RPM_TOOL" -o "$OUT/openvpn-gui-$VERSION-1.x86_64.rpm")

echo deb > "$BUNDLE"
mkdir -p "$R/DEBIAN"
install -m755 "$ROOT"/packaging/debian/{postinst,prerm,postrm} "$R/DEBIAN/"
(cd "$R" && find usr etc -type f | sort | xargs -d '\n' md5sum > DEBIAN/md5sums)
# glibc is a Pre-Depends: `dpkg -i`, used by the updater, then leaves the installed version untouched.
# Every library below already comes with the GTK stack of the 0.4.4 package.
cat > "$R/DEBIAN/control" <<D
Package: openvpn-gui
Version: $VERSION
Architecture: amd64
Maintainer: OpenVPN-GUI contributors
Installed-Size: $(du -sk --exclude=DEBIAN "$R" | cut -f1)
Pre-Depends: libc6 (>= $GLIBC)
Depends: openvpn, network-manager-openvpn, libstdc++6, libgcc-s1, libfontconfig1, libfreetype6, libegl1, libgl1, libx11-6, libx11-xcb1, libxcb1, libxi6, libxrender1, libxfixes3, libxkbcommon0, libwayland-client0, libwayland-egl1, libdbus-1-3
Recommends: libxkbcommon-x11-0, xdg-desktop-portal
Priority: optional
Description: OpenVPN profile UI
D
dpkg-deb --root-owner-group --build "$R" "$OUT/openvpn-gui_${VERSION}_amd64.deb" >/dev/null

echo "==> Packages ready in $OUT"

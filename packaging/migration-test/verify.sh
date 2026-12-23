#!/bin/bash
# Verifications sans root apres prepare.sh. Usage : verify.sh <dossier-de-travail>
# pkexec, sudo, zenity, kdialog et systemctl sont remplaces par des bouchons : rien ne touche le systeme.
set -uo pipefail
W=$(realpath "$1")
M=$(dirname "$(realpath "$0")")
OUT=$M/out
NEW=$(ls "$OUT"/serve/*.deb)
NEXT=$(ls "$OUT"/serve-next/*.deb)
OLD=$OUT/openvpn-gui_0.4.4-test_amd64.deb
CONF=$W/old044/src-tauri/tauri.conf.json
VER=$(dpkg-deb -f "$NEW" Version)

echo "== dpkg-deb -I / -c"; dpkg-deb -I "$NEW"; dpkg-deb -c "$NEW"
echo "== fichiers retires / ajoutes par rapport au 0.4.4"
diff <(dpkg-deb -c "$OLD" | awk '$1!~/^d/{print $6}' | sed 's|^\./||' | sort) \
     <(dpkg-deb -c "$NEW" | awk '$1!~/^d/{print $6}' | sed 's|^\./||' | sort)
echo "== dependances hors de la fermeture de GTK 3 et WebKitGTK (celles du 0.4.4 ; openvpn et network-manager-openvpn en dependaient deja)"
CLOSURE=$(LC_ALL=C apt-cache depends --recurse --no-recommends --no-suggests --no-conflicts --no-breaks \
  --no-replaces --no-enhances libgtk-3-0t64 libwebkit2gtk-4.1-0 | awk '$1=="Depends:"{print $2}')
for p in $(dpkg-deb -f "$NEW" Depends | tr -d ' ' | tr , ' '); do grep -qx "$p" <<<"$CLOSURE" || echo "  $p"; done
echo "== resolution des dependances (simulation apt)"; apt-get -s install --reinstall "$NEW" 2>&1 | grep -E '^(Inst|Remv|E:)'

echo "== harnais : tauri-plugin-updater 2.14.1 face au latest.json"
rm -rf "$W/harness"; cp -a "$M/harness" "$W/harness"
cp "$W/old044/src-tauri/Cargo.lock" "$W/harness/Cargo.lock"
CARGO_TARGET_DIR=$W/harness-target cargo build -q --release --manifest-path "$W/harness/Cargo.toml" || exit 1
# Meme marquage du binaire que le bundler Tauri
for t in DEB RPM UNK; do
  python3 -I -c 'import sys,pathlib
b=pathlib.Path(sys.argv[1]).read_bytes(); old=b"__TAURI_BUNDLE_TYPE_VAR_UNK"
assert b.count(old)>=1
pathlib.Path(sys.argv[2]).write_bytes(b.replace(old,b"__TAURI_BUNDLE_TYPE_VAR_"+sys.argv[3].encode(),1))' \
    "$W/harness-target/release/updater-harness" "$W/harness-$t" $t
  chmod +x "$W/harness-$t"
done

# Bac a sable dpkg : le paquet $1 est "installe" dans $S/root
sandbox() {
  S=$W/sandbox-$1; rm -rf "$S"; mkdir -p "$S/bin" "$S/root" "$S/admin"/{info,updates,triggers}; : > "$S/admin/status"
  for c in sudo zenity kdialog; do printf '#!/bin/sh\necho "%s" >> %q\nexit 1\n' "$c" "$S/calls.log" > "$S/bin/$c"; done
  printf '#!/bin/sh\necho "systemctl $*" >> %q\n' "$S/calls.log" > "$S/bin/systemctl"
  DPKG=(fakeroot dpkg "--admindir=$S/admin" "--instdir=$S/root" "--log=$S/dpkg.log" --force-not-root --force-script-chrootless --no-triggers)
  cat > "$S/bin/pkexec" <<P
#!/bin/sh
echo "pkexec \$*" >> "$S/calls.log"
case "\$1 \$2" in
  "dpkg -i") FAKEROOTDONTTRYCHOWN=1 exec ${DPKG[*]} --unpack "\$3" ;;
  "rpm -U") exit 0 ;;
esac
exit 1
P
  chmod +x "$S/bin"/*
  "${DPKG[@]}" --unpack "$2" >/dev/null || exit 1
}
state() {
  cat "$S/calls.log" 2>/dev/null | sed "s|$W|<travail>|g"
  dpkg-query "--admindir=$S/admin" -W -f '${Package} ${Version} ${Status}\n'
}

sandbox harness "$OLD"
(cd "$OUT/serve" && exec python3 -m http.server 8765 --bind 127.0.0.1 >"$W/http.log" 2>&1) &
HTTP=$!; trap 'kill $HTTP 2>/dev/null' EXIT; sleep 1
(
  export PATH=$S/bin:$PATH
  echo "-- cle de production face au paquet signe jetable (doit echouer)"
  python3 -I -c 'import json,sys;o=json.load(open(sys.argv[1]));o["plugins"]["updater"]["pubkey"]=json.load(open(sys.argv[2]))["plugins"]["updater"]["pubkey"];json.dump(o,open(sys.argv[3],"w"))' "$OUT/override.json" "$CONF" "$S/prodkey.json"
  "$W/harness-DEB" "$CONF" "$S/prodkey.json"
  echo "-- bundle inconnu (retombe sur linux-x86_64)"; "$W/harness-UNK" "$CONF" "$OUT/override.json"
  echo "-- rpm"; "$W/harness-RPM" "$CONF" "$OUT/override.json" --install
  echo "-- deb, installation complete dans le bac a sable"; "$W/harness-DEB" "$CONF" "$OUT/override.json" --install
)
state
cmp "$S/root/usr/bin/openvpn-gui" <(dpkg-deb --fsys-tarfile "$NEW" | tar -xO ./usr/bin/openvpn-gui) && echo "/usr/bin/openvpn-gui est le binaire Freya"
grep -o 'GET [^ ]*' "$W/http.log"
kill $HTTP; sleep 1

bw() { bwrap --dev-bind / / --tmpfs /run/openvpn-gui --tmpfs /run/user --tmpfs /tmp/.X11-unix \
  --unshare-net --unshare-pid --proc /proc --die-with-parent "$@"; }

echo "== interface Freya $VER installee : bandeau, mise a jour, relance, import des reglages"
sandbox update "$OUT"/debug/*.deb
bw sh "$M/gui.sh" "$S" "$M" update
echo "-- appels"; state
echo "captures : $S/shots"

echo "== authentification refusee : replis, bandeau retabli, rien d'installe"
sandbox refused "$OUT"/debug/*.deb
printf '#!/bin/sh\necho "pkexec $*" >> %q\nexit 126\n' "$S/calls.log" > "$S/bin/pkexec"
bw sh "$M/gui.sh" "$S" "$M" update
echo "-- appels"; state
echo "captures : $S/shots"

echo "== meme interface sans libxkbcommon-x11 sur le systeme"
sandbox fallback "$OUT"/debug/*.deb
HIDE=()
for lib in libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
  HIDE+=(--ro-bind /dev/null "$(realpath "/usr/lib/x86_64-linux-gnu/$lib")")
done
bw "${HIDE[@]}" sh "$M/gui.sh" "$S" "$M" fallback
echo "captures : $S/shots"

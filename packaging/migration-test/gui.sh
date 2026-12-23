#!/bin/sh
# Lance dans un bac a sable (appele par verify.sh, sous bwrap sans reseau) : le paquet Freya installe
# dans $S/root, avec de faux pkexec, demon et stockage de l'ancienne interface.
# Usage : gui.sh <bac> <dossier-test> <update|fallback>
S=$1 M=$2 MODE=$3
export XDG_CONFIG_HOME=$S/config XDG_DATA_HOME=$S/data XDG_CACHE_HOME=$S/cache XDG_RUNTIME_DIR=$S/run HOME=$S/home
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY XAUTHORITY LC_ALL LC_MESSAGES LANGUAGE GTK_THEME
export LANG=en_US.UTF-8 NO_PROXY=127.0.0.1 PATH=$S/bin:$PATH
# Court : un chemin de socket Unix est limite a 108 octets. /run/openvpn-gui est un tmpfs ici.
export OPENVPN_GUI_SOCKET=/run/openvpn-gui/test.sock
mkdir -p "$S/config" "$S/data/openvpn-gui/localstorage" "$S/cache" "$S/run" "$S/home" "$S/shots"

python3 -I - "$S/data/openvpn-gui/localstorage/tauri_localhost_0.localstorage" <<'P'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("PRAGMA journal_mode=WAL")
db.execute("CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB NOT NULL ON CONFLICT FAIL)")
for k, v in {"openvpn-gui-theme": "light", "app-lang": "fr", "openvpn-gui-settings": '{"showProfileBadges":true}'}.items():
    db.execute("INSERT INTO ItemTable VALUES (?, ?)", (k, v.encode("utf-16-le")))
db.commit()
P
# Faux demon : toujours deconnecte.
python3 -I - "$OPENVPN_GUI_SOCKET" <<'P' &
import json, socket, sys
s = socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); s.listen(16)
while True:
    c, _ = s.accept()
    f = c.makefile("rw")
    req = json.loads(f.readline())
    p = {"kind": "status", "status": "idle", "active_profile": None}
    if req["command"]["type"] == "get_logs":
        p = {"kind": "logs", "entries": [], "next_cursor": 0}
    f.write(json.dumps({"request_id": req["request_id"], "payload": p}) + "\n"); f.flush(); c.close()
P
# Xvfb choisit un numero d'ecran libre et l'ecrit dans $S/display.
Xvfb -displayfd 3 -screen 0 1280x720x24 -nolisten tcp 3>"$S/display" >"$S/xvfb.log" 2>&1 &
sleep 2
export DISPLAY=:"$(cat "$S/display")"
(cd "$M/out/serve-next" && exec python3 -m http.server 8765 --bind 127.0.0.1 >"$S/http.log" 2>&1) &
export OPENVPN_GUI_UPDATE_URL=http://127.0.0.1:8765/latest.json
export OPENVPN_GUI_UPDATE_PUBKEY="$(cat "$M/out/keys/jetable.key.pub")"
sleep 1
"$S/root/usr/bin/openvpn-gui" >"$S/app.log" 2>&1 &
APP=$!
sleep 6
python3 -I "$M/xi.py" "shot $S/shots/$MODE-banner.png"
echo "bibliotheques xkb chargees :"; grep -o '/[^ ]*lib[^ /]*x[^ /]*kb[^ /]*' "/proc/$APP/maps" | sort -u | sed "s|$S/root||"
if [ "$MODE" = update ]; then
  python3 -I "$M/xi.py" "click ${CLICK:-190 615}"
  sleep 8
  python3 -I "$M/xi.py" "shot $S/shots/$MODE-after.png"
  if kill -0 "$APP" 2>/dev/null; then echo "l'ancien processus tourne encore"; else echo "ancien processus termine"; fi
  for p in /proc/[0-9]*; do
    [ "${p#/proc/}" = "$APP" ] && continue
    exe=$(readlink "$p/exe" 2>/dev/null)
    case $exe in "$S"/root/usr/bin/openvpn-gui*)
      echo "relance : ${exe#"$S"/root}"
      cmp "$p/exe" "$M/../../ui-freya/target/release/openvpn-gui" && echo "le processus relance execute le binaire du nouveau paquet" ;;
    esac
  done
fi
echo "settings.json importe :"; cat "$S/config/openvpn-gui/settings.json"; echo
echo "journal de l'application :"; cat "$S/app.log"
grep -o 'GET [^ ]*' "$S/http.log"

#!/bin/sh
# UID allowed to drive the daemon.
# Domain accounts are not listed in /etc/passwd and their UID is often above
# 60000, so a passwd scan in that range selects the wrong local user.

_uid_ok() {
  case "$1" in
    ''|*[!0-9]*|0) return 1 ;;
  esac
}

_with_timeout() {
  if command -v timeout >/dev/null 2>&1; then
    timeout 2 "$@"
  else
    "$@"
  fi
}

_uid_from_name() {
  name=$1
  if [ -z "$name" ] || [ "$name" = "root" ]; then
    return 1
  fi
  uid=$(id -u "$name" 2>/dev/null || true)
  _uid_ok "$uid" || return 1
  echo "$uid"
}

# shortcut: root with no SUDO_USER and no terminal uses the first active seat, pass an explicit allowed_uid when several people share the machine
_seat_uid() {
  command -v loginctl >/dev/null 2>&1 || return 1
  sessions=$(_with_timeout loginctl list-sessions --no-legend 2>/dev/null || true)
  [ -n "$sessions" ] || return 1
  printf '%s\n' "$sessions" | while read -r session _rest; do
    case "$session" in
      ''|*[!0-9]*) continue ;;
    esac
    seat=$(_with_timeout loginctl show-session "$session" -p Seat --value 2>/dev/null || true)
    seat=${seat#Seat=}
    [ -n "$seat" ] || continue
    uid=$(_with_timeout loginctl show-session "$session" -p User --value 2>/dev/null || true)
    uid=${uid#User=}
    _uid_ok "$uid" || continue
    echo "$uid"
    break
  done
}

detect_allowed_uid() {
  uid=$(_uid_from_name "${SUDO_USER:-}" || true)
  if [ -n "$uid" ]; then
    echo "$uid"
    return 0
  fi

  if _uid_ok "${PKEXEC_UID:-}"; then
    echo "$PKEXEC_UID"
    return 0
  fi

  uid=$(_uid_from_name "${USER:-}" || true)
  if [ -n "$uid" ]; then
    echo "$uid"
    return 0
  fi

  name=$(logname 2>/dev/null || true)
  uid=$(_uid_from_name "$name" || true)
  if [ -n "$uid" ]; then
    echo "$uid"
    return 0
  fi

  uid=$(_seat_uid || true)
  if [ -n "$uid" ]; then
    echo "$uid"
    return 0
  fi

  return 1
}

upsert_allowed_uid() {
  config_file=$1
  chosen=$2
  _uid_ok "$chosen" || return 1
  if [ ! -f "$config_file" ]; then
    return 1
  fi
  if grep -q '^allowed_uid[[:space:]]*=' "$config_file"; then
    sed -i "s/^allowed_uid[[:space:]]*=.*/allowed_uid = ${chosen}/" "$config_file"
  else
    printf '\nallowed_uid = %s\n' "$chosen" >> "$config_file"
  fi
}

ensure_daemon_config() {
  config_path=$1
  chosen_uid=$2
  openvpn_bin=$3
  mkdir -p "$(dirname "$config_path")"
  if [ ! -f "$config_path" ]; then
    if [ -z "$chosen_uid" ]; then
      chosen_uid=$(awk -F: '$3 >= 1000 && $3 < 65534 { print $3; exit }' /etc/passwd)
      echo "openvpn-gui: installing user not detected; using local uid ${chosen_uid:-?}" >&2
    fi
    case "$chosen_uid" in
      ''|*[!0-9]*|0)
        echo "openvpn-gui: cannot choose allowed_uid" >&2
        return 1
        ;;
    esac
    cat > "$config_path" <<EOF
socket_path = "/run/openvpn-gui/openvpn-gui.sock"
allowed_uid = ${chosen_uid}
openvpn_binary = "${openvpn_bin}"
extra_args = ["--verb", "3"]
max_logs = 500
EOF
    chmod 644 "$config_path"
    return 0
  fi
  if [ -z "$chosen_uid" ]; then
    echo "openvpn-gui: installing user not detected; allowed_uid unchanged" >&2
    return 0
  fi
  upsert_allowed_uid "$config_path" "$chosen_uid"
}

case "$0" in
  */detect-allowed-uid.sh|detect-allowed-uid.sh)
    detect_allowed_uid
    ;;
esac

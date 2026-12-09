#!/bin/sh
set -eu
set -o pipefail
cd "$(dirname "$0")"
. ./detect-allowed-uid.sh

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

if _uid_ok 0; then fail "root uid accepted"; fi
if _uid_ok ""; then fail "empty uid accepted"; fi
if _uid_ok abc; then fail "text uid accepted"; fi
_uid_ok 1774207497 || fail "domain uid rejected"

tmpdir=$(mktemp -d)
trap 'rm -rf "$tmpdir"' EXIT

cat > "$tmpdir/id" <<'EOF'
#!/bin/sh
if [ "$1" = "-u" ]; then
  case "$2" in
    alice) echo 1000; exit 0 ;;
    bob) echo 1774207497; exit 0 ;;
  esac
fi
exit 1
EOF

cat > "$tmpdir/logname" <<'EOF'
#!/bin/sh
exit 1
EOF

cat > "$tmpdir/loginctl" <<'EOF'
#!/bin/sh
if [ "$1" = "list-sessions" ]; then
  printf '%s\n' "1 1774207497 bob seat0"
  exit 0
fi
if [ "$1" = "show-session" ] && [ "$3" = "-p" ] && [ "$4" = "Seat" ]; then
  printf '%s\n' "seat0"
  exit 0
fi
if [ "$1" = "show-session" ] && [ "$3" = "-p" ] && [ "$4" = "User" ]; then
  printf '%s\n' "1774207497"
  exit 0
fi
exit 1
EOF

chmod 755 "$tmpdir/id" "$tmpdir/logname" "$tmpdir/loginctl"
PATH="$tmpdir:${PATH}"
export PATH

SUDO_USER=alice
USER=root
PKEXEC_UID=
uid=$(detect_allowed_uid)
[ "$uid" = "1000" ] || fail "SUDO_USER got ${uid}"

SUDO_USER=
USER=root
PKEXEC_UID=1000
uid=$(detect_allowed_uid)
[ "$uid" = "1000" ] || fail "PKEXEC_UID got ${uid}"

SUDO_USER=
USER=bob
PKEXEC_UID=
uid=$(detect_allowed_uid)
[ "$uid" = "1774207497" ] || fail "USER got ${uid}"

SUDO_USER=
USER=root
PKEXEC_UID=
uid=$(detect_allowed_uid)
[ "$uid" = "1774207497" ] || fail "seat got ${uid}"

printf 'allowed_uid = 42\nopenvpn_binary = "/usr/sbin/openvpn"\n' > "$tmpdir/keep.toml"
ensure_daemon_config "$tmpdir/keep.toml" "" /bin/openvpn
grep -q '^allowed_uid = 42$' "$tmpdir/keep.toml" || fail "empty upgrade changed uid"
grep -q '^openvpn_binary = "/usr/sbin/openvpn"$' "$tmpdir/keep.toml" || fail "empty upgrade changed binary"

ensure_daemon_config "$tmpdir/fresh.toml" 1774207497 /usr/sbin/openvpn
grep -q '^allowed_uid = 1774207497$' "$tmpdir/fresh.toml" || fail "create"
ensure_daemon_config "$tmpdir/fresh.toml" 1000 /usr/sbin/openvpn
grep -q '^allowed_uid = 1000$' "$tmpdir/fresh.toml" || fail "upgrade uid"
grep -q '^openvpn_binary = "/usr/sbin/openvpn"$' "$tmpdir/fresh.toml" || fail "binary wiped"

echo OK

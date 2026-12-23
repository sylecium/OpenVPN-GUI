#!/bin/bash
# Construit dans out/ : cle jetable, vrais paquets Freya signes, latest.json, 0.4.4 de test.
# Sans root, sans installation. Usage : prepare.sh <dossier-de-travail>
# Le dossier contient tools/bin/cargo-generate-rpm ; son voisin src044 est une copie du tag
# v0.4.4 deja construite (npm ci puis npm run build:deb), dont on reprend node_modules et target.
set -euo pipefail
W=$(realpath "$1")
M=$(dirname "$(realpath "$0")")
REPO=$(realpath "$M/../..")
SRC=$W/../src044
OUT=$M/out
PORT=8765
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' "$REPO/ui-freya/Cargo.toml" | head -1)
NEXT=${VER%.*}.$((${VER##*.} + 1))
export TAURI=$SRC/node_modules/.bin/tauri
export CARGO_GENERATE_RPM=$W/tools/bin/cargo-generate-rpm
rm -rf "$OUT" "$W/old044"
mkdir -p "$OUT/keys" "$W/old044"

"$TAURI" signer generate --ci -p "" -w "$OUT/keys/jetable.key" >/dev/null
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$OUT/keys/jetable.key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""

# 1. Les paquets tels que la CI les construit, mise a jour proposee au 0.4.4.
OPENVPN_GUI_OUT=$OUT/serve bash "$REPO/packaging/build-freya.sh"
bash "$REPO/packaging/sign-release.sh" "$OUT/serve" "$VER" "http://127.0.0.1:$PORT" "test de migration"

# 2. Meme version avec debug-assertions : seule construction qui accepte une autre URL et une autre cle.
CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo build -q --release --locked \
  --manifest-path "$REPO/ui-freya/Cargo.toml" --target-dir "$W/debug-target"
OPENVPN_GUI_BIN=$W/debug-target/release/openvpn-gui OPENVPN_GUI_OUT=$OUT/debug bash "$REPO/packaging/build-freya.sh"

# 3. La version suivante, que le paquet 2 installe (meme binaire que 1, seul le paquet change de numero).
OPENVPN_GUI_BIN=$REPO/ui-freya/target/release/openvpn-gui OPENVPN_GUI_VERSION=$NEXT OPENVPN_GUI_OUT=$OUT/serve-next \
  bash "$REPO/packaging/build-freya.sh"
bash "$REPO/packaging/sign-release.sh" "$OUT/serve-next" "$NEXT" "http://127.0.0.1:$PORT" "test de mise a jour"

# 4. 0.4.4 de test : meme code, seuls l'URL et la cle publique changent.
git -C "$REPO" archive v0.4.4 | tar -x -C "$W/old044"
T=$W/old044
cat > "$OUT/override.json" <<D
{"plugins":{"updater":{"endpoints":["http://127.0.0.1:$PORT/latest.json"],"pubkey":"$(cat "$OUT/keys/jetable.key.pub")","dangerousInsecureTransportProtocol":true}}}
D
cp -a "$SRC/node_modules" "$T/"
cp -a "$SRC/src-tauri/target" "$T/src-tauri/target"
# fakeroot : tauri-bundler recopie l'uid dans l'en-tete ar du .deb (6 caracteres), un uid de domaine le corrompt
(cd "$T" && sh -c 'cd src-tauri && cargo build --release -p openvpn-daemon -p openvpn-cli && cd .. && fakeroot ./node_modules/.bin/tauri build --bundles deb --config "$0"' "$OUT/override.json")
cp "$T"/src-tauri/target/release/bundle/deb/openvpn-gui_0.4.4_amd64.deb "$OUT/openvpn-gui_0.4.4-test_amd64.deb"
ls -l "$OUT" "$OUT"/serve "$OUT"/serve-next "$OUT"/debug

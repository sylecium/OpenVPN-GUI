#!/usr/bin/env bash
# Re-run every measurement. Build first (see README). Keep the session unlocked and do not touch the windows.
cd "$(dirname "$0")"
SL=$PWD/slint-ui/target
./measure.sh tauri $PWD/../src-tauri/target/release/openvpn-gui
./measure.sh tauri-tuned env WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 JSC_useJIT=false GDK_GL=disable $PWD/../src-tauri/target/release/openvpn-gui
./measure.sh slint-femtovg $SL/bin-femtovg/openvpn-gui-slint-proto
./measure.sh slint-software $SL/bin-software/openvpn-gui-slint-proto
./measure.sh gpui $PWD/gpui-ui/target/release/gpui-ui
./measure.sh freya-gpu $PWD/freya-ui/target/release/freya-ui
./measure.sh freya-software env FREYA_RENDERER=software $PWD/freya-ui/target/release/freya-ui

# Native Rust UI prototypes

Standalone mockups of the 0.4.4 main screen, kept for a possible future migration away from Tauri. They are not part of the Tauri build.
They read profiles through `openvpn-ipc` (read only) and never connect. **Nothing has been migrated.**
The mockup sources are not committed: only this report and the measurement scripts are. `measure-all.sh` and the
build commands below need the local mockup directories.

## Comparison (2026-12-22, Debian 13, X11)

| | RAM (PSS) | CPU idle | Binary | File drop X11 / Wayland | Licence |
|---|---|---|---|---|---|
| Tauri 0.4.4 | 304 MB (3 processes) | 0.2 % | 5.7 MB + WebKitGTK | yes / yes | MIT/Apache |
| Tauri 0.4.4, env tuned | 273 MB | 0.1 % | same | not re-tested | same |
| Slint 1.19.1, femtovg | 113 MB | 0.5 % | 11.7 MB | yes (winit hook) / no | GPL, royalty-free or commercial |
| Slint 1.19.1, software | 21 MB | 7.3 % connected, 0 % offline | 11.7 MB | yes (winit hook) / no | same |
| GPUI (gpui-kit 1.1.0) | 165 MB | 0.7 % | 16.1 MB | yes / in source, untested | Apache-2.0 |
| Freya 0.6.0-alpha.5, GPU | 137 MB | 0 % | 18.1 MB | yes / in source, untested | MIT |
| Freya 0.6.0-alpha.5, software | 27 MB | 0 % | 18.1 MB | yes / in source, untested | MIT |

Caveats:
- Median of 3 launches, 12 s after start, isolated XDG dirs. The session was **screen-locked**, so GPU renderer figures should be re-measured unlocked (`./measure-all.sh`).
- Mockups hold 500 mock log lines; Tauri was measured with an empty profile list and no logs.
- Slint's software CPU cost comes from the animated status halo; the Freya mockup has no such animation.
- File drop on X11 was tested with a synthetic XDND source, not a real drag from a file manager.
- GPUI 0.3.0 needs `RUSTC_BOOTSTRAP=1` on rustc 1.95 (`gpui-ui/.cargo/config.toml`).
- `measure-all.sh` gathers the measured commands into one script; it was syntax-checked but not run as a whole.
- GTK4 and Qt Quick were not prototyped (missing dev packages).

Discarded without a prototype: iced and egui (no Wayland file drop on winit 0.30), tao+wry, Wails, Neutralino (same WebKitGTK cost),
Electron, Flutter, Avalonia, Compose (embedded runtime), Sciter and Ultralight (proprietary).

## Build

```bash
(cd slint-ui && cargo build --release && mkdir -p target/bin-femtovg && cp target/release/openvpn-gui-slint-proto target/bin-femtovg/)
(cd slint-ui && cargo build --release --no-default-features --features renderer-software && mkdir -p target/bin-software && cp target/release/openvpn-gui-slint-proto target/bin-software/)
(cd gpui-ui && cargo build --release)
(cd freya-ui && cargo build --release)   # software renderer: FREYA_RENDERER=software
```

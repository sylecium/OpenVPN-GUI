mod format;
mod import;
mod libs;
mod ovpn;
mod prefs;
mod traffic;
mod ui;
mod update;
mod worker;

use freya::prelude::*;

fn main() {
    // Debug builds only: aim the UI at a fake daemon.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("OPENVPN_GUI_SOCKET") {
        openvpn_ipc::client::set_socket_path(path.into());
    }

    // Both before anything else: the path of the binary and the preferences.
    libs::load(&update::EXE);
    import::run();

    let config = ui::fonts(LaunchConfig::new());
    launch(
        config.with_window(
            WindowConfig::new(ui::app)
                .with_title("OpenVPN-GUI")
                .with_app_id("openvpn-gui")
                .with_size(1280., 720.)
                .with_min_size(720., 520.)
                .with_background(ui::background()),
        ),
    );
}

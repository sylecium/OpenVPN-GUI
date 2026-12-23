//! winit loads `libxkbcommon-x11` at run time, and the dependencies of the 0.4.4 package do
//! not bring it: an update with `dpkg -i` cannot require it. The packages ship a copy, used
//! only when the system has none.

use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

fn open(name: &CStr) -> bool {
    // SAFETY: `name` is a valid C string; the library stays loaded for the whole run.
    !unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null()
}

/// Loads the shipped copies when the system library is missing, in dependency order.
/// The three go together: the X11 part relies on internals of its own `libxkbcommon`.
pub fn load(exe: &Path) {
    if open(c"libxkbcommon-x11.so.0") {
        return;
    }
    let Some(dir) = exe.parent().map(|bin| bin.join("../lib/openvpn-gui")) else {
        return;
    };
    for name in [
        "libxkbcommon.so.0",
        "libxcb-xkb.so.1",
        "libxkbcommon-x11.so.0",
    ] {
        // winit then finds them by name, already loaded.
        if let Ok(path) = CString::new(dir.join(name).as_os_str().as_bytes()) {
            open(&path);
        }
    }
}

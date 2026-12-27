// No console window behind the released app; debug builds keep it for the log.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    help_nvidia();
    polyfinch_lib::run()
}

/// With the driver of NVIDIA the window can crash under Wayland ("Error 71"). This switch is the
/// remedy that costs no speed (https://v2.tauri.app/develop/debug/linux-graphics). Somebody who
/// has set it already knows better.
#[cfg(target_os = "linux")]
fn help_nvidia() {
    const SWITCH: &str = "__NV_DISABLE_EXPLICIT_SYNC";
    let has_driver = std::path::Path::new("/proc/driver/nvidia/version").exists();
    if has_driver && std::env::var_os(SWITCH).is_none() {
        // SAFETY: the first thing the program does; no other thread is running yet.
        unsafe { std::env::set_var(SWITCH, "1") };
    }
}

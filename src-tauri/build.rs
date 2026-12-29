//! Tauri build step: embeds the icon and the Windows manifest, and generates one
//! `allow-…` permission per command listed here (granted in `capabilities/main.json`).
//!
//! `tauri.conf.json` cannot hold comments, so the reasons for its choices live here:
//! - `preventOverflow`: 1440x900 does not fit a 1920x1080 laptop at 125 % scaling.
//! - `browserAcceleratorKeys: false`: F5 or Ctrl+R would reload the page and lose the
//!   open model; Ctrl+F and Ctrl+P must stay free for our own shortcuts.
//! - `dragDropEnabled` stays on, which is its default: only the shell learns the path of a
//!   dropped file, and without it the file could not be saved again. The price is that HTML drag
//!   and drop does not work inside the page; panels have to move things with pointer events.
//! - `additionalBrowserArgs`: the resolver rule stops the page from reaching anything but
//!   this computer. It also stops WebView2 from contacting public DNS servers on its own
//!   (measured 2026-12-23); one connection from its main process to Microsoft remains.
//!   Setting this field drops wry's own defaults, so its `--disable-features` list is
//!   repeated here; compare it when Tauri is upgraded.
//! - `csp`: `wasm-unsafe-eval` lets the WASM core compile (it does not allow `eval`),
//!   `ipc:` and `http://ipc.localhost` carry the commands, and `data:` is where Vite
//!   puts small images and fonts. Nothing remote is allowed.
//!   Scripts cannot add `<style>` elements in the built app (setting `element.style` works).
//!   `tauri dev` does not show this: there the page comes straight from Vite and Tauri adds
//!   no policy at all, so check such changes in a built app.
//! - `devCsp`: used only if Tauri ever serves the page in development (hot reload needs
//!   inline scripts and styles and a web socket).

fn main() {
    let commands = tauri_build::AppManifest::new().commands(&[
        "read_settings",
        "write_settings",
        "read_progress",
        "write_progress",
        "write_log",
        "read_log",
        "choose_file_to_open",
        "choose_save_place",
        "read_file",
        "receive_bytes",
        "send_bytes",
        "save_file",
        "read_beside",
        "name_beside",
        "save_beside",
        "list_recent_files",
        "add_recent_file",
        "remove_recent_file",
        "list_shapes",
        "add_shape",
        "rename_shape",
        "remove_shape",
        "start_recovery",
        "write_autosave",
        "append_journal",
        "list_recovery",
        "read_autosave",
        "read_journal",
        "remove_recovery",
        "watch_window",
        "answer_close",
        "set_window_title",
        "read_update_state",
        "search_update",
        "plan_update",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(commands);
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

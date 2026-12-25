# Trying Polyfinch on Linux

This branch is for testing. It's unfinished code on its way to 0.2 with the Linux settings switched on, so expect rough edges. There's no ready-made package yet, you have to build it.

On Debian or Ubuntu:

```
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config
```

You also need Node 24 and Rust 1.100.1 with the `wasm32-unknown-unknown` target. Then:

```
cargo install wasm-pack --version 0.15.2 --locked
npm ci
npm run build
npx tauri build --config linux.json
```

The .deb and the AppImage end up in `target/release/bundle`. The program still calls itself 0.1.0.

What I already know about:

- Saving over a symlink turns it into a normal file, and the file permissions are reset.
- The file windows have no title.
- The .rpm package can't update itself.

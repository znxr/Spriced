# Spriced

> Experimental `iced.rs` project.
> This tool is **not production-ready** and should **not** be used as a daily production editor.
> It is currently a personal experiment/prototype.

## What It Is

Spriced is a desktop tilemap editor built in Rust with [`iced`](https://github.com/iced-rs/iced).
You can import tileset images, paint maps by layers, attach tile attributes, and export JSON data.

## Installation Requirements

### 1) Rust toolchain

- Rust (stable) with Edition 2024 support (`rustc 1.85+` recommended)
- Cargo (installed with Rust via `rustup`)

Install Rust:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2) Desktop runtime dependencies

Spriced uses native windows, GPU rendering (`iced`/`wgpu`), and native file dialogs (`rfd`).

- Linux: install GTK3 development files (for dialogs), for example:

```bash
sudo apt update
sudo apt install -y libgtk-3-dev pkg-config
```

- macOS / Windows: default system libraries are usually enough when Rust is installed.

## Run the Project

From the project root:

```bash
cargo run
```

Release build:

```bash
cargo run --release
```

## Known Issues on Arch-based Distros

This section applies to Arch Linux and derivatives (EndeavourOS, Omarchy, CachyOS, etc.).

### Install what you need for `cargo appimage`

Install base tooling and runtime requirements:

```bash
sudo pacman -S --needed base-devel rustup file fuse2 desktop-file-utils
rustup default stable
cargo install cargo-appimage
```

Install `appimagetool` (required by `cargo-appimage`):

- AUR option:

```bash
yay -S appimagetool-bin
```

- Manual option (no AUR helper):

```bash
curl -Lo appimagetool.AppImage \
  "https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-$(uname -m).AppImage"
chmod +x appimagetool.AppImage
sudo install -m 755 appimagetool.AppImage /usr/local/bin/appimagetool
```

Build the AppImage:

```bash
cargo appimage
```

Expected output:

```text
target/appimage/spriced.AppImage
```

## How to Use

### Quick Start

1. Start the app with `cargo run`.
2. Set tile size in **Grid / Slicing** (`tile width` / `tile height`) if needed.
3. Click **Import Tileset(s)** and choose one or more image files (`png`, `jpg`, `jpeg`, `bmp`, `gif`, `webp`).
4. In the palette (left panel), drag to select one tile or a tile rectangle (this becomes the brush).
5. Paint on the center map canvas using **Paint**.
6. Use **Erase** (or right click) to clear cells.
7. Use **Select** to create map selections for copy/cut/paste.
8. Manage layers on the right panel (**New Layer**, rename, delete).
9. Add tile attributes (bool/number/text) on the right panel.
10. Save editable work with **Save Project** or generate data with **Export JSON**.

## Mouse and Keyboard Controls

- Left click with `Paint`: paint.
- Left click with `Erase`: erase.
- Left click with `Select`: create/update selection.
- Right click on map: erase
- Middle click + drag: pan map camera
- Mouse wheel on map: zoom in/out
- `Ctrl/Cmd + Z`: undo
- `Ctrl/Cmd + Shift + Z` or `Ctrl/Cmd + Y`: redo
- `Ctrl/Cmd + C`: copy selection
- `Ctrl/Cmd + X`: cut selection
- `Ctrl/Cmd + V`: paste clipboard

## Save vs Export

- **Save Project**: stores Spriced project state (map, layers, tileset references, attributes, selection context).
- **Export JSON**: exports map-oriented JSON intended for external/runtime consumption.

## Important Notes

- This repository is an **experimental test in `iced.rs`**.
- Stability, performance, and edge-case handling are still in progress.

# Reveal

[![GitHub Release](https://img.shields.io/github/v/release/knst0/reveal.svg)](https://github.com/knst0/reveal/releases/latest)
[![cargo-binstall](https://img.shields.io/badge/cargo--binstall-supported-brightgreen.svg)](https://github.com/cargo-bins/cargo-binstall)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

A fast image viewer, built with Rust and GPUI.

<img width="1376" height="926" alt="{9D20585B-FC8C-4D2F-A5A3-DDF77C90430D}" src="https://github.com/user-attachments/assets/57652456-b88e-4ee6-970b-727d88ba3e3f" />

## Install

### Windows

#### Installer

Download and run the [installer](https://github.com/knst0/reveal/releases/latest/download/reveal-setup.exe).

#### Portable

Download the latest [release](https://github.com/knst0/reveal/releases/latest/download/reveal-x86_64-pc-windows-msvc.zip).

### macOS

Install with [Homebrew](https://brew.sh/):

```shell
brew install --cask knst0/reveal/reveal
```

Binaries are ad-hoc signed (not notarized with Apple). To bypass Gatekeeper's quarantine check:

```shell
xattr -dr com.apple.quarantine /Applications/Reveal.app
```

### Linux

#### Flatpak

Add the Reveal repository and install the app:

```shell
flatpak remote-add --if-not-exists reveal https://knst0.github.io/reveal/reveal.flatpakrepo
flatpak install reveal io.github.knst0.reveal
```

### Cargo

Install with [cargo-binstall](https://github.com/cargo-bins/cargo-binstall):

```shell
cargo binstall --git https://github.com/knst0/reveal reveal
```

## Build from source

Install [Rust](https://rustup.rs/); the toolchain version is pinned in `rust-toolchain.toml`.

On Linux, install the required system libraries (Debian/Ubuntu):

```shell
sudo apt-get update
sudo apt-get install -y \
  build-essential pkg-config \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libxcb-xkb-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libwayland-dev libasound2-dev libfontconfig-dev libgtk-3-dev libssl-dev \
  fonts-dejavu-core
```

On macOS, install the Xcode Command Line Tools. On Windows, use the MSVC Rust toolchain and Visual Studio Build Tools.

Clone the repository and build the release binary:

```shell
git clone https://github.com/knst0/reveal.git
cd reveal
cargo build --release --locked -p reveal --bin reveal
```

The binary is written to `target/release/reveal` (`reveal.exe` on Windows). To run it directly:

```shell
cargo run --release --locked -p reveal --bin reveal
```

## License

This project is licensed under the terms of the [MIT License](/LICENSE).

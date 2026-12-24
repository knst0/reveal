# Reveal

[![GitHub Release](https://img.shields.io/github/v/release/knst0/reveal.svg)](https://github.com/knst0/reveal/releases/latest)
[![cargo-binstall](https://img.shields.io/badge/cargo--binstall-supported-brightgreen.svg)](https://github.com/cargo-bins/cargo-binstall)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

A fast image viewer, built with Rust and GPUI.

<img width="1280" height="858" alt="reveal-screenshot" src="https://github.com/user-attachments/assets/6d482f80-6a8b-40cf-a659-6c17ebf5ec6b" />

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

See [BUILD.md](BUILD.md) for platform-specific build instructions.

## License

This project is licensed under the terms of the [MIT License](/LICENSE).

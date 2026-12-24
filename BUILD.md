# Building Reveal

Reveal pins its Rust toolchain in `rust-toolchain.toml`; install `rustup` and Cargo will use the pinned toolchain automatically.

## Linux

Install the system dependencies (Debian/Ubuntu):

```shell
sudo apt-get update
sudo apt-get install -y \
  build-essential pkg-config \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libxcb-xkb-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libwayland-dev libasound2-dev libfontconfig-dev libgtk-3-dev libssl-dev \
  fonts-dejavu-core
```

Build the release binary:

```shell
cargo build --release --locked -p reveal --bin reveal
```

## macOS

Install the Xcode Command Line Tools:

```shell
xcode-select --install
```

Build the release binary:

```shell
cargo build --release --locked -p reveal --bin reveal
```

## Windows

Install:

- Visual Studio Build Tools with the "Desktop development with C++" workload (MSVC and Windows SDK).
- [NASM](https://nasm.us/) (required by `rav1e`).
- [CMake](https://cmake.org/download/) (required by `turbojpeg-sys` and `jpegxl-sys`).
- [Ninja](https://ninja-build.org/) (used with CMake on Windows).

Make sure `nasm.exe`, `cmake.exe`, and `ninja.exe` are on `PATH`.

Initialize the MSVC environment by running the command from an "x64 Native Tools Command Prompt for VS 2022", or by calling `vcvars64.bat` inside your shell:

```bat
call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
```

Use Ninja as the CMake generator so `jpegxl-sys` builds with MSVC instead of requiring the ClangCL toolset:

```bat
set CMAKE_GENERATOR=Ninja
```

Build the release binary:

```bat
cargo build --release --locked -p reveal --bin reveal
```

The binary is written to `target\release\reveal.exe`.

### Debug build troubleshooting

If `rustc` runs out of memory while compiling the `windows` crate with debug information, disable debug info for development builds:

```bat
set CARGO_PROFILE_DEV_DEBUG=0
```

If `sccache` fails with `cannot find binary path`, make sure the MSVC environment is initialized (so `cl.exe` is on `PATH`) before running Cargo.

## Running

From the repository root:

```shell
cargo run --release --locked -p reveal --bin reveal
```

## Tests

```shell
cargo nextest run --workspace --locked --no-tests=pass
```

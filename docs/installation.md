# Installation

Laudacode ships as a single Rust binary. Prebuilt release binaries are available
for Termux and Linux; macOS builds from source.

## One-line installer

```sh
curl -fsSL https://raw.githubusercontent.com/Anon4You/Laudacode/main/install.sh | sh
```

The installer resolves the latest GitHub release and prefers a checksum-verified
prebuilt binary. If no matching asset exists it builds from source. On Termux it
installs into `$PREFIX/bin` without `sudo`; on macOS it builds from source.

Requirements: `curl` and `tar`. The source fallback also needs Rust:

```sh
pkg install curl tar rust    # Termux
```

Pin a specific release with `LAUDACODE_VERSION=vX.Y.Z`.

## Termux / Android

```sh
pkg update && pkg install rust git -y
git clone https://github.com/Anon4You/Laudacode.git
cd Laudacode
cargo build --release
cp target/release/laudacode "$PREFIX/bin/"
```

On low-memory devices, disable LTO for the build:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release
```

## Linux / macOS

```sh
cargo install --locked --git https://github.com/Anon4You/Laudacode
```

Or from a clone:

```sh
cargo install --locked --path .
```

## Verify

```sh
laudacode --version
```

## Update

Run `/update` inside the TUI to check GitHub releases and install a newer
binary, or re-run the one-line installer.

# Installation

Laudacode ships as a single Rust binary built for **Termux on Android**.
Prebuilt binaries are available for Termux and Linux; macOS builds from source.

## Termux / Android

### TermuxVoid (recommended)

```sh
pkg install laudacode
```

Laudacode is packaged in the [TermuxVoid repository](https://termuxvoid.github.io).

### One-line installer

```sh
pkg install curl tar
curl -fsSL https://raw.githubusercontent.com/Anon4You/Laudacode/main/install.sh | sh
```

The installer resolves the latest GitHub release, verifies checksums, and
installs into `$PREFIX/bin` without `sudo`. Pin a specific release with
`LAUDACODE_VERSION=vX.Y.Z`.

### Build from source

```sh
pkg install rust git -y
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

### One-line installer

```sh
curl -fsSL https://raw.githubusercontent.com/Anon4You/Laudacode/main/install.sh | sh
```

Requirements are `curl` and `tar`. Linux uses a prebuilt x86_64 or aarch64
binary (static musl preferred, glibc as fallback); macOS builds from source and
therefore needs Rust 1.75 or newer.

### Cargo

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
binary, re-run the one-line installer, or upgrade the package:

```sh
pkg upgrade laudacode    # TermuxVoid
```

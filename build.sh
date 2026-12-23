#!/usr/bin/env bash
# Builds Reliure for macOS, Linux and Windows, from a Mac, into dist/:
#
#   dist/Reliure-X.Y.Z-macos-arm64.dmg        Reliure.app, ad hoc signed
#   dist/Reliure-X.Y.Z-linux-x86_64.tar.gz    reliure, .desktop file, icon (glibc 2.31+)
#   dist/Reliure-X.Y.Z-windows-x86_64.zip     reliure.exe (Windows 10/11)
#   each with LICENSE and THIRD-PARTY-LICENSES.txt (packaging/third-party-licenses.sh)
#   dist/SHA256SUMS
#
# Usage:
#   ./build.sh                    everything, after fmt + clippy + tests
#   ./build.sh linux windows      only these platforms (mac | linux | windows)
#   ./build.sh --skip-checks …    without fmt / clippy / tests
#
# Linux and Windows are cross-compiled with cargo-zigbuild (zig as C compiler and linker).
# Prerequisites: docs/port/26-packaging.md.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")" && pwd)
cd "$ROOT"
DIST="$ROOT/dist"

# The pinned toolchain (rust-toolchain.toml) through rustup, not Homebrew's Rust; the cargo
# tools installed with `cargo install` (~/.cargo/bin).
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"

LINUX_TARGET=x86_64-unknown-linux-gnu
LINUX_GLIBC=2.31 # Ubuntu 20.04, Debian 11, Fedora 32 and later
WINDOWS_TARGET=x86_64-pc-windows-gnu

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
fail() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

# ---------------------------------------------------------------------------------------------
# Arguments

checks=true
platforms=()
for arg in "$@"; do
  case "$arg" in
    --skip-checks) checks=false ;;
    mac | linux | windows) platforms+=("$arg") ;;
    -h | --help) sed -n '2,15p' "$0"; exit 0 ;;
    *) fail "unknown argument: $arg (expected mac, linux, windows or --skip-checks)" ;;
  esac
done
[ ${#platforms[@]} -gt 0 ] || platforms=(mac linux windows)
wants() { [[ " ${platforms[*]} " == *" $1 "* ]]; }

# ---------------------------------------------------------------------------------------------
# Prerequisites

[ "$(uname -s)" = Darwin ] || fail "build.sh runs on macOS (the Mac package needs it)"
need() { command -v "$1" >/dev/null || fail "$1 not found. $2"; }
need cargo "Install rustup: brew install rustup"
need cargo-about "cargo install cargo-about --locked --features cli"
if wants mac; then
  need cargo-packager "cargo install cargo-packager --locked"
fi
if wants linux || wants windows; then
  need zig "brew install zig"
  need cargo-zigbuild "cargo install cargo-zigbuild --locked"
fi
if wants windows; then
  # Resource compiler for the Windows manifest embedded by GPUI.
  need x86_64-w64-mingw32-windres "brew install mingw-w64"
fi
wants linux && rustup target add "$LINUX_TARGET" >/dev/null
wants windows && rustup target add "$WINDOWS_TARGET" >/dev/null

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$VERSION" ] || fail "version not found in Cargo.toml ([workspace.package])"
echo "Reliure $VERSION: ${platforms[*]}"

# ---------------------------------------------------------------------------------------------
# Checks

if $checks; then
  step "Checks: fmt, clippy, tests"
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
fi

rm -rf "$DIST"
mkdir -p "$DIST"
STAGING=$(mktemp -d)
trap 'rm -rf "$STAGING"' EXIT

# Licenses of the components built into Reliure, shipped next to LICENSE in every package.
step "Third-party licenses"
LICENSES="$STAGING/THIRD-PARTY-LICENSES.txt"
packaging/third-party-licenses.sh "$LICENSES"

# ---------------------------------------------------------------------------------------------
# macOS: Reliure.app (cargo-packager), ad hoc signature, then a .dmg with an Applications link.

build_mac() {
  step "macOS (arm64)"
  cargo packager --release -p reliure --formats app
  local app="$ROOT/target/release/bundle/Reliure.app"
  [ -d "$app" ] || fail "$app was not produced"
  # Before the signature, which covers the bundle's resources.
  cp LICENSE "$app/Contents/Resources/LICENSE.txt"
  cp "$LICENSES" "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"
  # Names of the Finder services, by language (Info.plist, NSServices).
  cp -R packaging/macos/*.lproj "$app/Contents/Resources/"
  # Ad hoc signature: enough to run on Apple Silicon. Without a Developer ID certificate,
  # macOS asks for a confirmation at the first launch (packaging/release-notes.md).
  codesign --force --deep --sign - "$app"
  local dmg_dir="$STAGING/dmg"
  mkdir -p "$dmg_dir"
  cp -R "$app" "$dmg_dir/"
  ln -s /Applications "$dmg_dir/Applications"
  hdiutil create -quiet -volname "Reliure" -srcfolder "$dmg_dir" -ov -format UDZO \
    "$DIST/Reliure-$VERSION-macos-arm64.dmg"
}

# ---------------------------------------------------------------------------------------------
# Linux: x86_64, glibc 2.31+.
#
# GPUI links three X11 libraries present on every Linux desktop (libxcb, libxkbcommon,
# libxkbcommon-x11). The linker needs a copy of them: taken from the Ubuntu 20.04 packages,
# checked against the hashes of Ubuntu's package index, kept in target/linux-sysroot.
# fontconfig is loaded at run time (RUST_FONTCONFIG_DLOPEN), Wayland too.

LINUX_PACKAGES=(
  "pool/main/libx/libxcb/libxcb1_1.14-2_amd64.deb 3fcab5cc6a70bcb1e4157748f9c626be21bc18b4c8459447e4c213cba98b9831"
  "pool/main/libx/libxkbcommon/libxkbcommon0_0.10.0-1_amd64.deb b704ce1751dd938025b88a84c4054d4f36651661e473efeb3da8ed39aaf05868"
  "pool/main/libx/libxkbcommon/libxkbcommon-x11-0_0.10.0-1_amd64.deb 929d5e4ee88d6f5f3b09e238ffae60d667e4c9c4731a0210227b092fc578c6ac"
)

linux_sysroot() {
  local sysroot="$ROOT/target/linux-sysroot"
  local libs="$sysroot/usr/lib/x86_64-linux-gnu"
  if [ ! -e "$libs/libxkbcommon-x11.so" ]; then
    echo "Downloading the X11 libraries to link against (Ubuntu 20.04)…" >&2
    rm -rf "$sysroot"
    mkdir -p "$sysroot/debs"
    local entry path sha file
    for entry in "${LINUX_PACKAGES[@]}"; do
      read -r path sha <<<"$entry"
      file="$sysroot/debs/$(basename "$path")"
      curl -fsSL "http://archive.ubuntu.com/ubuntu/$path" -o "$file"
      echo "$sha  $file" | shasum -a 256 -c --quiet - >&2 || fail "bad checksum: $file"
      (cd "$sysroot/debs" && rm -rf x && mkdir x && cd x && ar x "$file" \
        && tar -xf data.tar.* -C "$sysroot" && cd .. && rm -rf x)
    done
    # The linker looks for libNAME.so.
    ln -sf libxcb.so.1 "$libs/libxcb.so"
    ln -sf libxkbcommon.so.0 "$libs/libxkbcommon.so"
    ln -sf libxkbcommon-x11.so.0 "$libs/libxkbcommon-x11.so"
  fi
  echo "$libs"
}

build_linux() {
  step "Linux (x86_64, glibc $LINUX_GLIBC+)"
  local libs
  libs=$(linux_sysroot)
  RUST_FONTCONFIG_DLOPEN=1 \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-L native=$libs" \
    cargo zigbuild --release --target "$LINUX_TARGET.$LINUX_GLIBC" -p reliure
  local bin="$ROOT/target/$LINUX_TARGET/release"
  local name="Reliure-$VERSION-linux-x86_64"
  local dir="$STAGING/$name"
  mkdir -p "$dir"
  cp "$bin/reliure" "$dir/"
  cp packaging/linux/reliure.desktop "$dir/"
  cp crates/app/assets/icon/icon.png "$dir/reliure.png"
  cp LICENSE "$dir/"
  cp "$LICENSES" "$dir/THIRD-PARTY-LICENSES.txt"
  # No macOS metadata (._ files) in the archive; files owned by root.
  COPYFILE_DISABLE=1 tar -czf "$DIST/$name.tar.gz" -C "$STAGING" \
    --uid 0 --gid 0 --uname root --gname root "$name"
}

# ---------------------------------------------------------------------------------------------
# Windows: x86_64, GNU target (the MSVC target needs the Windows SDK, which a Mac does not have).
# Only system DLLs are needed (Windows 10/11).

build_windows() {
  step "Windows (x86_64)"
  cargo zigbuild --release --target "$WINDOWS_TARGET" -p reliure
  local bin="$ROOT/target/$WINDOWS_TARGET/release"
  local name="Reliure-$VERSION-windows-x86_64"
  local dir="$STAGING/$name"
  mkdir -p "$dir"
  cp "$bin/reliure.exe" "$dir/"
  cp LICENSE "$dir/LICENSE.txt"
  cp "$LICENSES" "$dir/THIRD-PARTY-LICENSES.txt"
  (cd "$STAGING" && zip -qrX "$DIST/$name.zip" "$name")
}

# ---------------------------------------------------------------------------------------------

wants mac && build_mac
wants linux && build_linux
wants windows && build_windows

step "dist/"
(cd "$DIST" && shasum -a 256 Reliure-* >SHA256SUMS)
ls -lh "$DIST"

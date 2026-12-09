#!/usr/bin/env bash
# Reproducible release build of a binary (spike S08, plan §12.4).
# Usage: tools/repro/build.sh [package] [target]   (defaults: bluewatch, aarch64-unknown-linux-musl)
# Prints "<sha256>  <path>". The same commit must give the same hash on any host.
#
# Inputs that would leak the build environment into the binary are pinned:
#   - toolchain: rust-toolchain.toml; dependencies: Cargo.lock (--locked)
#   - paths: checkout, CARGO_HOME and rustup paths remapped to fixed prefixes
#   - time: SOURCE_DATE_EPOCH = commit time
#   - linker: rust-lld (static musl, no host C toolchain), one codegen unit, stripped
# C dependencies (bundled SQLCipher/OpenSSL in bw-store) still need a pinned C cross
# compiler here; `just targets` already uses the pinned Zig (tools/cross/) for checks.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
pkg="${1:-bluewatch}"
target="${2:-aarch64-unknown-linux-musl}"
cd "$root"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)"
export CARGO_INCREMENTAL=0
export RUSTFLAGS="-C linker=rust-lld -C linker-flavor=ld.lld -C target-feature=+crt-static \
--remap-path-prefix=$root=/build --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup"
target_dir="${CARGO_TARGET_DIR:-$root/target/repro}"
cargo build --quiet --release --locked --package "$pkg" --target "$target" --target-dir "$target_dir"
bin="$target_dir/$target/release/$pkg"
if command -v sha256sum >/dev/null; then sha256sum "$bin"; else shasum -a 256 "$bin"; fi

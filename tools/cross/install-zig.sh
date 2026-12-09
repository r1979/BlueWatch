#!/usr/bin/env bash
# Installs the pinned Zig used as C cross compiler (bundled SQLCipher/OpenSSL in bw-store)
# for the cross-target check. Usage: tools/cross/install-zig.sh <dest-dir>
# Verifies the tarball's SHA-256 before unpacking; prints the directory holding `zig`.
set -euo pipefail
version="0.17.1"
dest="${1:?usage: install-zig.sh <dest-dir>}"
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) platform="x86_64-linux"
    sha="3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a" ;;
  Darwin-arm64) platform="aarch64-macos"
    sha="75f1bc7a1e9852f17ec9a0c1895f767c4ec56d46bc8a834920eece1d0359dd8d" ;;
  *) echo "install-zig.sh: no pinned Zig for $(uname -s)-$(uname -m)" >&2; exit 1 ;;
esac
tarball="zig-$platform-$version.tar.xz"
mkdir -p "$dest"
curl -fsSL --proto '=https' -o "$dest/$tarball" "https://ziglang.org/download/$version/$tarball"
if command -v sha256sum >/dev/null; then
  echo "$sha  $dest/$tarball" | sha256sum -c --quiet -
else
  echo "$sha  $dest/$tarball" | shasum -a 256 -c --quiet -
fi
mkdir -p "$dest/zig-$version"
tar -xJf "$dest/$tarball" -C "$dest/zig-$version" --strip-components=1
rm "$dest/$tarball"
echo "$dest/zig-$version"

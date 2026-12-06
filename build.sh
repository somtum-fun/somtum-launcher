#!/usr/bin/env bash
# Builds release artifacts for Somtum Launcher:
#   - Linux x86_64 and aarch64 (against glibc 2.28 via cargo-zigbuild)
#   - Windows x86_64 (linked with MinGW-w64)
#   - linux/bootstrap.py (Python 1.x -> Rust migration shim)
#
# Output directory defaults to target/dist (override with DIST_DIR).
# Needs: rustup targets x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu,
# x86_64-pc-windows-gnu, cargo-zigbuild + zig, and mingw-w64.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
if [ -d "$HOME/.local/zig/zig-linux-x86_64-0.13.0" ]; then
  export PATH="$HOME/.local/zig/zig-linux-x86_64-0.13.0:$PATH"
fi
export PATH="$HOME/.cargo/bin:$PATH"

out="${DIST_DIR:-$here/target/dist}"
cd "$here"

cargo test --release --quiet
cargo clippy --release --quiet -- -D warnings
cargo clippy --release --quiet --target x86_64-pc-windows-gnu -- -D warnings

mkdir -p "$out"
for arch in x86_64 aarch64; do
  cargo zigbuild --release --quiet --target "$arch-unknown-linux-gnu.2.28"
  install -m 755 "target/$arch-unknown-linux-gnu/release/somtum" "$out/somtum-linux-rs-$arch"
done

# Windows: linked by MinGW-w64 (x86_64-w64-mingw32-gcc; windres embeds the icon and manifest).
cargo build --release --quiet --target x86_64-pc-windows-gnu
install -m 644 "target/x86_64-pc-windows-gnu/release/somtum.exe" "$out/somtum-launcher-rs.exe"

install -m 755 "$here/linux/bootstrap.py" "$out/somtum-linux-bootstrap"
echo "Built: $("$out/somtum-linux-rs-x86_64" --version) -> $out"

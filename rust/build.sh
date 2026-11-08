#!/usr/bin/env bash
# Builds the Rust launcher on somtum-build: somtum.fun and Dev, Linux x86_64 and aarch64 against glibc 2.28
# (Debian 10 / RHEL 8 / Ubuntu 18.10 and later) and Windows x86_64, plus linux/bootstrap.py for each server. Output:
#   ~/.cache/somtum-dist/launcher/somtum-linux-rs-{x86_64,aarch64}, somtum-linux-bootstrap, somtum-launcher-rs.exe
#   ~/.cache/somtum-dist/launcher-dev/  (the same, Somtum Launcher Dev for blueskychan.dev)
# Needs: rustup targets x86_64/aarch64-unknown-linux-gnu and x86_64-pc-windows-gnu, cargo-zigbuild, zig 0.13 in
# ~/.local/zig, and mingw-w64 (linker and windres) for Windows.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export PATH="$HOME/.local/zig/zig-linux-x86_64-0.13.0:$HOME/.cargo/bin:$PATH"
dist="$HOME/.cache/somtum-dist"
cd "$here"
cargo test --release --quiet
cargo clippy --release --quiet -- -D warnings
cargo clippy --release --quiet --target x86_64-pc-windows-gnu -- -D warnings
for server in somtum dev; do
  if [ "$server" = dev ]; then out="$dist/launcher-dev"; feat=(--features dev); else out="$dist/launcher"; feat=(); fi
  mkdir -p "$out"
  for arch in x86_64 aarch64; do
    cargo zigbuild --release --quiet --target "$arch-unknown-linux-gnu.2.28" --target-dir "target/$server" "${feat[@]}"
    install -m 755 "target/$server/$arch-unknown-linux-gnu/release/somtum" "$out/somtum-linux-rs-$arch"
  done
  # Windows: linked by MinGW-w64 (x86_64-w64-mingw32-gcc; its windres puts the icon and manifest in the exe).
  cargo build --release --quiet --target x86_64-pc-windows-gnu --target-dir "target/$server" "${feat[@]}"
  install -m 644 "target/$server/x86_64-pc-windows-gnu/release/somtum.exe" "$out/somtum-launcher-rs.exe"
  sed "s/^SERVER = 'somtum'$/SERVER = '$server'/" "$here/../linux/bootstrap.py" > "$out/somtum-linux-bootstrap"
  grep -q "^SERVER = '$server'$" "$out/somtum-linux-bootstrap"
  chmod 755 "$out/somtum-linux-bootstrap"
  echo "$server: $("$out/somtum-linux-rs-x86_64" --version)"
done

#!/usr/bin/env bash
# Builds the Rust launcher for Linux on somtum-build: somtum.fun and Dev, x86_64 and aarch64, against glibc 2.28
# (Debian 10 / RHEL 8 / Ubuntu 18.10 and later), plus linux/bootstrap.py for each server. Output:
#   ~/.cache/somtum-dist/launcher/somtum-linux-rs-{x86_64,aarch64}, somtum-linux-bootstrap
#   ~/.cache/somtum-dist/launcher-dev/  (the same, Somtum Launcher Dev for blueskychan.dev)
# Needs: rustup targets x86_64/aarch64-unknown-linux-gnu, cargo-zigbuild, zig 0.13 in ~/.local/zig.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export PATH="$HOME/.local/zig/zig-linux-x86_64-0.13.0:$HOME/.cargo/bin:$PATH"
dist="$HOME/.cache/somtum-dist"
cd "$here"
cargo test --release --quiet
cargo clippy --release --quiet -- -D warnings
for server in somtum dev; do
  if [ "$server" = dev ]; then out="$dist/launcher-dev"; feat=(--features dev); else out="$dist/launcher"; feat=(); fi
  mkdir -p "$out"
  for arch in x86_64 aarch64; do
    cargo zigbuild --release --quiet --target "$arch-unknown-linux-gnu.2.28" --target-dir "target/$server" "${feat[@]}"
    install -m 755 "target/$server/$arch-unknown-linux-gnu/release/somtum" "$out/somtum-linux-rs-$arch"
  done
  sed "s/^SERVER = 'somtum'$/SERVER = '$server'/" "$here/../linux/bootstrap.py" > "$out/somtum-linux-bootstrap"
  grep -q "^SERVER = '$server'$" "$out/somtum-linux-bootstrap"
  chmod 755 "$out/somtum-linux-bootstrap"
  echo "$server: $("$out/somtum-linux-rs-x86_64" --version)"
done

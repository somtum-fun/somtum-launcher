#!/bin/sh
# Somtum Launcher for Linux, installed in one go (no root, no Python):
#   curl -fsSL https://dl.somtum.fun/launcher/install.sh | sh
# Downloads the launcher for this computer (x86_64 or aarch64) from the file host's manifest.json,
# checks it, then runs its own "install": ~/.local/bin/<name>, and the launcher and TumThai in the app menu.
# The dev copy (dl.blueskychan.dev) is this file with HOST changed.
#
# somtum.fun is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.
set -eu

HOST=dl.somtum.fun

case "$(uname -m)" in
	x86_64 | amd64) KEY=linux_x86_64 ;;
	aarch64 | arm64) KEY=linux_aarch64 ;;
	*)
		echo "The launcher isn't made for $(uname -m) computers yet. Ask on our Discord."
		exit 1
		;;
esac

if command -v curl >/dev/null 2>&1; then
	fetch() { curl -fsSL -A SomtumLauncher-Install/1 "$1"; }
	fetch_to() { curl -fL --progress-bar -A SomtumLauncher-Install/1 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
	fetch() { wget -qO- -U SomtumLauncher-Install/1 "$1"; }
	fetch_to() { wget -q --show-progress -U SomtumLauncher-Install/1 -O "$2" "$1"; }
else
	echo "This needs curl or wget. Install one of them and run it again."
	exit 1
fi

# SOMTUM_MANIFEST_URL points it elsewhere, for testing.
manifest=$(fetch "${SOMTUM_MANIFEST_URL:-https://$HOST/manifest.json}") || {
	echo "Can't reach $HOST. Check your connection and try again."
	exit 1
}

# The "self" section's entry for this computer (the manifest is written one key per line).
entry=$(printf '%s\n' "$manifest" | awk -v key="\"$KEY\":" '
	/"self": *\{/ { self = 1 }
	self && index($0, key) { found = 1; next }
	found && /"(version|url|sha256)":/ {
		name = $0; sub(/^[^"]*"/, "", name); sub(/".*/, "", name)
		value = $0; sub(/^[^:]*: *"/, "", value); sub(/".*/, "", value)
		print name, value
	}
	found && /}/ { exit }')
url=$(printf '%s\n' "$entry" | awk '$1 == "url" { print $2 }')
sha=$(printf '%s\n' "$entry" | awk '$1 == "sha256" { print $2 }')
version=$(printf '%s\n' "$entry" | awk '$1 == "version" { print $2 }')
if [ -z "$url" ]; then
	echo "The launcher isn't available for this computer right now. Please try again later."
	exit 1
fi

tmp=$(mktemp "${TMPDIR:-/tmp}/somtum-launcher.XXXXXX")
trap 'rm -f "$tmp"' EXIT INT TERM

echo "Downloading Somtum Launcher $version..."
fetch_to "$url" "$tmp" || {
	echo "The download failed. Check your connection and try again."
	exit 1
}

if [ -n "$sha" ]; then
	if command -v sha256sum >/dev/null 2>&1; then
		got=$(sha256sum "$tmp" | awk '{ print $1 }')
	elif command -v shasum >/dev/null 2>&1; then
		got=$(shasum -a 256 "$tmp" | awk '{ print $1 }')
	else
		got=$sha
	fi
	if [ "$got" != "$sha" ]; then
		echo "The download was damaged on the way. Please try again."
		exit 1
	fi
fi

chmod 755 "$tmp"
"$tmp" install

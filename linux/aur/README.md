# AUR packaging

Two PKGBUILDs:

- [`somtum-launcher-bin/`](somtum-launcher-bin/) — installs the prebuilt binary from the GitHub
  release; fast. One source array per architecture (`x86_64`, `aarch64`); the desktop files, icons
  and metainfo come from the same release.
- [`somtum-launcher/`](somtum-launcher/) — builds from the source tarball with the `packaged`
  cargo feature. Needs `rust`/`cargo` at build time.

Both publish as `somtum-launcher` from the player's point of view (one provides/conflicts with the
other). The `validpgpkeys=()` arrays are placeholders until the owner's OpenPGP key is published —
add it there and the fingerprint will be checked at build time.

## Testing

```sh
# Lint the files (Arch container):
podman run --rm -v $(pwd)/somtum-launcher-bin:/pkg:ro -w /pkg \
    docker.io/library/archlinux:latest bash -c \
    'pacman -Sy --noconfirm namcap && namcap PKGBUILD'

# A real build needs the release assets; use `--nodeps --skippgpcheck --skipchecksums` first.
```

## Publishing to AUR

1. `updpkgsums` inside each directory to fill `sha256sums`.
2. `makepkg --printsrcinfo > .SRCINFO`.
3. `git clone ssh://aur@aur.archlinux.org/somtum-launcher-bin.git aur-bin && cp -a somtum-launcher-bin/{PKGBUILD,.SRCINFO} aur-bin/ && cd aur-bin && git commit -am "2.3.13" && git push`.
4. Same for `somtum-launcher`.

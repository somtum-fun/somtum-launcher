# linux/packaging

Files distributions install for the `packaged` build of the launcher.

- `fun.somtum.Launcher.desktop`, `fun.somtum.TumThai.desktop` → `/usr/share/applications/`
- `fun.somtum.Launcher.metainfo.xml` → `/usr/share/metainfo/`
- icons under `../assets/*.png` → `/usr/share/icons/hicolor/<size>x<size>/apps/`

The `packaged` cargo feature stops the launcher from writing any of these itself. Build with
`cargo build --release --features packaged` and let the distribution install the files above.

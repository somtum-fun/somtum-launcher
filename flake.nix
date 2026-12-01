{
  description = "Somtum Launcher — plays somtum.fun's clients (TumThai, osu!(stable), 2008-2015 legacy)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils, ... }:
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = import nixpkgs { inherit system; };

        version = "2.3.13";

        # The launcher itself, built with the `packaged` feature so it never writes to ~/.local/bin
        # or ~/.local/share/applications; the Nix module below installs the desktop entries.
        unwrapped = pkgs.rustPlatform.buildRustPackage {
          pname = "somtum-launcher-unwrapped";
          inherit version;
          src = pkgs.lib.cleanSourceWith {
            src = ./.;
            filter = path: _: let p = toString path; in !(
              pkgs.lib.hasSuffix "/target" p ||
              pkgs.lib.hasInfix "/Somtum.Launcher/" p
            );
          };
          sourceRoot = "source/rust";
          cargoLock.lockFile = ./rust/Cargo.lock;
          buildFeatures = [ "packaged" ];
          doCheck = false;

          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [ ];

          postInstall = ''
            install -Dm644 ../linux/packaging/fun.somtum.Launcher.desktop \
              $out/share/applications/fun.somtum.Launcher.desktop
            install -Dm644 ../linux/packaging/fun.somtum.TumThai.desktop \
              $out/share/applications/fun.somtum.TumThai.desktop
            install -Dm644 ../linux/packaging/fun.somtum.Launcher.metainfo.xml \
              $out/share/metainfo/fun.somtum.Launcher.metainfo.xml
            for size in 48 128 256; do
              install -Dm644 ../linux/assets/somtum-launcher-$size.png \
                $out/share/icons/hicolor/''${size}x''${size}/apps/somtum-launcher.png
              install -Dm644 ../linux/assets/tumthai-$size.png \
                $out/share/icons/hicolor/''${size}x''${size}/apps/tumthai.png
            done
          '';

          meta = with pkgs.lib; {
            description = "Plays somtum.fun's clients (TumThai, osu!(stable), 2008-2015 legacy)";
            homepage = "https://github.com/somtum-fun/somtum-launcher";
            license = licenses.mit;
            platforms = [ "x86_64-linux" "aarch64-linux" ];
            mainProgram = "somtum";
          };
        };

        # The launcher downloads its own Wine (NelloKudo WineBuilder's wow64 wine-osu) at runtime
        # and opens a GUI. On NixOS the dynamic linker finds no system libraries, so we wrap the
        # whole thing in an FHS env with the GL/Vulkan/audio/X11/Wayland/font libraries that Wine,
        # TumThai (AppImage) and the launcher's tiny-skia window all need. nix-gaming's wine-osu is
        # the usual NixOS alternative; see docs/.
        wrapped = pkgs.buildFHSEnv {
          name = "somtum";
          targetPkgs = p: with p; [
            # The launcher itself (with the desktop files and icons)
            unwrapped

            # TumThai (AppImage) needs these too.
            fuse

            # Wine / osu!
            gnutls
            mpg123
            openal
            v4l-utils
            alsa-lib
            pulseaudio
            pipewire
            libpulseaudio
            gst_all_1.gst-plugins-base
            gst_all_1.gstreamer

            # GL/Vulkan
            libGL
            libGLU
            libglvnd
            vulkan-loader
            vulkan-tools

            # X11 / Wayland
            libxkbcommon
            wayland
            libx11
            libxcomposite
            libxcursor
            libxext
            libxi
            libxrandr
            libxrender
            libxfixes
            libxxf86vm
            libxscrnsaver

            # Fonts (corefonts is unfree; the launcher's own Wine setup installs Tahoma into
            # the prefix via winetricks, so free replacements here are enough for the FHS env).
            fontconfig
            freetype
            cairo
            dejavu_fonts
            liberation_ttf
            noto-fonts
            noto-fonts-cjk-sans

            # Runtime toolchain Wine's prefix setup reaches for
            gnused
            gnutar
            xz
            which
            curl
            cabextract
            icoutils
            # Somtum's Wine installs .NET/fonts/DXVK through winetricks (ported from osu-winello).
            winetricks

            # Desktop integration (menu, xdg-open for in-game links)
            xdg-utils
            zenity
            glib
            gtk3

            # Core
            glibc
            gcc-unwrapped.lib
            zlib
            openssl
          ];
          runScript = "somtum";
          meta = unwrapped.meta;
          extraInstallCommands = ''
            # Share the unwrapped package's desktop files and icons so GNOME/KDE see them.
            mkdir -p $out/share
            for d in applications metainfo icons; do
              if [ -d ${unwrapped}/share/$d ]; then
                cp -r ${unwrapped}/share/$d $out/share/
              fi
            done
          '';
        };

      in {
        packages = {
          default = wrapped;
          somtum = wrapped;
          somtum-unwrapped = unwrapped;
        };

        apps.default = {
          type = "app";
          program = "${wrapped}/bin/somtum";
        };

        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            rustc
            cargo
            clippy
            rustfmt
            pkg-config
          ];
          # Native build: no FHS sandbox, library paths come from nix.
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
            libGL
            libxkbcommon
            wayland
            libx11
            fontconfig
            freetype
          ]);
        };
      });
}

{
  description = "Development environment for the Stechuhr app (Flutter + Rust)";

  inputs = {
    # nixos-26.05 has flutter332 = 3.32.8, the version pinned in pubspec.yaml.
    # Keep the two in step: when pubspec.yaml moves to another Flutter version,
    # pick the matching `flutterNNN` below (and a nixpkgs that has it).
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

    # Rust toolchains with exactly the targets we ask for (Android needs some).
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      mkPkgs =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
          config = {
            # The Android SDK/NDK are unfree. Only the android shell uses them;
            # entering it means accepting their licenses.
            allowUnfree = true;
            android_sdk.accept_license = true;
          };
        };

      # The version of flutter_rust_bridge_codegen the project is built with
      # (the `flutter_rust_bridge` crate and Dart package are pinned to it).
      # nixpkgs ships a different one, so it is installed once, on first use,
      # into .dev/cargo (see `codegen` below).
      frbVersion = "2.11.1";

      mkShell =
        {
          pkgs,
          withAndroid,
        }:
        let
          inherit (pkgs) lib;

          androidTargets = [
            "aarch64-linux-android"
            "armv7-linux-androideabi"
            "x86_64-linux-android"
            "i686-linux-android"
          ];

          rust = pkgs.rust-bin.stable.latest.default.override {
            extensions = [
              "rust-src"
              "rust-analyzer"
            ];
            targets = lib.optionals withAndroid androidTargets;
          };

          # cargokit (the glue that builds the Rust library for Flutter) insists
          # on calling `rustup`, and toolchains installed by rustup do not run
          # on NixOS. This stands in for the three things it asks of rustup and
          # answers them from the toolchain above.
          #
          # Note: a real rustup in ~/.cargo/bin takes precedence over this one
          # (cargokit looks there first). That is fine on a non-NixOS system.
          rustupShim = pkgs.writeShellScriptBin "rustup" ''
            set -eu
            export PATH=${rust}/bin:$PATH
            host=$(rustc -vV | sed -n 's/^host: //p')
            sysroot=$(rustc --print sysroot)
            case "''${1:-} ''${2:-}" in
              "toolchain list")
                echo "stable-$host (default)"
                ;;
              "target list")
                # rustup target list --toolchain <name> --installed
                for lib in "$sysroot"/lib/rustlib/*/lib; do
                  [ -d "$lib" ] && basename "$(dirname "$lib")"
                done
                ;;
              "run "*)
                # rustup run <toolchain> <command> ...
                shift 2
                exec "$@"
                ;;
              *)
                echo "rustup (Nix shim): 'rustup $*' is not supported." >&2
                echo "The Rust toolchain comes from the Nix dev shell; targets are listed in flake.nix." >&2
                exit 1
                ;;
            esac
          '';

          # flutter_rust_bridge_codegen in exactly the project's version, built
          # on first use with the shell's own toolchain.
          codegen = pkgs.writeShellScriptBin "flutter_rust_bridge_codegen" ''
            set -eu
            export PATH=${rust}/bin:${pkgs.pkg-config}/bin:$PATH
            root="''${CARGO_INSTALL_ROOT:-$HOME/.cargo}"
            bin="$root/bin/flutter_rust_bridge_codegen"
            if [ ! -x "$bin" ] || [ "$("$bin" --version)" != "flutter_rust_bridge_codegen ${frbVersion}" ]; then
              echo "Building flutter_rust_bridge_codegen ${frbVersion} (once, a few minutes)..." >&2
              cargo install flutter_rust_bridge_codegen --version ${frbVersion} --locked --root "$root" >&2
            fi
            exec "$bin" "$@"
          '';

          androidSdk =
            (pkgs.androidenv.composeAndroidPackages {
              # What Flutter 3.32.8 and the Android Gradle plugin 8.7.3 of this
              # project ask for (flutter.compileSdkVersion / flutter.ndkVersion).
              platformVersions = [ "35" ];
              buildToolsVersions = [
                "34.0.0"
                "35.0.0"
              ];
              includeNDK = true;
              ndkVersions = [ "26.3.11579264" ];
              includeEmulator = false;
              includeSystemImages = false;
            }).androidsdk;
          sdkRoot = "${androidSdk}/libexec/android-sdk";
        in
        pkgs.mkShell {
          packages = [
            pkgs.flutter332
            rust
            rustupShim
            codegen
            pkgs.pkg-config
            pkgs.openssl # to build flutter_rust_bridge_codegen
            pkgs.git
            # scripts/build_linux.sh
            pkgs.dpkg
            pkgs.gnutar
            pkgs.gzip
            # scripts/test_integration.sh, and the file dialogs / links of the app
            pkgs.xvfb-run
            pkgs.zenity
            pkgs.xdg-utils
          ]
          ++ lib.optionals withAndroid [
            pkgs.jdk17
            androidSdk
          ];

          env = lib.optionalAttrs withAndroid {
            ANDROID_HOME = sdkRoot;
            ANDROID_SDK_ROOT = sdkRoot;
            JAVA_HOME = pkgs.jdk17.home;
            # The aapt2 that Gradle downloads cannot run on NixOS; use the SDK's.
            GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${sdkRoot}/build-tools/35.0.0/aapt2";
          };

          shellHook = ''
            root=$(git rev-parse --show-toplevel 2>/dev/null || pwd)
            # Tools installed by `cargo install` stay inside the project.
            export CARGO_INSTALL_ROOT="$root/.dev/cargo"
            mkdir -p "$CARGO_INSTALL_ROOT"

            # Programs from Nix do not find the graphics drivers of a non-NixOS
            # system ("No GL implementation is available"). There, fall back to
            # Mesa's software renderer, which works everywhere. For the GPU use
            # nixGL, see README.md. NixOS has /run/opengl-driver and needs nothing.
            if [ ! -d /run/opengl-driver ] && [ -z "''${STECHUHR_NO_SOFTWARE_GL:-}" ]; then
              export LD_LIBRARY_PATH="${pkgs.libglvnd}/lib:${pkgs.mesa}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
              export __EGL_VENDOR_LIBRARY_FILENAMES="${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json"
              export LIBGL_DRIVERS_PATH="${pkgs.mesa}/lib/dri"
              export LIBGL_ALWAYS_SOFTWARE=1
            fi

            echo "Stechuhr dev shell${lib.optionalString withAndroid " (with Android)"}: $(rustc --version)"
          '';
        };
    in
    {
      devShells = forAllSystems (
        system:
        let
          pkgs = mkPkgs system;
        in
        {
          # Linux development: Flutter, Rust, all tests, Linux builds.
          default = mkShell {
            inherit pkgs;
            withAndroid = false;
          };
        }
        # Flutter's Android tooling is only packaged for x86_64.
        // nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
          # The same plus JDK, Android SDK and NDK, for Android builds.
          android = mkShell {
            inherit pkgs;
            withAndroid = true;
          };
        }
      );
    };
}

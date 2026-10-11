# Simple Stechuhr App

A simple app to record working times, like a good old-fashioned Stechuhr (time clock).
Punch in, punch out, see how much you worked per day and week, and compare it with
your target. Flutter for the UI, Rust for everything else (storage, time accounting,
CSV, sync decisions), connected with
[flutter_rust_bridge](https://github.com/fzyzcjy/flutter_rust_bridge).

The project started as a first trial of Flutter with a Rust backend. The scope is meant to
stay small.

**Target platforms:** Linux (for development and desktop use) and Android (for actual use).

## Features

- [x] Punch in / punch out with two buttons. Only the one that makes sense is active, also
      after restarting the app.
- [x] Times are aggregated per day. A stretch that crosses midnight (for example 23:00 to
      02:00) is split between the two days. Days are cut at local midnight.
- [x] **Day view:** all stretches of a day with start, stop and duration, the pause to
      subtract, the target, the recorded time as hours and minutes and as decimal hours, and
      the difference to the target.
- [x] **Week view:** the same values for every day of a week (Monday to Sunday) plus the sums.
- [x] Pause and target can be set per day.
- [x] **Daily target schedule:** a default target per weekday, valid from a chosen date on, so
      a new contract does not change past days (default: 7h 24m Monday to Friday).
- [x] Wrong or forgotten punches can be corrected, deleted, or added by hand. Overlaps are
      rejected.
- [x] **CSV export** (two files: the times, and the days with statistics for spreadsheets) and
      **CSV import** (times; pauses and targets in bulk), see [CSV files](#csv-files).
- [ ] Google Drive sync between devices. *Prepared: the code is written and tested against
      fakes, but it needs a Google Cloud project and a test on real devices before it works,
      see [TODO.md](TODO.md#1-finish-google-drive-sync).*
- [ ] Assign stretches to projects and see a view per project, see [TODO.md](TODO.md).

## Setup

> Prefer not to install anything by hand? The [Nix dev shell](#development-environment-nix)
> provides everything below, for Linux and Android.

### Everything

- [Flutter](https://docs.flutter.dev/get-started/install) **3.32.8**. This version is pinned
  in `pubspec.yaml` (`environment: flutter:`), and CI and the releases use exactly it. Another
  version makes `flutter pub get` complain; to upgrade, change the pin and run the tests.
- [Rust](https://rustup.rs) (stable). The Rust library is built automatically by Flutter.
- Only to *change* the Rust API (not needed to build or run):
  `cargo install flutter_rust_bridge_codegen --version 2.11.1 --locked`

### Linux

```bash
scripts/install_linux_deps.sh   # clang, cmake, ninja, GTK, xvfb, zenity (Debian/Ubuntu)
flutter run -d linux
```

- `zenity` is used by the file dialogs for the CSV export and import.
- If the build stops with `'type_traits' file not found`, clang picked a GCC version whose
  C++ headers are missing: `sudo apt install libstdc++-14-dev` (the script does this).
- The data is one SQLite file, `~/.local/share/<application id>/stechuhr.sqlite`.

### Android

1. Install Android Studio (or just the command line tools), an SDK and the NDK, and accept the
   licenses: `flutter doctor --android-licenses`. `flutter doctor` must show no problem for
   the Android toolchain.
2. Enable developer mode and USB debugging on the phone (or start an emulator).
3. `flutter run -d <device>` (see `flutter devices`).

The Rust library is cross compiled for the phone automatically; `rustup` has to be installed
for that. The data is stored in the app's private storage.

### Google Drive sync

Sync keeps the same data on several devices (for example phone and laptop). The data is
saved as **one readable JSON file** (`stechuhr.json`) in the app's hidden folder of your
Google Drive. The app only asks for the permission to see that folder, nothing else in your
Drive.

How it decides what to do, with the data of this device and the Drive file:

| Situation                                                    | What happens                          |
| ------------------------------------------------------------ | ------------------------------------- |
| No file in Drive yet                                         | this device uploads                   |
| Same data on both sides                                      | nothing                               |
| Only this device changed since the last sync                 | upload                                |
| Only Drive changed since the last sync (e.g. another device) | this device's data is replaced        |
| Both changed (or both have data and never synced)            | **you choose** which version to keep  |

Because whole snapshots are exchanged, corrections and deletions sync correctly. Nothing is
overwritten without a decision.

**Setting it up** needs OAuth client ids from a Google Cloud project, which cannot be
included in the repository. The steps are in [TODO.md](TODO.md#1-finish-google-drive-sync).
The ids are given at build time:

```bash
# Linux
flutter run -d linux \
  --dart-define=GOOGLE_DESKTOP_CLIENT_ID=... \
  --dart-define=GOOGLE_DESKTOP_CLIENT_SECRET=...
# Android
flutter run -d <device> --dart-define=GOOGLE_WEB_CLIENT_ID=...
```

The release scripts and workflows read the same names from the environment (or from GitHub
secrets). Without them the app works fine and the sync page says that sync is not set up.

## Development environment (Nix)

`flake.nix` defines the whole toolchain, so nothing has to be installed by hand. It has two
shells:

| Shell                  | Contains                                                                       |
| ---------------------- | ------------------------------------------------------------------------------ |
| `nix develop`          | Flutter 3.32.8 (the pinned version), Rust, everything for the tests and Linux builds, `xvfb-run`, `zenity`, `dpkg` |
| `nix develop .#android`| the same plus JDK 17, Android SDK 35 and NDK 26.3.11579264 (several GB; entering it accepts the Android SDK licenses). x86_64 Linux only |

Details that are not obvious:

- Rust comes from the flake. cargokit, the glue that builds the Rust library, insists on
  calling `rustup`, and rustup toolchains do not run on NixOS, so the shell has a tiny
  `rustup` stand-in that answers the three questions cargokit asks from the Nix toolchain.
  A real rustup in `~/.cargo/bin` takes precedence over it (fine on Debian).
- `flutter_rust_bridge_codegen` is built on first use (a few minutes) in exactly the version
  the project is pinned to (2.11.1; nixpkgs has another one). It is kept in the ignored
  directory `.dev/`.
- Update the pinned inputs with `nix flake update`. The flake uses `nixos-26.05`, which has
  Flutter 3.32.8. When `pubspec.yaml` moves to another Flutter version, pick the matching
  `flutterNNN` in `flake.nix`.
- Not NixOS: programs started from Nix do not find the host's graphics drivers ("No GL
  implementation is available"). The shell then switches to Mesa's software renderer, which
  works everywhere but does not use the GPU. Set `STECHUHR_NO_SOFTWARE_GL=1` to switch that
  off, for example together with [nixGL](https://github.com/nix-community/nixGL) (not
  tried here). On NixOS nothing is changed and the GPU is used.

### In the terminal

You need [Nix](https://nixos.org/download) with flakes enabled. Enter the shell in the
repository, then use the commands from the rest of this README:

```bash
nix develop                  # or: nix develop .#android
flutter run -d linux
scripts/test_all.sh
scripts/build_linux.sh       # in the android shell also: scripts/build_android.sh
```

or run a single command without staying in the shell:
`nix develop --command scripts/test_all.sh`.

**NixOS.** Enable flakes in `configuration.nix`
(`nix.settings.experimental-features = [ "nix-command" "flakes" ];`), rebuild, and use the
commands above. Graphics drivers work without further steps.

**Debian, Ubuntu and other systems.** Install Nix, for example with the
[official installer](https://nixos.org/download) (multi-user), or from the distribution
(`sudo apt install nix-bin`). With the distribution package, add yourself to the `nix-users`
group (`sudo usermod -aG nix-users $USER`) and log in again; without that every command fails
with "Permission denied" on `/nix/var/nix/daemon-socket/socket`. Then enable flakes in
`~/.config/nix/nix.conf` (or `/etc/nix/nix.conf`):

```
experimental-features = nix-command flakes
```

and use the commands above. The first `nix develop` downloads the toolchain from the binary
cache (a few minutes, the Android shell about as long again). Nothing needs `sudo` after that,
and none of the apt packages from `scripts/install_linux_deps.sh` is needed.

**direnv.** To get the shell automatically when you enter the directory (and in editors),
install [direnv](https://direnv.net) and [nix-direnv](https://github.com/nix-community/nix-direnv),
hook direnv into your shell, and run `direnv allow` once. The repository's `.envrc` contains
`use flake`; for Android builds change it to `use flake .#android`.

### VS Code

1. Install the extensions the workspace recommends (VS Code asks, or see
   `.vscode/extensions.json`): Dart, Flutter, rust-analyzer and *direnv*.
2. Set up direnv as above and run `direnv allow` in the repository. The direnv extension then
   loads the Nix shell into the editor, so the Dart/Flutter extension finds `flutter`, and
   rust-analyzer finds `cargo`; restart the extensions when it asks to.
3. The workspace settings (`.vscode/settings.json`) already point rust-analyzer at
   `rust/Cargo.toml`, since the crate is not in the repository root, and hide the generated
   code from search.

Without direnv you can start the editor from inside the shell: `nix develop --command code .`

### Containers (Podman or Docker)

The same shells run in a container, which is handy to build or test without installing Nix on
the host. Use the official `nixos/nix` image with the repository mounted and a volume for
`/nix`, so that the toolchain is downloaded only once:

```bash
podman run --rm -it \
  -v "$PWD":/work:Z -w /work \
  -v stechuhr-nix:/nix \
  -e NIX_CONFIG=$'experimental-features = nix-command flakes\nsandbox = false' \
  docker.io/nixos/nix:latest \
  nix develop --command scripts/test_all.sh
```

- `docker` works the same way; drop the `:Z` (SELinux label) there. With Docker the files
  created in the repository (`build/`, `dist/`) belong to root; rootless Podman avoids that.
- Without a display the integration tests use `xvfb-run` automatically.
- Replace the last line for other jobs: `nix develop .#android --command scripts/build_android.sh`,
  or just `nix develop` for an interactive shell. Release artifacts end up in `dist/`.
- Running the app window from a container needs the host's display passed through; use the
  tests and builds in containers, and run the app on the host.

**Dev container for VS Code.** `.devcontainer/devcontainer.json` is an example: an Ubuntu
container with Nix installed in it, direnv and the recommended extensions. With the *Dev
Containers* extension use *Reopen in Container*; for Podman set the extension's
*Docker Path* setting to `podman`. The first start installs Nix and downloads the toolchain.

> **What has been tested.** On an Ubuntu 24.04 machine with Nix 2.18 from `apt`, both shells
> build. With the host environment removed (`nix develop --ignore-environment`) these ran inside
> the default shell: all Rust tests, `flutter analyze` and the Flutter tests, the integration
> tests under `xvfb-run` without a display, the Linux release build (the app starts), and in the
> android shell the apk and aab build, also signed with a keystore. **Not tested:** NixOS itself,
> nixGL, direnv and VS Code (including the dev container), and everything with Podman or Docker;
> those instructions are written from the documentation of the tools. How to try them, step
> by step: [TODO.md](TODO.md#3-try-the-nix-environment-where-it-was-not-tested). If a step
> does not work for you, please open an issue.

## CSV files

*Settings drawer → Export CSV / Import CSV.* Export asks twice where to save:

- **`stechuhr-times-<date>.csv`**: one row per stretch, exactly what the import reads.
  A stretch that is still running has an empty `stop`.
  ```csv
  start,stop
  2026-10-08T08:00:00+02:00,2026-10-08T12:00:00+02:00
  2026-10-08T13:00:00+02:00,
  ```
- **`stechuhr-days-<date>.csv`**: one row per day with the statistics, for spreadsheets
  (Excel, LibreOffice, Google Sheets). `target` is the value the difference is calculated from.
  This file cannot be imported.
  ```csv
  date,weekday,pause,target,recorded,recorded_decimal,difference_to_target
  2026-10-08,Thu,00:30,07:24,09:00,9.00,+01:36
  ```

Import recognises two kinds of files by their header and shows a **preview** before anything
changes. If *any* row is malformed (or, for times, the result would overlap), **nothing is
imported** and every faulty row is listed with its line number. Commas and semicolons both work.

- **Times** (`start,stop`): every day that appears in the file is **replaced as a whole**: the
  stretches of that day in the app are deleted and the ones from the file are put in. A
  stretch belongs to the day it starts on. Days that are not in the file are not touched.
- **Pauses and targets** (`date,pause,target`): sets the pause and/or the target of single
  days, for example many at once. Dates as `YYYY-MM-DD`, durations as `HH:MM`. An empty cell
  keeps the current value. A target equal to the weekday's default removes a manual target.
  ```csv
  date,pause,target
  2026-10-05,00:30,07:24
  2026-10-06,00:45,
  2026-10-07,,06:00
  ```

The same help is shown in the app before you choose a file.

## Tests

```bash
scripts/test_all.sh                    # everything, as CI runs it
scripts/test_all.sh --no-integration   # without the integration tests
scripts/test_rust.sh                   # the Rust backend
scripts/test_flutter.sh                # flutter analyze + unit and widget tests
scripts/test_integration.sh            # real Rust library inside the Linux app (opens a window;
                                       # uses a virtual display if there is none)
```

- Rust unit tests cover storage, time accounting (midnight splits, daylight saving, pauses),
  editing, the CSV formats and the sync decisions.
- Flutter tests use an in-memory fake of the Rust API (`test/fake_rust_api.dart`), a fake of
  the file dialogs and a fake Google Drive, so they need no Google account.
- Integration tests run the real library, against a temporary database.

## Releases

Pushing a tag `vX.Y.Z` (it must match `version:` in `pubspec.yaml`, which the workflow checks)
runs all tests, builds the installers and publishes them as a GitHub release:

| File                                | What it is                                           |
| ----------------------------------- | ---------------------------------------------------- |
| `stechuhr-X.Y.Z-linux-x64.tar.gz`   | portable: unpack and run `stechuhr/stechuhr`         |
| `stechuhr_X.Y.Z_amd64.deb`          | Debian/Ubuntu package (`sudo apt install ./….deb`)   |
| `stechuhr-X.Y.Z-android.apk`        | install directly on a phone                          |
| `stechuhr-X.Y.Z-android.aab`        | for the Play Store                                   |

The same artifacts can be built locally: `scripts/build_linux.sh` and
`scripts/build_android.sh` write to `dist/`.

CI is in `.github/workflows/`: `test.yml` runs all tests for every pull request, and
`release.yml` builds the release. They only call the scripts above. Optional **GitHub
secrets** for releases: `GOOGLE_WEB_CLIENT_ID`, `GOOGLE_DESKTOP_CLIENT_ID`,
`GOOGLE_DESKTOP_CLIENT_SECRET` (Drive sync), and `ANDROID_KEYSTORE_BASE64`,
`ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD` (release signing;
without them the Android build is signed with the debug key).

## Changing the Rust API

After changing a `pub fn` or a public struct in `rust/src/api/`, regenerate the Dart side
and commit the generated files:

```bash
flutter_rust_bridge_codegen generate
```

Only `rust/src/api/` is visible to Dart; everything else in `rust/src/` is internal.

## Repository structure

```
.
├── README.md, TODO.md, LICENSE
├── pubspec.yaml                     Flutter dependencies and the pinned Flutter version
├── flutter_rust_bridge.yaml         code generator settings
├── flake.nix, flake.lock            Nix dev shells (default, android), see above
├── .envrc, .vscode/, .devcontainer/ direnv, VS Code settings, example dev container
├── .github/workflows/               test.yml (pull requests), release.yml (version tags)
├── scripts/                         test_*.sh, build_*.sh, install_linux_deps.sh
├── rust/src/
│   ├── api/                         what Dart can call (the only part the generator reads)
│   ├── db.rs                        SQLite schema, punches
│   ├── aggregate.rs                 pure time accounting: intervals, midnight split, totals
│   ├── report.rs                    day and week reports, pauses, targets, schedule
│   ├── edit.rs                      correct, delete and add stretches
│   ├── csv_io.rs                    CSV export and import
│   └── sync.rs                      snapshot, content hash, push/pull/conflict decision
├── lib/
│   ├── main.dart
│   ├── pages/                       overview (home), day, week, schedule, sync, CSV actions
│   ├── widgets/                     clock, buttons, time log, day summary, edit dialog
│   ├── sync/                        sync service, Google Drive backend, per-platform accounts
│   ├── services/                    file dialogs for the CSV files
│   ├── util/
│   └── src/rust/                    generated bridge code (do not edit)
├── test/                            unit and widget tests, fakes
├── integration_test/                tests with the real Rust library
├── android/, linux/                 platform projects
└── rust_builder/                    glue that builds the Rust library with Flutter
```

## License

[EUPL-1.2](LICENSE)

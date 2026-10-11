# TODO

Step-by-step manuals for what is left. Work through the numbered steps in order and tick the
boxes. Section 1 finishes the Google Drive sync, section 2 checks the release pipeline for the
first time, section 3 tries the parts of the Nix development environment that could not be
tested, section 4 is a feature that is not started.

## 1. Finish Google Drive sync

### What is already done

- The **decision logic** and the data format, in Rust (`rust/src/sync.rs`): a readable JSON
  snapshot of all data, a content hash, and the push / pull / conflict decision from the hashes
  of this device, the Drive file and the last sync. Fully unit tested, including two simulated
  devices.
- The **sync run** (`lib/sync/sync_service.dart`): download the file, ask Rust what to do, upload
  or replace the local data, remember the result. Tested with Rust (integration test) and with
  fakes.
- The **Drive part** (`lib/sync/drive_backend.dart`): one file `stechuhr.json` in the hidden
  `appDataFolder`. Tested against a fake of the Drive REST API using the real `googleapis`
  client, so the request shapes are checked.
- The **settings page** (drawer → Google Drive Sync): sign in / out, sync now, last result, and
  the conflict dialog. Widget tested.
- The **sign-in code** for both platforms: Android with `google_sign_in`
  (`lib/sync/android_account.dart`), Linux with the browser-based installed-app flow
  (`lib/sync/desktop_account.dart`). It compiles against the real packages but **has never run**:
  it needs credentials.
- Android has the `INTERNET` permission in the main manifest, which release builds need.

### What is missing

Only things that cannot be done without your Google account: the Google Cloud project with its
OAuth clients, putting the ids into the builds, and trying it on real devices. The steps below
include what to do if a try fails.

### Step 1: choose the final application id (do this first)

The project still uses the template id `com.example.stechuhr`. Google ties the Android OAuth
client to the id, and the id decides where the data lives, so change it **before** creating the
clients and before you rely on the app. Pick something you own, for example
`io.github.<your-github-name>.stechuhr`.

- [ ] `android/app/build.gradle.kts`: change `namespace` and `applicationId`.
- [ ] Move `android/app/src/main/kotlin/com/example/stechuhr/MainActivity.kt` to the matching
      directory (`.../kotlin/io/github/<name>/stechuhr/`) and change its `package` line.
- [ ] `linux/CMakeLists.txt`: change `APPLICATION_ID`.
- [ ] Linux keeps its data in `~/.local/share/<application id>/`. If you already have data,
      export the times and days with *Export CSV* (or move the directory) before the first run
      with the new id, then import the times again.
- [ ] Run `scripts/test_all.sh`.

### Step 2: create the Google Cloud project

1. Open <https://console.cloud.google.com/> and create a project, for example "Stechuhr".
2. *APIs & Services → Library*: search for **Google Drive API** and **Enable** it.
3. *APIs & Services → OAuth consent screen* (called *Google Auth Platform* in the newer
   console):
   - User type **External**, app name "Stechuhr", your e-mail as support and developer contact.
   - Scopes: add `https://www.googleapis.com/auth/drive.appdata` ("See, create, and delete its
     own configuration data in your Google Drive"). This is the only scope the app asks for. It
     should be listed as a non-sensitive scope; check the label in the console.
   - Test users: add every Google account that will use the app.
   - **Publishing status:** while it says *Testing*, sign-ins expire after 7 days and you have to
     sign in again every week. Press **Publish app** to move it to *In production*. For a
     non-sensitive scope this needs no Google review; users may see a short "unverified app"
     notice at the first sign-in.

### Step 3: create the three OAuth clients

*APIs & Services → Credentials → Create credentials → OAuth client ID.* Android and Linux need
different kinds of clients, and Android needs two (this is how `google_sign_in` 7 works).

**a) Web application** (needed by the Android app, only its id is used)

- [ ] Application type *Web application*, name "Stechuhr web". No redirect URIs are needed.
- [ ] Copy the **Client ID** → this is `GOOGLE_WEB_CLIENT_ID`.

**b) Android** (one per signing key)

- [ ] Application type *Android*, package name = your application id from step 1.
- [ ] SHA-1 of the **debug key** (used by `flutter run` and the debug-signed release builds):
      ```bash
      keytool -list -v -keystore ~/.android/debug.keystore \
        -alias androiddebugkey -storepass android -keypass android | grep SHA1
      ```
- [ ] Create a **release key** once and keep it safe. Back it up: an app signed with a
      different key cannot be updated in place, and a changed key also breaks Google sign-in
      until its SHA-1 is registered:
      ```bash
      keytool -genkeypair -v -keystore stechuhr-release.jks -alias stechuhr \
        -keyalg RSA -keysize 2048 -validity 10000
      keytool -list -v -keystore stechuhr-release.jks -alias stechuhr | grep SHA1
      ```
- [ ] Create **one Android client per SHA-1** (debug and release). If you later publish through
      the Play Store with *Play App Signing*, add a client with the SHA-1 shown in the Play
      Console under *App integrity* as well.
- [ ] Nothing from these clients goes into the app; Google matches them by package name and
      signature.

**c) Desktop app** (Linux)

- [ ] Application type *Desktop app*, name "Stechuhr desktop".
- [ ] Copy the **Client ID** → `GOOGLE_DESKTOP_CLIENT_ID` and the **Client secret** →
      `GOOGLE_DESKTOP_CLIENT_SECRET`. Google documents that the secret of an installed-app client
      is not confidential, but do not commit it anyway; it is passed at build time.

### Step 4: build with the ids

- [ ] Linux: `flutter run -d linux --dart-define=GOOGLE_DESKTOP_CLIENT_ID=… --dart-define=GOOGLE_DESKTOP_CLIENT_SECRET=…`
- [ ] Android: `flutter run -d <device> --dart-define=GOOGLE_WEB_CLIENT_ID=…`
- [ ] Optional: keep the values in a file outside the repository and
      `export` them before running `scripts/build_*.sh`, which pass them on.

Without the ids the app builds and runs; the sync page says what is missing.

### Step 5: try it on Linux

- [ ] Drawer → *Google Drive Sync* → **Sign in**. The browser opens Google's consent page; it
      should say that the app wants to "see, create and delete its own configuration data in your
      Google Drive". After you agree, the page shows "Signed in".
- [ ] **Sync now** → "Uploaded N times to Google Drive". Run it again → "Already up to date".
- [ ] Restart the app: still signed in (the refresh token is stored in the app database).
- [ ] The file is invisible in the Drive web interface by design. To look at it or reset it:
      Drive → *Settings → Manage apps* → Stechuhr → *Delete hidden app data*.
- [ ] Sign out and in again; sign-in with the wrong account / cancelling shows an error and
      leaves the app usable.

If it does not work:

- Browser does not open → `launchUrl` needs a default browser configured for the desktop; the
  error message contains the link, open it by hand.
- `redirect_uri_mismatch` / `invalid_client` → the client is not of type *Desktop app*, or the
  id or secret was copied wrong.
- `access_denied` / "app not verified" blocking you → your account is not in the *Test users*
  list while the app is in *Testing*.
- Signed in, but sync says `403` → the Drive API is not enabled in this project (step 2), or
  the scope was not added to the consent screen.

### Step 6: try it on Android

- [ ] Install a build made with the **same package name and signing key** as the Android client
      from step 3 (`flutter run` uses the debug key).
- [ ] Sign in, accept the Drive permission, **Sync now**. Then sync again.
- [ ] Close and reopen the app: sign-in is restored without a dialog and **Sync now** works.

If it does not work:

- Error `serverClientId must be provided` → built without `GOOGLE_WEB_CLIENT_ID`.
- Sign-in dialog closes straight away (reported as "canceled") → almost always a configuration
  mistake: wrong package name, missing or wrong **SHA-1** for the key that signed the build, or
  a wrong web client id. Check each against step 3. Changes in the console can take a few
  minutes to apply.
- The `INTERNET` permission is already in the manifest; a `SocketException` means a real
  network problem.

### Step 7: try two devices (the actual point)

Use the phone and the Linux app with the same Google account. Each line is one thing to do and
what must happen.

- [ ] Phone: record some times, sync → uploaded. Linux (empty): sync → "Downloaded N times".
- [ ] Linux: punch in and out, sync → uploaded. Phone: sync → downloaded, the new times appear.
- [ ] Linux: **delete** a stretch, sync. Phone: sync → the stretch is gone there too.
- [ ] Change something on **both** without syncing in between, then sync on one: the conflict
      dialog lists both sides; check that *Cancel* changes nothing, *Keep this device*
      overwrites Drive, *Keep Google Drive* replaces the device. Then sync the other device
      and see that it follows.
- [ ] Airplane mode: **Sync now** shows an error and loses nothing; sync works again later.
- [ ] Revoke the app's access in the Google account (<https://myaccount.google.com/permissions>);
      the next sync shows an error and signing in again repairs it.

### Step 8: release builds

- [ ] Add the GitHub secrets listed in the README (*Releases*): `GOOGLE_WEB_CLIENT_ID`,
      `GOOGLE_DESKTOP_CLIENT_ID`, `GOOGLE_DESKTOP_CLIENT_SECRET`.
- [ ] Android release key: `base64 -w0 stechuhr-release.jks` into `ANDROID_KEYSTORE_BASE64`,
      plus `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`. The
      SHA-1 of this key needs its own Android OAuth client (step 3b), otherwise Google sign-in
      fails in the released app although it works with `flutter run`.
- [ ] Install the released apk and repeat steps 6 and 7 with it.

### Step 9 (optional): improvements to consider

None of these is needed for sync to work.

- **Automatic sync:** at app start, and some seconds after a change (debounced). The conflict
  dialog needs a user, so a background sync that finds a conflict should only mark "needs
  attention".
- **Show the account name on Linux:** request the `email` scope too and read the address from the
  ID token; at the moment it says "Google account".
- **Revoke the token on sign out** (`https://oauth2.googleapis.com/revoke`) instead of only
  forgetting it.
- **Close the upload race:** if two devices sync within seconds, the second upload overwrites the
  first. Before uploading, ask Drive for the file's `headRevisionId`/`modifiedTime` and compare
  it with the one seen at download; if it changed, start over.
- **Merging instead of choosing** when both sides changed: union of stretches with the Drive
  version winning for days and schedules, with a preview like the CSV import. The format and
  the hash would not change.
- **Other platforms:** `google_sign_in` also works on iOS and macOS; Windows would use the
  desktop flow of `desktop_account.dart`. Add the client ids and a branch in
  `lib/sync/sync_account.dart`.

## 2. Check the release pipeline once

The workflows and scripts (`.github/workflows/`, `scripts/build_*.sh`) were run locally, but not
on GitHub. What was verified, and what is left:

- Verified (in the Nix dev shells, see the README): `scripts/test_all.sh` (including the
  headless `xvfb-run` branch of the integration tests), `scripts/build_linux.sh` (tarball and
  deb; the app starts), and `scripts/build_android.sh` in the `android` shell: an apk and an
  aab with the Rust library for all three ABIs, signed with the debug key, and, with a
  throw-away keystore in the `ANDROID_*` variables, signed with that key (checked with
  `apksigner verify --print-certs`; `key.properties` is removed again afterwards).
- Not verified: the runs **on GitHub's runners**, and the Gradle licenses/NDK there.
- [ ] Flutter warns during the Android build that the plugins want **NDK 27.0.12077973** while
      the project uses Flutter's default 26.3.11579264 ("they are backward compatible"). The
      build works. To silence it set `ndkVersion = "27.0.12077973"` in
      `android/app/build.gradle.kts` and `ndkVersions` in `flake.nix` to the same, then rebuild.
- [ ] First pull request: `test.yml` runs `scripts/test_all.sh` on GitHub. The integration
      tests there run under `xvfb-run`. That worked in the Nix shell (with Nix's Mesa), but the
      runner uses Ubuntu's packages instead, which were not tried. If a step fails because a
      package is missing, add it to `scripts/install_linux_deps.sh`.
- [ ] First release: bump `version:` in `pubspec.yaml`, merge, then
      `git tag v0.1.0 && git push origin v0.1.0` (the tag must equal the version; the first job
      checks that). On the Android runner, if Gradle complains about licenses or the NDK, add
      `yes | sdkmanager --licenses` to `scripts/build_android.sh`.
- [ ] Download the artifacts from the release page and install them: the `.deb`
      (`sudo apt install ./stechuhr_0.1.0_amd64.deb`), the tarball, the apk.
- [ ] Optional: a check that the generated bridge code is current (install
      `flutter_rust_bridge_codegen`, run `generate`, fail on `git diff`). It was left out of the
      workflow because installing the generator takes minutes.
- [ ] When bumping Flutter: change `environment: flutter:` in `pubspec.yaml`; CI follows.

## 3. Try the Nix environment where it was not tested

The two dev shells in `flake.nix` were built and used on an Ubuntu machine (tests, Linux and
Android builds, see the README, "Development environment"). **Not tried:** NixOS itself, GPU
rendering through nixGL, direnv, VS Code (including the dev container), Podman and Docker.
Each step below says what to do, what you should see, and what to try if you do not. Each
works independently of the others; do the ones you use.

When something needed a fix, change the files (`flake.nix`, `.envrc`, `.vscode/`,
`.devcontainer/`, the README) in the same commit. When a part works, remove it from the "Not
tested" note at the end of the README's Nix section; when all work, remove the note.

### 3.1 NixOS

- [ ] Enable flakes in `configuration.nix`
      (`nix.settings.experimental-features = [ "nix-command" "flakes" ];`) and rebuild.
- [ ] In the repository: `nix develop --command scripts/test_all.sh`. All tests pass, including
      the integration tests (they use your real display).
- [ ] `nix develop`, then `echo "$LD_LIBRARY_PATH"`: it must **not** contain a `mesa` path.
      The software-rendering fallback is only meant for systems without `/run/opengl-driver`,
      and NixOS has it (`ls /run/opengl-driver`). Then `flutter run -d linux`: the window opens
      and uses the GPU.
- [ ] `nix develop .#android --command scripts/build_android.sh` (first run downloads the SDK
      and NDK) produces `dist/stechuhr-*-android.apk`.
- [ ] A phone: in the android shell `adb devices` lists it (NixOS needs permission to use USB
      devices, for example `programs.adb.enable = true;` and your user in the `adbusers` group, or
      the udev rules of your NixOS version), then `flutter run -d <device>`.

If it fails: a `rustup` in `~/.cargo/bin` is used instead of the stand-in (delete it or remove it
from the path of the session). An error that a downloaded program "could not start dynamically
linked executable" means another tool is fetched as a binary during the Android build; add the
nixpkgs package for it to the android shell, the way `aapt2` is handled in `flake.nix`.

### 3.2 GPU on other Linux systems with nixGL

By default the shell renders with Mesa's software renderer outside NixOS. To use the GPU:

- [ ] `STECHUHR_NO_SOFTWARE_GL=1 nix develop`, then run the app through
      [nixGL](https://github.com/nix-community/nixGL):
      `nix run --impure github:nix-community/nixGL -- flutter run -d linux`
      (NVIDIA proprietary drivers need the variant described in nixGL's README).
- [ ] The window opens, and the renderer is the GPU, not `llvmpipe`:
      `nix shell nixpkgs#mesa-demos --command nix run --impure github:nix-community/nixGL -- glxinfo -B | grep "OpenGL renderer"`

If it fails: stay with the software renderer (do not set the variable); it is slower but works
everywhere. If nixGL works, add the command to the README.

### 3.3 direnv

- [ ] Install direnv and [nix-direnv](https://github.com/nix-community/nix-direnv), hook direnv
      into your shell (`eval "$(direnv hook bash)"` in `~/.bashrc`, or the equivalent), and for
      nix-direnv add `source $HOME/.nix-profile/share/nix-direnv/direnvrc` (the path depends on
      how you installed it) to `~/.config/direnv/direnvrc`.
- [ ] In the repository `direnv allow`. The first time it prints that it is loading the flake.
- [ ] `which flutter rustc` points into `/nix/store/...`; after `cd ..` and back in, nothing is
      rebuilt and entering is instant. `direnv status` says the `.envrc` is allowed.
- [ ] Edit `.envrc` to `use flake .#android` and `direnv allow`: `echo $ANDROID_HOME` is set.
      Change it back.

If it fails: "`.envrc` is blocked" means `direnv allow` is missing. Without nix-direnv the shell
is evaluated again on every change and every start, which is slow but works.

### 3.4 VS Code

Needs 3.3. Open the repository folder (not a parent) in VS Code that was **not** started from
another shell, so that the editor really gets the environment from direnv.

- [ ] VS Code offers to install the recommended extensions (Dart, Flutter, rust-analyzer,
      direnv). Install them. The direnv extension asks to restart the extensions; allow it.
- [ ] Open `lib/main.dart`: no missing-SDK message; the status bar shows Flutter 3.32.8 and a
      device ("Linux"). F5 starts the app.
- [ ] Open `rust/src/db.rs`: rust-analyzer loads the crate (hover shows types), and the
      "Run Test" link above a `#[test]` runs it. This relies on `rust-analyzer.linkedProjects`
      in `.vscode/settings.json`.
- [ ] The terminal inside VS Code: `which flutter` is in `/nix/store`.

If it fails: the Dart extension cannot find the SDK: *Dart: Change SDK*, or set
`dart.flutterSdkPath` to `$(dirname $(dirname $(readlink -f $(which flutter))))` run in the
shell. rust-analyzer says it cannot find `cargo`: the extension started before direnv had loaded;
run *Developer: Restart Extension Host*, or start the editor from the shell with
`nix develop --command code .`. A VS Code installed as Flatpak or Snap runs in a sandbox that
does not see `/nix`; use a normal installation.

### 3.5 Podman

- [ ] Run the command from the README ("Containers") from the repository. It downloads the
      image and the toolchain into the volume `stechuhr-nix`, then runs all the tests. They pass;
      the integration tests run under `xvfb-run` because there is no display.
- [ ] Run it again: it starts within seconds, since the volume has the toolchain
      (`podman volume ls` shows `stechuhr-nix`).
- [ ] `build/` and `dist/` files in the repository belong to your user (rootless Podman maps the
      container's root to you).
- [ ] The Android build: replace the last line with
      `nix develop .#android --command scripts/build_android.sh`; `dist/` has the apk and aab.
- [ ] An interactive shell: replace the last line with `nix develop`.

If it fails: "Nix not found" or an empty `/nix` means the volume was created empty by an earlier
run that mounted it over the image's `/nix`; remove it (`podman volume rm stechuhr-nix`) and try
again. Permission errors from Nix's sandbox: `sandbox = false` is in the command already; if the
image rejects `NIX_CONFIG` written that way, pass `--option sandbox false` to `nix` instead.
SELinux denials on the repository: keep the `:Z` on the mount.

### 3.6 Docker

- [ ] The same command with `docker` and without `:Z`: same results as for Podman.
- [ ] Files in `build/` and `dist/` belong to root. Fix them with
      `sudo chown -R "$USER": build dist`, or run Docker rootless. If that is a nuisance, say so
      in the README (it already warns about it) or look at user-namespace remapping.

### 3.7 Dev container for VS Code

Needs 3.4 and 3.5 or 3.6, and the *Dev Containers* extension. The file
`.devcontainer/devcontainer.json` is an untested example.

- [ ] With Podman: set the extension setting `dev.containers.dockerPath` to `podman`. The
      container user must be able to write the mounted repository: if not, add
      `"runArgs": ["--userns=keep-id"]` (rootless Podman).
- [ ] *Dev Containers: Reopen in Container*. The first start builds the container, installs Nix
      (a feature), then runs `postCreateCommand`: installs direnv and nix-direnv, allows the
      `.envrc` and downloads the toolchain. This takes some minutes; the log is shown.
- [ ] In the container terminal: `which flutter` is in `/nix/store`, and
      `scripts/test_all.sh` passes (integration tests via `xvfb-run`). Dart and rust-analyzer work
      as in 3.4.

If it fails: the container has no systemd, so a multi-user Nix cannot start its daemon: add
`"multiUser": false` to the Nix feature's options in `devcontainer.json`. If `postCreateCommand`
stops at one of its steps, run that step by hand in the terminal to see the real error (the
steps are separated by `&&`); `direnv allow` must run in the repository directory. Android
builds in the dev container need a lot of disk space (`nix develop .#android`); change `.envrc`
to `use flake .#android` for them.

### 3.8 Optional: let CI use the flake too

The GitHub workflows install their tools with `scripts/install_linux_deps.sh` and the Flutter
action. Using the flake there would give CI and developers the identical toolchain:

- [ ] Replace the Flutter/Rust/apt steps of `test.yml` by
      `DeterminateSystems/nix-installer-action` and `nix develop --command scripts/test_all.sh`
      (add `DeterminateSystems/magic-nix-cache-action` for speed). Compare the run time with
      the current workflow before switching; keep the current one if it is not clearly better.

## 4. Feature: assign time to projects and see a view per project

Not started. The idea: every stretch can belong to a project, and a new page shows the time per
project over a period. This section is the plan, in the order to build it; each step ends with
tests, and each should be its own commit.

**Decide first** (these change the design):

- *Pauses are per day, not per project.* How should a day's pause count in the project view?
  Options: (a) project time is shown **gross** and the pause only appears in the day totals
  (simplest); (b) the pause is subtracted **proportionally** to the project times of that day;
  (c) the pause is assigned to a project by hand. Recommended: (a) first.
- *Which project does a new punch get?* Recommended: the one used last, changeable before
  punching in, with "no project" allowed.
- *Can a stretch that crosses midnight, or one running now, change project?* Yes: the project is
  a property of the whole stretch, like its times.

### Step 1: data model and migration

- [ ] The database currently only uses `CREATE TABLE IF NOT EXISTS`, which cannot change an
      existing table. Add schema versioning first: `PRAGMA user_version`, and a list of
      migrations applied in order in `Store::init` (`rust/src/db.rs`). Test: a database
      created by today's schema opens, gets migrated, and keeps its data.
- [ ] Migration 1: `CREATE TABLE projects (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
      archived INTEGER NOT NULL DEFAULT 0)` and `ALTER TABLE punches ADD COLUMN project_id
      INTEGER REFERENCES projects(id)`. The project is stored on the stretch's **punch-in** row.
- [ ] Rust API: create, rename, archive/unarchive and delete a project (deleting asks what to
      do with its stretches: move them to another project or to none), list projects.

### Step 2: carry the project through the Rust code

- [ ] `aggregate::Interval` and `DaySlice` get `project_id: Option<i64>`; `intervals()` reads it
      from the punch-in; `SliceView` in `rust/src/api/timelog.rs` exposes it.
- [ ] Punching in, `add_interval` and `update_interval` take an optional project;
      `Store::punch` for an out-punch needs none.
- [ ] `import_times_csv` rebuilds the punches: it must keep the project of kept stretches and
      take it from the file for new ones.
- [ ] Regenerate the bridge (`flutter_rust_bridge_codegen generate`).

### Step 3: CSV and sync formats

- [ ] Times CSV: optional third column `project` (name). Export writes it; import accepts
      files with and without it (header `start,stop` or `start,stop,project`; update
      `detect_kind` and the help text). Unknown project names in an import: create them, and say
      so in the preview.
- [ ] Days CSV: unchanged (still the totals).
- [ ] Sync snapshot: bump `VERSION` in `rust/src/sync.rs` to 2; add `projects` and a `project`
      on each stretch. Keep reading version 1 files. Old app versions already refuse a newer
      file with a clear message. Tests: v1 file is accepted, v2 round trip, hash changes when a
      stretch's project changes.

### Step 4: the project report

- [ ] `Store::project_report(from, to)` in `rust/src/report.rs`: for each project (and "no
      project"), the clipped slices per day (reuse `slices_for_day`) summed to minutes, per day
      and in total. Apply the pause rule decided above.
- [ ] Unit tests: midnight split between two projects' days, a running stretch, a period over a
      month change, "no project", archived projects still reported.

### Step 5: UI

- [ ] Home page: a project selector next to the Start button (dropdown with the last project
      preselected). Remember the choice with `set_meta`.
- [ ] Edit/add dialog (`lib/widgets/interval_dialog.dart`): project dropdown.
- [ ] Day view log table: a project column (or a chip on the row).
- [ ] *Projects* page in the drawer: add, rename, archive, delete.
- [ ] **Project view** page (reachable from the home page next to Day view / Week view): choose
      a project (or "all") and a period (this week, this month, custom range); show a table with
      one row per day and the total, in `HHh MMm` and decimal hours like the other views.
- [ ] Widget tests with the fake API (extend `test/fake_rust_api.dart`), integration test with
      the real library.

### Step 6: finish

- [ ] README: add the feature and the CSV column; update the in-app import help.
- [ ] Release note about the schema migration (it cannot be undone; export the times first).

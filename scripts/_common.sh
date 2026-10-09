# Shared by the build scripts; sourced, not run.

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="$repo_root/dist"

# "0.1.0" from "version: 0.1.0+0" in pubspec.yaml.
version="$(sed -n 's/^version: *\([0-9][0-9.]*\).*/\1/p' "$repo_root/pubspec.yaml")"

# --dart-define flags for the Google client ids, from the environment. Without
# them the app builds fine, but Google Drive sync shows that it is not set up.
dart_defines=()
for name in GOOGLE_WEB_CLIENT_ID GOOGLE_DESKTOP_CLIENT_ID GOOGLE_DESKTOP_CLIENT_SECRET; do
  if [ -n "${!name:-}" ]; then
    dart_defines+=("--dart-define=$name=${!name}")
  fi
done

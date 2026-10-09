#!/usr/bin/env bash
# Builds the Android app as dist/stechuhr-<version>-android.apk (installable
# directly) and dist/stechuhr-<version>-android.aab (for the Play Store).
#
# Signing: with ANDROID_KEYSTORE_BASE64 (the keystore file, base64 encoded),
# ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS and ANDROID_KEY_PASSWORD set,
# the release is signed with that key. Without them it is signed with the debug
# key, which is fine for trying it out but cannot be used for Google sign-in
# in a way that survives, see TODO.md.
#
# Google Drive sync is configured through the environment, see README.md:
#   GOOGLE_WEB_CLIENT_ID
set -euo pipefail
source "$(dirname "$0")/_common.sh"
cd "$repo_root"

if [ -n "${ANDROID_KEYSTORE_BASE64:-}" ]; then
  echo "$ANDROID_KEYSTORE_BASE64" | base64 --decode > android/release.keystore
  cat > android/key.properties <<PROPS
storeFile=$repo_root/android/release.keystore
storePassword=$ANDROID_KEYSTORE_PASSWORD
keyAlias=$ANDROID_KEY_ALIAS
keyPassword=$ANDROID_KEY_PASSWORD
PROPS
  trap 'rm -f android/release.keystore android/key.properties' EXIT
else
  echo "No keystore given: signing with the debug key." >&2
fi

flutter pub get
flutter build apk --release "${dart_defines[@]}"
flutter build appbundle --release "${dart_defines[@]}"

mkdir -p "$dist"
cp build/app/outputs/flutter-apk/app-release.apk "$dist/stechuhr-$version-android.apk"
cp build/app/outputs/bundle/release/app-release.aab "$dist/stechuhr-$version-android.aab"
ls -lh "$dist"

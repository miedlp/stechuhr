#!/usr/bin/env bash
# Builds the Linux app and packs it as dist/stechuhr-<version>-linux-x64.tar.gz
# and a Debian package, dist/stechuhr_<version>_amd64.deb.
#
# Google Drive sync is configured through the environment, see README.md:
#   GOOGLE_DESKTOP_CLIENT_ID, GOOGLE_DESKTOP_CLIENT_SECRET
set -euo pipefail
source "$(dirname "$0")/_common.sh"
cd "$repo_root"

flutter pub get
flutter build linux --release "${dart_defines[@]}"

bundle="$repo_root/build/linux/x64/release/bundle"
mkdir -p "$dist"

# 1. Portable archive: unpack anywhere and run ./stechuhr/stechuhr
tar -C "$(dirname "$bundle")" --transform 's/^bundle/stechuhr/' \
  -czf "$dist/stechuhr-$version-linux-x64.tar.gz" bundle

# 2. Debian package: the bundle in /opt, a launcher in /usr/bin, a menu entry.
pkg="$(mktemp -d)"
trap 'rm -rf "$pkg"' EXIT
mkdir -p "$pkg/opt/stechuhr" "$pkg/usr/bin" "$pkg/usr/share/applications" "$pkg/DEBIAN"
cp -r "$bundle"/. "$pkg/opt/stechuhr/"
ln -s /opt/stechuhr/stechuhr "$pkg/usr/bin/stechuhr"
cat > "$pkg/usr/share/applications/stechuhr.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Stechuhr
Comment=Record working times
Exec=/opt/stechuhr/stechuhr
Categories=Office;
Terminal=false
DESKTOP
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: stechuhr
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Depends: libgtk-3-0t64 | libgtk-3-0, libstdc++6, libc6
Recommends: zenity
Installed-Size: $(du -sk "$pkg/opt" | cut -f1)
Maintainer: Philipp Miedl <philipp.miedl@gmail.com>
Description: Simple time recording app
 Punch in and out, see the recorded time per day and week, and keep the
 data in sync through Google Drive.
CONTROL
chmod -R u=rwX,go=rX "$pkg"
dpkg-deb --root-owner-group --build "$pkg" "$dist/stechuhr_${version}_amd64.deb"

ls -lh "$dist"

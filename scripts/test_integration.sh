#!/usr/bin/env bash
# Integration tests: the real Rust library inside the real Linux app.
# Needs a display; without one (CI) it runs inside a virtual one.
set -euo pipefail
cd "$(dirname "$0")/.."

flutter pub get
if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  xvfb-run --auto-servernum flutter test integration_test -d linux
else
  flutter test integration_test -d linux
fi

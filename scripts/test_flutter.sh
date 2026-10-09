#!/usr/bin/env bash
# Static analysis and the Flutter unit and widget tests (backend mocked).
set -euo pipefail
cd "$(dirname "$0")/.."

flutter pub get
flutter analyze
flutter test

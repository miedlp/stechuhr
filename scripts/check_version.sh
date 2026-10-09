#!/usr/bin/env bash
# Fails unless the release tag (default: $GITHUB_REF_NAME) is v<version from
# pubspec.yaml>, e.g. tag v0.1.0 for "version: 0.1.0+0".
set -euo pipefail
source "$(dirname "$0")/_common.sh"

tag="${1:-${GITHUB_REF_NAME:-}}"
if [ "$tag" != "v$version" ]; then
  echo "Tag '$tag' does not match pubspec.yaml (version $version): expected v$version." >&2
  exit 1
fi
echo "Tag $tag matches pubspec.yaml."

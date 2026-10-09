#!/usr/bin/env bash
# Runs every test. This is what CI runs for pull requests.
#
#   scripts/test_all.sh                  everything
#   scripts/test_all.sh --no-integration skip the integration tests (they open
#                                        a window and take a minute)
set -euo pipefail
here="$(dirname "$0")"

"$here/test_rust.sh"
"$here/test_flutter.sh"
if [ "${1:-}" != "--no-integration" ]; then
  "$here/test_integration.sh"
fi
echo "All tests passed."

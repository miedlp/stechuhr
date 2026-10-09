#!/usr/bin/env bash
# Rust unit tests (the backend: storage, accounting, CSV, sync decisions).
set -euo pipefail
cd "$(dirname "$0")/../rust"

cargo test --locked

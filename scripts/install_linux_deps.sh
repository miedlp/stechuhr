#!/usr/bin/env bash
# Installs what building and testing the Linux app needs (Debian/Ubuntu).
# Used by CI; on a developer machine run it once with sudo rights.
set -euo pipefail

sudo apt-get update
sudo apt-get install -y \
  clang cmake ninja-build pkg-config libgtk-3-dev liblzma-dev libstdc++-14-dev \
  xvfb zenity libgl1-mesa-dri libegl1

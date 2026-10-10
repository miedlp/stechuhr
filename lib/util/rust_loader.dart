// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:path/path.dart' as p;

import 'package:stechuhr/src/rust/frb_generated.dart';

/// Loads the Rust library and initialises the bridge.
///
/// On Linux the library is opened by its full path next to the executable
/// (`<bundle>/lib/librust_lib_stechuhr.so`). The default way, asking the system
/// loader for the bare file name, only works if the executable's library search
/// path is an RPATH; linkers that emit the newer RUNPATH (Fedora, Arch, Nix) make
/// it fail with "cannot open shared object file". Elsewhere, and when running
/// from the source tree, the default lookup is used.
Future<void> initRust() {
  return RustLib.init(externalLibrary: _bundledLibrary());
}

ExternalLibrary? _bundledLibrary() {
  if (!Platform.isLinux) return null;
  final path = p.join(
    p.dirname(Platform.resolvedExecutable),
    'lib',
    'librust_lib_stechuhr.so',
  );
  return File(path).existsSync() ? ExternalLibrary.open(path) : null;
}

// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:math';

import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import "package:scaled_app/scaled_app.dart";

import 'package:stechuhr/pages/overview.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';

// The layout is designed for a 375x700 logical-pixel portrait screen. Scaling
// by the width alone blows up wide, short windows (desktop) until the content
// no longer fits, so the smaller of both ratios is used.
double scaleFactorCallback(Size deviceSize) {
  const double widthOfDesign = 375;
  const double heightOfDesign = 700;
  return min(deviceSize.width / widthOfDesign,
      deviceSize.height / heightOfDesign);
}

Future<void> main() async {
  // runAppScaled reuses this binding; it must be the scaled one, as plugins
  // such as path_provider need a binding before runApp.
  ScaledWidgetsFlutterBinding.ensureInitialized(
      scaleFactor: scaleFactorCallback);
  await RustLib.init();
  final dir = await getApplicationSupportDirectory();
  await initStore(dbPath: p.join(dir.path, 'stechuhr.sqlite'));
  // TODO PMi: Init and start sync
  runAppScaled(const StechuhrApp(), scaleFactor: scaleFactorCallback);
}

class StechuhrApp extends StatelessWidget {
  const StechuhrApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Stechuhr App',
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: Colors.blue),
      ),
      home: OverviewPage(),
    );
  }
}
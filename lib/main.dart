// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import "package:scaled_app/scaled_app.dart";

import 'package:stechuhr/pages/overview.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';

double scaleFactorCallback(Size deviceSize) {
  const double widthOfDesign = 375;
  return deviceSize.width / widthOfDesign;
}

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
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
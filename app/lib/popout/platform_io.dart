import 'package:caney/caney.dart' show WindowsHost;
import 'package:flutter/widgets.dart' show Widget;

// A desktop's windows are windows of its own engine, drawn beside the app.

void startApp(Widget app) => WindowsHost.run(app);

/// One video and sound player over several engines, whose picture shows in any window through `package:caney/playback.dart`.
///
/// An app gives the ways to get an item, in the order it wants them tried; [AppPlayer] takes the first this device plays, says
/// which, and goes on to the next when one fails.
library;

export 'package:caney_core/links.dart' show PlayerLink;

export 'src/app_player.dart';
export 'src/values.dart';

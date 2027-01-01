/// What a person sees of playing on another device: the button, the list of devices, what stands in the picture's
/// place and a bar for while one browses on, over `ElsewherePlayer` and `PlayMove`. An app that has no such devices
/// imports nothing of it.
library;

export 'src/screen/bar.dart';
export 'src/screen/button.dart';
export 'src/screen/device_list.dart';
export 'src/screen/devices.dart';
export 'src/screen/place.dart';
export 'src/screen/play_elsewhere.dart'
    show DeviceLink, PlayElsewhere, PlayingOn;
export 'src/screen/said.dart' show MoveMessage, moveMessage;

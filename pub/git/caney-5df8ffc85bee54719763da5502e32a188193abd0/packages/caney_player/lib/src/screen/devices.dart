import 'package:flutter/foundation.dart';

/// What a device is, as far as an icon and a word go.
enum PlayDeviceShape { television, speaker, screen, group, other }

/// A device an item can play on, as the app's host knows it.
@immutable
final class PlayDevice {
  const PlayDevice({
    required this.id,
    required this.name,
    this.model,
    this.shape = PlayDeviceShape.other,
    this.inUse = false,
  });

  /// The app's own, opaque here.
  final String id;
  final String name;
  final String? model;
  final PlayDeviceShape shape;

  /// Somebody has it. No title of theirs is given. False also where that is not known: nobody is then asked before
  /// what is on it is replaced.
  final bool inUse;

  @override
  bool operator ==(Object other) =>
      other is PlayDevice &&
      other.id == id &&
      other.name == name &&
      other.model == model &&
      other.shape == shape &&
      other.inUse == inUse;

  @override
  int get hashCode => Object.hash(id, name, model, shape, inUse);

  @override
  String toString() => 'PlayDevice($id)';
}

/// Why no device can be found.
@immutable
final class NoDevices {
  /// There is no local network to look in.
  const NoDevices.noNetwork() : key = 'noNetwork', words = null;

  /// The system or the server does not let the app look.
  const NoDevices.notAllowed() : key = 'notAllowed', words = null;

  /// Looking is turned off.
  const NoDevices.off() : key = 'off', words = null;

  /// The host's own words, shown as they are.
  const NoDevices.because(String this.words) : key = null;

  /// The word of caney's that says it; null with [words].
  final String? key;
  final String? words;

  @override
  bool operator ==(Object other) =>
      other is NoDevices && other.key == key && other.words == words;

  @override
  int get hashCode => Object.hash(key, words);
}

/// The search for devices, as the app has it now.
@immutable
final class DeviceSearch {
  /// [devices] found so far; [looking] while more may come.
  const DeviceSearch({this.looking = false, this.devices = const []})
    : why = null;

  /// None can be found: there is no button to play on one until that changes.
  const DeviceSearch.cannot(NoDevices this.why)
    : looking = false,
      devices = const [];

  final bool looking;

  /// Not changed after it is given.
  final List<PlayDevice> devices;
  final NoDevices? why;
}

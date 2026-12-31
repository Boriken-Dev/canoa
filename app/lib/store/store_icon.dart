import 'dart:typed_data';

import 'package:caney/pictures.dart' show AppPicture;
import 'package:material_ui/material_ui.dart';

import 'package:coqui_aos/coqui_aos.dart' as aos;

/// An overlay's or a catalog's icon as AOS lets a store show one: PNG or WebP only, its size and the dimensions in its
/// header checked against [limits] before anything decodes it, and shown as the still pixels of its first frame. Anything
/// refused or undecodable shows [OverlayPlaceholder] drawn from [name], never another image.
class StillIcon extends StatefulWidget {
  const StillIcon({super.key, required this.name, required this.path, required this.bytes, this.size = 40,
      this.limits});

  /// The overlay's name, for the placeholder.
  final String name;

  /// The icon's path, whose extension names its format; null when there is no icon.
  final String? path;
  final List<int>? bytes;
  final double size;
  final aos.Settings? limits;

  @override
  State<StillIcon> createState() => _StillIconState();
}

class _StillIconState extends State<StillIcon> {
  /// The bytes to draw, null where there is no icon or AOS refuses it. Held: another list is another picture.
  late Uint8List? _shown = _accepted();

  Uint8List? _accepted() {
    final path = widget.path, bytes = widget.bytes;
    if (path == null || bytes == null) return null;
    try {
      final held = Uint8List.fromList(bytes);
      aos.readIcon(held, path, widget.limits ?? aos.defaultSettings);
      return held;
    } on Object {
      return null;
    }
  }

  @override
  void didUpdateWidget(StillIcon old) {
    super.didUpdateWidget(old);
    if (old.bytes != widget.bytes || old.path != widget.path || old.limits != widget.limits) _shown = _accepted();
  }

  @override
  Widget build(BuildContext context) {
    final placeholder = OverlayPlaceholder(name: widget.name, size: widget.size);
    return SizedBox.square(
      dimension: widget.size,
      child: AppPicture.bytes(_shown, animate: false, empty: placeholder, loading: placeholder, failed: (_, _) => placeholder),
    );
  }
}

/// The store's own placeholder for an overlay with no icon it may show: the first letter of its name on a colour taken
/// from the name.
class OverlayPlaceholder extends StatelessWidget {
  const OverlayPlaceholder({super.key, required this.name, this.size = 40});
  final String name;
  final double size;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final hue = name.codeUnits.fold<int>(0, (sum, unit) => (sum * 31 + unit) & 0xffff) % 360;
    final letter = name.isEmpty ? '?' : String.fromCharCode(name.runes.first).toUpperCase();
    return Container(
      key: const Key('overlay-placeholder'),
      width: size,
      height: size,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: HSLColor.fromAHSL(1, hue.toDouble(), 0.45, scheme.brightness == Brightness.dark ? 0.35 : 0.7).toColor(),
        borderRadius: BorderRadius.circular(size / 5),
      ),
      child: Text(letter, style: TextStyle(fontSize: size / 2, fontWeight: FontWeight.w600, color: scheme.onSurface)),
    );
  }
}

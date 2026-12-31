import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

/// One place of the gallery: the widgets it shows, and what draws them.
final class GalleryEntry {
  const GalleryEntry(
    this.id,
    this.title, {
    required this.widgets,
    required this.builder,
    this.size = const Size(720, 420),
    this.padded = true,
  });

  /// Also the name of its code: from `//> id` to the next `//<` in the file of its group.
  final String id;

  final String title;

  /// The widgets of caney it is an example of, by name: a release build for the web keeps none of a type's.
  final Set<String> widgets;

  final WidgetBuilder builder;

  /// The room it looks best in.
  final Size size;

  /// Whether it stands on the ground with room around it, or fills the stage as a window's content does.
  final bool padded;
}

/// A file of `entries/` and what is in it.
typedef GalleryGroup = ({
  String id,
  String label,
  IconData icon,
  List<GalleryEntry> entries,
});

/// The code of the entry [id] in the text of its file.
String codeOf(String id, String source) {
  final text = source.replaceAll('\r\n', '\n');
  final start = text.indexOf('//> $id\n');
  if (start < 0) throw ArgumentError.value(id, 'id', 'has no code');
  final from = text.indexOf('\n', start) + 1;
  return text.substring(from, text.indexOf('//<', from)).trimRight();
}

/// Keeps a value that a widget shows and asks to change, as an app's own state does.
class Held<T> extends StatefulWidget {
  const Held(this.start, {super.key, required this.builder});

  /// Makes the value once, when it is first shown.
  final T Function() start;

  final Widget Function(BuildContext context, T value, ValueChanged<T> set)
  builder;

  @override
  State<Held<T>> createState() => _HeldState<T>();
}

class _HeldState<T> extends State<Held<T>> {
  late T _value = widget.start();

  @override
  Widget build(BuildContext context) => widget.builder(
    context,
    _value,
    (value) => setState(() => _value = value),
  );
}

/// How the gallery draws an entry.
@immutable
final class StageLook {
  const StageLook({
    this.dark = false,
    this.finger = false,
    this.rtl = false,
    this.width,
    this.look,
  });

  /// Null: the gallery's own colours.
  final AppLook? look;

  final bool dark;

  /// The room between things for a finger in place of a pointer.
  final bool finger;

  /// Right to left, as in Arabic and Hebrew.
  final bool rtl;

  /// Null: all there is.
  final double? width;
}

ThemeData themeOf({required bool dark, bool finger = false, AppLook? look}) {
  if (look != null) return _themeOfLook(look, dark: dark, finger: finger);
  final scheme = ColorScheme.fromSeed(
    seedColor: const Color(0xFF2F5D8A),
    brightness: dark ? Brightness.dark : Brightness.light,
  );
  final tokens = LookTokens.fromScheme(
    scheme,
  ).copyWith(density: finger ? VisualDensity.standard : VisualDensity.compact);
  return ThemeData(
    colorScheme: scheme,
    visualDensity: tokens.density,
    extensions: [tokens, ShellLook.fromLook(tokens)],
  );
}

/// A look's side, with the room for a finger where that is asked for.
ThemeData _themeOfLook(
  AppLook look, {
  required bool dark,
  required bool finger,
}) {
  final theme = look.theme(dark ? Brightness.dark : Brightness.light);
  if (!finger) return theme;
  final tokens = theme.extension<LookTokens>()!;
  return theme.copyWith(
    visualDensity: VisualDensity.standard,
    extensions: [
      ...theme.extensions.values,
      tokens.copyWith(density: VisualDensity.standard),
    ],
  );
}

/// Draws [entry] in the look asked for, as the content of a window of that width.
class Stage extends StatelessWidget {
  const Stage({super.key, required this.entry, this.look = const StageLook()});

  final GalleryEntry entry;
  final StageLook look;

  @override
  Widget build(BuildContext context) => Theme(
    data: themeOf(dark: look.dark, finger: look.finger, look: look.look),
    child: Directionality(
      textDirection: look.rtl ? TextDirection.rtl : TextDirection.ltr,
      child: Center(
        child: SizedBox(
          width: look.width,
          child: LayoutBuilder(
            builder: (context, room) => MediaQuery(
              data: MediaQuery.of(context).copyWith(size: room.biggest),
              child: SizedBox.fromSize(
                size: room.biggest,
                child: Material(
                  color: LookTokens.of(context).bg,
                  child: Padding(
                    padding: EdgeInsets.all(entry.padded ? 24 : 0),
                    child: Center(child: Builder(builder: entry.builder)),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

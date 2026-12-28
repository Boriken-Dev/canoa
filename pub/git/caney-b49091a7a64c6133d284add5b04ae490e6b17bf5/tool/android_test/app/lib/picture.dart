// A widget as a player's picture: a platform view over a SurfaceView, shown by PictureSurfaces in the ways an app might.
import 'package:caney/caney.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// How Flutter composes the native view: its three ways of making the controller.
enum Composition { texture, surface, expensive }

class CounterView extends StatelessWidget {
  const CounterView(this.composition, {super.key});

  final Composition composition;

  @override
  Widget build(BuildContext context) => PlatformViewLink(
    viewType: 'counter',
    surfaceFactory: (context, controller) => AndroidViewSurface(
      controller: controller as AndroidViewController,
      hitTestBehavior: PlatformViewHitTestBehavior.opaque,
      gestureRecognizers: const <Factory<OneSequenceGestureRecognizer>>{},
    ),
    onCreatePlatformView: (params) {
      final create = switch (composition) {
        Composition.texture => PlatformViewsService.initAndroidView,
        Composition.surface => PlatformViewsService.initSurfaceAndroidView,
        Composition.expensive => PlatformViewsService.initExpensiveAndroidView,
      };
      return create(
          id: params.id,
          viewType: 'counter',
          layoutDirection: TextDirection.ltr,
          onFocus: () => params.onFocusChanged(true),
        )
        ..addOnPlatformViewCreatedListener(params.onPlatformViewCreated)
        ..create();
    },
  );
}

/// What the lab's commands change.
class Lab extends ChangeNotifier {
  Lab() {
    use(Composition.texture);
  }

  late PictureHost host;
  Composition composition = Composition.texture;
  final size = ValueNotifier<Size?>(const Size(640, 360));
  final scroll = ScrollController();

  /// A second surface beside the first; the first moved to the second's place by its GlobalKey.
  bool second = false, moved = false, takes = false, started = false;

  /// `plain`, `scroll`, `clip`, `turn` or `swap`.
  String layout = 'plain';

  /// Which surface `swap` shows: each number is another one.
  int which = 0;
  BoxFit fit = BoxFit.contain;
  int taps = 0;
  final surface = GlobalKey();

  void use(Composition next) {
    if (started) host.dispose();
    started = true;
    composition = next;
    host = PictureHost(WidgetPicture(CounterView(next), size: size));
    notifyListeners();
  }

  void change(VoidCallback edit) {
    edit();
    notifyListeners();
  }
}

final lab = Lab();

Widget placeholder(String name) => ColoredBox(
  color: const Color(0xFF777777),
  child: Center(child: Text('$name: placeholder')),
);

class PicturePage extends StatelessWidget {
  const PicturePage({super.key});

  Widget _surface(String name, {Key? key}) => PictureSurface(
    key: key,
    host: lab.host,
    fit: lab.fit,
    takesPointer: lab.takes,
    placeholder: placeholder(name),
  );

  /// A surface inside an orange margin, so that a picture that leaves its box is seen.
  Widget _boxed(Widget surface) => ColoredBox(
    color: const Color(0xFFFF9800),
    child: Padding(padding: const EdgeInsets.all(40), child: surface),
  );

  Widget _body() {
    // A surface of its own each time it is built in another place, as none has the GlobalKey.
    if (lab.layout == 'turn') {
      return LayoutBuilder(
        builder: (context, box) {
          final halves = [
            Expanded(child: _boxed(_surface('turn'))),
            const Expanded(child: SizedBox.expand()),
          ];
          return box.maxWidth > box.maxHeight
              ? Row(children: halves)
              : Column(children: halves);
        },
      );
    }
    if (lab.layout == 'swap') {
      return KeyedSubtree(
        key: ValueKey(lab.which),
        child: _boxed(_surface('swap ${lab.which}')),
      );
    }
    final first = _surface('first', key: lab.surface);
    switch (lab.layout) {
      case 'scroll':
        return ListView(
          controller: lab.scroll,
          children: [
            const SizedBox(height: 120, child: Center(child: Text('above'))),
            SizedBox(height: 360, child: _boxed(first)),
            for (var i = 0; i < 20; i++)
              SizedBox(height: 80, child: Center(child: Text('row $i'))),
          ],
        );
      case 'clip':
        return Center(
          child: SizedBox.square(
            dimension: 420,
            child: ColoredBox(
              color: const Color(0xFFFF9800),
              child: Padding(
                padding: const EdgeInsets.all(40),
                child: ClipOval(child: first),
              ),
            ),
          ),
        );
    }
    return Row(
      children: [
        Expanded(child: _boxed(lab.moved ? const SizedBox.expand() : first)),
        Expanded(
          child: _boxed(
            lab.moved
                ? first
                : lab.second
                ? _surface('second')
                : const SizedBox.expand(),
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: lab,
    builder: (context, _) => Material(
      child: Column(
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  '  ${lab.composition.name}, ${lab.layout}, ${lab.fit.name}, taps ${lab.taps}',
                ),
              ),
              ToolMenu(
                icon: Icons.more_vert,
                tooltip: 'A menu over the picture',
                items: () => [
                  for (var i = 1; i <= 8; i++)
                    ShellMenuItem(label: 'Menu entry $i', onPressed: () {}),
                ],
              ),
            ],
          ),
          Expanded(
            child: GestureDetector(
              onTap: () => lab.change(() => lab.taps++),
              child: _body(),
            ),
          ),
        ],
      ),
    ),
  );
}

/// The right panel's surface: newer than the page's, and with its tickers off while the panel is closed.
class PicturePanel extends StatelessWidget {
  const PicturePanel({super.key});

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: lab,
    builder: (context, _) =>
        PictureSurface(host: lab.host, placeholder: placeholder('panel')),
  );
}

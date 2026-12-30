// What only a remote does: a home that hears its keys itself, a dialog it opens by OK, notices over a picture, a
// page that Escape leaves and the height of a settings page's rows. All of it is logged.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'picture.dart';

/// Logs every key event the app is given, and takes none.
void logKeys() => HardwareKeyboard.instance.addHandler((event) {
  debugPrint(
    'lab key ${event.runtimeType} ${event.logicalKey.keyLabel} from ${event.deviceType.name}',
  );
  return false;
});

/// The notices drawn over [RemoteHome]'s picture.
final remoteNotices = ShellNotices();

void remoteHome(BuildContext context) => unawaited(
  Navigator.of(context, rootNavigator: true).push(
    MaterialPageRoute<void>(builder: (_) => const Scaffold(body: RemoteHome())),
  ),
);

/// A picture that fills the screen, with the keys on the home itself: OK asks, Channel Up and Down change the channel.
class RemoteHome extends StatefulWidget {
  const RemoteHome({super.key});

  @override
  State<RemoteHome> createState() => _RemoteHomeState();
}

class _RemoteHomeState extends State<RemoteHome> {
  var _channel = 1;
  Steering? _steering;

  late final _keys = ShortcutTable([
    ShortcutSpec(
      id: 'ask',
      what: 'Ask',
      also: {LogicalKeyboardKey.select},
      repeats: false,
    ),
    ShortcutSpec(
      id: 'next',
      what: 'Next channel',
      also: {LogicalKeyboardKey.channelUp, LogicalKeyboardKey.pageUp},
      repeats: false,
    ),
    // Repeats as it is held, beside the one that does not.
    ShortcutSpec(
      id: 'previous',
      what: 'Previous channel',
      also: {LogicalKeyboardKey.channelDown, LogicalKeyboardKey.pageDown},
    ),
  ]);

  bool _tune(int by) {
    setState(() => _channel += by);
    debugPrint('lab channel $_channel');
    remoteNotices.show('Channel $_channel', replace: true);
    return true;
  }

  bool _ask() {
    unawaited(
      showShellDialog<String>(
        context,
        builder: (context) => ShellDialog(
          title: 'Leave the channel?',
          body: const Text('The first button has the focus.'),
          actions: [
            for (final label in ['No', 'Yes'])
              TextButton(
                autofocus: label == 'No',
                onFocusChange: (has) => debugPrint(
                  'lab dialog focus $label: $has, marks ${FocusManager.instance.highlightMode.name}',
                ),
                onPressed: () {
                  debugPrint('lab dialog pressed $label');
                  Navigator.of(context).pop(label);
                },
                child: Text(label),
              ),
          ],
        ),
      ).then((answer) => debugPrint('lab dialog closed: $answer')),
    );
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final steering = ShellReach.of(context).steering;
    if (steering != _steering) {
      _steering = steering;
      debugPrint('lab steering: ${steering.name}');
    }
    return Focus(
      autofocus: true,
      onKeyEvent: _keys.handler({
        'ask': _ask,
        'next': () => _tune(1),
        'previous': () => _tune(-1),
      }),
      child: Material(
        color: Colors.black,
        child: Stack(
          fit: StackFit.expand,
          children: [
            ListenableBuilder(
              listenable: lab,
              builder: (context, _) => PictureSurface(
                host: lab.host,
                placeholder: placeholder('remote'),
              ),
            ),
            SafeArea(
              child: Align(
                alignment: AlignmentDirectional.bottomCenter,
                child: Padding(
                  padding: const EdgeInsets.all(24),
                  child: NoticeView.plain(
                    notices: remoteNotices,
                    style: const TextStyle(color: Colors.white, fontSize: 32),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

var _pages = 0;

/// A page of the app's own that Escape leaves as Back does: each one pushed is over the last.
void escapePage(BuildContext context) {
  final number = ++_pages;
  unawaited(
    Navigator.of(context, rootNavigator: true).push(
      MaterialPageRoute<void>(
        builder: (_) => Scaffold(body: EscapeLeaves(child: _Numbered(number))),
      ),
    ),
  );
}

class _Numbered extends StatefulWidget {
  const _Numbered(this.number);

  final int number;

  @override
  State<_Numbered> createState() => _NumberedState();
}

class _NumberedState extends State<_Numbered> {
  @override
  void initState() {
    super.initState();
    debugPrint('lab page ${widget.number} opened');
  }

  @override
  void dispose() {
    debugPrint('lab page ${widget.number} left');
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Center(
    child: TextButton(
      autofocus: true,
      onPressed: () {},
      child: Text('Page ${widget.number}, which Escape leaves'),
    ),
  );
}

/// A page of settings rows with one line each, which are taller where arrows may steer.
void shortRows(BuildContext context) => unawaited(
  Navigator.of(context, rootNavigator: true).push(
    MaterialPageRoute<void>(
      builder: (_) => const Scaffold(
        body: SingleChildScrollView(
          child: SettingsGroup(
            children: [
              SettingsRow(title: 'One line'),
              SettingsRow(title: 'One line more'),
            ],
          ),
        ),
      ),
    ),
  ),
);

/// Logs the height of each settings row there is, in logical pixels, and what steers at [context].
void logRows(BuildContext context) {
  debugPrint('lab rows steering: ${ShellReach.of(context).steering.name}');
  final root = WidgetsBinding.instance.rootElement!;
  void visit(Element element) {
    if (element.widget case final SettingsRow row) {
      debugPrint('lab row ${element.size?.height}: ${row.title}');
    }
    element.visitChildren(visit);
  }

  root.visitChildren(visit);
}

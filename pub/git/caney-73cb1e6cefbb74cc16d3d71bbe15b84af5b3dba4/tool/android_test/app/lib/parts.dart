// caney's other parts as a phone answers them: each call is logged with its answer, and as HUNG after 20 seconds.
import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

Future<void> report(String what, FutureOr<Object?> Function() call) async {
  try {
    final answer = await Future<Object?>.sync(call)
        .timeout(const Duration(seconds: 20));
    debugPrint('lab $what: $answer');
  } on TimeoutException {
    debugPrint('lab $what: HUNG');
  } catch (error) {
    debugPrint('lab $what: THREW $error');
  }
}

Future<void> notify(BuildContext context) async {
  final notifier = AppNotifier(appName: 'Caney check', appId: 'caneycheck');
  await report('notify leave before', () => notifier.leave.value);
  await report('notify ask', notifier.ask);
  await report(
    'notify show',
    () => notifier.show(const AppNotice(id: 'a', title: 'A', silent: true)),
  );
  await report('notify lastProblem', () => notifier.lastProblem);
  await report('notify withdraw', () => notifier.withdraw('a'));
  await report('notify dispose', notifier.dispose);
}

Future<void> person() async {
  final events = personHere.events.listen(
    (event) => debugPrint('lab person event: $event'),
  );
  await report('person reach', () async {
    final reach = await personHere.reach();
    return 'idle=${reach.idle.name} lock=${reach.lock} sleep=${reach.sleep}';
  });
  await report('person untouchedFor', personHere.untouchedFor);
  await report('person cancel', events.cancel);
}

/// An icon in the tray and the start at sign-in, which this system may not have.
Future<void> tray() => report('tray', () async {
  final tray = await AppTray.show(
    look: TrayLook(tooltip: 'Caney check', paint: (canvas, size, bar) {}),
    menu: () => const [],
  );
  final state = tray.state.value;
  await tray.remove();
  return state;
});

Future<void> login() async {
  final login = LoginStart(app: 'dev.boriken.caneycheck', name: 'Caney check');
  await report('login state', login.state);
  await report('login set', () => login.set(true));
  await report('login set off', () => login.set(false));
}

Future<void> pick(BuildContext context) =>
    report('pickFiles', () => pickFiles(context));

Future<void> save(BuildContext context) async {
  final bytes = Uint8List.fromList('caney check'.codeUnits);
  await report(
    'saveFile dialog',
    () => saveFile(context, name: 'check.txt', bytes: bytes),
  );
  await report('saveFile folder', () async {
    final folder = '${Directory.systemTemp.path}/saved';
    final answer = await saveFile(
      context,
      name: 'check.txt',
      bytes: bytes,
      folder: folder,
    );
    return answer is Saved ? 'Saved ${answer.path}' : answer;
  });
}

Future<void> link(BuildContext context) => report(
  'openLink',
  () => openLink(context, Uri.parse('http://127.0.0.1:1/caney-check')),
);

Future<void> windows(BuildContext context) async {
  final windows = AppWindows.of(context);
  await report('windows available', () => windows.available);
  await report('windows open', () {
    final handle = windows.open(
      WindowRequest(
        kind: 'check',
        title: 'Check',
        builder: (_) => const SizedBox(),
      ),
    );
    return '$handle, lastRefusal ${windows.lastRefusal}';
  });
  await report('windows fullscreen', () => WindowFullscreen.of(context));
  await report('windows attended', () => windows.attended.value);
}

Future<void> copy(BuildContext context) async {
  await report('copyText', () => copyText(context, 'copied by caney'));
  await report('clipboardText', () async {
    final answer = await clipboardText(context);
    return answer is PastedText ? 'PastedText "${answer.text}"' : answer;
  });
}

/// The system's keys and the pointer's lock, asked while the field inside has the focus.
class InputPage extends StatelessWidget {
  const InputPage({super.key});

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Keys and pointer')),
    body: SystemKeysArea(
      child: PointerLockArea(
        onMotion: (delta) => debugPrint('lab motion: $delta'),
        child: Center(
          child: Builder(
            builder: (context) => Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                const TextField(autofocus: true),
                FilledButton(
                  onPressed: () async {
                    final lock = PointerLock.of(context);
                    await report('pointer available', () => lock.available);
                    await report('pointer request', lock.request);
                    await Future<void>.delayed(const Duration(seconds: 1));
                    await report('pointer locked', () => lock.value);
                    await report('pointer release', lock.release);
                    await report('system keys', () => systemKeys.value);
                  },
                  child: const Text('Ask for the pointer and the keys'),
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}

/// Fields low on a page, where the on-screen keyboard comes over them unless something makes room.
/// A row with a menu of its own, opened by a held finger.
class _Held extends StatelessWidget {
  const _Held();

  @override
  Widget build(BuildContext context) => MenuArea(
    items: () => [
      for (var i = 1; i <= 3; i++)
        ShellMenuItem(label: 'Held entry $i', onPressed: () {}),
    ],
    child: ListTile(title: const Text('Hold for a menu'), onTap: () {}),
  );
}

class FieldsPage extends StatelessWidget {
  const FieldsPage({super.key});

  @override
  Widget build(BuildContext context) => const Material(
    child: Column(
      mainAxisAlignment: MainAxisAlignment.end,
      children: [
        _Held(),
        Padding(padding: EdgeInsets.all(16), child: Text('A field at the end')),
        Padding(
          padding: EdgeInsets.all(16),
          child: TextField(
            decoration: InputDecoration(
              border: OutlineInputBorder(),
              labelText: 'Low field',
            ),
          ),
        ),
      ],
    ),
  );
}

void signIn(BuildContext context) => unawaited(
  Navigator.of(context, rootNavigator: true).push(
    MaterialPageRoute<void>(
      builder: (context) => Scaffold(
        body: SignInScreen(
          brand: const SignInBrand(name: 'Example Works'),
          methods: const [
            SignInMethod(SignInMethodKind.password, 'Password'),
            SignInMethod(SignInMethodKind.passkey, 'Passkey'),
          ],
          callbacks: SignInCallbacks(
            password: (account, password) async => password == 'demo'
                ? const SignedIn()
                : const SignInRefused('Wrong account or password.'),
            passkey: (account, passkeys) async =>
                const SignInRefused('No passkey here.'),
          ),
          onSignedIn: () => Navigator.of(context).pop(),
        ),
      ),
    ),
  ),
);

void dialog(BuildContext context) => unawaited(
  showShellDialog<void>(
    context,
    builder: (context) => ShellDialog(
      title: 'A dialog',
      body: const Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text('Drawn above what is there.'),
          TextField(decoration: InputDecoration(labelText: 'A field in it')),
        ],
      ),
      actions: [
        FilledButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    ),
  ),
);

void pushPage(BuildContext context) => unawaited(
  Navigator.of(context).push(
    MaterialPageRoute<void>(
      builder: (context) => Scaffold(
        appBar: AppBar(title: const Text('A pushed page')),
        body: const Center(child: Text('Back returns from here.')),
      ),
    ),
  ),
);

/// A page that asks before it is left, with a menu of each kind on it.
void askingPage(BuildContext context) => unawaited(
  Navigator.of(context).push(
    MaterialPageRoute<void>(
      builder: (context) => PopScope<Object?>(
        canPop: false,
        onPopInvokedWithResult: (popped, _) {
          if (popped) return;
          debugPrint('lab asked');
          unawaited(
            showDialog<void>(
              context: context,
              builder: (_) =>
                  const AlertDialog(title: Text('Discard changes?')),
            ),
          );
        },
        child: Scaffold(
          appBar: AppBar(
            title: const Text('Asks before leaving'),
            actions: [
              ToolMenu(
                icon: Icons.more_vert,
                tooltip: 'More',
                items: () => [
                  ShellMenuItem(label: 'Tool entry', onPressed: () {}),
                ],
              ),
            ],
          ),
          body: Column(
            children: [
              const _Held(),
              SizedBox(
                width: 140,
                child: SegmentedChoice<int>(
                  label: 'Show',
                  options: const [
                    SegmentOption(value: 1, label: 'Everything'),
                    SegmentOption(value: 2, label: 'What failed'),
                  ],
                  selected: 1,
                  onChanged: (_) {},
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  ),
);

void palette(BuildContext context) => unawaited(
  showCommandPalette(
    context,
    items: [
      for (final name in ['Open the tasks', 'Open the reports', 'Settings'])
        CommandItem(label: name, detail: 'A command', run: () {}),
    ],
  ),
);

/// Shows a film or a live channel on the system's media session, with a picture of bytes, and logs each key that comes back.
Future<void> playing({required bool live}) async {
  void said(String key) => debugPrint('lab playing: $key');
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawRect(
    const Rect.fromLTWH(0, 0, 1600, 900),
    Paint()..color = const Color(0xffcc4400),
  );
  final image = await recorder.endRecording().toImage(1600, 900);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  NowPlaying.show(
    PlayingInfo(
      title: live ? 'The evening news' : 'A film',
      artist: live ? 'Channel 7' : '',
      pictures: [
        PlayingPicture.bytes(png!.buffer.asUint8List(), type: 'image/png'),
      ],
    ),
    PlayingKeys(
      play: () {
        said('play');
        _place(live, playing: true);
      },
      pause: () {
        said('pause');
        _place(live, playing: false);
      },
      stop: () => said('stop'),
      next: () => said('next'),
      previous: () => said('previous'),
      skip: live ? null : (by) => said('skip ${by.inSeconds}'),
      seek: live ? null : (to) => said('seek ${to.inSeconds}'),
    ),
  );
  _place(live, playing: true);
}

void _place(bool live, {required bool playing}) => NowPlaying.position(
  at: live ? Duration.zero : const Duration(minutes: 10),
  length: live ? null : const Duration(hours: 2),
  playing: playing,
);

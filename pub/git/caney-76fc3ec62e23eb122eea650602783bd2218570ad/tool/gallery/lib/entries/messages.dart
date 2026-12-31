import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const messageEntries = [
  GalleryEntry(
    'dialog',
    'Dialog',
    widgets: {'ShellDialog'},
    builder: dialog,
    size: Size(560, 230),
  ),
  GalleryEntry(
    'notices',
    'Notices',
    widgets: {'ShellNoticesScope', 'NoticeView'},
    builder: notices,
    size: Size(560, 460),
  ),
  GalleryEntry(
    'television_notice',
    'Television notices',
    widgets: {'NoticeView'},
    builder: televisionNotice,
    size: Size(640, 340),
  ),
  GalleryEntry(
    'away',
    'When the person is away',
    widgets: {'WhenAway'},
    builder: away,
    size: Size(560, 120),
  ),
  GalleryEntry(
    'times',
    'Ages, spans, sizes and rates',
    widgets: {'AgeText', 'ElapsedText', 'CountingText'},
    builder: times,
    size: Size(560, 260),
  ),
  GalleryEntry(
    'copy',
    'Copy and say so',
    widgets: {'CopyButton', 'CopyableText'},
    builder: copy,
    size: Size(560, 200),
  ),
  GalleryEntry(
    'address',
    'Open an address',
    widgets: {},
    builder: address,
    size: Size(560, 160),
  ),
  GalleryEntry(
    'confirm',
    'Ask before removing, or another step',
    widgets: {},
    builder: removal,
    size: Size(560, 120),
  ),
  GalleryEntry(
    'there_or_new',
    'A file there or to be made',
    widgets: {},
    builder: thereOrNew,
    size: Size(560, 160),
  ),
  GalleryEntry(
    'held',
    'A button held back',
    widgets: {'HeldBack'},
    builder: held,
    size: Size(560, 160),
  ),
];

//> dialog
Widget dialog(BuildContext context) => Align(
  alignment: Alignment.topCenter,
  // showShellDialog(context, builder: ...) opens it over the window.
  child: ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: 460),
    child: Card(
      color: LookTokens.of(context).raised,
      child: ShellDialog(
        title: 'Delete the run?',
        body: const Text(
          'Its 14 frames go with it. A copy in the archive stays.',
        ),
        actions: [
          TextButton(onPressed: () {}, child: const Text('Keep it')),
          FilledButton(onPressed: () {}, child: const Text('Delete')),
        ],
      ),
    ),
  ),
);
//<

//> notices
Widget notices(BuildContext context) => ListView(
  children: [
    for (final (kind, text, action) in const [
      (NoticeKind.info, 'The dome opens at 19:00', null),
      (NoticeKind.success, 'Night survey: done', null),
      (NoticeKind.warning, 'The disk has 2 GB left', 'Free some'),
      (NoticeKind.error, 'The run could not be saved', 'Try again'),
    ])
      Held(
        // In a ShellFrame: ShellNotices.of(context).show(text, kind: kind).
        () => ShellNotices()
          ..show(
            text,
            kind: kind,
            duration: ShellNotices.stays,
            action: action == null
                ? null
                : NoticeAction(label: action, onPressed: () {}),
          ),
        builder: (_, notices, _) => ShellNoticesScope(
          notices: notices,
          child: Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: NoticeView(notices: notices),
          ),
        ),
      ),
  ],
);

//<

//> television_notice
Widget televisionNotice(BuildContext context) => const _Television();

class _Television extends StatefulWidget {
  const _Television();

  @override
  State<_Television> createState() => _TelevisionState();
}

class _TelevisionState extends State<_Television> {
  final notices = ShellNotices();
  final keys = ShortcutTable([
    ShortcutSpec(
      id: 'next',
      what: 'Next channel',
      keys: 'Mod+J',
      also: {LogicalKeyboardKey.channelUp, LogicalKeyboardKey.pageUp},
      repeats: false,
    ),
  ]);
  int channel = 1;

  bool next() {
    channel = channel % 9 + 1;
    notices.show('Channel $channel', replace: true);
    return true;
  }

  @override
  void dispose() {
    notices.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ShellReachScope(
    reach: const ShellReach(steering: Steering.arrows),
    // It only listens: the button under it has the focus.
    child: Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: keys.handler({'next': next}),
      child: ColoredBox(
        color: Colors.black,
        child: Stack(
          fit: StackFit.expand,
          children: [
            const Icon(Icons.live_tv, color: Colors.white24, size: 104),
            Align(
              alignment: Alignment.topCenter,
              child: FilledButton(
                autofocus: true,
                onPressed: next,
                child: Text('Next channel · ${keys.keys('next')}'),
              ),
            ),
            Align(
              alignment: Alignment.bottomCenter,
              child: NoticeView.plain(
                notices: notices,
                style: const TextStyle(color: Colors.white, fontSize: 32),
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
//<

//> away
Widget away(BuildContext context) => Held(
  () => 'Leave the keys and the pointer alone for 5 seconds.',
  // Around the whole app; five minutes is a usual time.
  builder: (_, text, set) => WhenAway(
    after: const Duration(seconds: 5),
    onAway: (reason) => set('You were away: ${reason.name}.'),
    onBack: () => set('You are back.'),
    child: Center(child: Text(text)),
  ),
);
//<

//> times
Widget times(BuildContext context) => Held(
  DateTime.now,
  builder: (context, opened, _) {
    // In the words of the app: AppWords.of(context).
    final words = AppWords.of(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        AgeText(opened.subtract(const Duration(minutes: 3))),
        ElapsedText(opened),
        ElapsedText(opened, asClock: true),
        // One timer counts for all of them.
        CountingText((now) => 'Open for ${words.span(now.difference(opened))}'),
        Text('${words.byteSize(4404019)} · ${words.compactCount(120400)} rows'),
        Text(
          '${words.bitRate(4200000)} · '
          '${words.span(const Duration(hours: 30), largest: SpanUnit.hours)}',
        ),
      ],
    );
  },
);
//<

//> copy
Widget copy(BuildContext context) => const Column(
  mainAxisSize: MainAxisSize.min,
  children: [
    // Refused by the system, each keeps the text on screen, selected.
    CopyableText('7QK4-M2PD-91XA', tooltip: 'Copy the invitation'),
    CopyButton('flutter pub add caney', tooltip: 'Copy the command'),
    CopyButton('The report, whole.', label: 'Copy the report'),
  ],
);
//<

//> address
Widget address(BuildContext context) => Center(
  child: Wrap(
    spacing: 8,
    children: [
      for (final (label, link) in const [
        ('Ask first', 'https://bücher.example/catalogue?page=2'),
        ('A trusted host', 'https://docs.example.org/start'),
        ('Refused', 'https://bank.example@elsewhere.test/sign-in'),
      ])
        OutlinedButton(
          onPressed: () => openAddress(
            context,
            Uri.parse(link),
            trusted: const {'docs.example.org'},
          ),
          child: Text(label),
        ),
    ],
  ),
);
//<

//> confirm
Widget removal(BuildContext context) => Held(
  () => 'The run is here.',
  builder: (context, text, set) => Center(
    child: Wrap(
      spacing: 8,
      children: [
        TextButton(
          onPressed: () async {
            final yes = await confirmRemoval(
              context,
              title: 'Delete the run?',
              body: 'Its 14 frames go with it. A copy in the archive stays.',
              action: 'Delete the run',
            );
            set(yes ? 'It is gone.' : 'It was kept.');
          },
          child: Text('$text Delete…'),
        ),
        TextButton(
          onPressed: () async {
            final yes = await confirmAction(
              context,
              title: 'Sign out?',
              action: 'Sign out',
            );
            set(yes ? 'Signed out.' : 'Still signed in.');
          },
          child: const Text('Sign out…'),
        ),
      ],
    ),
  ),
);
//<

//> there_or_new
Widget thereOrNew(BuildContext context) => Held(
  () => 'No file chosen.',
  builder: (context, text, set) => Center(
    child: Column(
      mainAxisSize: MainAxisSize.min,
      spacing: 8,
      children: [
        // No button where it cannot work: a browser gives no path.
        if (!pickersGivePaths)
          const Text('This system gives no path of a file.')
        else ...[
          TextButton(
            onPressed: () async {
              final answer = await pickExistingOrNewFile(
                context,
                name: 'runs.db',
                accept: ['.db'],
              );
              if (answer case PickedNewFile(:final path)) set(path);
            },
            child: const Text('Choose the database…'),
          ),
          Text(text),
        ],
      ],
    ),
  ),
);
//<

//> held
Widget held(BuildContext context) => Held(
  () => 0,
  builder: (context, sent, set) => Center(
    child: Column(
      mainAxisSize: MainAxisSize.min,
      spacing: 8,
      children: [
        // A new key makes a new button, held back again: the second press of
        // a double click does nothing. In a dialog's actions, the same.
        HeldBack(
          key: ValueKey(sent),
          child: FilledButton(
            onPressed: () => set(sent + 1),
            child: const Text('Send'),
          ),
        ),
        Text('Sent $sent times'),
      ],
    ),
  ),
);
//<

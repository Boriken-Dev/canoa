import 'package:caney/caney.dart';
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
    'away',
    'When the person is away',
    widgets: {'WhenAway'},
    builder: away,
    size: Size(560, 120),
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

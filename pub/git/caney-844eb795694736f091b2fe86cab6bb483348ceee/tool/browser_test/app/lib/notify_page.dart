// The page `tool/browser_test/notify.mjs` drives (the test app opened with `?notify`): an `AppNotifier` and a `NotifyWhenAway` over the
// app's `AppWindows.attended`, buttons that ask, show and open a window in the click, and the same calls without one. What they did is
// read back through `window.probeNotify()`; `window.probeNotifyDo(name, json)` makes a call the script chooses, with no click behind it.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';

final notifyMode = Uri.base.queryParameters.containsKey('notify');

JSObject get _globals => globalContext;

final _keys = <int, Map<String, GlobalKey>>{};
final _log = <Map<String, Object?>>[];
final _opened = <Map<String, Object?>>[];
final _leaveLog = <String>[];
AppNotifier? _notifier;
NotifyWhenAway? _away;
AppWindows? _windows;
bool _listening = false;
bool _installed = false;

/// How many times the script's spy saw `window.focus()` called, or -1 where there is no spy.
int _focuses() {
  final spy = _globals['__spy'];
  if (!spy.isA<JSObject>()) return -1;
  final count = (spy as JSObject)['focuses'];
  return count.isA<JSNumber>() ? (count as JSNumber).toDartInt : -1;
}

AppNotifier get _app =>
    _notifier ??= AppNotifier(appName: 'caney browser test', appId: 'caney');

NotifyWhenAway get _awayNotifier =>
    _away ??= NotifyWhenAway(notifier: _app, attended: _windows!.attended);

void _leaveChanged() => _leaveLog.add(_app.leave.value.name);

Map<String, Object?> _rect(GlobalKey key) {
  final box = key.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached) return {};
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

AppNotice _notice(Map<String, Object?> json) => AppNotice(
  id: json['id'] as String? ?? 'job',
  title: json['title'] as String? ?? 'Job done',
  body: json['body'] as String?,
  silent: json['silent'] as bool? ?? false,
);

/// Makes the call [name]; each is recorded in `calls` when it ends.
Future<Object?> _do(String name, Map<String, Object?> args) async {
  final entry = <String, Object?>{'name': name, 'done': false};
  _log.add(entry);
  try {
    switch (name) {
      case 'ask':
        entry['result'] = (await _app.ask()).name;
      case 'show':
        entry['result'] = await _app.show(_notice(args));
      case 'away':
        entry['result'] = await _awayNotifier.show(_notice(args));
      case 'withdraw':
        _app.withdraw(args['id'] as String);
      case 'listen':
        if (!_listening) {
          _listening = true;
          _app.leave.addListener(_leaveChanged);
        }
      case 'unlisten':
        if (_listening) {
          _listening = false;
          _app.leave.removeListener(_leaveChanged);
        }
      case 'follow':
        _awayNotifier;
      case 'dispose':
        _away?.dispose();
        _app.dispose();
    }
  } on Object catch (error) {
    entry['error'] = '$error';
  }
  entry['done'] = true;
  return entry['result'];
}

void installNotifyGlobals() {
  if (_installed) return;
  _installed = true;
  _globals['probeNotifyDo'] = ((JSString name, JSString args) {
    return _do(
      name.toDart,
      jsonDecode(args.toDart) as Map<String, Object?>,
    ).then((value) => null).toJS;
  }).toJS;
  _globals['probeNotify'] = (() {
    return jsonEncode({
      'leave': _app.leave.value.name,
      'problem': _app.lastProblem,
      'opened': _opened,
      'leaveLog': _leaveLog,
      'calls': _log,
      'attended': _windows?.attended.value,
      'views': {
        for (final entry in _keys.entries)
          '${entry.key}': {
            for (final key in entry.value.entries) key.key: _rect(key.value),
          },
      },
    }).toJS;
  }).toJS;
  _globals['probeNotifyReset'] = (() {
    _log.clear();
    _opened.clear();
    _leaveLog.clear();
  }).toJS;
}

/// What each view of the page draws: a button for each call, in the click.
Widget notifyPanel(
  BuildContext context,
  String Function() open,
  AppWindows windows,
) {
  _windows = windows;
  installNotifyGlobals();
  _subscribed ??= _app.opened.listen(
    (id) => _opened.add({'id': id, 'focuses': _focuses()}),
  );
  final keys = _keys.putIfAbsent(
    View.of(context).viewId,
    () => {
      for (final name in const ['ask', 'show', 'away', 'open'])
        name: GlobalKey(),
    },
  );
  const style = TextStyle(fontSize: 16, color: Color(0xFF000000));
  Widget button(String name, VoidCallback onTap) => GestureDetector(
    key: keys[name],
    onTap: onTap,
    child: Container(
      padding: const EdgeInsets.all(8),
      color: const Color(0xFFDDDDDD),
      child: Text(name, style: style),
    ),
  );
  return ColoredBox(
    color: const Color(0xFFFFFFFF),
    child: Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('view ${View.of(context).viewId}', style: style),
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              button('ask', () => unawaited(_do('ask', const {}))),
              button('show', () => unawaited(_do('show', const {}))),
              button('away', () => unawaited(_do('away', const {}))),
              button('open', open),
            ],
          ),
        ],
      ),
    ),
  );
}

StreamSubscription<String>? _subscribed;

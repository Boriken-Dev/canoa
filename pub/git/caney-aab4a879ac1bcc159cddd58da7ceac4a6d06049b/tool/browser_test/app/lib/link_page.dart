// The page `tool/browser_test/instance_link.mjs` drives (the test app opened with `?link&name=...&side=first|second&me=...`): an
// InstanceLink over `pageChannel(name)`, made again whenever it ends, that serves a call (`echo`), follows or publishes a counter
// (`state`, published by the first side) and takes every hand-over offered, with a start that lasts `start` milliseconds (0 by
// default). What happened is read back through `window.probeLink()`; `window.probeLinkDo(name, json)` makes a call the script chooses.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:caney/instance_link.dart';
import 'package:flutter/widgets.dart';

final _query = Uri.base.queryParameters;
final linkMode = _query.containsKey('link');

final _name = _query['name'] ?? 'link';
final _side = _query['side'] == 'second' ? LinkSide.second : LinkSide.first;
final _me = InstanceInfo(
  id: _query['me'] ?? 'page',
  name: 'Page ${_query['me'] ?? ''}',
);
final _startMs = int.tryParse(_query['start'] ?? '') ?? 0;

InstanceLink? _link;
StatePublisher<int, int>? _publisher;
var _counter = 0;
int? _followed;
var _linked = 0;
var _refused = false;
final _ended = <String>[];
final _log = <Map<String, Object?>>[];
final _peers = <String>[];

Uint8List _bytes(String text) => Uint8List.fromList(utf8.encode(text));
String _text(Uint8List bytes) => utf8.decode(bytes);
Uint8List _int(int value) => _bytes('$value');
int _intOf(Uint8List bytes) => int.parse(_text(bytes));
const _codec = StateCodec<int, int>(
  encodeSnapshot: _int,
  decodeSnapshot: _intOf,
  encodeUpdate: _int,
  decodeUpdate: _intOf,
);

/// Links over a new page channel each time the last link ended, until a third end is refused.
Future<void> _run() async {
  for (;;) {
    final InstanceLink link;
    try {
      link = await InstanceLink.connect(
        pageChannel(_name),
        me: _me,
        side: _side,
        timeout: const Duration(seconds: 3),
      );
    } on TimeoutException {
      continue;
    } on StreamEnded catch (error) {
      if (error.reason == 'refused') {
        _refused = true;
        return;
      }
      await Future<void>.delayed(const Duration(milliseconds: 200));
      continue;
    }
    _link = link;
    _linked++;
    _peers.add(link.peer.id);
    unawaited(_serve(link));
    link.offers.listen(_take);
    if (_side == LinkSide.first) {
      _publisher = StatePublisher<int, int>(
        await link.open('state'),
        _codec,
        snapshot: () => _counter,
      );
    }
    _ended.add(await link.ended);
    _link = null;
    _publisher = null;
  }
}

Future<void> _serve(InstanceLink link) async {
  for (;;) {
    final stream = await link.accept();
    if (stream == null) return;
    switch (stream.protocol) {
      case 'echo':
        unawaited(
          CallStream.serve<String, String>(
            stream,
            decode: _text,
            encode: _bytes,
            handler: (text) => '$text, said ${_me.id}',
          ),
        );
      case 'state':
        StateStream<int, int>(stream, _codec).events.listen(
          (event) => _followed = switch (event) {
            StateSnapshot(:final state) => state,
            StateUpdate(:final update) => update,
          },
          onError: (Object _) {},
        );
      default:
        stream.close(CloseReason.refused);
    }
  }
}

Future<void> _take(HandOverOffer offer) async {
  final entry = <String, Object?>{
    'offer': offer.id,
    'kind': offer.kind,
    'from': offer.from.id,
  };
  _log.add(entry);
  entry['taken'] = await offer.take(() async {
    entry['started'] = true;
    await Future<void>.delayed(Duration(milliseconds: _startMs));
    entry['startDone'] = true;
  });
}

Future<Object?> _do(String name, Map<String, Object?> args) async {
  final link = _link;
  if (link == null) return {'error': 'no link'};
  switch (name) {
    case 'call':
      return CallStream.call<String, String>(
        link,
        'echo',
        args['text'] as String? ?? '',
        encode: _bytes,
        decode: _text,
      );
    case 'bump':
      _counter++;
      await _publisher?.update(_counter);
      return _counter;
    case 'handOver':
      final entry = <String, Object?>{'sent': args['id']};
      _log.add(entry);
      final result = await link.handOver(
        args['id'] as String,
        'draft',
        _bytes('a draft'),
        timeout: Duration(milliseconds: args['timeout'] as int? ?? 10000),
      );
      return entry['result'] = switch (result) {
        HandOverTaken() => 'taken',
        HandOverRefused(:final why) => 'refused: $why',
        HandOverWithdrawn() => 'withdrawn',
        HandOverUnknown() => 'unknown',
      };
    case 'fate':
      return (await link.fateOf(args['id'] as String)).name;
  }
  return {'error': 'no call $name'};
}

/// Starts the link and puts `probeLink` and `probeLinkDo` on the page.
void startLink() {
  globalContext['probeLink'] = (() => jsonEncode({
    'me': _me.id,
    'side': _side.name,
    'linked': _linked,
    'up': _link != null,
    'peers': _peers,
    'ended': _ended,
    'refused': _refused,
    'followed': _followed,
    'log': _log,
  }).toJS).toJS;
  globalContext['probeLinkDo'] = ((JSString name, JSString json) {
    final args = (jsonDecode(json.toDart) as Map).cast<String, Object?>();
    return _do(name.toDart, args)
        .then<String>(
          (value) => jsonEncode({'value': value}),
          onError: (Object error) => jsonEncode({'error': '$error'}),
        )
        .then((text) => text.toJS)
        .toJS;
  }).toJS;
  unawaited(_run());
}

/// What the page draws: who it is and whether it is linked.
Widget linkPage() => const _LinkPanel();

final class _LinkPanel extends StatefulWidget {
  const _LinkPanel();

  @override
  State<_LinkPanel> createState() => _LinkPanelState();
}

final class _LinkPanelState extends State<_LinkPanel> {
  late final Timer _tick = Timer.periodic(
    const Duration(milliseconds: 250),
    (_) => setState(() {}),
  );

  @override
  void initState() {
    super.initState();
    _tick;
  }

  @override
  void dispose() {
    _tick.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Directionality(
    textDirection: TextDirection.ltr,
    child: Center(
      child: Text(
        '${_me.id} (${_side.name}): ${_link == null ? 'not linked' : 'linked to ${_link!.peer.id}'}',
        style: const TextStyle(fontSize: 20, color: Color(0xff000000)),
      ),
    ),
  );
}

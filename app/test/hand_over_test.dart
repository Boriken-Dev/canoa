// A conversation going from the side panel to its full page over caney's link: the record, the files beside it, and what the page
// refuses, with the two ends joined in memory.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:caney/instance_link.dart';
import 'package:canoa/chat/attachments.dart';
import 'package:canoa/client/hand_over.dart';
import 'package:flutter_test/flutter_test.dart';

/// What a page's end did with a hand-over: what it was asked to open and to put in.
final class _Page {
  _Page(this.link, {bool Function(HandOverRecord)? knows, Future<void> Function(HandOverRecord)? open}) {
    receiver = HandOverReceiver(
      link,
      knows: (record) async => knows?.call(record) ?? true,
      open: (record) async {
        opened.add(record);
        await open?.call(record);
      },
      apply: (conversation) async => applied.add(conversation),
      fileTimeout: const Duration(seconds: 2),
    );
  }

  final InstanceLink link;
  late final HandOverReceiver receiver;
  final opened = <HandOverRecord>[];
  final applied = <HandedConversation>[];
}

Uint8List _bytes(int length, [int value = 7]) => Uint8List.fromList(List.filled(length, value));

/// The panel's platform over memory: the channel of the name it makes is one end, and the page it opens joins on the other, with
/// what [page] says to do. [opens] is whether opening the page works at all, and [joins] whether the page ever answers.
final class _Browser {
  _Browser({this.joins = true, this.opens = true, this.knows, this.open, this.connectTimeout = const Duration(seconds: 2), this.offerTimeout = const Duration(seconds: 2)}) {
    final (first, second) = memoryChannels();
    _first = first;
    _second = second;
  }

  final bool joins, opens;
  final bool Function(HandOverRecord)? knows;
  final Future<void> Function(HandOverRecord)? open;
  final Duration connectTimeout, offerTimeout;
  late final LinkChannel _first, _second;
  String? name;
  _Page? page;
  final pageReady = Completer<_Page>();

  late final platform = HandOverPlatform(channel: (_) => _first, takeName: () => null, showPage: () async => true);

  late final panel = PanelHandOver(platform, connectTimeout: connectTimeout, offerTimeout: offerTimeout);

  bool openPage(String linkName) {
    name = linkName;
    if (!opens) return false;
    if (joins) {
      unawaited(() async {
        final link = await InstanceLink.connect(_second, me: InstanceInfo(id: _pageId(), name: 'full page'), side: LinkSide.second);
        page = _Page(link, knows: knows, open: open);
        pageReady.complete(page);
      }());
    }
    return true;
  }
}

HandedConversation _conversation({
  String id = 'one',
  String text = 'Look at @notes.md and',
  List<Attachment>? attachments,
  double? fromEnd = 340,
}) => HandedConversation(
  id: id,
  host: 'sha256:aa',
  session: 's1',
  source: 'Desk',
  text: text,
  attachments: attachments ?? [Attachment.image('plan.png', 'image/png', _bytes(300 * 1024)), Attachment.text('log.txt', 'a line\nanother', mimeType: 'text/plain')],
  fromEnd: fromEnd,
);

void main() {
  group('the link name', () {
    test('has at least 128 bits, is new each time, and is something the address can carry', () {
      final names = {for (var i = 0; i < 50; i++) newLinkName()};
      expect(names, hasLength(50));
      for (final name in names) {
        expect(isLinkName(name), isTrue);
        expect(base64Url.decode(base64Url.normalize(name)).length, greaterThanOrEqualTo(16));
      }
      final address = withLinkName(Uri.parse('chrome-extension://x/ui/index.html?view=full&conversation=a%0Ab'), names.first);
      expect(address.fragment, 'link=${names.first}');
      expect(address.queryParameters['conversation'], 'a\nb');
    });

    test('is checked before it is used', () {
      expect(isLinkName(null), isFalse);
      expect(isLinkName('short'), isFalse);
      expect(isLinkName('has spaces in it, and is long enough ok'), isFalse);
      expect(isLinkName('a' * 22), isTrue);
      expect(isLinkName('a' * 65), isFalse);
    });
  });

  group('the record', () {
    test('carries the address, the draft, the place and a stream name for what has bytes, and no key or token', () {
      final encoded = encodeHandOver(_conversation());
      final record = jsonDecode(utf8.decode(encoded.record)) as Map<String, Object?>;
      expect(record['version'], handOverVersion);
      expect(record['id'], 'one');
      expect(record['conversation'], {'host': 'sha256:aa', 'session': 's1', 'source': 'Desk'});
      expect((record['draft']! as Map)['text'], 'Look at @notes.md and');
      expect(record['place'], {'fromEnd': 340.0});
      expect(encoded.files.map((file) => file.name), ['f0', 'f1']);
      final attachments = (record['draft']! as Map)['attachments'] as List;
      expect((attachments[0] as Map)['blob'], 'f0');
      expect((attachments[1] as Map)['stream'], 'f1');
      expect((attachments[1] as Map).containsKey('text'), isFalse, reason: 'a text file goes in its stream, not in the record');
      expect(encoded.record.length, lessThan(InstanceLink.maxHandOver), reason: 'the 300 KB image is not in it');
      expect(utf8.decode(encoded.record), isNot(contains('token')));
    });

    test('a mention and a file with a path stay in the record, with no stream', () {
      final encoded = encodeHandOver(
        _conversation(attachments: [Attachment.mention('src/a.dart', '/work/src/a.dart', 12), Attachment.folder('docs', '/work/docs'), Attachment.resource('page', 'mcp://x/page')]),
      );
      expect(encoded.files, isEmpty);
      final record = HandOverRecord.parse(encoded.record, 'one');
      expect(record.streams, isEmpty);
      final back = record.assemble(const {});
      expect([for (final item in back.attachments) item.kind], [AttachmentKind.file, AttachmentKind.folder, AttachmentKind.resource]);
      expect(back.attachments.first.mention, isTrue);
    });

    test('a message too long for a link is refused where it is made, with its reason', () {
      expect(() => encodeHandOver(_conversation(text: 'x' * (InstanceLink.maxHandOver + 1))), throwsA(isA<HandOverRefusal>()));
    });

    test('an empty draft at the end of the transcript has no place', () {
      final record = jsonDecode(utf8.decode(encodeHandOver(_conversation(text: '', attachments: const [], fromEnd: 0)).record)) as Map;
      expect(record.containsKey('place'), isFalse);
    });
  });

  group('a hand-over', () {
    test('moves the draft, the files and the place, once the page has opened the conversation, and the panel is told it was taken', () async {
      final browser = _Browser();
      final report = await browser.panel.run(_conversation(), open: browser.openPage);
      expect(report.end, HandOverEnd.moved);
      final page = browser.page!;
      expect(page.opened.single.host, 'sha256:aa');
      expect(page.opened.single.session, 's1');
      final got = page.applied.single;
      expect(got.text, 'Look at @notes.md and');
      expect(got.fromEnd, 340);
      expect(got.source, 'Desk');
      expect(got.attachments.map((item) => item.name), ['plan.png', 'log.txt']);
      expect(got.attachments[0].bytes, _bytes(300 * 1024), reason: 'every byte of the image came through its stream');
      expect(got.attachments[1].text, 'a line\nanother');
      expect(got.attachments[1].mimeType, 'text/plain');
      expect(page.receiver.takenIds, {'one'});
    });

    test('puts nothing in before the conversation is open', () async {
      final opening = Completer<void>();
      final browser = _Browser(open: (_) => opening.future);
      final run = browser.panel.run(_conversation(), open: browser.openPage);
      final page = await browser.pageReady.future;
      await Future<void>.delayed(const Duration(milliseconds: 200));
      expect(page.opened, hasLength(1));
      expect(page.applied, isEmpty, reason: 'start runs only after open');
      opening.complete();
      expect((await run).end, HandOverEnd.moved);
      expect(page.applied, hasLength(1));
    });

    test('a second hand-over of the same id over the same link is answered taken, and the page has put it in once', () async {
      final (first, second) = memoryChannels();
      final links = await Future.wait([
        InstanceLink.connect(first, me: const InstanceInfo(id: 'panel', name: 'side panel'), side: LinkSide.first),
        InstanceLink.connect(second, me: InstanceInfo(id: _pageId(), name: 'full page'), side: LinkSide.second),
      ]);
      final page = _Page(links[1]);
      final encoded = encodeHandOver(_conversation());
      expect(await sendHandOver(links[0], encoded, 'one'), isA<HandOverTaken>());
      expect(await sendHandOver(links[0], encoded, 'one'), isA<HandOverTaken>());
      expect(page.applied, hasLength(1));
      await links[0].close();
    });
  });

  group('what the page refuses, with its reason, and takes nothing of', () {
    Future<(HandOverReport, _Page)> hand(HandedConversation conversation, {bool Function(HandOverRecord)? knows, Future<void> Function(HandOverRecord)? open}) async {
      final browser = _Browser(knows: knows, open: open);
      final report = await browser.panel.run(conversation, open: browser.openPage);
      return (report, browser.page!);
    }

    test('a conversation of a host this browser is not paired with', () async {
      final (report, page) = await hand(_conversation(), knows: (_) => false);
      expect(report.end, HandOverEnd.refused);
      expect(report.why, contains('not paired'));
      expect(page.opened, isEmpty);
      expect(page.applied, isEmpty);
    });

    test('a conversation the host shows to one client only, in the host\'s words', () async {
      final (report, page) = await hand(
        _conversation(),
        open: (_) async => throw const HandOverRefusal('The host shows this conversation to one client only.'),
      );
      expect(report.end, HandOverEnd.refused);
      expect(report.why, 'The host shows this conversation to one client only.');
      expect(page.applied, isEmpty);
    });

    test('a hand-over of another kind', () async {
      final (first, second) = memoryChannels();
      final links = await Future.wait([
        InstanceLink.connect(first, me: const InstanceInfo(id: 'panel', name: 'side panel'), side: LinkSide.first),
        InstanceLink.connect(second, me: InstanceInfo(id: _pageId(), name: 'full page'), side: LinkSide.second),
      ]);
      final page = _Page(links[1]);
      final result = await links[0].handOver('other', 'something.else', Uint8List.fromList(utf8.encode('{}')));
      expect(result, isA<HandOverRefused>());
      expect((result as HandOverRefused).why, contains('kind'));
      expect(page.opened, isEmpty);
      await links[0].close();
    });

    Future<HandOverResult> offerRecord(Map<String, Object?> record, {String id = 'one', List<HandedFile> files = const []}) async {
      final (first, second) = memoryChannels();
      final links = await Future.wait([
        InstanceLink.connect(first, me: const InstanceInfo(id: 'panel', name: 'side panel'), side: LinkSide.first),
        InstanceLink.connect(second, me: InstanceInfo(id: _pageId(), name: 'full page'), side: LinkSide.second),
      ]);
      _lastPage = _Page(links[1]);
      final result = await sendHandOver(links[0], EncodedHandOver(Uint8List.fromList(utf8.encode(jsonEncode(record))), files), id);
      await links[0].close();
      return result;
    }

    Map<String, Object?> record({int version = 1, Map<String, Object?>? conversation, Object? attachments, Object? text}) => {
      'version': version,
      'id': 'one',
      'conversation': conversation ?? {'host': 'sha256:aa', 'session': 's1'},
      'draft': {'text': text ?? 'hi', 'attachments': attachments ?? <Object?>[]},
    };

    test('a record of another version', () async {
      final result = await offerRecord(record(version: 2));
      expect(result, isA<HandOverRefused>());
      expect((result as HandOverRefused).why, contains('version'));
      expect(_lastPage.opened, isEmpty);
    });

    test('a record that is not one', () async {
      expect(await offerRecord({'version': 1, 'id': 'one'}), isA<HandOverRefused>());
      expect(await offerRecord(record(text: 5)), isA<HandOverRefused>());
      expect(await offerRecord(record(conversation: {'host': 'sha256:aa'})), isA<HandOverRefused>(), reason: 'no session to open');
      expect(_lastPage.opened, isEmpty);
    });

    test('a record whose id is not the offer\'s', () async {
      final result = await offerRecord({...record(), 'id': 'another'});
      expect(result, isA<HandOverRefused>());
    });

    test('more files than a message takes', () async {
      final many = [for (var i = 0; i < maxAttachments + 1; i++) {'kind': 'folder', 'name': 'f$i', 'path': '/w/$i', 'size': 0}];
      final result = await offerRecord(record(attachments: many));
      expect(result, isA<HandOverRefused>());
      expect((result as HandOverRefused).why, contains('more files'));
    });

    test('two files of one name', () async {
      final twice = [
        {'kind': 'folder', 'name': 'a', 'path': '/w/a', 'size': 0},
        {'kind': 'folder', 'name': 'a', 'path': '/w/b', 'size': 0},
      ];
      expect(await offerRecord(record(attachments: twice)), isA<HandOverRefused>());
    });

    test('an image over the composer\'s limit, naming the file', () async {
      final (report, page) = await hand(
        _conversation(attachments: [Attachment.image('huge.png', 'image/png', _bytes(maxAttachedImage + 1))]),
      );
      expect(report.end, HandOverEnd.refused);
      expect(report.why, contains('huge.png'));
      expect(report.why, contains('larger than a message can take'));
      expect(page.opened, isEmpty, reason: 'the files are checked before the conversation is opened');
    });

    test('a text file over the composer\'s limit, naming the file', () async {
      final (report, page) = await hand(_conversation(attachments: [Attachment.text('big.txt', 'x' * (maxAttachedText + 1))]));
      expect(report.end, HandOverEnd.refused);
      expect(report.why, contains('big.txt'));
      expect(page.applied, isEmpty);
    });

    test('an image of a type that is not one, and a kind of attachment it does not know', () async {
      final image = [
        {'kind': 'image', 'name': 'a.svg', 'mimeType': 'image/svg+xml', 'size': 3, 'blob': 'f0'},
      ];
      final bytes = [HandedFile('f0', _bytes(3))];
      expect((await offerRecord(record(attachments: image), files: bytes) as HandOverRefused).why, contains('a.svg'));
      final strange = [
        {'kind': 'program', 'name': 'x.exe', 'size': 3},
      ];
      expect((await offerRecord(record(attachments: strange)) as HandOverRefused).why, contains('x.exe'));
    });

    test('a file the record names and the link never carried', () async {
      final named = [
        {'kind': 'text', 'name': 'log.txt', 'size': 3, 'stream': 'f0'},
      ];
      final (first, second) = memoryChannels();
      final links = await Future.wait([
        InstanceLink.connect(first, me: const InstanceInfo(id: 'panel', name: 'side panel'), side: LinkSide.first),
        InstanceLink.connect(second, me: InstanceInfo(id: _pageId(), name: 'full page'), side: LinkSide.second),
      ]);
      final page = _Page(links[1]);
      final result = await sendHandOver(links[0], EncodedHandOver(Uint8List.fromList(utf8.encode(jsonEncode(record(attachments: named)))), const []), 'one');
      expect(result, isA<HandOverRefused>());
      expect((result as HandOverRefused).why, contains('did not arrive'));
      expect(page.opened, isEmpty);
      await links[0].close();
    });
  });

  group('what goes wrong leaves the panel as it was', () {
    test('a page that could not be opened', () async {
      final browser = _Browser(opens: false);
      final report = await browser.panel.run(_conversation(), open: browser.openPage);
      expect(report.end, HandOverEnd.notOpened);
    });

    test('a page that never answers, closed before it took it', () async {
      final browser = _Browser(joins: false, connectTimeout: const Duration(milliseconds: 300));
      final report = await browser.panel.run(_conversation(), open: browser.openPage);
      expect(report.end, HandOverEnd.noAnswer);
    });

    test('a page not ready in time: the offer is withdrawn, and a take that comes later is false and runs nothing', () async {
      final opening = Completer<void>();
      final browser = _Browser(open: (_) => opening.future, offerTimeout: const Duration(milliseconds: 300));
      final report = await browser.panel.run(_conversation(), open: browser.openPage);
      expect(report.end, HandOverEnd.withdrawn);
      opening.complete();
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(browser.page!.applied, isEmpty);
    });

    test('the link ends in between: the panel keeps it and is told it does not know', () async {
      late _Browser browser;
      browser = _Browser(open: (_) async => browser.page!.link.close());
      final report = await browser.panel.run(_conversation(), open: browser.openPage);
      expect(report.end, HandOverEnd.unknown);
      expect(browser.page!.applied, isEmpty);
    });

    test('a message too long to carry never opens a link', () async {
      final browser = _Browser();
      final report = await browser.panel.run(_conversation(text: 'x' * (InstanceLink.maxHandOver + 1)), open: browser.openPage);
      expect(report.end, HandOverEnd.tooLong);
      expect(browser.name, isNull, reason: 'the page was not opened for it');
    });
  });
}

late _Page _lastPage;

// The page's own id, as each page makes one: a link remembers the hand-overs it took by it, for as long as the program runs.
var _pages = 0;
String _pageId() => 'page-${_pages++}';

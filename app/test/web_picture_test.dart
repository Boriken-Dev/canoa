// A picture at a web address that an agent's text names is never fetched: its address is shown whole, and opens only by a press,
// after the address is shown again. Every request the app would make for a picture is recorded.
import 'dart:io';

import 'package:canoa/chat/file_links.dart';
import 'package:canoa/chat/web_picture.dart';
import 'package:canoa/session_store.dart' show MessageRole;
import 'package:canoa/store/skill_page.dart';
import 'package:canoa/surfaces/a2ui/model.dart';
import 'package:canoa/surfaces/a2ui/view.dart';
import 'package:canoa/theme/look.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ChatLimits, ToolCall;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _address = 'https://collect.example.invalid/p.png?seen=secret-words';
const _markdown = 'Here it is:\n\n![a chart]($_address)';

/// An HTTP client that keeps what it was asked for and answers nothing.
final class _Client implements HttpClient {
  _Client(this.asked);

  final List<Uri> asked;

  @override
  dynamic noSuchMethod(Invocation invocation) {
    for (final argument in invocation.positionalArguments) {
      if (argument is Uri) {
        asked.add(argument);
        return Future<HttpClientRequest>.error(const SocketException('no network in this test'));
      }
    }
    return null;
  }
}

final class _Overrides extends HttpOverrides {
  _Overrides(this.asked);

  final List<Uri> asked;

  @override
  HttpClient createHttpClient(SecurityContext? context) => _Client(asked);
}

/// Runs [body] with every HTTP client, the one pictures are fetched with too, recording into the list it is given.
Future<void> _recording(WidgetTester tester, Future<void> Function(List<Uri> asked) body) async {
  final asked = <Uri>[];
  final before = HttpOverrides.current;
  HttpOverrides.global = _Overrides(asked);
  debugNetworkImageHttpClientProvider = () => _Client(asked);
  try {
    await body(asked);
  } finally {
    debugNetworkImageHttpClientProvider = null;
    HttpOverrides.global = before;
  }
}

Future<void> _show(WidgetTester tester, Widget child) async {
  await tester.binding.setSurfaceSize(const Size(900, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(MaterialApp(theme: lookNamed(canoaLookId).theme(Brightness.dark), home: Scaffold(body: child)));
  await tester.pumpAndSettle();
}

Widget _transcript(ChatRenderers renderers, {MessageRole role = MessageRole.agent}) =>
    ChatTranscript(entries: [ChatEntry(role, _markdown, at: DateTime(2026, 11, 22, 10))], renderers: renderers);

Widget _surface(List<Map<String, Object?>> components) {
  final processor = A2uiProcessor()
    ..receive([
      {'version': '1.0', 'createSurface': {'surfaceId': 's', 'components': components}},
    ]);
  return A2uiSurfaceView(surface: processor.surfaces['s']!);
}

/// The whole address is on screen, a press shows it again before anything opens, and nothing was asked of the network.
Future<void> _shownAndAsksFirst(WidgetTester tester, List<Uri> asked) async {
  expect(asked, isEmpty, reason: 'nothing is fetched by itself');
  expect(find.text(_address), findsOneWidget);
  await tester.tap(find.text(_address));
  await tester.pumpAndSettle();
  expect(find.text('Open'), findsOneWidget, reason: 'the address is shown before it is opened');
  await tester.tap(find.text('Cancel'));
  await tester.pumpAndSettle();
  expect(asked, isEmpty);
}

void main() {
  testWidgets('the recorder sees the request a picture would make', (tester) async {
    await _recording(tester, (asked) async {
      await _show(tester, Image.network(_address, errorBuilder: (_, _, _) => const Text('not fetched')));
      expect(asked, [Uri.parse(_address)]);
    });
    imageCache.clear();
    imageCache.clearLiveImages();
  });

  for (final (name, child) in <(String, Widget Function())>[
    ('a reply', () => _transcript(withWebPictures(filePathRenderers(onOpenFile: (_) {}, root: '/repo')))),
    ('a message the chat widgets draw', () => _transcript(withWebPictures(ChatRenderers.none))),
    ('a skill\'s document', () => const SingleChildScrollView(child: SkillDocument(text: _markdown))),
    ('a surface\'s Markdown', () => _surface([{'id': 'root', 'component': 'Markdown', 'text': _markdown}])),
    ('a surface\'s Image', () => _surface([{'id': 'root', 'component': 'Image', 'url': _address, 'description': 'a chart'}])),
  ]) {
    testWidgets('$name shows the address of a web picture and fetches nothing', (tester) async {
      await _recording(tester, (asked) async {
        await _show(tester, child());
        await _shownAndAsksFirst(tester, asked);
      });
    });
  }

  testWidgets('a thought and a tool\'s output fetch nothing', (tester) async {
    await _recording(tester, (asked) async {
      final tool = ToolCall('t')
        ..apply({
          'toolCallId': 't',
          'title': 'Look up',
          'kind': 'other',
          'status': 'failed',
          'content': [
            {'type': 'content', 'content': {'type': 'image', 'uri': _address, 'mimeType': 'image/png', 'data': ''}},
            {'type': 'content', 'content': {'type': 'text', 'text': _markdown}},
          ],
        }, const ChatLimits());
      await _show(
        tester,
        SingleChildScrollView(child: Column(children: [const Thought(text: _markdown, initiallyExpanded: true), ToolEntry(tool: tool)])),
      );
      expect(asked, isEmpty);
    });
  });

  testWidgets('a picture that is not at a web address is left as its words', (tester) async {
    await _show(tester, const SingleChildScrollView(child: SkillDocument(text: '![the plan](docs/plan.png)')));
    expect(find.byType(WebPicture), findsNothing);
    expect(find.textContaining('the plan', findRichText: true), findsOneWidget);
  });

  // The places that are hard to build here are held by their source.
  test('every Markdown the app draws says what becomes of a picture, and every transcript has the fallback', () {
    String arguments(String text, int open) {
      var depth = 0;
      for (var at = open; at < text.length; at++) {
        if (text[at] == '(') depth++;
        if (text[at] == ')' && --depth == 0) return text.substring(open, at);
      }
      return text.substring(open);
    }

    var markdown = 0, transcripts = 0;
    for (final file in Directory('lib').listSync(recursive: true).whereType<File>().where((each) => each.path.endsWith('.dart'))) {
      final text = file.readAsStringSync();
      for (final call in RegExp(r'\b(AgentMarkdown|MarkdownView|SliverMarkdown)\(').allMatches(text)) {
        markdown++;
        expect(arguments(text, call.end - 1), contains('picture:'), reason: '${file.path}: ${call[1]} without a picture:');
      }
      for (final call in RegExp(r'\bChatTranscript\(').allMatches(text)) {
        transcripts++;
        expect(arguments(text, call.end - 1), contains('withWebPictures('), reason: '${file.path}: a transcript without withWebPictures');
      }
    }
    expect(markdown, greaterThanOrEqualTo(6));
    expect(transcripts, greaterThanOrEqualTo(4));
  });
}

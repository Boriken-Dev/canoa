// A conversation going from the extension's side panel to its full page, once, over caney's link between two instances: what
// the page cannot read from the host (the draft, the place in the transcript, the files chosen and not sent) and the address of
// the conversation, which it opens itself. Nothing is kept in step afterwards, and no key, token or pairing goes over.
import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:caney/instance_link.dart';

import '../chat/attachments.dart';
import '../l10n/app_text.dart';

/// What a hand-over of a conversation is called, and the version of its record.
const String handOverKind = 'canoa.conversation';
const int handOverVersion = 1;

/// The protocol of each stream that carries a file beside the record; its metadata is the name the record gives it.
const String handOverFileProtocol = 'canoa/hand-over-file';

/// The address fragment that names the link, which the page takes out of its address at once.
const String handOverFragment = 'link=';

/// The most files a record may name, and the most bytes of one.
const int handOverMaxFiles = maxAttachments;
const int handOverMaxFile = maxAttachedImage;

final _linkName = RegExp(r'^[A-Za-z0-9_-]{22,64}$');

/// A name for a link: 192 random bits, base64url, made for one hand-over.
String newLinkName([Random? random]) {
  final draw = random ?? Random.secure();
  return base64Url.encode([for (var i = 0; i < 24; i++) draw.nextInt(256)]).replaceAll('=', '');
}

/// Whether [name] is a name [newLinkName] could have made.
bool isLinkName(String? name) => name != null && _linkName.hasMatch(name);

/// [address] with the link's [name] in its fragment.
Uri withLinkName(Uri address, String name) => address.replace(fragment: '$handOverFragment$name');

/// Why a hand-over cannot be made or taken, in words for the person.
final class HandOverRefusal implements Exception {
  const HandOverRefusal(this.why);
  final String why;
  @override
  String toString() => why;
}

/// What goes from the panel to the page. A conversation of a host is named by the host's peer id and its session id; the
/// assistant's by [assistant]; [source] is the label of the source it runs, as the panel shows it.
final class HandedConversation {
  const HandedConversation({
    required this.id,
    this.host,
    this.session,
    this.assistant = false,
    this.source,
    this.text = '',
    this.attachments = const [],
    this.fromEnd,
  });

  /// The hand-over's own id.
  final String id;
  final String? host, session, source;
  final bool assistant;

  /// What the composer holds: the message, with its mentions and what was quoted into it, which are text.
  final String text;

  /// The files chosen and not sent, and the mentions that name something.
  final List<Attachment> attachments;

  /// How far from the end of the transcript the person had scrolled; null or 0 is at the end.
  final double? fromEnd;
}

/// A file that goes beside the record, as a stream of the same link.
final class HandedFile {
  const HandedFile(this.name, this.bytes);
  final String name;
  final Uint8List bytes;
}

/// The record that is `what` of the offer, and the files it names.
final class EncodedHandOver {
  const EncodedHandOver(this.record, this.files);
  final Uint8List record;
  final List<HandedFile> files;
}

/// [conversation] as a record and its files. Throws [HandOverRefusal] when the record would be more than a link carries.
EncodedHandOver encodeHandOver(HandedConversation conversation) {
  final files = <HandedFile>[];
  final kept = <Map<String, Object?>>[];
  for (final attachment in conversation.attachments) {
    final name = 'f${files.length}';
    switch (attachment.kind) {
      case AttachmentKind.image:
        final bytes = attachment.bytes;
        if (bytes == null) continue;
        files.add(HandedFile(name, Uint8List.fromList(bytes)));
        kept.add(attachment.toJson(blob: name));
      case AttachmentKind.text:
        final text = attachment.text;
        if (text == null) continue;
        files.add(HandedFile(name, Uint8List.fromList(utf8.encode(text))));
        kept.add({...attachment.toJson()..remove('text'), 'stream': name});
      case AttachmentKind.file || AttachmentKind.folder || AttachmentKind.resource:
        kept.add(attachment.toJson());
    }
  }
  final fromEnd = conversation.fromEnd;
  final record = Uint8List.fromList(
    utf8.encode(
      jsonEncode({
        'version': handOverVersion,
        'id': conversation.id,
        'conversation': {
          if (conversation.assistant) 'assistant': true,
          'host': ?conversation.host,
          'session': ?conversation.session,
          'source': ?conversation.source,
        },
        'draft': {'text': conversation.text, 'attachments': kept},
        if (fromEnd != null && fromEnd > 0) 'place': {'fromEnd': fromEnd},
      }),
    ),
  );
  if (record.length > InstanceLink.maxHandOver) {
    throw HandOverRefusal(AppText.current('handover.why_long'));
  }
  return EncodedHandOver(record, files);
}

/// A record read, with the files it names not yet read.
final class HandOverRecord {
  HandOverRecord._(this.id, this.host, this.session, this.assistant, this.source, this.text, this._attachments, this.fromEnd);

  final String id;
  final String? host, session, source;
  final bool assistant;
  final String text;
  final double? fromEnd;
  final List<Map<String, Object?>> _attachments;

  /// The name of the file whose bytes come in the stream [stream].
  String fileNamed(String stream) => [
    for (final json in _attachments) if (_streamOf(json) == stream) json['name']! as String,
  ].firstOrNull ?? stream;

  /// The names of the streams the record's files come in.
  List<String> get streams => [for (final json in _attachments) ?_streamOf(json)];

  static String? _streamOf(Map<String, Object?> json) => (json['stream'] ?? json['blob']) as String?;

  /// Reads [what], which came as the offer [id]. Throws [HandOverRefusal] for anything that is not a record of this kind and
  /// version, or that names more than a message takes.
  static HandOverRecord parse(Uint8List what, String id) {
    final Object? json;
    try {
      json = jsonDecode(utf8.decode(what));
    } on FormatException {
      throw HandOverRefusal(AppText.current('handover.why_read'));
    }
    if (json is! Map<String, Object?>) throw HandOverRefusal(AppText.current('handover.why_read'));
    if (json['version'] != handOverVersion) {
      throw HandOverRefusal(AppText.current('handover.why_version'));
    }
    if (json['id'] != id) throw HandOverRefusal(AppText.current('handover.why_read'));
    final conversation = json['conversation'];
    final draft = json['draft'];
    if (conversation is! Map<String, Object?> || draft is! Map<String, Object?>) {
      throw HandOverRefusal(AppText.current('handover.why_read'));
    }
    final assistant = conversation['assistant'] == true;
    final host = conversation['host'], session = conversation['session'], source = conversation['source'];
    if (!assistant && (host is! String || host.isEmpty || session is! String || session.isEmpty)) {
      throw HandOverRefusal(AppText.current('handover.why_address'));
    }
    if (source != null && source is! String) throw HandOverRefusal(AppText.current('handover.why_read'));
    final text = draft['text'];
    final list = draft['attachments'];
    if (text is! String || list is! List) throw HandOverRefusal(AppText.current('handover.why_read'));
    if (list.length > handOverMaxFiles) {
      throw HandOverRefusal(AppText.current('handover.why_many'));
    }
    final attachments = <Map<String, Object?>>[];
    final names = <String>{};
    for (final each in list) {
      if (each is! Map<String, Object?>) throw HandOverRefusal(AppText.current('handover.why_read'));
      final name = each['name'];
      if (name is! String || name.isEmpty || name.length > 255 || !names.add(name)) {
        throw HandOverRefusal(AppText.current('handover.why_names'));
      }
      attachments.add(each);
    }
    final place = json['place'];
    double? fromEnd;
    if (place != null) {
      final value = place is Map<String, Object?> ? place['fromEnd'] : null;
      if (value is! num || !value.isFinite || value < 0) throw HandOverRefusal(AppText.current('handover.why_read'));
      fromEnd = value.toDouble();
    }
    final streams = [for (final json in attachments) ?_streamOf(json)];
    if (streams.toSet().length != streams.length) throw HandOverRefusal(AppText.current('handover.why_read'));
    return HandOverRecord._(id, assistant ? null : host as String, assistant ? null : session as String, assistant, source as String?, text, attachments, fromEnd);
  }

  /// The conversation with its files, from the bytes of the streams [files] names. Throws [HandOverRefusal] for a file over the
  /// limits a message has, or one that is not what the record says.
  HandedConversation assemble(Map<String, Uint8List> files) {
    final out = <Attachment>[];
    for (final json in _attachments) {
      final name = json['name'] as String;
      final stream = _streamOf(json);
      final kind = json['kind'];
      final bytes = stream == null ? null : files[stream];
      if (stream != null && bytes == null) throw HandOverRefusal(AppText.current('handover.why_missing', {'name': name}));
      final map = {...json};
      switch (kind) {
        case 'image':
          if (bytes!.length > maxAttachedImage) throw HandOverRefusal(AppText.current('handover.why_image_big', {'name': name}));
          if (!const {'image/png', 'image/jpeg', 'image/gif', 'image/webp'}.contains(json['mimeType'])) {
            throw HandOverRefusal(AppText.current('handover.why_image_type', {'name': name}));
          }
        case 'text':
          if (bytes!.length > maxAttachedText) throw HandOverRefusal(AppText.current('handover.why_text_big', {'name': name}));
          try {
            map['text'] = utf8.decode(bytes);
          } on FormatException {
            throw HandOverRefusal(AppText.current('handover.why_not_text', {'name': name}));
          }
        case 'file' || 'folder' || 'resource':
          if (stream != null) throw HandOverRefusal(AppText.current('handover.why_stream', {'name': name}));
        default:
          throw HandOverRefusal(AppText.current('handover.why_attachment', {'name': name}));
      }
      final attachment = Attachment.fromJson(map, blob: (blob) => files[blob]);
      if (attachment == null) throw HandOverRefusal(AppText.current('handover.why_unread', {'name': name}));
      out.add(attachment);
    }
    return HandedConversation(
      id: id,
      host: host,
      session: session,
      assistant: assistant,
      source: source,
      text: text,
      attachments: out,
      fromEnd: fromEnd,
    );
  }
}

/// Offers [conversation] over [link] and answers what it came to. The files go in streams of the link beside the offer, and are
/// ended when it was not taken.
Future<HandOverResult> sendHandOver(InstanceLink link, EncodedHandOver encoded, String id, {Duration timeout = const Duration(seconds: 60)}) async {
  final streams = <MuxStream>[];
  try {
    for (final file in encoded.files) {
      final stream = await link.open(handOverFileProtocol, Uint8List.fromList(utf8.encode(file.name)));
      streams.add(stream);
      // A file that cannot be sent is not reported here: the page does not take what it did not read, and says so in the answer.
      unawaited(_sendFile(stream, file.bytes).then((_) {}, onError: (Object _) {}));
    }
    return await link.handOver(id, handOverKind, encoded.record, timeout: timeout);
  } finally {
    for (final stream in streams) {
      stream.close();
    }
  }
}

Future<void> _sendFile(MuxStream stream, Uint8List bytes) async {
  const chunk = 64 * 1024;
  for (var at = 0; at < bytes.length; at += chunk) {
    await stream.send(Uint8List.sublistView(bytes, at, min(bytes.length, at + chunk)));
  }
  await stream.finish();
}

/// What the panel's attempt came to; anything but [moved] leaves the panel as it was.
enum HandOverEnd {
  /// The page has it: the panel lets go.
  moved,

  /// The page could not be opened.
  notOpened,

  /// The record is more than a link carries.
  tooLong,

  /// The page did not answer: it was closed, or did not load in time.
  noAnswer,

  /// The page said no; [HandOverReport.why] is its reason.
  refused,

  /// The offer was withdrawn: the page was not ready in time.
  withdrawn,

  /// The link ended before the page answered: it may have the conversation too.
  unknown,
}

/// [HandOverEnd] with the page's own words when it refused.
final class HandOverReport {
  const HandOverReport(this.end, [this.why]);
  final HandOverEnd end;
  final String? why;
}

/// What a platform gives the hand-over: the channel of two pages of one browser and origin, the name this page's address came
/// with (once), and the way back to the other page.
final class HandOverPlatform {
  const HandOverPlatform({required this.channel, required this.takeName, required this.showPage});

  /// The channel named [name].
  final LinkChannel Function(String name) channel;

  /// The link name this page was opened with, taken out of its address; null the second time, and for a page opened without one.
  final String? Function() takeName;

  /// Brings the full page forward; false when none is open.
  final Future<bool> Function() showPage;
}

/// The panel's end: makes the link, opens the page, offers the conversation.
final class PanelHandOver {
  PanelHandOver(this.platform, {this.connectTimeout = const Duration(seconds: 60), this.offerTimeout = const Duration(seconds: 60)});

  final HandOverPlatform platform;

  /// How long the page has to load and answer, and then to open the conversation.
  final Duration connectTimeout, offerTimeout;

  /// Hands [conversation] over. [open] opens the full page with the link's name in its address; false when it could not.
  Future<HandOverReport> run(HandedConversation conversation, {required bool Function(String name) open}) async {
    final EncodedHandOver encoded;
    try {
      encoded = encodeHandOver(conversation);
    } on HandOverRefusal catch (refusal) {
      return HandOverReport(HandOverEnd.tooLong, refusal.why);
    }
    final name = newLinkName();
    final channel = platform.channel(name);
    Object? failure;
    final connecting = InstanceLink.connect(
      channel,
      me: InstanceInfo(id: newLinkName(), name: 'side panel'),
      side: LinkSide.first,
      timeout: connectTimeout,
    ).then<InstanceLink?>((link) => link, onError: (Object error) {
      failure = error;
      return null;
    });
    if (!open(name)) {
      await channel.close();
      await connecting;
      return const HandOverReport(HandOverEnd.notOpened);
    }
    final link = await connecting;
    if (link == null) return HandOverReport(HandOverEnd.noAnswer, '$failure');
    try {
      final result = await sendHandOver(link, encoded, conversation.id, timeout: offerTimeout);
      return switch (result) {
        HandOverTaken() => const HandOverReport(HandOverEnd.moved),
        HandOverRefused(:final why) => HandOverReport(HandOverEnd.refused, why),
        HandOverWithdrawn() => const HandOverReport(HandOverEnd.withdrawn),
        HandOverUnknown() => const HandOverReport(HandOverEnd.unknown),
      };
    } on StreamEnded {
      return const HandOverReport(HandOverEnd.unknown);
    } finally {
      await link.close();
    }
  }
}

/// A stream carried more than a file can be.
final class _TooLarge implements Exception {
  const _TooLarge();
}

/// The page's end: takes the offers of one link. What arrives is data, so a record of another kind or version, one that names
/// more than a message takes, an address [knows] does not, or a file over the limits is refused with its reason, and nothing is
/// asked of [open] before then.
final class HandOverReceiver {
  HandOverReceiver(
    this.link, {
    required this.knows,
    required this.open,
    required this.apply,
    this.fileTimeout = const Duration(seconds: 30),
  }) {
    _offers = link.offers.listen((offer) => unawaited(_offer(offer)));
    unawaited(_accept());
  }

  final InstanceLink link;

  /// Whether the page can open the conversation [conversation] names: it is of a host this browser is paired with.
  final Future<bool> Function(HandOverRecord conversation) knows;

  /// Opens the conversation in this page, ready for [apply]. Throws [HandOverRefusal] with the reason when it cannot, such as a
  /// host that shows a conversation to one client only.
  final Future<void> Function(HandOverRecord conversation) open;

  /// Puts the draft, the files and the place in; once, after the conversation is open and the sender has said go.
  final Future<void> Function(HandedConversation conversation) apply;

  /// How long the files of an offer have to arrive.
  final Duration fileTimeout;

  late final StreamSubscription<HandOverOffer> _offers;
  final _files = <String, Completer<Uint8List>>{};
  final _taken = <String>{};

  /// Ids this page took, so a second offer of one is the link's to answer and never run twice here.
  Set<String> get takenIds => Set.unmodifiable(_taken);

  Completer<Uint8List> _file(String name) => _files.putIfAbsent(name, () {
    final completer = Completer<Uint8List>();
    // Nobody may ever ask for it: the error then is not an unhandled one.
    unawaited(completer.future.then((_) {}, onError: (Object _) {}));
    return completer;
  });

  /// Reads every stream the other end opens for a file, as it arrives, so none waits for an offer to be looked at.
  Future<void> _accept() async {
    try {
      for (;;) {
        final stream = await link.accept();
        if (stream == null) return;
        if (stream.protocol != handOverFileProtocol || _files.length >= handOverMaxFiles * 2) {
          stream.close(CloseReason.refused);
          continue;
        }
        unawaited(_read(stream));
      }
    } on Object {
      // The link ended.
    }
  }

  Future<void> _read(MuxStream stream) async {
    final name = utf8.decode(stream.metadata, allowMalformed: true);
    final completer = _file(name);
    final into = BytesBuilder(copy: false);
    try {
      for (;;) {
        final part = await stream.receive();
        if (part == null) break;
        into.add(part);
        if (into.length > handOverMaxFile) {
          stream.close(CloseReason.refused);
          if (!completer.isCompleted) completer.completeError(const _TooLarge());
          return;
        }
      }
      if (!completer.isCompleted) completer.complete(into.takeBytes());
    } on Object catch (error) {
      if (!completer.isCompleted) completer.completeError(error);
    }
  }

  Future<void> _offer(HandOverOffer offer) async {
    try {
      if (offer.kind != handOverKind) throw HandOverRefusal(AppText.current('handover.why_kind'));
      final record = HandOverRecord.parse(offer.what, offer.id);
      if (!await knows(record)) throw HandOverRefusal(AppText.current('handover.why_host'));
      final files = <String, Uint8List>{};
      for (final name in record.streams) {
        try {
          files[name] = await _file(name).future.timeout(fileTimeout, onTimeout: () => throw HandOverRefusal(AppText.current('handover.why_late')));
        } on _TooLarge {
          throw HandOverRefusal(AppText.current('handover.why_big', {'name': record.fileNamed(name)}));
        }
      }
      final conversation = record.assemble(files);
      for (final name in files.keys) {
        _files.remove(name);
      }
      await open(record);
      final taken = await offer.take(() => apply(conversation));
      if (taken) _taken.add(offer.id);
    } on HandOverRefusal catch (refusal) {
      offer.refuse(refusal.why);
    } on Object catch (error) {
      offer.refuse(_bounded('$error'));
    }
  }

  static String _bounded(String text) => text.length > 120 ? '${text.substring(0, 120)}…' : text;

  /// Stops listening; the link is the caller's.
  Future<void> close() => _offers.cancel();
}

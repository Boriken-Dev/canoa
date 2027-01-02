// How the page that hosts the app asks for it: the whole app, or the chat alone with the sessions of what the host page is
// showing first. The extension's side panel and an Office task pane both ask for the second.
import 'package:canoa_client/ledger/host_conversation.dart';

import 'relation.dart';

/// Which app a page shows, from its address.
///
/// `mode=chat` asks for the chat alone: the conversation and the sessions related to what is in front of the client, with no
/// workspace, terminal, Store or Settings. `relation=<kind>:<key>` (with `scope=` and `label=`) names what is in front when the
/// client knows it at load; a client that learns it later gives the app a [RelationSource] instead. `client=<kind>` says which
/// kind of client it is, which canoa.cfg may give a default loadout of its own.
final class ClientMode {
  const ClientMode({this.chatOnly = false, this.relation, this.client});

  /// The whole app.
  static const full = ClientMode();

  /// The address parameter that picks the chat alone, and its value.
  static const parameter = 'mode', chatValue = 'chat';

  /// The parameters of a relation, which a link to the whole app leaves out.
  static const relationParameters = ['relation', 'scope', 'label'];

  /// The address parameter that says which kind of client asked for the chat.
  static const clientParameter = 'client';

  /// Whether the page shows the chat alone.
  final bool chatOnly;

  /// What was in front of the client when the page loaded, if its address said.
  final Relation? relation;

  /// The kind of client the address names, as written; null when it names none. The host knows which kinds have a loadout of
  /// their own, and treats any other as a label.
  final String? client;

  /// The kind of client this is: the one the address names, else what the relation shows (a webpage's origin is a browser's, a mail
  /// conversation Outlook's); null where neither says, as for an Office document, which a Word and an Excel pane both relate to.
  String? get kind =>
      client ??
      switch (relation?.kind) {
        Relation.originKind => 'browser',
        Relation.conversationKind => 'outlook',
        _ => null,
      };

  /// The mode [address] asks for; the whole app when it asks for none.
  factory ClientMode.fromUri(Uri address) {
    final query = address.queryParameters;
    if (query[parameter] != chatValue) return full;
    return ClientMode(
      chatOnly: true,
      relation: Relation.parse(query['relation'], scope: query['scope'], label: query['label']),
      client: query[clientParameter]?.isEmpty ?? true ? null : query[clientParameter],
    );
  }

  /// The address parameter that names a conversation by ledger key or by its entry and session on the current host.
  static const conversationParameter = HostConversation.parameter;

  /// The value of [conversationParameter] that names the assistant's conversation, whose session the host names (`assistant/open`):
  /// a ledger key always holds a line break, so no key is mistaken for it.
  static const assistantConversation = 'assistant';

  /// The conversation [address] asks the whole app to open on; null when it names none.
  static String? conversationOf(Uri address) {
    final key = address.queryParameters[conversationParameter];
    return key == null || key.isEmpty ? null : key;
  }

  /// The address parameter that names an ask a link to the app brings up, as a notice on a phone has it.
  static const askParameter = 'ask';

  /// The ask [address] asks the app to bring up; null when it names none.
  static String? askOf(Uri address) {
    final id = address.queryParameters[askParameter];
    return id == null || id.isEmpty ? null : id;
  }

  /// What a [conversationParameter] value asks for: the assistant, a conversation, or nothing.
  static ConversationLink? parseConversation(String? value) => value == null || value.isEmpty
      ? null
      : value == assistantConversation
      ? const ConversationLink.assistant()
      : ConversationLink.ledger(value);

  static String? argument(List<String> args, String flag) {
    final at = args.indexOf(flag);
    if (at < 0 || at + 1 == args.length) return null;
    final value = args[at + 1];
    return value.isEmpty || value.startsWith('--') ? null : value;
  }

  /// [address] as a link to the whole app: its mode and relation dropped, `view=full` set, anything else it carries kept. With
  /// [conversation] (a ledger key) the whole app opens on that conversation.
  static Uri fullAppOf(Uri address, {String? conversation}) {
    final query = {
      for (final entry in address.queryParameters.entries)
        if (entry.key != parameter && entry.key != clientParameter && entry.key != conversationParameter && entry.key != askParameter && !relationParameters.contains(entry.key))
          entry.key: entry.value,
      'view': 'full',
      conversationParameter: ?conversation,
    };
    return address.removeFragment().replace(queryParameters: query);
  }
}

/// The conversation a link to the whole app opens on: the assistant's, or one the ledger holds under [key].
final class ConversationLink {
  const ConversationLink.assistant() : key = null;
  const ConversationLink.ledger(String this.key);

  /// The ledger key or the entry and session on the current host. Null for the assistant.
  final String? key;

  bool get isAssistant => key == null;
  HostConversation? get hostSession => key == null ? null : HostConversation.parse(key!);

  @override
  bool operator ==(Object other) => other is ConversationLink && other.key == key;

  @override
  int get hashCode => key.hashCode;
}

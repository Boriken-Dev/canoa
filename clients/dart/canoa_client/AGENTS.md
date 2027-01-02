# `canoa_client`: what a program needs of a host, without Flutter

A Dart package (`publish_to: none`) that the app (`app/`, by path) and a program that runs without Flutter share. No file in it, and
nothing it imports, needs Flutter or `dart:ui`; `test/no_flutter_test.dart` fails when one does. What tells of a change is a
`ChatNotifier` of `coqui_acp_chat` (the app gets a `Listenable` from `app/lib/listenable.dart`). Git dependencies are at the
commits `app/pubspec.yaml` names: move both together.

Check it with the SDK `tools/flutter.pin` names, in this folder: `dart pub get --enforce-lockfile`, `dart analyze`, `dart test`
(`tools/test.py` runs them when a file here changed). Import a library as `package:canoa_client/<path>`.

## The host

```dart
// control/host_link.dart: a connection to one entry of a host, whole messages each way.
abstract interface class HostLink { Stream<String> get messages; Future<void> send(String message); Future<void> close(); }
abstract interface class HostLinkSecret { Uint8List? takeLinkSecret(); }          // a host in this process
abstract interface class HostLinkBinding { Future<LinkSecretIdentity?> secretBinding(); }  // a host over the network

// control/control_client.dart: the control channel (@control) over a link.
ControlClient(HostLink link, {Duration timeout, String Function()? language});
  Future<Object?> call(String method, [Map<String, Object?> params, ControlListener? listener, Duration? wait]);
  Stream<ControlPush> get pushes;  bool get over;  Future<void> get ended;  Future<void> close();
  Future<LinkSecretIdentity?> linkSecrets();
final class ControlFailed implements Exception { int code; String message; }
String hostWords(Object error);  bool linkEnded(Object error);

// control/program_link.dart: `canoa link` as a process (dart:io lives only here). The multiplexer is the cabuya package.
ProgramLink.start(String program, {List<String> arguments = const ['link'], String? workingDirectory, Map<String, String>? environment, bool includeParentEnvironment = true, String? language});
  Future<HostLink> open(String name, {bool another = false}); // @control, @tools or an entry; another opens an independent stream
  Future<void> close();                  // closes the program's input; the host goes on
  Future<String> get ended;              // the sentence once the program has exited
final class ProgramEnded extends StateError { String message; int? exitCode; String? reason; }
String linkWords(String language, {int? code, String? reason, String? text, String stderr = ''});

// control/host_control.dart: one shared control link, opened again when the host was started anew.
typedef ControlLinkOpener = Future<HostLink> Function({required bool wait, required bool Function() closed});
HostControl(ControlLinkOpener start, {Duration wait});          // a host the program runs
HostControl.dialing(Future<HostLink> Function() dial, {Duration wait});   // a host over the network
  Future<ControlClient> ready({bool wait});  Future<ControlClient> open({bool wait});
  Stream<void> get reconnected;  void expectRestart([Duration within]);  Future<void> close();
```

## A conversation

`coqui_acp_chat` holds the conversation; these are what Canoa adds to reach an agent and what goes with a message.

| Library | Holds |
| --- | --- |
| `acp/client.dart` | `VerifiedAgent` (`VerifiedAgent.open`: no client until the peer is proven by a `VerifyAcpPeer`), `AgentDecider`, `AgentElicitor`; re-exports `coqui_acp` |
| `acp/chat_connection.dart` | `VerifiedChatConnection`: a `ChatConnection` over that client |
| `acp/delegate.dart`, `acp/delegate_targets.dart` | subagent tasks and who a conversation may hand work to |
| `acp/child_view.dart`, `acp/child_thread.dart` | the shared child tree, state labels, and transcript built from a child's own updates |
| `acp/hub_wire.dart`, `acp/mcp_list.dart`, `acp/usage_wire.dart`, `acp/message_limit.dart` | what the host says beside ACP: its hub, the MCP servers, usage and profile approvals, the message limit |
| `acp/answers.dart` | who answered a permission request: `answerDevice` (where this program's answers are given), `AnswerRecord` (the host's record: how, who, what, when); `HubWire.answerMeta(how:, rule:, then:)` is the `_meta` a program puts on an answer (`ChatSession.permissionMeta`), null unless a device is set and the host says it reads it; the hub's `HubAnswered` event brings the record |
| `acp/link_secret.dart`, `acp/secret_wire.dart`, `acp/noise_secret.dart` | the sealed secret prompts: `linkSecretIdentity`, `SecretIdentity`, `AgentSecrets` |
| `acp/local_agent.dart` | `readLocalFile`, `localFileSize` (on the web, unsupported) |
| `chat/attachments.dart` | `Attachment`, `PromptTakes`, `toAcp`, the limits |
| `chat/agent_events.dart`, `chat/modes.dart`, `chat/session_options.dart`, `chat/context_kinds.dart`, `chat/cache_lifetime.dart` | the update types, modes, options, context kinds, cache lifetimes |
| `chat/timing_log.dart` | `timingMark` |

## Agents, sources and accounts

```dart
// providers/provider_catalog.dart: the agents the host has loaded (`providers/list`).
final ProviderCatalog providerCatalog;            // a ChatNotifier
  void adopt(Object? answer);  void replace(...);  void failed(String reason);  void clear();
  AgentProvider? byId(String? id);  AgentProvider? resolve(String? name);  String titleOf(String id);
// sources/agent_marks.dart: a vendor's mark as data; a colour is 0xAARRGGBB, null for the text's.
AgentMark? parseMarkSvg(String svg);
// sources/sources.dart, sources/source_choices.dart: what can be started, and what it offers.
AgentSource.hosted(String hostEntry, {...});  List<AgentSource> hostedSources(Iterable<HostListening> serving);
String sourceKey(AgentSource source);  SourceCheck, SourceState, reconcileRows(...)
SourceChoices, ModelChoice, ChoicesLoader, AccountChoicesLoader
  // a failed or empty reading keeps the last good list: isStale, staleBecause, staleAgeSeconds(now), keptOnFailure(reason, now); unreached: the host gave no answer
// acp/agent_commands.dart: AgentCommand, parseCommand, usageFor.
// control/host_listening.dart: HostListening.parse(line), what `serve` prints for an entry.
// accounts/account_models.dart: AccountProvider, AccountEntry, AccountInfo, PoolInfo, TurnAdvice, TurnRefused.
// accounts/accounts_control.dart: AccountsControl (non-interactive accounts/*, pools/* and history/account over @control).
// roles/role_models.dart: MoveLoss, RoleSkip, RoleMember, RunLimit, RoleList, RoleInfo, RoleResolution, RoleRefused, RoleEnd, RoleTarget, RoleMoved, RoleServing, RoleAskPush, RoleServedInfo, RoleAsk.
// roles/roles_host.dart: RolesHost, ControlRolesHost (with ControlRolesHost.connected).
// usage/key_spending.dart: SpendingPeriod, KeySpending.
// usage/usage_host.dart: UsageSource, UsageReader, ControlUsageSource (with .connected), UsageRow, AccountLimits, ReadNote, AccountWho, AccountModels, accountDisplayName, warnPermilleFromConfig, bucketWarnLevel, tightestBucket, lowAllowanceBucket, percentLeftOf, orderedBuckets, usageSections, formatDollars, formatGroupedDigits, formatSpan.
// usage/limit_models.dart: LimitState, LimitScope, LimitKind, LimitRow, LimitsCall, LimitsLink, LimitsOf, limitEntry, readEntry.
// What a provider takes and one sign-in as state (AccountCatalog, SignIn): coqui_acp_chat's accounts.dart.
```

## The session list

```dart
// ledger/session_ledger.dart
SessionLedger(LedgerBackend backend, {LedgerSettings settings, DateTime Function()? clock});   // a ChatNotifier
  Future<void> load();  Future<void> flush();  List<LedgerEntry> get entries;
  LedgerEntry? record({...});  LedgerEntry? find(String peerId, String sessionId);  void touch(...);  void remove(LedgerEntry);
  SourceMemory? source(String label);  void rememberChoice(String label, OptionRole role, String value);
// client/relation.dart: Relation, originRelation.  workspace/site.dart: siteFqdn, siteName, punycodeEncode.
// ledger/host_conversation.dart: HostConversation(entry, session), a handoff key resolved on the current host; at(address) makes its link.
```

## Asks: what agents left for the person

```dart
// asks/ask.dart: one ask as `asks/*` answers it. Title, details, choices, meanwhile, neededBy, references and the agent's thread
// lines are the agent's words: untrusted text.
Ask? Ask.parse(Object? data);        // null for what this program cannot read
  AskGroup get group;                // open | answered | settled (delivered, withdrawn, dismissed)
  bool later(DateTime now);  bool due(DateTime now);  List<AskChoice> get picked;
  AskKind kind;  AskState state;  AskDelivery delivery;  AskHold? hold;  String? held;  int revision;
  List<AskLine> thread;  int threadCount;   // a list gives the count alone, `asks/read` the lines
AskCounts, AskChange;                // `asks/list`'s counts; `asks/changed`: {id, revision}
// The turn the host hands an agent with the person's answers:
(String, List<String>)? askTurnOf(Map<String, Object?> update);      // its text and ask ids, from _meta["dev.boriken.canoa/turn"]
(String, List<String>)? askTurnNamed(Object? turn);                  // the same, from a `turns` member of `history/export`
Map<String, String?> askTurnBlocks(String turn, List<String> refs);  // what the text says of each ask

// asks/asks_host.dart
abstract interface class AsksHost { list, read, answer, reply, later, dismiss, reopen, sendAgain, continueNow, changes, reconnected, subscribe, dispose }
ControlAsksHost(HostControl control);               // a change names the revision of the Ask given it
ControlAsksHost.connected(ControlClient client);    // borrows a channel its caller already holds

// asks/asks_model.dart
AsksModel(AsksHost host, {DateTime Function()? now});   // a ChatNotifier; dispose closes the host
  Future<void> start();  Future<void> refresh();        // start subscribes, reads all, then follows pushes and reconnects
  bool loaded, loading, offered;  String? error;       // offered is false once the host has no asks/* method
  List<Ask> get asks;  Ask? operator [](String id);
  List<Ask> shown(AskGroup group, {String? workspace, String? session});
  int dueCount([String? session]);  bool has(String session);  List<String> get workspaces;
  AskDraft draft(String id);  write(id, text);  pick(id, choice, {on});  change(id);  keep(id);
  void openThread(id);   // reads the lines of an ask a view opens; `reconnected` also fires on `asks/changed` {missed: true}
  Future<bool> answer(id), askBack(id), decideYourself(id), later(id, until), reopen(id), sendAgain(id), continueNow(id);
  bool busy(id), continuing(id);  AskProblem? problem(id);
```

- What the person writes is held by ask id, so every view of one ask holds the same words.
- `answer` sends nothing when the ask changed since the person began (`problem(id).moved`); the next call answers it as it is then.
  A change the host refuses as stale reads the ask again and keeps the words. Picked choices are dropped when the agent offers
  others (`draft.choicesChanged`): a choice is named by its place.
- A host answers these methods to a key holding `asks` (or `services.setup`), and pushes only after `subscribe` (`asks/watch`,
  which brings `asks/changed` and no desktop notice).

## What is kept

| Library | Holds |
| --- | --- |
| `permissions/permission_rules.dart` | `PermissionRules` (a `ChatNotifier`): what the person allows without asking; `RuleSubject`, `PermissionRule`, `RuleLog`, `PermissionGuards` |
| `permissions/protected_paths.dart` | `ProtectedPaths`: the paths no rule covers |
| `ledger/ledger_backend.dart` | `LedgerBackend` (one JSON document read and written whole), `MemoryLedgerBackend` |
| `drafts/draft_store.dart` | `DraftKeeper` over a `DraftBackend` |
| `worktree/worktree.dart` | `Worktrees`, `SessionWorktree`, branch names |
| `workspace/workspace_template.dart` | `expandWorkspace`, `workspaceProblem`, `newSessionUuid` |
| `accounts/account_meta.dart` | the account, model, message limit and profile keys a message's `_meta` names |

## What goes wrong unseen

`log.dart`: `void Function(String line) clientLog`, where a draft or a list that could not be written is said. It is standard output until the
program sets it; one that draws on the terminal must, or the line lands in its picture.

## Words and names

```dart
// brand.dart: what this build is called (--dart-define).
abstract final class Brand { static const String name, shortName, id, executable, program, configFile, folder, homeDir, envPrefix; }

const AppBrand canoaBrand;  // caney_core's: {brand}, {short}, {cli}, {config_file}

// l10n/base_text.dart, l10n/roles_text.dart: the app's words by language and key.
const String baseLanguage;  const Map<String, Map<String, String>> baseStrings;
const WordPack canoaWords;  // baseStrings as caney_core's pack
// l10n/terminal_text.dart: the terminal client's sentences (`terminal.*`), spread into baseStrings.

// The lookup is caney_core's, not this package's:
//   AppWords('es', app: canoaWords, brand: canoaBrand)('nav.store')
```

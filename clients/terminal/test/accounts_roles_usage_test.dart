import 'dart:async';

import 'package:canoa_client/accounts/account_models.dart';
import 'package:canoa_client/control/control_client.dart' show ControlFailed;
import 'package:canoa_client/roles/role_models.dart';
import 'package:canoa_client/roles/roles_host.dart';
import 'package:canoa_client/usage/usage_host.dart';
import 'package:canoa_terminal/accounts_panel.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/roles_panel.dart';
import 'package:canoa_terminal/usage_panel.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;
import 'package:test/test.dart';

import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));
const _escape = Stroke.chord(Chord('Esc'));
const _pageDown = Stroke.chord(Chord('PageDown'));
final _now = DateTime(2027, 1, 2, 11, 0);
final _nowSec = _now.millisecondsSinceEpoch ~/ 1000;

final class _FakeUsageHost implements UsageSource, UsageReader {
  List<Object?> cachedLimits = const [];
  final reads = <String, Future<Object?> Function()>{};
  int readCount = 0;

  @override
  String get name => 'This host';

  @override
  Future<List<Object?>> limits() async => cachedLimits;

  @override
  Future<Object?> summary(Map<String, Object?> params) async => const {};

  @override
  Future<Object?> read(
    String name, {
    String? harness,
    bool refresh = false,
  }) async {
    readCount++;
    final fn = reads[name];
    if (fn == null) return {'account': name, 'supported': true, 'buckets': []};
    return fn();
  }
}

final class _FakeRolesHost implements RolesHost {
  RoleList listed = const RoleList();
  Object? listError;
  final Map<String, Object> resolves = {};
  final movesCtrl = StreamController<RoleMoved>.broadcast();
  final asksCtrl = StreamController<RoleAskPush>.broadcast();
  final withdrawnCtrl = StreamController<RoleEnd>.broadcast();
  final continued = <String>[];

  @override
  Future<RoleList> list() async {
    if (listError case final err?) throw err;
    return listed;
  }

  @override
  Future<RoleResolution> resolve(
    String role, {
    String? model,
    String? current,
  }) async {
    final result = resolves[role];
    if (result is Exception) throw result;
    return result as RoleResolution;
  }

  @override
  Future<void> bind({
    required String role,
    required String member,
    required String entry,
    required String session,
    required String cwd,
  }) async {}

  @override
  Future<void> unbind({
    required String entry,
    required String session,
  }) async {}

  @override
  Future<void> continueMove(String session) async => continued.add(session);

  @override
  Future<void> setRole(String name, Map<String, Object?> table) async {}

  @override
  Future<void> removeRole(String name) async {}

  @override
  Future<RoleServedInfo> served(String entry, String session) async =>
      const RoleServedInfo();

  @override
  Stream<RoleMoved> get moves => movesCtrl.stream;

  @override
  Stream<RoleAskPush> get asks => asksCtrl.stream;

  @override
  Stream<RoleEnd> get withdrawn => withdrawnCtrl.stream;

  Future<void> dispose() async {
    await movesCtrl.close();
    await asksCtrl.close();
    await withdrawnCtrl.close();
  }
}

final class _Harness {
  _Harness({TerminalSize size = (columns: 100, rows: 30), bool plain = false})
    : session = ChatSession(id: 's', agent: 'claude', sessionId: 's1'),
      screen = Screen(size),
      plain = plain {
    chat = Conversation(session)
      ..size = size
      ..plain = plain
      ..clock = () => _now;
    renderer = Renderer(screen.write, screen.size);
  }

  final ChatSession session;
  final Screen screen;
  final bool plain;
  late final Conversation chat;
  late final Renderer renderer;
  final fixed = <String>[];
  List<String> _live = const [];

  String get visible => _live.join('\n');
  String get history => fixed.join('\n');
  List<String> get liveLines => _live;

  void draw() {
    String text(Line line) => line.map((span) => span.text).join();
    chat.render((f, l) {
      fixed.addAll(f.map(text));
      _live = l.map(text).toList();
      if (!plain) renderer.draw(f, l);
    });
  }

  Future<void> submit(String text) async {
    await chat.press(Stroke.typed(text));
    await chat.press(_enter);
    draw();
  }
}

Future<void> _pump() => Future<void>.delayed(Duration.zero);

void main() {
  group('/usage', () {
    test(
      'shows cached limits at once, marks current account first, formats bar, local refill, key spending, and refreshes without one failure holding up others',
      () async {
        final h = _Harness();
        final usageHost = _FakeUsageHost();
        final refillAt = _nowSec + 3600;
        final refillLocal = formatLocalTime(refillAt, _now);
        final accounts = [
          const AccountInfo(
            name: 'alpha',
            provider: 'claude',
            kind: 'claude-login',
            id: 'id-alpha',
          ),
          const AccountInfo(
            name: 'work',
            provider: 'claude',
            kind: 'claude-login',
            id: 'id-work',
          ),
          const AccountInfo(
            name: 'apikey',
            provider: 'anthropic',
            kind: 'anthropic-api-key',
            id: 'id-key',
          ),
          const AccountInfo(
            name: 'local',
            provider: 'claude',
            kind: 'local',
            id: 'local:claude',
            automatic: true,
            via: 'environment key (ANTHROPIC_API_KEY)',
          ),
        ];
        usageHost.cachedLimits = [
          {
            'account': 'id-work',
            'observed_at': _nowSec - 60,
            'buckets': [
              {
                'id': 'five_hour',
                'label': '5-hour',
                'used': 200,
                'limit': 1000,
                'refill': {'kind': 'fixed_window', 'resets_at': refillAt},
              },
            ],
          },
        ];
        final workRead = Completer<Object?>();
        final alphaRead = Completer<Object?>();
        final keyRead = Completer<Object?>();
        final localRead = Completer<Object?>();
        usageHost.reads['work'] = () => workRead.future;
        usageHost.reads['alpha'] = () => alphaRead.future;
        usageHost.reads['apikey'] = () => keyRead.future;
        usageHost.reads['local'] = () => localRead.future;

        h.chat.usagePanel = UsagePanel(
          listAccounts: () async => accounts,
          source: usageHost,
          reader: usageHost,
          currentAccount: () => 'work',
          onChanged: h.draw,
          onCurrentReport: (r) => h.chat.accountUsage = r,
          now: () => _now,
          plain: false,
        );
        h.draw();
        await h.submit('/usage');

        // Cached reading shows immediately with a reading indicator; current account is first and marked.
        expect(h.visible, contains(tr('usage_reading')));
        expect(
          h.visible,
          stringContainsInOrder([
            'work · ${tr('usage_current')}',
            '5-hour',
            '80%',
            tr('usage_refills', {'when': refillLocal}),
            'Environment key (ANTHROPIC_API_KEY)',
            'alpha',
          ]),
        );
        expect(h.visible, contains('[████████░░]'));

        // One account fails immediately while others still answer cleanly.
        alphaRead.completeError(const ControlFailed(-32002, 'provider offline'));
        keyRead.complete({
          'account': 'id-key',
          'supported': false,
          'buckets': [],
          'through_canoa': {
            'today_utc': {'cost_micro_usd': 1250000},
            'last_30_days': {'cost_micro_usd': 18400000},
          },
        });
        await _pump();
        expect(h.visible, contains(tr('usage_read_failed', {'why': 'provider offline'})));
        expect(h.visible, contains(r'$1.25'));
        expect(h.visible, contains(r'$18.40'));

        workRead.complete({
          'account': 'id-work',
          'observed_at': _nowSec,
          'supported': true,
          'buckets': [
            {
              'id': 'five_hour',
              'label': '5-hour',
              'used': 500,
              'limit': 1000,
              'refill': {'kind': 'fixed_window', 'resets_at': refillAt},
            },
          ],
        });
        localRead.complete({'account': 'local:claude', 'supported': true, 'buckets': []});
        await _pump();
        await _pump();
        expect(h.visible, isNot(contains(tr('usage_reading'))));
        expect(h.visible, contains('[█████░░░░░] 50%'));
      },
    );

    test('no figure known is never shown as 0% or 100%', () async {
      final h = _Harness();
      final usageHost = _FakeUsageHost();
      usageHost.reads['mystery'] = () async => {
        'account': 'id-m',
        'supported': true,
        'buckets': [
          {'id': 'unmeasured', 'label': 'Quota'},
          {
            'id': 'expired',
            'label': 'Old window',
            'used': 500,
            'limit': 1000,
            'refill': {'kind': 'fixed_window', 'resets_at': _nowSec - 60},
          },
        ],
      };
      usageHost.reads['empty'] = () async => {
        'account': 'id-e',
        'supported': true,
        'buckets': [],
      };
      h.chat.usagePanel = UsagePanel(
        listAccounts: () async => const [
          AccountInfo(name: 'mystery', provider: 'claude', kind: 'claude-login', id: 'id-m'),
          AccountInfo(name: 'empty', provider: 'claude', kind: 'claude-login', id: 'id-e'),
        ],
        source: usageHost,
        reader: usageHost,
        currentAccount: () => null,
        onChanged: h.draw,
        now: () => _now,
        plain: false,
      );
      await h.submit('/usage');
      await _pump();
      await _pump();
      expect(h.visible, contains('Quota · ${tr('usage.not_reported')}'));
      expect(h.visible, contains('Old window · ${tr('usage.reset_unreported')}'));
      expect(h.visible, contains(tr('usage.not_reported_yet')));
      expect(h.visible, isNot(contains('0%')));
      expect(h.visible, isNot(contains('100%')));
      expect(h.visible, isNot(contains('[')));
    });

    test('long list scrolls, narrow screen fits, and plain mode prints numbered lines', () async {
      final accounts = [
        for (var i = 1; i <= 15; i++)
          AccountInfo(
            name: 'acct-${i.toString().padLeft(2, '0')}',
            provider: 'claude',
            kind: 'claude-login',
            id: 'id-$i',
          ),
      ];
      final usageHost = _FakeUsageHost();
      for (final a in accounts) {
        usageHost.reads[a.name] = () async => {
          'account': a.id,
          'supported': true,
          'buckets': [
            {'id': 'w', 'label': 'Weekly', 'used': 300, 'limit': 1000},
          ],
        };
      }

      // Narrow screen + long list scrolling.
      final narrow = _Harness(size: (columns: 38, rows: 12));
      narrow.chat.usagePanel = UsagePanel(
        listAccounts: () async => accounts,
        source: usageHost,
        reader: usageHost,
        currentAccount: () => 'acct-01',
        onChanged: narrow.draw,
        now: () => _now,
        plain: false,
      );
      await narrow.submit('/usage');
      narrow.chat.input.before = 'keep draft';
      await _pump();
      await _pump();
      for (final line in narrow.liveLines) {
        expect(cells(line), lessThanOrEqualTo(38), reason: 'line: $line');
      }
      expect(narrow.visible, contains('acct-01'));
      await narrow.chat.press(_pageDown);
      await narrow.chat.press(_pageDown);
      narrow.draw();
      expect(narrow.visible, contains('acct-15'));
      await narrow.chat.press(_escape);
      narrow.draw();
      expect(narrow.chat.usagePanel!.open, isFalse);
      expect(narrow.chat.input.text, 'keep draft');

      // Plain mode numbered lines.
      final plain = _Harness(plain: true);
      plain.chat.usagePanel = UsagePanel(
        listAccounts: () async => accounts.take(3).toList(),
        source: usageHost,
        reader: usageHost,
        currentAccount: () => 'acct-02',
        onChanged: plain.draw,
        now: () => _now,
        plain: true,
      );
      await plain.submit('/usage');
      expect(plain.history, contains('1  acct-02 · ${tr('usage_current')}'));
      expect(plain.history, contains('2  acct-01'));
      expect(plain.history, contains('3  acct-03'));
      expect(plain.history, isNot(contains('\x1b')));
    });
  });

  group('/accounts', () {
    test('lists states, agents, sign-in locations, details, and switches conversation account', () async {
      final switched = <String>[];
      final accounts = [
        const AccountInfo(
          name: 'work',
          provider: 'claude',
          kind: 'claude-login',
          id: 'id-work',
          status: AccountStatus.signedIn,
          fits: ['claude'],
          types: ['claude-code'],
        ),
        const AccountInfo(
          name: 'backup',
          provider: 'claude',
          kind: 'claude-login',
          id: 'id-backup',
          status: AccountStatus.signedIn,
          fits: ['claude'],
          types: ['claude-code'],
        ),
        const AccountInfo(
          name: 'expired',
          provider: 'claude',
          kind: 'claude-login',
          id: 'id-exp',
          status: AccountStatus.needsSignIn,
          fits: ['claude'],
        ),
        const AccountInfo(
          name: 'busy',
          provider: 'claude',
          kind: 'claude-login',
          id: 'id-busy',
          status: AccountStatus.inUse,
          holders: [AccountHolder(id: 'h1', name: 'Other host (s9)')],
          fits: ['claude'],
        ),
        const AccountInfo(
          name: 'broken',
          provider: 'claude',
          kind: 'claude-login',
          id: 'id-bad',
          status: AccountStatus.unreadable,
          stateText: 'vault locked',
          fits: ['claude'],
        ),
      ];
      final entries = [
        const AccountEntry(
          name: 'claude',
          harness: 'claude',
          accounts: ['work', 'backup'],
          usable: ['work', 'backup', 'expired', 'busy', 'broken'],
        ),
      ];

      expect(signInWhere((desktop: true, web: true)), tr('accounts_sign_in_all'));
      expect(signInWhere((desktop: true, web: false)), tr('accounts_sign_in_desktop_cli'));
      expect(signInWhere((desktop: false, web: true)), tr('accounts_sign_in_web_cli'));
      expect(signInWhere((desktop: false, web: false)), tr('accounts_sign_in_cli'));

      final h = _Harness();
      h.chat.accountsPanel = AccountsPanel(
        listAccounts: () async => accounts,
        listEntries: () async => entries,
        signInPlaces: () async => (desktop: false, web: true),
        currentEntry: () => 'claude',
        currentAccount: () => 'work',
        switchBlock: () => null,
        switchAccount: (to) async {
          switched.add(to);
          return const AccountMove(moved: true, session: 's2', via: 'provider');
        },
        agentTitles: const {'claude': 'Claude'},
        onNote: h.chat.note,
        plain: false,
      );
      await h.submit('/accounts');
      expect(h.visible, contains('work · ${tr('usage_current')} · ${tr('accounts_state_ready')} · Claude'));
      expect(h.visible, contains('expired · ${tr('accounts_state_signed_out')}'));
      expect(h.visible, contains(tr('accounts_sign_in_web_cli')));
      expect(h.visible, contains('busy · ${tr('accounts_state_held_by', {'by': 'Other host (s9)'})}'));
      expect(h.visible, contains('broken · ${tr('accounts_state_refused_why', {'why': 'vault locked'})}'));

      // Choose backup (#2), view details, and switch conversation to it.
      await h.submit('2');
      expect(h.history, contains('backup'));
      expect(h.visible, contains(tr('accounts_use_here')));
      await h.submit('1');
      expect(switched, ['backup']);
      expect(h.history, contains(tr('accounts_switch_moved', {'account': 'backup'})));
      expect(h.chat.accountsPanel!.open, isFalse);
    });

    test('plain mode and narrow screen for /accounts', () async {
      final accounts = [
        for (var i = 1; i <= 12; i++)
          AccountInfo(
            name: 'account-$i',
            provider: 'claude',
            kind: 'claude-login',
            id: 'id-$i',
            fits: const ['claude'],
          ),
      ];
      final narrow = _Harness(size: (columns: 40, rows: 10));
      narrow.chat.accountsPanel = AccountsPanel(
        listAccounts: () async => accounts,
        listEntries: () async => const [],
        signInPlaces: () async => (desktop: false, web: false),
        currentEntry: () => 'claude',
        currentAccount: () => 'account-1',
        switchBlock: () => null,
        switchAccount: (_) async => const AccountMove(moved: false, session: 's1'),
        plain: false,
      );
      await narrow.submit('/accounts');
      for (final line in narrow.liveLines) {
        expect(cells(line), lessThanOrEqualTo(40));
      }

      final plain = _Harness(plain: true);
      plain.chat.accountsPanel = AccountsPanel(
        listAccounts: () async => accounts.take(2).toList(),
        listEntries: () async => const [],
        signInPlaces: () async => (desktop: false, web: false),
        currentEntry: () => 'claude',
        currentAccount: () => 'account-1',
        switchBlock: () => null,
        switchAccount: (_) async => const AccountMove(moved: false, session: 's1'),
        plain: true,
      );
      await plain.submit('/accounts');
      expect(plain.history, contains('1  account-1'));
      expect(plain.history, contains('2  account-2'));
      expect(plain.history, isNot(contains('\x1b')));
      await plain.submit('3');
      expect(plain.chat.accountsPanel!.open, isFalse);
    });
  });

  group('/roles, roles/moved, roles/ask, and roles/withdrawn', () {
    test('lists roles, serving member, why others do not, and starts a conversation on a role', () async {
      final host = _FakeRolesHost();
      addTearDown(host.dispose);
      final untilAt = _nowSec + 1800;
      final role = RoleInfo(
        name: 'planner',
        title: 'Planner',
        serving: 'claude/work',
        members: [
          const RoleMember(id: 'claude/work', agent: 'claude', account: 'work', serving: true),
          RoleMember(
            id: 'codex/personal',
            agent: 'codex',
            account: 'personal',
            whyNot: RoleSkip(member: 'codex/personal', why: 'five-hour window used up', until: untilAt, allowance: true),
          ),
          const RoleMember(
            id: 'claude/old',
            agent: 'claude',
            account: 'old',
            whyNot: RoleSkip(member: 'claude/old', why: 'account needs sign-in', unavailable: true),
          ),
        ],
      );
      host.listed = RoleList(roles: [role]);
      host.resolves['planner'] = RoleResolution(role: 'planner', member: role.members.first);

      final started = <(String, String)>[];
      final h = _Harness();
      h.chat.rolesPanel = RolesPanel(
        host: host,
        agentTitles: const {'claude': 'Claude', 'codex': 'Codex'},
        startOnRole: (r, res) async => started.add((r.name, res.member.id)),
        now: () => _now,
        plain: false,
      );
      await h.submit('/roles');
      expect(h.visible, contains('Planner'));
      expect(h.visible, contains('Claude · work (${tr('roles.chip.serving')})'));
      expect(h.visible, contains('five-hour window used up'));

      await h.submit('1');
      expect(h.history, contains('* Claude · work · ${tr('roles.chip.serving')}'));
      expect(h.history, contains('five-hour window used up'));
      expect(h.history, contains('account needs sign-in'));
      expect(h.history, contains(formatLocalTime(untilAt, _now)));
      expect(h.visible, contains(tr('roles_start')));

      await h.submit('1');
      expect(started, [('planner', 'claude/work')]);
      expect(h.chat.rolesPanel!.open, isFalse);
    });

    test('plain mode and narrow screen for /roles', () async {
      final host = _FakeRolesHost();
      addTearDown(host.dispose);
      host.listed = RoleList(
        roles: [
          for (var i = 1; i <= 10; i++)
            RoleInfo(
              name: 'role-$i',
              title: 'Role $i',
              nothingLeft: 'all members refused',
            ),
        ],
      );
      final narrow = _Harness(size: (columns: 36, rows: 10));
      narrow.chat.rolesPanel = RolesPanel(
        host: host,
        startOnRole: (_, _) async {},
        now: () => _now,
        plain: false,
      );
      await narrow.submit('/roles');
      for (final line in narrow.liveLines) {
        expect(cells(line), lessThanOrEqualTo(36));
      }

      final plain = _Harness(plain: true);
      plain.chat.rolesPanel = RolesPanel(
        host: host,
        startOnRole: (_, _) async {},
        now: () => _now,
        plain: true,
      );
      await plain.submit('/roles');
      expect(plain.history, contains('1  Role 1 · all members refused'));
      expect(plain.history, contains('10  Role 10 · all members refused'));
      expect(plain.history, isNot(contains('\x1b')));
    });

    test('roles/moved prints one line, roles/ask asks like a permission, and roles/withdrawn closes it', () async {
      final h = _Harness();
      h.draw();

      // roles/moved -> one line in history.
      final before = h.fixed.length;
      h.chat.noteRoleMoved(
        const RoleMoved(
          role: 'planner',
          from: RoleEnd(entry: 'claude', session: 's1'),
          to: RoleEnd(entry: 'codex', session: 's2'),
          losses: [MoveLoss('thinking', 2, null)],
        ),
        roleTitle: 'Planner',
        fromLabel: 'Claude · work',
        toLabel: 'Codex · personal',
        at: _now,
      );
      h.draw();
      final added = h.fixed.skip(before).toList();
      expect(added, hasLength(1));
      expect(added.single, contains('Planner'));
      expect(added.single, contains('Claude · work'));
      expect(added.single, contains('Codex · personal'));
      expect(added.single, contains(tr('role.losses_count', {'count': 1})));

      // roles/ask -> shows question + choices, closes on roles/withdrawn.
      var continued = 0;
      h.chat.askRoleMove(
        const RoleAsk(
          role: 'planner',
          from: RoleMember(id: 'claude/work', agent: 'claude', account: 'work'),
          to: RoleMember(id: 'codex/personal', agent: 'codex', account: 'personal'),
          left: 'five-hour window used up',
        ),
        fromLabel: 'Claude · work',
        toLabel: 'Codex · personal',
        onContinue: () async => continued++,
      );
      h.draw();
      expect(h.chat.hasRoleAsk, isTrue);
      expect(h.history, contains('│ five-hour window used up'));
      expect(h.visible, contains(tr('role.ask_continue')));
      expect(h.visible, contains(tr('role.ask_not_now')));

      // Withdrawn elsewhere closes it cleanly.
      h.chat.withdrawRoleAsk();
      h.draw();
      expect(h.chat.hasRoleAsk, isFalse);
      expect(h.history, contains(tr('role_ask_withdrawn')));
      expect(continued, 0);

      // Interactive answer after 700ms quiet guard.
      h.chat.askRoleMove(
        const RoleAsk(
          role: 'planner',
          from: RoleMember(id: 'claude/work', agent: 'claude', account: 'work'),
          to: RoleMember(id: 'codex/personal', agent: 'codex', account: 'personal'),
        ),
        fromLabel: 'Claude · work',
        toLabel: 'Codex · personal',
        onContinue: () async => continued++,
      );
      h.draw();
      await Future<void>.delayed(const Duration(milliseconds: 720));
      await h.chat.press(const Stroke.typed('1'));
      await h.chat.press(_enter);
      h.draw();
      expect(continued, 1);
      expect(h.chat.hasRoleAsk, isFalse);

      // Plain mode prints numbered choices and answers by number.
      final plain = _Harness(plain: true);
      var plainContinued = 0;
      plain.chat.askRoleMove(
        const RoleAsk(
          role: 'planner',
          from: RoleMember(id: 'claude/work', agent: 'claude', account: 'work'),
          to: RoleMember(id: 'codex/personal', agent: 'codex', account: 'personal'),
        ),
        fromLabel: 'Claude · work',
        toLabel: 'Codex · personal',
        onContinue: () async => plainContinued++,
      );
      plain.draw();
      expect(plain.history, contains('1  ${tr('role.ask_continue')}'));
      expect(plain.history, contains('2  ${tr('role.ask_not_now')}'));
      await plain.submit('1');
      expect(plainContinued, 1);
      expect(plain.chat.hasRoleAsk, isFalse);
    });
  });

  group('status line low-usage rule and agent command precedence', () {
    test('shows tightest limit only when low by warnPermille and nothing when calm', () {
      final h = _Harness();
      h.chat.warnPermille = 800;
      // 70% used (30% left) -> calm -> nothing in status line.
      h.chat.accountUsage = UsageReport(
        supported: true,
        observedAt: _nowSec,
        buckets: [
          UsageBucket(
            id: 'five',
            label: '5-hour',
            used: 700,
            limit: 1000,
            refill: UsageRefill('fixed_window', resetsAt: _nowSec + 3600),
          ),
        ],
      );
      h.draw();
      expect(h.visible, isNot(contains('5-hour')));
      expect(h.visible, isNot(contains('30%')));

      // Lower threshold to 650 -> now low -> names limit and percent left.
      h.chat.warnPermille = 650;
      h.draw();
      expect(h.visible, contains(tr('usage_status_low', {'name': '5-hour', 'n': 30})));

      // Exhausted bucket -> names limit as reached.
      h.chat.warnPermille = 800;
      h.chat.accountUsage = UsageReport(
        supported: true,
        observedAt: _nowSec + 1,
        buckets: [
          UsageBucket(
            id: 'weekly',
            label: 'Weekly',
            used: 1000,
            limit: 1000,
            status: 'exhausted',
            refill: UsageRefill('fixed_window', resetsAt: _nowSec + 3600),
          ),
        ],
      );
      h.draw();
      expect(h.visible, contains(tr('usage_status_exhausted', {'name': 'Weekly'})));

      // Past reset -> calm -> nothing shown.
      h.chat.accountUsage = UsageReport(
        supported: true,
        observedAt: _nowSec + 2,
        buckets: [
          UsageBucket(
            id: 'weekly',
            label: 'Weekly',
            used: 950,
            limit: 1000,
            refill: UsageRefill('fixed_window', resetsAt: _nowSec - 10),
          ),
        ],
      );
      h.draw();
      expect(h.visible, isNot(contains('Weekly')));
    });

    test('agent commands of the same name win over /usage, /accounts, and /roles', () async {
      final h = _Harness();
      h.session.apply(
        AcpSessionUpdate('s1', {
          'sessionUpdate': 'available_commands_update',
          'availableCommands': [
            {'name': 'usage', 'description': 'Agent usage command'},
            {'name': 'accounts', 'description': 'Agent accounts command'},
            {'name': 'roles', 'description': 'Agent roles command'},
          ],
        }),
      );
      h.chat.usagePanel = UsagePanel(
        listAccounts: () async => const [],
        source: _FakeUsageHost(),
        reader: _FakeUsageHost(),
        currentAccount: () => null,
        plain: false,
      );
      await h.chat.press(const Stroke.typed('/us'));
      h.draw();
      expect(h.visible, contains('Agent usage command'));
      expect(h.visible, isNot(contains(tr('cmd_usage'))));
      h.chat.input.clear();
      await h.chat.press(const Stroke.typed('/ac'));
      h.draw();
      expect(h.visible, contains('Agent accounts command'));
      h.chat.input.clear();
      await h.chat.press(const Stroke.typed('/ro'));
      h.draw();
      expect(h.visible, contains('Agent roles command'));
    });
  });
}

import 'dart:async';

import 'package:canoa_client/accounts/account_models.dart';
import 'package:canoa_client/control/control_client.dart' show hostWords;
import 'package:canoa_client/usage/usage_host.dart' show accountDisplayName;
import 'package:caney_tui/caney_tui.dart';

import 'chat.dart' show tr;

typedef _Action = FutureOr<void> Function();

/// Where the host offers sign-in for accounts (desktop app, web page, and/or CLI).
typedef SignInPlaces = ({bool desktop, bool web});

/// Human-readable sentence telling the person where to sign in, naming only what this host really offers.
String signInWhere(SignInPlaces places) => switch ((places.desktop, places.web)) {
  (true, true) => tr('accounts_sign_in_all'),
  (true, false) => tr('accounts_sign_in_desktop_cli'),
  (false, true) => tr('accounts_sign_in_web_cli'),
  (false, false) => tr('accounts_sign_in_cli'),
};

/// Human-readable state of [account]: ready, signed out, held by another program, or refused.
String accountStateLabel(AccountInfo account) {
  if (account.holders.isNotEmpty) {
    final who = account.holders.map((h) => disclose(h.name)).join(', ');
    return tr('accounts_state_held_by', {'by': who});
  }
  return switch (account.status) {
    AccountStatus.signedIn => tr('accounts_state_ready'),
    AccountStatus.whereItRuns => tr('accounts_state_ready'),
    AccountStatus.needsSignIn => tr('accounts_state_signed_out'),
    AccountStatus.inUse => tr('accounts_state_held'),
    AccountStatus.unreadable => account.stateText.isEmpty
        ? tr('accounts_state_refused')
        : tr('accounts_state_refused_why', {'why': disclose(account.stateText)}),
  };
}

/// The `/accounts` picker and detail screen, including switching the current conversation to another account where allowed.
final class AccountsPanel {
  AccountsPanel({
    required this.listAccounts,
    required this.listEntries,
    required this.signInPlaces,
    required this.currentEntry,
    required this.currentAccount,
    required this.switchBlock,
    required this.switchAccount,
    this.agentTitles = const {},
    this.onNote,
    required this.plain,
  });

  final Future<List<AccountInfo>> Function() listAccounts;
  final Future<List<AccountEntry>> Function() listEntries;
  final Future<SignInPlaces> Function() signInPlaces;
  final String? Function() currentEntry;
  final String? Function() currentAccount;
  final String? Function() switchBlock;
  final Future<AccountMove> Function(String to) switchAccount;
  final Map<String, String> agentTitles;
  final void Function(String line)? onNote;
  final bool plain;

  List<AccountInfo> _accounts = const [];
  List<AccountEntry> _entries = const [];
  SignInPlaces _places = (desktop: false, web: false);
  AccountInfo? _detail;
  AccountInfo? _printed;
  List<PickItem<_Action>> _items = const [];
  Choice? _choice;
  NumberedList<_Action>? _numbered;
  String _number = '';
  String _heading = '';
  final _fixed = <Line>[];

  bool get open => _choice != null;

  String _displayName(AccountInfo account) =>
      accountDisplayName(account, machineLoginLabel: tr('accounts.machine_login'));

  bool _isCurrent(AccountInfo account) {
    final active = currentAccount();
    if (active != null && active.isNotEmpty) {
      if (account.name == active || account.id == active) return true;
    }
    final entry = _currentEntryInfo();
    if (account.automatic &&
        entry != null &&
        (active == null || active.isEmpty || active == localAccount) &&
        (account.agent == entry.harness || account.groupId == entry.harness || account.fits.contains(entry.harness))) {
      return true;
    }
    return false;
  }

  AccountEntry? _currentEntryInfo() {
    final name = currentEntry();
    if (name == null) return null;
    return _entries.where((e) => e.name == name).firstOrNull;
  }

  /// Agents that use [account]: entries that offer it, else agents it fits.
  List<String> _agentsUsing(AccountInfo account) {
    final offered = <String>[
      for (final entry in _entries)
        if (!account.automatic && entry.accounts.contains(account.name) ||
            account.automatic && entry.harness == (account.agent ?? account.groupId))
          agentTitles[entry.name] ?? entry.name,
    ];
    if (offered.isNotEmpty) return offered;
    return [for (final fit in account.fits) agentTitles[fit] ?? fit];
  }

  /// Why this conversation cannot switch to [account], or null when it can.
  String? _cannotSwitchReason(AccountInfo account) {
    if (_isCurrent(account)) return null;
    final entry = _currentEntryInfo();
    final entryName = currentEntry();
    if (entry == null) {
      return tr('accounts_cannot_switch_agent', {'agent': disclose(agentTitles[entryName] ?? entryName ?? '')});
    }
    final fits = account.automatic
        ? (account.agent == entry.harness || account.groupId == entry.harness || account.fits.contains(entry.harness))
        : (entry.accounts.contains(account.name) ||
            (entry.usable?.contains(account.name) ?? account.fits.contains(entry.harness)));
    if (!fits) {
      return tr('accounts_cannot_switch_agent', {'agent': disclose(agentTitles[entry.name] ?? entry.name)});
    }
    if (!account.usable || account.holders.isNotEmpty) {
      return tr('accounts_cannot_switch_unusable');
    }
    return switchBlock();
  }

  /// Opens `/accounts`, loading the host's accounts, entries, and sign-in locations. Returns a one-line message if nothing opens.
  Future<String?> show() async {
    try {
      final (accounts, entries, places) = await (
        listAccounts(),
        listEntries().catchError((Object _) => const <AccountEntry>[]),
        signInPlaces().catchError((Object _) => (desktop: false, web: false)),
      ).wait;
      _accounts = accounts;
      _entries = entries;
      _places = places;
    } on Object catch (error) {
      return tr('accounts_failed', {'why': hostWords(error)});
    }
    if (_accounts.isEmpty) {
      return '${tr('accounts_empty')} ${signInWhere(_places)}';
    }
    _showList();
    return null;
  }

  void _showList() {
    _detail = _printed = null;
    final items = <PickItem<_Action>>[
      for (final account in _accounts)
        _item(
          [
            disclose(_displayName(account)),
            if (_isCurrent(account)) tr('usage_current'),
            accountStateLabel(account),
            if (_agentsUsing(account) case final agents when agents.isNotEmpty) disclose(agents.join(', ')),
            if (account.status == AccountStatus.needsSignIn) signInWhere(_places),
          ].join(' · '),
          () => _showDetail(account),
        ),
      _item(tr('foryou_back'), _close),
    ];
    _menu(tr('accounts_title'), items);
  }

  void _showDetail(AccountInfo account) {
    _detail = account;
    _printed = null;
    final canSwitch = !_isCurrent(account) && _cannotSwitchReason(account) == null;
    final items = <PickItem<_Action>>[
      if (canSwitch)
        _item(tr('accounts_use_here'), () => _switchTo(account)),
      _item(tr('foryou_back'), _showList),
    ];
    _menu(disclose(_displayName(account)), items);
  }

  Future<void> _switchTo(AccountInfo account) async {
    final target = account.automatic ? machineLogin : account.name;
    final label = disclose(_displayName(account));
    try {
      final move = await switchAccount(target);
      _close();
      final message = tr(move.moved ? 'accounts_switch_moved' : 'accounts_switched', {'account': label});
      onNote?.call(message);
    } on Object catch (error) {
      final message = tr('accounts_switch_failed', {'account': label, 'why': hostWords(error)});
      if (onNote != null) {
        onNote!(message);
      } else {
        _say(message);
      }
      _close();
    }
  }

  void _close() {
    _detail = _printed = null;
    _choice = null;
    _numbered = null;
    _items = const [];
  }

  PickItem<_Action> _item(String label, _Action action) => PickItem(action, label: label);

  void _menu(String title, List<PickItem<_Action>> items) {
    _heading = title;
    _items = items;
    _number = '';
    _choice = Choice([for (final item in items) item.label]);
    _numbered = NumberedList(items, again: tr('pick_again'));
    if (plain && _detail == null) _fixed.add([Span(title, Style.bold)]);
  }

  void _say(String text) {
    for (final line in text.replaceAll('\r\n', '\n').split('\n')) {
      _fixed.add([Span(disclose(line))]);
    }
  }

  void _writeDetails(AccountInfo account) {
    _fixed.add([Span(disclose(_displayName(account)), Style.bold)]);
    final summary = [
      accountStateLabel(account),
      if (_isCurrent(account)) tr('usage_current'),
      if (account.provider.isNotEmpty) '${account.provider} (${account.kind})',
    ].join(' · ');
    _say(summary);
    if (account.types.isNotEmpty) {
      _say(tr('accounts_standards', {'standards': standardsText(account.types)}));
    }
    final agents = _agentsUsing(account);
    if (agents.isNotEmpty) {
      _say(tr('accounts_agents', {'agents': agents.join(', ')}));
    }
    for (final unfit in account.unfit) {
      final who = unfit.agent == null ? '' : '${agentTitles[unfit.agent] ?? unfit.agent}: ';
      _say('  $who${unfit.why}');
    }
    if (account.note case final note?) _say(note);
    for (final warning in account.warnings) {
      _say(warning);
    }
    if (account.expiresAt case final expires?) {
      _say(tr('accounts_expires', {'when': expires}));
    }
    if (account.vault case final vault?) {
      final where = account.item == null ? vault : '$vault / ${account.item}';
      _say(tr('accounts_vault', {'vault': where}));
    }
    if (account.route case final route?) {
      _say(tr('accounts_route', {'route': route}));
    }
    if (!_isCurrent(account)) {
      if (_cannotSwitchReason(account) case final why?) {
        _say(why);
      }
    }
    if (account.status == AccountStatus.needsSignIn || !account.automatic) {
      _say(signInWhere(_places));
    }
  }

  void back() {
    if (_detail != null) {
      _showList();
    } else {
      _close();
    }
  }

  Future<void> press(Stroke stroke) async {
    if (stroke.pasted) return;
    final _Action? action;
    if (plain) {
      action = _numbered?.press(stroke)?.value;
    } else {
      if (stroke.chord == null && RegExp(r'^\d+$').hasMatch(stroke.text)) {
        _number += stroke.text;
        _choice?.selected = null;
        _choice?.press(Stroke.typed(_number));
        return;
      }
      _number = '';
      final index = _choice?.press(stroke);
      action = index == null ? null : _items[index].value;
    }
    if (action != null) await action();
  }

  void draw(List<Line> fixed, List<Line> live, TerminalSize size) {
    if (_detail case final account? when !identical(_printed, account)) {
      _printed = account;
      _writeDetails(account);
    }
    fixed.addAll(_fixed);
    _fixed.clear();
    if (plain) {
      fixed.addAll(_numbered!.unwritten());
      return;
    }
    live.add([Span(oneRow(_heading, size.columns), Style.bold)]);
    final choice = _choice!;
    final rows = (size.rows - 4).clamp(1, _items.length);
    final first = ((choice.selected ?? 0) - rows ~/ 2).clamp(0, _items.length - rows);
    live.addAll(
      choice
          .lines()
          .skip(first)
          .take(rows)
          .map((line) => [Span(oneRow(line.single.text, size.columns), line.single.style)]),
    );
  }
}

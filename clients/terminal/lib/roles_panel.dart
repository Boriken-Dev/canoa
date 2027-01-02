import 'dart:async';

import 'package:canoa_client/control/control_client.dart' show hostWords;
import 'package:canoa_client/roles/role_models.dart';
import 'package:canoa_client/roles/roles_host.dart';
import 'package:caney_tui/caney_tui.dart';

import 'chat.dart' show tr;
import 'usage_panel.dart' show formatLocalTime;

typedef _Action = FutureOr<void> Function();

/// The `/roles` picker and detail screen: shows each role, who serves it now, why the other members do not, and starts a new
/// conversation on a chosen role.
final class RolesPanel {
  RolesPanel({
    required this.host,
    required this.startOnRole,
    this.agentTitles = const {},
    this.now = DateTime.now,
    this.onNote,
    required this.plain,
  });

  final RolesHost host;
  final Future<void> Function(RoleInfo role, RoleResolution resolved) startOnRole;
  final Map<String, String> agentTitles;
  final DateTime Function() now;
  final void Function(String line)? onNote;
  final bool plain;

  List<RoleInfo> _roles = const [];
  RoleInfo? _detail;
  RoleInfo? _printed;
  List<PickItem<_Action>> _items = const [];
  Choice? _choice;
  NumberedList<_Action>? _numbered;
  String _number = '';
  String _heading = '';
  final _fixed = <Line>[];

  bool get open => _choice != null;

  String _memberLabel(RoleMember member) => disclose(member.label(agentName: agentTitles[member.agent] ?? member.agent));

  String _skipText(RoleSkip skip) {
    final why = disclose(skip.why);
    if (skip.until case final until?) {
      return '$why (${tr('roles_until', {'when': formatLocalTime(until, now())})})';
    }
    return why;
  }

  /// Opens `/roles`. Returns a one-line message if the host has no roles or failed to list them.
  Future<String?> show() async {
    try {
      final listed = await host.list();
      _roles = listed.roles;
    } on Object catch (error) {
      return tr('roles_failed', {'why': hostWords(error)});
    }
    if (_roles.isEmpty) return tr('role.host_none');
    _showList();
    return null;
  }

  void _showList() {
    _detail = _printed = null;
    final items = <PickItem<_Action>>[
      for (final role in _roles)
        _item(_roleSummary(role), () => _showDetail(role)),
      _item(tr('foryou_back'), _close),
    ];
    _menu(tr('roles_title'), items);
  }

  String _roleSummary(RoleInfo role) {
    final serving = role.servingMember;
    final status = serving != null
        ? '${_memberLabel(serving)} (${tr('roles.chip.serving')})'
        : disclose(role.nothingLeft ?? tr('roles.no_members'));
    final skipped = [
      for (final member in role.members)
        if (!member.serving && member.whyNot != null) '${_memberLabel(member)}: ${_skipText(member.whyNot!)}',
    ];
    return [
      disclose(role.label),
      status,
      if (skipped.isNotEmpty) skipped.join('; '),
    ].join(' · ');
  }

  void _showDetail(RoleInfo role) {
    _detail = role;
    _printed = null;
    final items = <PickItem<_Action>>[
      if (role.serving != null) _item(tr('roles_start'), () => _start(role)),
      _item(tr('foryou_back'), _showList),
    ];
    _menu(disclose(role.label), items);
  }

  Future<void> _start(RoleInfo role) async {
    try {
      final resolved = await host.resolve(role.name);
      _close();
      await startOnRole(role, resolved);
    } on RoleRefused catch (refused) {
      final message = tr('roles_start_failed', {'role': disclose(role.label), 'why': refused.message});
      _say(message);
    } on Object catch (error) {
      final message = tr('roles_start_failed', {'role': disclose(role.label), 'why': hostWords(error)});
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

  void _writeDetails(RoleInfo role) {
    _fixed.add([Span(disclose(role.label), Style.bold)]);
    if (role.handover == 'ask') _say(tr('roles.handover_ask_line'));
    if (role.nothingLeft case final nothing?) _say(nothing);
    if (role.members.isEmpty) {
      _say(tr('roles.no_members'));
      return;
    }
    for (final member in role.members) {
      final label = _memberLabel(member);
      if (member.serving || member.id == role.serving) {
        _say('  * $label · ${tr('roles.chip.serving')}');
      } else if (member.whyNot case final whyNot?) {
        _say('  - $label · ${_skipText(whyNot)}');
      } else {
        _say('  · $label · ${tr('roles.chip.available')}');
      }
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
    if (_detail case final role? when !identical(_printed, role)) {
      _printed = role;
      _writeDetails(role);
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

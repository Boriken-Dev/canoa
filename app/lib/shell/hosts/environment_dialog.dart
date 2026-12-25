/// Makes an environment or changes one: its name (fixed once made), its kind and the form that kind's provider describes. The host
/// judges the settings before it writes them and a refusal is shown in its own words.
library;

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../desktop/control_client.dart' show hostWords;
import '../../forms/shared_form.dart';
import '../../l10n/app_text.dart';
import 'environments.dart';

Future<void> showEnvironmentDialog(BuildContext context, HostEnvironments environments, {EnvironmentRow? row}) =>
    showDialog<void>(context: context, builder: (_) => EnvironmentDialog(environments: environments, row: row));

class EnvironmentDialog extends StatefulWidget {
  const EnvironmentDialog({super.key, required this.environments, this.row});

  final HostEnvironments environments;

  /// The environment being changed; null makes a new one.
  final EnvironmentRow? row;

  @override
  State<EnvironmentDialog> createState() => _EnvironmentDialogState();
}

class _EnvironmentDialogState extends State<EnvironmentDialog> {
  late final TextEditingController _name = TextEditingController(text: widget.row?.name ?? '');
  late String? _kind = _initial()?.kind;
  late Map<String, Object?> _start = {...?widget.row?.settings};
  var _form = SharedFormController();
  int _generation = 0;
  bool _saving = false;
  String? _problem;

  EnvironmentKind? get _offer => widget.environments.kinds.where((each) => each.kind == _kind).firstOrNull;

  EnvironmentKind? _initial() {
    final kinds = widget.environments.kinds;
    final held = widget.row?.kind;
    // This computer is every host's own and is not made again: the first kind that is a place to reach is the one offered.
    return kinds.where((each) => each.kind == held).firstOrNull ?? kinds.where((each) => each.kind != 'local').firstOrNull ?? kinds.firstOrNull;
  }

  @override
  void dispose() {
    _name.dispose();
    _form.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final text = AppText.of(context);
    final offer = _offer;
    final name = _name.text.trim();
    if (offer == null) return;
    if (name.isEmpty) {
      setState(() => _problem = text('hosts.env.name_needed'));
      return;
    }
    if (!_form.check()) {
      setState(() => _problem = text('form.fix'));
      return;
    }
    setState(() {
      _saving = true;
      _problem = null;
    });
    try {
      await widget.environments.save(name, offer.kind, _form.values());
      if (mounted) Navigator.pop(context);
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _saving = false;
          _problem = hostWords(error);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final offer = _offer;
    final scheme = Theme.of(context).colorScheme;
    final kinds = [for (final each in widget.environments.kinds) if (each.kind != 'local' || widget.row?.kind == 'local') each];
    return AlertDialog(
      key: const Key('environment-dialog'),
      title: Text(widget.row == null ? text('hosts.env.add_title') : text('hosts.env.edit_title', {'name': widget.row!.name})),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          // Room for the label over the first box, which the scroll would cut.
          padding: const EdgeInsets.only(top: 8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            TextField(
              key: const Key('environment-name'),
              controller: _name,
              enabled: widget.row == null,
              decoration: InputDecoration(labelText: text('hosts.env.name')),
            ),
            const SizedBox(height: 12),
            DropdownButtonFormField<String>(
              key: const Key('environment-kind'),
              initialValue: offer?.kind,
              decoration: InputDecoration(labelText: text('hosts.env.kind')),
              items: [for (final each in kinds) DropdownMenuItem(value: each.kind, child: Text(each.title))],
              onChanged: widget.row != null
                  ? null
                  : (picked) => setState(() {
                      _kind = picked;
                      _start = {};
                      _form.dispose();
                      _form = SharedFormController();
                      _generation++;
                    }),
            ),
            if (offer != null)
              SharedForm(
                key: ValueKey('environment-form-${offer.kind}-$_generation'),
                controller: _form,
                schema: offer.schema,
                form: offer.form,
                values: _start,
              ),
            if (_problem != null)
              Padding(padding: const EdgeInsets.only(top: 8), child: Text(_problem!, key: const Key('environment-dialog-problem'), style: TextStyle(color: scheme.error))),
          ]),
        ),
      ),
      actions: [
        TextButton(key: const Key('environment-cancel'), onPressed: () => Navigator.pop(context), child: Text(text('common.cancel'))),
        FilledButton(key: const Key('environment-save'), onPressed: _saving ? null : () => unawaited(_save()), child: Text(text('common.save'))),
      ],
    );
  }
}

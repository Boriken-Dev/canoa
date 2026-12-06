/// Settings › Network › Connection: the `[network] endpoints` list, the URLs the programs the host starts will reach, which the host
/// adds to the addresses a PAC script is asked about when it gives them their proxy variables.
library;

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import 'settings_row.dart';

/// The schemes the proxy lookup tells apart: `http` and `ws` take the http proxy, `https` and `wss` the https one.
const endpointSchemes = {'http', 'https', 'ws', 'wss'};

/// Why [text] cannot be an endpoint, as the key of the words that say it, or null when it can: an address with one of
/// [endpointSchemes] and a host, no spaces. [others] are the endpoints already listed (a repeat is refused, the host would
/// ask about it twice).
String? endpointProblem(String text, {Iterable<String> others = const []}) {
  final url = text.trim();
  if (url.isEmpty) return 'network.endpoints_empty';
  if (url.contains(RegExp(r'\s'))) return 'network.endpoints_form';
  final uri = Uri.tryParse(url);
  if (uri == null || !uri.hasScheme || !uri.hasAuthority) return 'network.endpoints_form';
  if (!endpointSchemes.contains(uri.scheme.toLowerCase())) return 'network.endpoints_scheme';
  if (uri.host.isEmpty) return 'network.endpoints_form';
  if (others.contains(url)) return 'network.endpoints_repeat';
  return null;
}

/// The list as a row: each URL with Edit and Remove, and a field to add one. A URL is checked before it is written; the host's own
/// refusal of the file, if it gives one, shows at the foot of Settings.
class EndpointsRow extends StatefulWidget {
  const EndpointsRow({super.key, required this.endpoints, required this.onChanged});

  final List<String> endpoints;
  final ValueChanged<List<String>> onChanged;

  @override
  State<EndpointsRow> createState() => _EndpointsRowState();
}

class _EndpointsRowState extends State<EndpointsRow> {
  final _add = TextEditingController();
  final _edit = TextEditingController();
  int? _editing;
  String? _addProblem, _editProblem;

  @override
  void dispose() {
    _add.dispose();
    _edit.dispose();
    super.dispose();
  }

  List<String> get _list => widget.endpoints;

  void _submitAdd() {
    final problem = endpointProblem(_add.text, others: _list);
    setState(() => _addProblem = problem);
    if (problem != null) return;
    widget.onChanged([..._list, _add.text.trim()]);
    _add.clear();
  }

  void _submitEdit() {
    final index = _editing!;
    final problem = endpointProblem(_edit.text, others: [for (var i = 0; i < _list.length; i++) if (i != index) _list[i]]);
    setState(() => _editProblem = problem);
    if (problem != null) return;
    final next = [..._list]..[index] = _edit.text.trim();
    setState(() => _editing = null);
    if (next[index] != _list[index]) widget.onChanged(next);
  }

  void _remove(int index) {
    setState(() => _editing = null);
    widget.onChanged([..._list]..removeAt(index));
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    Widget problem(String key, String keyName) =>
        Padding(padding: const EdgeInsets.only(top: 4), child: Text(text(key), key: Key(keyName), style: TextStyle(color: scheme.error)));
    return SettingsRow(
      title: text('network.endpoints'),
      description: text('network.endpoints_description'),
      configKey: const ['network', 'endpoints'],
      below: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        for (var i = 0; i < _list.length; i++)
          if (_editing == i)
            Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Row(children: [
                Expanded(
                  child: TextField(
                    key: const Key('endpoint-edit'),
                    controller: _edit,
                    autofocus: true,
                    onSubmitted: (_) => _submitEdit(),
                  ),
                ),
                IconButton(key: const Key('endpoint-save'), tooltip: text('common.save'), icon: const Icon(Icons.check), onPressed: _submitEdit),
                IconButton(
                  key: const Key('endpoint-cancel'),
                  tooltip: text('common.cancel'),
                  icon: const Icon(Icons.close),
                  onPressed: () => setState(() => _editing = null),
                ),
              ]),
              if (_editProblem != null) problem(_editProblem!, 'endpoint-edit-problem'),
            ])
          else
            Row(children: [
              Expanded(child: Text(_list[i], key: Key('endpoint $i'), overflow: TextOverflow.ellipsis)),
              IconButton(
                key: Key('endpoint-edit $i'),
                tooltip: text('common.edit'),
                icon: const Icon(Icons.edit_outlined, size: 20),
                onPressed: () => setState(() {
                  _editing = i;
                  _edit.text = _list[i];
                  _editProblem = null;
                }),
              ),
              IconButton(key: Key('endpoint-remove $i'), tooltip: text('common.remove'), icon: const Icon(Icons.delete_outline, size: 20), onPressed: () => _remove(i)),
            ]),
        Row(children: [
          Expanded(
            child: TextField(
              key: const Key('endpoint-add'),
              controller: _add,
              decoration: InputDecoration(hintText: text('network.endpoints_hint')),
              onChanged: (_) {
                if (_addProblem != null) setState(() => _addProblem = null);
              },
              onSubmitted: (_) => _submitAdd(),
            ),
          ),
          IconButton(key: const Key('endpoint-add-button'), tooltip: text('network.endpoints_add'), icon: const Icon(Icons.add), onPressed: _submitAdd),
        ]),
        if (_addProblem != null) problem(_addProblem!, 'endpoint-add-problem'),
      ]),
    );
  }
}

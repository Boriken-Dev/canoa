/// Settings › Network › Proxy: the routes of the host (how its traffic leaves this computer), which one is the default, where each is
/// used, and making, trying and removing them. A route is a provider of the host's `network_route` kind and its settings; the form of
/// a new one is drawn from the provider's own schema, and a setting that names a host variable asks for the name of the variable.
library;

import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show hostWords;
import '../forms/shared_form.dart';
import '../l10n/app_text.dart';
import '../profile/report.dart' show linkMeta;
import '../shell/confirm_remove.dart';
import 'endpoints_row.dart';
import 'settings_controller.dart';
import 'settings_row.dart';

/// What the app asks the host with: the `routes/*` methods.
typedef RoutesCall = Future<Object?> Function(String method, Map<String, Object?> params);

Map<String, Object?> _map(Object? value) => value is Map ? value.cast<String, Object?>() : const {};
List<String> _names(Object? value) => value is List ? [for (final each in value) '$each'] : const [];

/// One route as `routes/list` says it.
final class RouteRow {
  const RouteRow({
    required this.name,
    required this.provider,
    required this.title,
    required this.isDefault,
    required this.builtin,
    required this.settings,
    required this.shareWith,
    required this.accounts,
    required this.profiles,
    required this.leases,
    required this.state,
    required this.problems,
    this.unlockTitle,
    this.unlockDetail,
    this.unlocked = false,
    bool? inForce,
  }) : inForce = inForce ?? isDefault;

  static RouteRow? read(Object? raw) {
    final map = _map(raw);
    final name = map['name'];
    if (name is! String) return null;
    final uses = _map(map['uses']);
    final unlock = _map(map['unlock']);
    return RouteRow(
      unlockTitle: unlock['title'] is String ? unlock['title'] as String : null,
      unlockDetail: unlock['detail'] is String ? unlock['detail'] as String : null,
      unlocked: unlock['unlocked'] == true,
      name: name,
      provider: '${map['provider'] ?? name}',
      title: map['title'] is String ? map['title'] as String : '${map['provider'] ?? name}',
      isDefault: map['default'] == true,
      inForce: map['in_force'] is bool ? map['in_force'] as bool : null,
      builtin: map['builtin'] == true,
      settings: _map(map['settings']),
      shareWith: _names(map['share_with']),
      accounts: _names(uses['accounts']),
      profiles: _names(uses['profiles']),
      leases: map['leases'] is int ? map['leases'] as int : 0,
      state: map['state'] is String ? map['state'] as String : null,
      problems: _names(map['problems']),
    );
  }

  final String name;
  final String provider;
  final String title;

  /// Whether canoa.cfg names it as the default, which the host takes when it starts.
  final bool isDefault;

  /// Whether the running host leaves by it: the default it started with.
  final bool inForce;
  final bool builtin;
  final Map<String, Object?> settings;

  /// The scopes besides the ones that use the route whose providers may ask the host for it (`host`, `account:NAME`, `session:ID`,
  /// `account:*`, `session:*`, `*`).
  final List<String> shareWith;
  final List<String> accounts;
  final List<String> profiles;
  final int leases;
  final String? state;
  final List<String> problems;

  /// What the route asks of the person before it opens (an identity's passphrase), when it asks; null for a route that asks nothing.
  final String? unlockTitle, unlockDetail;

  /// Whether this connection has answered: the answer and the route's lease belong to it alone and end with it.
  final bool unlocked;

  bool get asksUnlock => unlockTitle != null;
}

/// One provider a route can be made of, as `routes/offers` says it.
final class RouteOffer {
  const RouteOffer({required this.provider, required this.title, required this.description, required this.secrets, required this.schema, required this.form});

  static RouteOffer? read(Object? raw) {
    final map = _map(raw);
    final provider = map['provider'];
    if (provider is! String) return null;
    return RouteOffer(
      provider: provider,
      title: map['title'] is String ? map['title'] as String : provider,
      description: map['description'] is String ? map['description'] as String : null,
      secrets: _names(map['secrets']),
      schema: _map(map['schema']),
      form: _map(map['form']),
    );
  }

  final String provider;
  final String title;
  final String? description;

  /// The settings whose value is the name of a host variable.
  final List<String> secrets;
  final Map<String, Object?> schema;
  final Map<String, Object?> form;
}

/// A route a provider found, or could not look for, that the host does not offer, and why.
final class LeftOutRoute {
  const LeftOutRoute({required this.name, required this.provider, required this.why});

  static LeftOutRoute? read(Object? raw) {
    final map = _map(raw);
    final (provider, why) = (map['provider'], map['why']);
    if (provider is! String || why is! String) return null;
    return LeftOutRoute(name: map['name'] is String ? map['name'] as String : null, provider: provider, why: why);
  }

  /// Null when the provider could not say what it finds.
  final String? name;
  final String provider;
  final String why;
}

/// The host's routes, read and changed over the control channel.
class NetworkRoutes extends ChangeNotifier {
  NetworkRoutes(this._call);

  final RoutesCall _call;
  List<RouteRow> routes = const [];
  List<RouteOffer> offers = const [];
  List<LeftOutRoute> leftOut = const [];
  bool loaded = false;

  /// The control link these requests travel on, as the host numbers it; null before the host has said.
  int? link;

  /// What `initialize` carries for a session started now, so that it reaches the routes this connection has unlocked: the link,
  /// once a route is unlocked here, else nothing.
  Map<String, Object?> get sessionMeta => switch (link) {
    final link? when routes.any((route) => route.unlocked) => {linkMeta: link},
    _ => const {},
  };

  /// Why the last read failed, in the host's words.
  String? problem;

  Future<void> refresh() async {
    try {
      final list = _map(await _call('routes/list', const {}));
      final offered = _map(await _call('routes/offers', const {}));
      link = list['link'] is int ? list['link'] as int : null;
      routes = [for (final each in list['routes'] as List<Object?>? ?? const []) ?RouteRow.read(each)];
      offers = [for (final each in offered['offers'] as List<Object?>? ?? const []) ?RouteOffer.read(each)];
      leftOut = [for (final each in list['left_out'] as List<Object?>? ?? const []) ?LeftOutRoute.read(each)];
      problem = null;
    } on Object catch (error) {
      problem = hostWords(error);
    }
    loaded = true;
    notifyListeners();
  }

  /// Makes or changes a route; the host refuses one its provider finds wrong, saying why.
  Future<void> save(String name, String provider, Map<String, Object?> settings, {List<String>? shareWith}) async {
    await _call('routes/set', {'name': name, 'provider': provider, 'settings': settings, 'share_with': ?shareWith});
    await refresh();
  }

  Future<void> remove(String name) async {
    await _call('routes/remove', {'name': name});
    await refresh();
  }

  Future<void> makeDefault(String name) async {
    await _call('routes/default', {'name': name});
    await refresh();
  }

  /// Answers what [name] asks with [answer]: the host judges it and opens the route for this connection alone. The host's refusal is
  /// thrown as it words it, and nothing of [answer] is kept here.
  Future<void> unlock(String name, String answer) async {
    try {
      await _call('routes/unlock', {'name': name, 'answer': answer});
    } finally {
      await refresh();
    }
  }

  /// Takes the route [name] back from this connection.
  Future<void> lock(String name) async {
    await _call('routes/lock', {'name': name});
    await refresh();
  }

  /// Makes the requests of the account [account] leave by [route], or by the host's own when it is null.
  Future<void> setAccountRoute(String account, String? route) async {
    await _call('accounts/set_route', {'account': account, 'route': route});
    await refresh();
  }

  /// The route the running host leaves by, which an account with none follows; null before the host has answered.
  String? get defaultRoute => routes.where((route) => route.inForce).firstOrNull?.name;

  /// The default the host takes when it starts again, when that is another than [defaultRoute].
  String? get nextDefault => routes.where((route) => route.isDefault && !route.inForce).firstOrNull?.name;

  /// How the route reaches [url]: the host's answer.
  Future<Map<String, Object?>> test(String name, String? url) async =>
      _map(await _call('routes/test', {'name': name, if (url != null && url.isNotEmpty) 'url': url}));
}

/// The Network section: the Proxy group (the host's routes, where there is a host to ask) and the Connection group, the
/// application's own keys of `[network]`.
class NetworkSection extends StatefulWidget {
  const NetworkSection({super.key, required this.controller, this.routes});

  final SettingsController controller;

  /// The host's routes; null where there is no host to ask, and the Proxy group is left out.
  final NetworkRoutes? routes;

  @override
  State<NetworkSection> createState() => _NetworkSectionState();
}

class _NetworkSectionState extends State<NetworkSection> {
  NetworkRoutes get _routes => widget.routes!;
  final Map<String, String> _tried = {};

  @override
  void initState() {
    super.initState();
    widget.routes?.addListener(_changed);
    if (widget.routes case final routes?) unawaited(routes.refresh());
  }

  @override
  void dispose() {
    widget.routes?.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  void _say(String words) {
    if (!mounted) return;
    ShellNotices.maybeOf(context)?.show(words, kind: NoticeKind.error);
  }

  Future<void> _edit([RouteRow? route]) async {
    await showDialog<void>(context: context, builder: (_) => RouteDialog(routes: _routes, route: route));
  }

  Future<void> _remove(RouteRow route) async {
    final text = AppText.of(context);
    final uses = [
      if (route.accounts.isNotEmpty) text('network.used_by_accounts', {'names': route.accounts.join(', ')}),
      if (route.profiles.isNotEmpty) text('network.used_by_profiles', {'names': route.profiles.join(', ')}),
    ];
    final confirmed = await confirmRemoval(
      context,
      title: text('network.remove_title', {'name': route.name}),
      body: [text('network.remove_body'), ...uses].join(' '),
      confirmLabel: text('common.remove'),
      cancelLabel: text('common.keep'),
      dialogKey: const Key('remove-route'),
      cancelKey: null,
      confirmKey: const Key('remove-route-confirm'),
    );
    if (!confirmed) return;
    try {
      await _routes.remove(route.name);
    } on Object catch (error) {
      _say(hostWords(error));
    }
  }

  Future<void> _unlock(RouteRow route) async {
    await showDialog<void>(context: context, builder: (_) => RouteUnlockDialog(routes: _routes, route: route));
  }

  Future<void> _lock(RouteRow route) async {
    try {
      await _routes.lock(route.name);
    } on Object catch (error) {
      _say(hostWords(error));
    }
  }

  Future<void> _default(RouteRow route) async {
    try {
      await _routes.makeDefault(route.name);
    } on Object catch (error) {
      _say(hostWords(error));
    }
  }

  Future<void> _try(RouteRow route) async {
    final text = AppText.of(context);
    setState(() => _tried[route.name] = text('network.testing'));
    String words;
    try {
      final answer = await _routes.test(route.name, null);
      if (answer['ok'] == true) {
        final via = answer['via'] is List && (answer['via'] as List).isNotEmpty ? (answer['via'] as List).join(', ') : text('network.direct_word');
        words = text('network.test_ok', {'url': '${answer['url']}', 'via': via, 'ms': '${answer['millis']}'});
      } else {
        words = text('network.test_failed', {'why': '${answer['why']}'});
      }
    } on Object catch (error) {
      words = text('network.test_failed', {'why': hostWords(error)});
    }
    if (mounted) setState(() => _tried[route.name] = words);
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    final config = widget.controller;
    return ListenableBuilder(
      listenable: config,
      builder: (context, _) => Column(
      key: const Key('settings-network'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.routes != null) SettingsGroup(
          key: const Key('network-routes'),
          title: text('network.title'),
          leading: const Icon(Icons.alt_route, size: 20),
          trailing: TextButton.icon(
            key: const Key('add-route'),
            onPressed: _routes.offers.isEmpty ? null : () => unawaited(_edit()),
            icon: const Icon(Icons.add, size: 18),
            label: Text(text('network.add')),
          ),
          children: [
            SettingsRow(title: text('network.intro_title'), description: text('network.intro')),
            if (_routes.problem != null) Padding(padding: const EdgeInsets.all(8), child: Text(_routes.problem!, key: const Key('routes-problem'), style: TextStyle(color: scheme.error))),
            if (!_routes.loaded) const Padding(padding: EdgeInsets.all(16), child: LinearProgressIndicator()),
            for (final route in _routes.routes) _row(context, route),
            for (final (index, each) in _routes.leftOut.indexed)
              SettingsRow(
                key: Key('route-left-out $index'),
                title: each.name ?? each.provider,
                leading: const Icon(Icons.block, size: 24),
                description: text('network.left_out', {'provider': each.provider, 'why': each.why}),
              ),
          ],
        ),
        SettingsGroup(key: const Key('network-connection'), title: text('network.connection'), children: [
          SwitchRow(
            title: text('network.prefer_webtransport'),
            configKey: const ['network', 'prefer_webtransport'],
            description: text('network.prefer_webtransport_description'),
            value: config.config.preferWebTransport,
            onChanged: (v) => config.change((x) => x.copyWith(preferWebTransport: v)),
          ),
          SwitchRow(
            title: text('settings.sole_certificate'),
            configKey: const ['network', 'send_sole_certificate'],
            description: text('settings.sole_certificate_description'),
            value: config.config.sendSoleCertificate,
            onChanged: (v) => config.change((x) => x.copyWith(sendSoleCertificate: v)),
          ),
          SwitchRow(
            title: text('network.failover'),
            configKey: const ['network', 'failover'],
            description: text('network.failover_description'),
            value: config.config.failover,
            onChanged: (v) => config.change((x) => x.copyWith(failover: v)),
          ),
          NumberRow(
            title: text('network.bad_proxy_ttl'),
            configKey: const ['network', 'bad_proxy_ttl'],
            description: text('network.bad_proxy_ttl_description'),
            child: true,
            fieldKey: const ValueKey('settings-bad-proxy-ttl'),
            unit: 's',
            enabled: config.config.failover,
            value: config.config.badProxyTtl,
            presets: const [60, 300, 900, 3600],
            onChanged: (v) => config.change((x) => x.copyWith(badProxyTtl: v.round())),
          ),
          NumberRow(
            title: text('network.timeout'),
            configKey: const ['network', 'connect_timeout'],
            description: text('network.timeout_description'),
            child: true,
            fieldKey: const ValueKey('settings-timeout'),
            unit: 's',
            value: config.config.connectTimeout,
            presets: const [5, 10, 15, 30, 60],
            onChanged: (v) => config.change((x) => x.copyWith(connectTimeout: v)),
          ),
          EndpointsRow(endpoints: config.config.endpoints, onChanged: (v) => config.change((x) => x.copyWith(endpoints: v))),
        ]),
      ],
    ),
    );
  }

  Widget _row(BuildContext context, RouteRow route) {
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    final used = [
      if (route.inForce) text('network.used_by_host'),
      if (route.accounts.isNotEmpty) text('network.used_by_accounts', {'names': route.accounts.join(', ')}),
      if (route.profiles.isNotEmpty) text('network.used_by_profiles', {'names': route.profiles.join(', ')}),
    ];
    final words = [
      route.title,
      if (used.isEmpty) text('network.unused') else ...used,
      if (route.leases > 0) text('network.leases', {'count': '${route.leases}'}),
      if (route.state != null) route.state!,
      if (route.asksUnlock) text(route.unlocked ? 'network.unlocked_here' : 'network.locked_here'),
    ].join(' · ');
    final tried = _tried[route.name];
    return SettingsRow(
      key: Key('route ${route.name}'),
      title: route.name,
      leading: Icon(route.inForce ? Icons.alt_route : Icons.call_split, size: 24),
      description: words,
      below: (route.problems.isEmpty && tried == null)
          ? null
          : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              for (final problem in route.problems) Text(problem, key: Key('route-issue ${route.name}'), style: TextStyle(color: scheme.error)),
              if (tried != null) Text(tried, key: Key('route-test ${route.name}'), style: Theme.of(context).textTheme.bodySmall),
            ]),
      control: Wrap(spacing: 4, crossAxisAlignment: WrapCrossAlignment.center, children: [
        if (route.isDefault)
          Chip(key: Key('route-default ${route.name}'), label: Text(text(route.inForce ? 'network.default_badge' : 'network.default_after_restart')))
        else if (route.inForce)
          Chip(key: Key('route-in-force ${route.name}'), label: Text(text('network.default_until_restart'))),
        if (!route.isDefault)
          TextButton(key: Key('route-make-default ${route.name}'), onPressed: () => unawaited(_default(route)), child: Text(text('network.make_default'))),
        if (route.asksUnlock)
          route.unlocked
              ? TextButton(key: Key('route-lock ${route.name}'), onPressed: () => unawaited(_lock(route)), child: Text(text('network.lock')))
              : FilledButton(key: Key('route-unlock ${route.name}'), onPressed: () => unawaited(_unlock(route)), child: Text(text('network.unlock'))),
        TextButton(key: Key('route-test-run ${route.name}'), onPressed: () => unawaited(_try(route)), child: Text(text('network.test'))),
        if (!route.builtin) ...[
          IconButton(key: Key('route-edit ${route.name}'), tooltip: text('common.edit'), icon: const Icon(Icons.edit_outlined, size: 20), onPressed: () => unawaited(_edit(route))),
          IconButton(
            key: Key('route-remove ${route.name}'),
            tooltip: text('common.remove'),
            icon: Icon(Icons.delete_outline, size: 20, color: scheme.error),
            onPressed: () => unawaited(_remove(route)),
          ),
        ],
      ]),
    );
  }
}

/// Asks what a route asks of the person (an identity's passphrase) and hands it to the host, which keeps it for this connection alone.
/// What was typed is cleared once the host has taken it; a refusal is shown in the host's words and the field keeps its place, so the
/// person tries again without starting over.
class RouteUnlockDialog extends StatefulWidget {
  const RouteUnlockDialog({super.key, required this.routes, required this.route});

  final NetworkRoutes routes;
  final RouteRow route;

  @override
  State<RouteUnlockDialog> createState() => _RouteUnlockDialogState();
}

class _RouteUnlockDialogState extends State<RouteUnlockDialog> {
  final _answer = TextEditingController();
  bool _working = false;
  String? _problem;

  @override
  void dispose() {
    _answer.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_answer.text.isEmpty) return;
    setState(() {
      _working = true;
      _problem = null;
    });
    try {
      await widget.routes.unlock(widget.route.name, _answer.text);
      _answer.clear();
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted) setState(() => _problem = hostWords(error));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final route = widget.route;
    return AlertDialog(
      key: Key('route-unlock-dialog ${route.name}'),
      title: Text(route.unlockTitle ?? text('network.unlock')),
      content: SizedBox(
        width: 420,
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          if (route.unlockDetail case final detail?) Padding(padding: const EdgeInsets.only(bottom: 8), child: Text(detail)),
          Text(text('network.unlock_scope'), style: Theme.of(context).textTheme.bodySmall),
          const SizedBox(height: 8),
          TextField(
            key: Key('route-unlock-field ${route.name}'),
            controller: _answer,
            autofocus: true,
            obscureText: true,
            enableSuggestions: false,
            autocorrect: false,
            enableIMEPersonalizedLearning: false,
            decoration: const InputDecoration(border: OutlineInputBorder()),
            onSubmitted: (_) => unawaited(_submit()),
          ),
          if (_problem != null)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(_problem!, key: Key('route-unlock-problem ${route.name}'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
            ),
        ]),
      ),
      actions: [
        TextButton(onPressed: _working ? null : () => Navigator.of(context).pop(), child: Text(text('common.cancel'))),
        FilledButton(key: Key('route-unlock-submit ${route.name}'), onPressed: _working ? null : () => unawaited(_submit()), child: Text(text('network.unlock'))),
      ],
    );
  }
}

/// Makes a route or changes one: its name (fixed once made), the provider and the form that provider's schema describes. A setting
/// that names a host variable is the name of the variable, never a value. A refusal is shown in the host's own words.
class RouteDialog extends StatefulWidget {
  const RouteDialog({super.key, required this.routes, this.route});

  final NetworkRoutes routes;

  /// The route being changed; null makes a new one.
  final RouteRow? route;

  @override
  State<RouteDialog> createState() => _RouteDialogState();
}

class _RouteDialogState extends State<RouteDialog> {
  late final TextEditingController _name = TextEditingController(text: widget.route?.name ?? '');
  late String? _provider = _initial()?.provider;
  late Map<String, Object?> _start = {...?widget.route?.settings};
  var _form = SharedFormController();
  late final TextEditingController _share = TextEditingController(text: (widget.route?.shareWith ?? const <String>[]).join(', '));
  int _generation = 0;
  bool _saving = false;
  String? _problem;

  RouteOffer? get _offer => widget.routes.offers.where((each) => each.provider == _provider).firstOrNull;

  RouteOffer? _initial() {
    final offers = widget.routes.offers;
    final held = widget.route?.provider;
    return offers.where((each) => each.provider == held).firstOrNull ?? offers.firstOrNull;
  }

  @override
  void dispose() {
    _name.dispose();
    _share.dispose();
    _form.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final text = AppText.of(context);
    final offer = _offer;
    final name = _name.text.trim();
    if (offer == null) return;
    if (name.isEmpty) {
      setState(() => _problem = text('network.name_needed'));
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
      final shared = [for (final scope in _share.text.split(RegExp(r'[,\s]+'))) if (scope.isNotEmpty) scope];
      // Sent when it has something to say or has something to clear, so a route made without it is written as before.
      final send = shared.isNotEmpty || (widget.route?.shareWith.isNotEmpty ?? false);
      await widget.routes.save(name, offer.provider, _form.values(), shareWith: send ? shared : null);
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
    return AlertDialog(
      key: const Key('route-dialog'),
      title: Text(widget.route == null ? text('network.add_title') : text('network.edit_title', {'name': widget.route!.name})),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          // Room for the label over the first box, which the scroll would cut.
          padding: const EdgeInsets.only(top: 8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            TextField(
              key: const Key('route-name'),
              controller: _name,
              enabled: widget.route == null,
              decoration: InputDecoration(labelText: text('network.name')),
            ),
            const SizedBox(height: 12),
            DropdownButtonFormField<String>(
              key: const Key('route-provider'),
              initialValue: offer?.provider,
              decoration: InputDecoration(labelText: text('network.provider')),
              items: [for (final each in widget.routes.offers) DropdownMenuItem(value: each.provider, child: Text(each.title))],
              onChanged: widget.route != null
                  ? null
                  : (picked) => setState(() {
                      _provider = picked;
                      _start = {};
                      _form.dispose();
                      _form = SharedFormController();
                      _generation++;
                    }),
            ),
            if (offer?.description != null) Padding(padding: const EdgeInsets.only(top: 6), child: Text(offer!.description!, style: Theme.of(context).textTheme.bodySmall)),
            if (offer != null && offer.secrets.isNotEmpty)
              Padding(padding: const EdgeInsets.only(top: 6), child: Text(text('network.secret_note'), style: Theme.of(context).textTheme.bodySmall)),
            if (offer != null)
              SharedForm(
                key: ValueKey('route-form-${offer.provider}-$_generation'),
                controller: _form,
                schema: offer.schema,
                form: offer.form,
                values: _start,
              ),
            const SizedBox(height: 12),
            TextField(
              key: const Key('route-share-with'),
              controller: _share,
              decoration: InputDecoration(labelText: text('network.share_with'), helperText: text('network.share_with_help'), helperMaxLines: 3),
            ),
            if (_problem != null) Padding(padding: const EdgeInsets.only(top: 8), child: Text(_problem!, key: const Key('route-dialog-problem'), style: TextStyle(color: scheme.error))),
          ]),
        ),
      ),
      actions: [
        TextButton(key: const Key('route-cancel'), onPressed: () => Navigator.pop(context), child: Text(text('common.cancel'))),
        FilledButton(key: const Key('route-save'), onPressed: _saving ? null : () => unawaited(_save()), child: Text(text('common.save'))),
      ],
    );
  }
}

/// Picks the route an account's own requests leave by: the host's, or one of its routes. Pops the name, the empty text for the host's,
/// and null when the person leaves it as it is.
class AccountRouteDialog extends StatelessWidget {
  const AccountRouteDialog({super.key, required this.account, required this.current, required this.routes});

  final String account;
  final String? current;
  final NetworkRoutes routes;

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    Widget row(String keyName, String title, String? detail, bool chosen, String value) => ListTile(
      key: Key('account-route-pick $keyName'),
      title: Text(title),
      subtitle: detail == null ? null : Text(detail),
      trailing: chosen ? const Icon(Icons.check, size: 20) : null,
      onTap: () => Navigator.of(context).pop(value),
    );
    return AlertDialog(
      key: const Key('account-route-dialog'),
      title: Text(text('network.account_route_title', {'name': account})),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Padding(padding: const EdgeInsets.only(bottom: 8), child: Text(text('network.account_route_help'))),
            row('default', text('network.account_route_default', {'name': routes.defaultRoute ?? 'system'}), switch (routes.nextDefault) {
              final next? => text('network.account_route_default_next', {'name': next}),
              null => null,
            }, current == null, ''),
            for (final route in routes.routes) row(route.name, route.name, route.title, current == route.name, route.name),
          ]),
        ),
      ),
      actions: [TextButton(onPressed: () => Navigator.of(context).pop(), child: Text(text('common.cancel')))],
    );
  }
}

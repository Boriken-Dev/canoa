/// Canoa's part of the shared account screens (`package:coqui_acp_chat_ui/accounts.dart`): its marks and names, the form it
/// draws for what a method asks before it runs, and the words it says of its own.
library;

import 'dart:async';

import 'package:coqui_acp_chat_ui/accounts.dart';
import 'package:material_ui/material_ui.dart';

import '../forms/guatiao_library.dart';
import '../forms/draft_form.dart';
import '../l10n/app_text.dart';
import '../sources/source_icons.dart';
import '../store/programs.dart';
import '../store/programs_view.dart' show runProgramAction;
import 'account_models.dart';
import 'accounts_controller.dart';

/// Adds an account, through the account provider [provider] as it opens, or shows [signIn]. Completes with the account's name
/// once it signed in and the person closed the dialog, else null.
Future<String?> showCanoaAccountDialog(
  BuildContext context,
  AccountsController accounts, {
  String? provider,
  SignIn? signIn,
  ProgramStores? programs,
}) async {
  final text = AppText.of(context);
  final spanish = Localizations.maybeLocaleOf(context)?.languageCode == 'es';
  final host = _DialogSignIns(accounts, signIn);
  String groupOf(AccountProviderInfo each) => accounts.providerNamed(each.id)?.groupId ?? each.id;
  String? installedFor;
  final account = await showAccountDialog(
    context,
    host: host,
    away: !accounts.hostIsHere,
    provider: provider,
    signIn: signIn,
    options: AccountOptions(
      words: spanish ? _SpanishWords(text, host) : _Words(text, host),
      providerIcon: (_, each) => SourceMark.provider(groupOf(each), size: 18),
      methodIcon: (_, each, method) => SourceMark.provider(accountMarkId(groupOf(each), method.produces), size: 24, key: Key('method-mark ${method.id}')),
      standardTitle: standardTitle,
      suggestName: (each) => groupOf(each).toLowerCase().replaceAll('_accounts', ''),
      taken: (name) => accounts.named(name) != null,
      inputs: (_, method, onChanged) => _MethodInputs(key: ObjectKey(method), method: method, onChanged: onChanged),
      more: programs == null ? null : (dialog, draft) {
        final provider = accounts.providerNamed(draft.provider.id);
        final harness = provider?.agent;
        final catalog = accounts.catalogIfKnown(draft.provider.id);
        if (provider == null || harness == null || catalog?.logins.any((method) => method.unavailable != null) != true) return null;
        return TextButton(
          key: const Key('account-install'),
          child: Text(text('store.install_program', {'program': provider.label})),
          onPressed: () async {
            await programs.ensure();
            if (!dialog.mounted) return;
            final status = programs.forSource(harness: harness, label: provider.label);
            if (status == null) {
              ScaffoldMessenger.maybeOf(dialog)?.showSnackBar(SnackBar(content: Text(text('accounts.install_unavailable'))));
              return;
            }
            if (status.copy == null && !await runProgramAction(dialog, programs, status, 'install')) return;
            if (!dialog.mounted) return;
            installedFor = provider.id;
            Navigator.pop(dialog);
          },
        );
      },
    ),
  );
  final installed = installedFor;
  if (installed != null && context.mounted) {
    return showCanoaAccountDialog(context, accounts, provider: installed, programs: programs);
  }
  return account;
}

/// Tracks whether this dialog's sign-in has presented its first page or question.
final class _DialogSignIns implements SignInHost {
  _DialogSignIns(this.accounts, SignIn? signIn) {
    if (signIn != null) _follow(signIn);
  }

  final AccountsController accounts;
  bool prompted = false;

  @override
  Future<AccountCatalog> catalog(String provider) => accounts.catalog(provider);

  @override
  Future<List<AccountProviderInfo>> providers() => accounts.providers();

  @override
  Future<List<SignIn>> underWay() => accounts.underWay();

  @override
  bool get keepsSignIns => accounts.keepsSignIns;

  @override
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key}) =>
      _follow(accounts.begin(provider: provider, name: name, method: method, inputs: inputs, again: again, key: key));

  SignIn _follow(SignIn run) {
    prompted = run.page != null || run.asking != null;
    if (prompted || !run.running) return run;
    void changed() {
      prompted = run.page != null || run.asking != null;
      if (prompted || !run.running) run.removeListener(changed);
    }
    run.addListener(changed);
    return run;
  }
}

/// The shared words, with what Canoa does with an account it added.
mixin _Offers on AccountWords {
  AppText get app;
  _DialogSignIns get host;

  @override
  String added(String name) => app('accounts.added_offered', {'name': name});

  @override
  String get waiting => host.prompted ? super.waiting : app('accounts.waiting_for_program');
}

final class _Words extends AccountWords with _Offers {
  _Words(this.app, this.host);

  @override
  final AppText app;
  @override
  final _DialogSignIns host;
}

final class _SpanishWords extends SpanishAccountWords with _Offers {
  _SpanishWords(this.app, this.host);

  @override
  final AppText app;
  @override
  final _DialogSignIns host;
}

/// What a method asks before it runs, drawn as every form of Canoa's is. The shared dialog takes no secret here.
class _MethodInputs extends StatefulWidget {
  const _MethodInputs({super.key, required this.method, required this.onChanged});

  final LoginMethodInfo method;

  /// Given the values, or null while they cannot be sent.
  final ValueChanged<Map<String, Object?>?> onChanged;

  @override
  State<_MethodInputs> createState() => _MethodInputsState();
}

class _MethodInputsState extends State<_MethodInputs> {
  /// What the form starts with: each member's default, so what is shown chosen is what is answered.
  late final Map<String, Object?> _start = {
    for (final MapEntry(:key, :value) in widget.method.inputFields.entries)
      if (value['default'] != null) key: value['default'],
  };
  final _form = FormDraft();

  @override
  void initState() {
    super.initState();
    // Reported once the form is made, which waits for guatiao's functions: after the frame, so that the form asked for them first.
    WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(loadGuatiao().then((_) {
      if (mounted && _form.ready) _report(_form.acceptable);
    }, onError: (Object _) {})));
  }

  @override
  void dispose() {
    _form.dispose();
    super.dispose();
  }

  void _report(bool sendable) => widget.onChanged(sendable ? _form.values() : null);

  @override
  Widget build(BuildContext context) => DraftForm(
    draft: _form,
    schema: widget.method.inputs,
    values: _start,
    // Not `check`, which takes the focus to the first member that is wrong: what typed text is wrong with is said at its member
    // as it is typed, and one still needed only holds the button.
    onChanged: (_) => _report(_form.acceptable),
  );
}

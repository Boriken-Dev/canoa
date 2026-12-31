/// Canoa's part of the shared account screens (`package:coqui_acp_chat_ui/accounts.dart`): its marks and names, the form it
/// draws for what a method asks before it runs, and the words it says of its own.
library;

import 'dart:async';

import 'package:coqui_acp_chat_ui/accounts.dart';
import 'package:flutter/widgets.dart';

import '../forms/guatiao_library.dart';
import '../forms/draft_form.dart';
import '../l10n/app_text.dart';
import '../sources/source_icons.dart';
import 'account_models.dart';
import 'accounts_controller.dart';

/// Adds an account, through the account provider [provider] as it opens, or shows [signIn]. Completes with the account's name
/// once it signed in and the person closed the dialog, else null.
Future<String?> showCanoaAccountDialog(BuildContext context, AccountsController accounts, {String? provider, SignIn? signIn}) {
  final text = AppText.of(context);
  final spanish = Localizations.maybeLocaleOf(context)?.languageCode == 'es';
  String groupOf(AccountProviderInfo each) => accounts.providerNamed(each.id)?.groupId ?? each.id;
  return showAccountDialog(
    context,
    host: accounts,
    away: !accounts.hostIsHere,
    provider: provider,
    signIn: signIn,
    options: AccountOptions(
      words: spanish ? _SpanishWords(text) : _Words(text),
      providerIcon: (_, each) => SourceMark.provider(groupOf(each), size: 18),
      methodIcon: (_, each, method) => SourceMark.provider(accountMarkId(groupOf(each), method.produces), size: 24, key: Key('method-mark ${method.id}')),
      standardTitle: standardTitle,
      suggestName: (each) => groupOf(each).toLowerCase().replaceAll('_accounts', ''),
      taken: (name) => accounts.named(name) != null,
      inputs: (_, method, onChanged) => _MethodInputs(key: ObjectKey(method), method: method, onChanged: onChanged),
    ),
  );
}

/// The shared words, with what Canoa does with an account it added.
mixin _Offers on AccountWords {
  AppText get app;

  @override
  String added(String name) => app('accounts.added_offered', {'name': name});
}

final class _Words extends AccountWords with _Offers {
  _Words(this.app);

  @override
  final AppText app;
}

final class _SpanishWords extends SpanishAccountWords with _Offers {
  _SpanishWords(this.app);

  @override
  final AppText app;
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

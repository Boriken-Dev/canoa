import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';

/// One line of the account menu: what it is called, its symbol and what choosing it does. The menu is a list of these, so a later
/// option (a profile, a change of look) is one more entry and no new widget.
class AccountMenuItem {
  const AccountMenuItem({required this.id, required this.label, required this.symbol, required this.onSelected, this.danger = false});

  /// Names the entry in the menu's keys (`account-menu <id>`).
  final String id;
  final String label;

  /// The symbol the entry draws, by the name the look can replace.
  final String symbol;
  final VoidCallback onSelected;

  /// Whether the entry ends something (signing out), drawn in the error colour.
  final bool danger;
}

/// Up to two capital letters that stand for [name], a display name or an email address: the first letters of its first and last
/// words (the local part of an address, without a +tag, split at dots, underscores and hyphens). One word gives one letter; null when it holds no
/// letter at all, which is when the corner draws a person's outline instead.
String? accountInitials(String? name) {
  if (name == null) return null;
  var text = name.trim();
  final at = text.indexOf('@');
  if (at > 0) {
    text = text.substring(0, at);
    final tag = text.indexOf('+');
    if (tag > 0) text = text.substring(0, tag);
  }
  final words = [
    for (final word in text.split(RegExp(r'[\s._\-]+')))
      if (RegExp(r'^\p{L}', unicode: true).hasMatch(word)) word,
  ];
  if (words.isEmpty) return null;
  String letter(String word) => String.fromCharCode(word.runes.first).toUpperCase();
  return words.length == 1 ? letter(words.first) : letter(words.first) + letter(words.last);
}

/// The account at the foot of the section rail: a small circle with the person's picture, else their initials, else a person's
/// outline, and a menu that opens beside it with who is signed in and [items].
class AccountCorner extends StatelessWidget {
  const AccountCorner({super.key, this.name, this.detail, this.avatar, this.items = const []});

  /// Who is signed in (a name or an email address); null where nobody is: the local app.
  final String? name;

  /// Where they are signed in: the address of the portal, shown under the name.
  final String? detail;

  /// The person's picture, when one is known.
  final ImageProvider? avatar;
  final List<AccountMenuItem> items;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final initials = accountInitials(name);
    final who = name ?? context.t('account.this_computer');
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
      child: PopupMenuButton<AccountMenuItem>(
        key: const ValueKey('account'),
        tooltip: name == null ? context.t('account.title') : context.t('account.signed_in_as', {'account': name}),
        position: PopupMenuPosition.over,
        offset: const Offset(52, 0),
        onSelected: (item) => item.onSelected(),
        itemBuilder: (context) => [
          PopupMenuItem<AccountMenuItem>(
            key: const ValueKey('account-menu who'),
            enabled: false,
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              Text(who, style: Theme.of(context).textTheme.titleSmall?.copyWith(color: scheme.onSurface)),
              if (detail != null) Text(detail!, style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
            ]),
          ),
          if (items.isNotEmpty) const PopupMenuDivider(),
          for (final item in items)
            PopupMenuItem<AccountMenuItem>(
              key: ValueKey('account-menu ${item.id}'),
              value: item,
              child: Row(children: [
                SymbolIcon(item.symbol, size: 20, color: item.danger ? scheme.error : scheme.onSurfaceVariant),
                const SizedBox(width: 12),
                Flexible(child: Text(item.label, overflow: TextOverflow.ellipsis, style: item.danger ? TextStyle(color: scheme.error) : null)),
              ]),
            ),
        ],
        child: SizedBox(
          width: 44,
          height: 44,
          child: Center(
            child: Container(
              key: const ValueKey('account-circle'),
              width: 32,
              height: 32,
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: scheme.primaryContainer,
                shape: BoxShape.circle,
                border: Border.all(color: scheme.outlineVariant),
                image: avatar == null ? null : DecorationImage(image: avatar!, fit: BoxFit.cover),
              ),
              child: avatar != null
                  ? null
                  : initials == null
                      ? SymbolIcon('account', size: 18, color: scheme.onPrimaryContainer)
                      : Text(
                          initials,
                          style: TextStyle(color: scheme.onPrimaryContainer, fontWeight: FontWeight.w600, fontSize: 12),
                        ),
            ),
          ),
        ),
      ),
    );
  }
}

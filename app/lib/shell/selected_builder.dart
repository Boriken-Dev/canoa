import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';

/// Builds from what [select] reads of whatever [listenable] holds, and builds again only when what it reads is no longer the
/// same: a page that shows one concern of a store that tells of every concern listens to that one.
///
/// The owner keeps the state; this keeps only the last value read, to compare. [builder] draws from the value it is given and
/// reads nothing else of the owner, since a change in anything else would not reach it. A value is the same as the last when it
/// is equal to it ([==]; lists are compared by their items), or when [same] says so.
class SelectedBuilder<T> extends StatefulWidget {
  const SelectedBuilder({super.key, required this.listenable, required this.select, required this.builder, this.same});

  final Listenable listenable;

  /// Reads the concern. It runs at each notice of [listenable], so it is cheap.
  final T Function() select;

  final Widget Function(BuildContext context, T value) builder;

  /// Whether two values read are the same; [==] where null.
  final bool Function(T before, T after)? same;

  @override
  State<SelectedBuilder<T>> createState() => _SelectedBuilderState<T>();
}

class _SelectedBuilderState<T> extends State<SelectedBuilder<T>> {
  late T _value = widget.select();

  bool _same(T before, T after) {
    final same = widget.same;
    if (same != null) return same(before, after);
    if (before is List && after is List) return listEquals(before, after);
    return before == after;
  }

  void _noticed() {
    if (!mounted) return;
    final next = widget.select();
    if (_same(_value, next)) return;
    setState(() => _value = next);
  }

  @override
  void initState() {
    super.initState();
    widget.listenable.addListener(_noticed);
  }

  @override
  void didUpdateWidget(SelectedBuilder<T> old) {
    super.didUpdateWidget(old);
    if (!identical(old.listenable, widget.listenable)) {
      old.listenable.removeListener(_noticed);
      widget.listenable.addListener(_noticed);
    }
    // A parent that builds again may hand over another way of reading, so what is shown is read again.
    _value = widget.select();
  }

  @override
  void dispose() {
    widget.listenable.removeListener(_noticed);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _value);
}

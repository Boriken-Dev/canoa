// The models without Flutter tell of a change through ChatNotifier; widgets watch them as a Listenable.
import 'package:canoa/listenable.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ChatNotifier;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Model extends ChatNotifier {
  int count = 0;

  void add() {
    count++;
    notifyListeners();
  }
}

void main() {
  testWidgets('a widget follows a model through one Listenable, and lets go of it', (tester) async {
    final model = _Model();
    expect(identical(model.listenable, model.listenable), isTrue);
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: ListenableBuilder(listenable: model.listenable, builder: (context, _) => Text('${model.count}')),
    ));
    model.add();
    await tester.pump();
    expect(find.text('1'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    expect(model.hasListeners, isFalse);
  });
}

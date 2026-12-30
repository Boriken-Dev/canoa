import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

/// Stands in for the app's data.
const tasks = [
  (id: '1', title: 'Name the app', about: 'In main.dart and shell.dart.'),
  (id: '2', title: 'Choose its colour', about: 'The seed is in look.dart.'),
  (id: '3', title: 'Give it its data', about: 'This list is in tasks.dart.'),
];

/// A list and its detail: beside each other where both have room, else the detail over the list.
class TasksPage extends StatelessWidget {
  const TasksPage({super.key, required this.layout, required this.routes});

  final ShellLayout layout;
  final ShellRoutes routes;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: routes,
    builder: (context, _) {
      final shown = tasks.where((each) => each.id == routes.item).firstOrNull;
      return ListDetail(
        layout: layout,
        id: 'tasks',
        list: ListView(
          children: [
            for (final task in tasks)
              SideRow(
                leading: const Icon(Icons.circle_outlined),
                title: task.title,
                selected: task == shown,
                onTap: () => routes.go('tasks', task.id),
              ),
          ],
        ),
        empty: const EmptyState(icon: Icons.task_alt, title: 'Choose a task'),
        detail: shown == null ? null : _detail(shown),
        detailLabel: shown?.title,
        onClose: () => routes.go('tasks'),
      );
    },
  );

  Widget _detail(({String id, String title, String about}) task) => Builder(
    key: ValueKey(task.id),
    builder: (context) => ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Row(
          spacing: 8,
          children: [
            if (!ListDetail.isBeside(context))
              ToolButton(
                icon: Icons.arrow_back,
                tooltip: 'Back to the tasks',
                onPressed: () => routes.go('tasks'),
              ),
            Expanded(
              child: Text(
                task.title,
                style: Theme.of(context).textTheme.titleLarge,
              ),
            ),
          ],
        ),
        const SizedBox(height: 8),
        Text(task.about),
        const SizedBox(height: 16),
        Align(
          alignment: AlignmentDirectional.centerStart,
          child: FilledButton(
            onPressed: () =>
                ShellNotices.of(context)
                    .show('${task.title}: done', kind: NoticeKind.success),
            child: const Text('Mark as done'),
          ),
        ),
      ],
    ),
  );
}

import '../store/programs.dart';
import 'sources.dart';

/// What the Store's extensions report of [source]'s program, as the source's readiness; null when no extension serves it, and
/// then the host's own listing of what the source is missing stands. Asks the host for the copies the first time, nothing
/// more: the newest version is asked only by a page that shows it.
Future<SourceCheck?> storeReadiness(ProgramStores programs, AgentSource source) async {
  await programs.ensure();
  final status = programs.forSource(harness: source.harness, label: source.label);
  if (status == null) return null;
  final copy = status.copy;
  final note = switch (copy?.update) {
    UpdatedElsewhere(:final how) => how,
    UpdatedNever(:final why) => why,
    _ => null,
  };
  return SourceCheck.fromStore(
    store: status.info.provider,
    title: status.info.title,
    installed: status.installed,
    path: copy?.path,
    version: status.version,
    latest: status.latest?.known == true ? status.latest?.version : null,
    updateAvailable: status.updateAvailable,
    updateNote: note,
    problem: status.problem,
    managed: copy?.managed ?? false,
  );
}

/// What the Store's report [store] and the host's own list of what [source] is missing ([hostMissing], empty when the host found
/// everything it runs) say together. The Store only knows the copies it can see: a program the host runs from somewhere else (a
/// file named in the entry, a command already on PATH) is one it does not list, and offering to install a second copy of a program
/// that is running would be wrong. So a source the host runs is ready, not managed, with the Store's buttons still there for a
/// person who wants its own copy. A program the Store has not found and the host has not either stays missing.
SourceCheck reconcileCheck(SourceCheck store, List<String> hostMissing) {
  if (store.problem != null || store.missing.isEmpty || hostMissing.isNotEmpty) return store;
  return SourceCheck(
    store: store.store,
    title: store.title,
    found: store.found,
    updateNote: store.updateNote,
  );
}

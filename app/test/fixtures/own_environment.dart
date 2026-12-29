/// The environment of a test process, made the test's own as `crates/canoa-host/src/test_isolation.rs` does: a host run in
/// the test's process keeps credentials in memory, never in the person's store, and is told nothing of the session that
/// runs the tests.
library;

export 'own_environment_stub.dart' if (dart.library.ffi) 'own_environment_io.dart';

/// What a run or a host sets on what it starts for an agent, and the person's own choice of `canoa.cfg`.
const _ofARun = {'CANOA_CONFIG', 'CANOA_AGENT_STARTED', 'CANOA_RUN_DEPTH', 'CANOA_TASK_URL', 'CANOA_TASK_TOKEN', 'CANOA_DELEGATE_URL', 'CANOA_DELEGATE_TOKEN'};

/// Whether a test process is to be without the variable [name]: it says who a session is, or comes from a run.
bool notForATest(String name) {
  final upper = name.toUpperCase();
  return upper == 'AGENT' || upper.startsWith('AGENTS_') || upper.startsWith('AOS_') || upper.endsWith('_OVERLAY_ROOT') || upper.endsWith('_OVERLAY_STATE') || _ofARun.contains(upper);
}

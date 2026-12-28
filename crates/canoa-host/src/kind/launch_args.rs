//! The arguments a profile adds to the command line of a program that takes its access when it starts. A harness provider takes
//! no arguments, so they are put after its own as the program is spawned.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{ProcessSpawner, SpawnSpec, SpawnedProcess};

/// `inner` starting every program with `args` after its own; `inner` itself when there are none.
pub(crate) fn spawner(
    inner: Object<dyn ProcessSpawner>,
    args: &[String],
) -> Object<dyn ProcessSpawner> {
    if args.is_empty() {
        return inner;
    }
    WithArgs {
        args: args.to_vec(),
        inner,
    }
    .into_object()
}

/// A spawner that appends [`Self::args`] to each program's and does all else as the one it wraps.
struct WithArgs {
    args: Vec<String>,
    inner: Object<dyn ProcessSpawner>,
}

impl canoa::environment::spawner::ProcessSpawnerWrapper for WithArgs {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn ProcessSpawner {
        &*self.inner
    }

    fn spawn(&self, mut spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        spec.args.extend(self.args.iter().cloned());
        self.inner.spawn(spec)
    }
}

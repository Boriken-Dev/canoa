//! The commands the secret tools run (`secret_use`) hold a secret in their environment. They are started by the host's own process
//! starter, in a group of their own, so that ending one never signals a group whose leader someone else collected.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks and processes are std's"
)]

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use canoa::connection_layer::{Launch, LayerHost, Running, Started};

/// The host the commands are started through, with its handle: the one that last gave a connection its tools.
static HOST: Mutex<Option<(String, Arc<dyn LayerHost>)>> = Mutex::new(None);

/// Has the secret tools' commands start through `host`, known as `handle`, from now on.
pub(crate) fn use_host(handle: &str, host: &Arc<dyn LayerHost>) {
    if !host.starts_processes() {
        return;
    }
    *HOST.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((handle.to_owned(), Arc::clone(host)));
    coqui_acp_secrets::set_starter(Arc::new(ThroughHost));
}

/// Lets go of the host known as `handle`, which is gone.
pub(crate) fn forget_host(handle: &str) {
    let mut kept = HOST.lock().unwrap_or_else(PoisonError::into_inner);
    let gone = kept.take_if(|(held, _)| held == handle);
    drop(kept);
    drop(gone);
}

struct ThroughHost;

impl coqui_acp_secrets::Starter for ThroughHost {
    fn start(&self, launch: &coqui_acp_secrets::Launch) -> io::Result<coqui_acp_secrets::Started> {
        let host = HOST
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|(_, host)| Arc::clone(host))
            .ok_or_else(|| io::Error::other("no host to start the command through"))?;
        let Started {
            process,
            stdout,
            stderr,
        } = host.start_process(&Launch {
            program: launch.program.clone(),
            args: launch.args.clone(),
            cwd: launch.cwd.clone(),
            env: launch.env.clone(),
        })?;
        Ok(coqui_acp_secrets::Started {
            process: Box::new(Held(process)),
            stdout,
            stderr,
        })
    }
}

/// A process the host started, as the tools' runner holds it.
struct Held(Box<dyn Running>);

impl coqui_acp_secrets::Process for Held {
    fn try_wait(&mut self) -> io::Result<Option<Option<i32>>> {
        self.0.try_wait()
    }

    fn end_group_after_exit(&mut self) {
        self.0.end_group_after_exit();
    }

    fn end(&mut self) {
        self.0.end();
    }
}

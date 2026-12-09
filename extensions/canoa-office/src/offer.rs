//! Starting and stopping the offer of the application's tools to the host. It runs on a thread of its own from `OnConnection` to the
//! application's shutdown; `OnConnection` itself only marshals the `Application` object and starts the thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::System::Com::IDispatch;

use crate::ask::DialogAsker;
use crate::context::{client_of_exe, current_exe_name};
use crate::dispatch::{Apartment, hand_off};
use crate::host::{TOOLS_ENTRY, door_name, home_dir};
use crate::link::DoorLink;
use crate::log::log;
use crate::tools::serve::{Link, Offer};
use crate::tools::{PROVIDERS, keep_offering, tools_for};

/// The offer, for as long as it is held: dropping it stops the thread.
#[derive(Debug)]
pub struct Offering {
    stop: Arc<AtomicBool>,
}

impl Drop for Offering {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Starts offering the tools of the application this process is, with `application` as its object. `None` for a process that is not
/// one of the four, or when the object cannot be handed to the thread.
#[must_use]
pub fn start(application: &IDispatch) -> Option<Offering> {
    let exe = current_exe_name();
    let provider = client_of_exe(&exe);
    if !PROVIDERS.contains(&provider) {
        return None;
    }
    let handoff = match hand_off(application) {
        Ok(handoff) => handoff,
        Err(why) => {
            log(&format!(
                "tools: the application could not be marshalled: {why}"
            ));
            return None;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let held = Arc::clone(&stop);
    let spawned = std::thread::Builder::new()
        .name("canoa-office-tools".to_owned())
        .spawn(move || {
            // The apartment outlives the proxy it holds: locals drop in reverse order.
            let _apartment = Apartment::enter();
            let app = match handoff.receive() {
                Ok(app) => app,
                Err(why) => {
                    log(&format!("tools: no proxy to the application: {why}"));
                    return;
                }
            };
            let tools = tools_for(provider);
            let offer = Offer {
                provider,
                tools: &tools,
                app: &app,
                asker: &DialogAsker,
            };
            let mut connect = || {
                let home = home_dir().ok_or_else(|| std::io::Error::other("no home folder"))?;
                DoorLink::open(&door_name(&home), TOOLS_ENTRY)
                    .map(|link| Box::new(link) as Box<dyn Link>)
            };
            log(&format!("tools: offering {provider}"));
            keep_offering(&offer, &mut connect, &held, &|line| log(line));
            log("tools: stopped");
        });
    spawned.ok().map(|_| Offering { stop })
}

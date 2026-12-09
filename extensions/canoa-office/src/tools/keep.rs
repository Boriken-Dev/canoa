//! Keeping the offer up: connecting to the host's door, serving until it ends, and again later, for as long as the add-in lives.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::serve::{Ended, Link, Offer};

/// The first wait after a failure, doubled up to [`LONGEST`].
const SHORTEST: Duration = Duration::from_secs(1);
/// The longest wait between two tries.
const LONGEST: Duration = Duration::from_secs(15);

/// Sleeps `wait`, looking at `stop` meanwhile.
fn pause(wait: Duration, stop: &AtomicBool) {
    let until = Instant::now() + wait;
    while Instant::now() < until && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Offers the tools to the host until `stop` is set: with no host (no door, or the host started again) it tries again a little later,
/// each time a little longer, so a session started outside the application finds the tools whenever both run. `note` hears what
/// happened, in a line, for the log.
pub fn keep_offering(
    offer: &Offer<'_>,
    connect: &mut dyn FnMut() -> io::Result<Box<dyn Link>>,
    stop: &AtomicBool,
    note: &dyn Fn(&str),
) {
    let mut wait = SHORTEST;
    while !stop.load(Ordering::SeqCst) {
        match connect() {
            Ok(mut link) => {
                note("tools: connected to the host");
                match offer.serve(&mut *link, stop) {
                    Ended::Stopped => break,
                    Ended::Refused(why) => {
                        note(&format!("tools: the host did not take them: {why}"));
                        wait = LONGEST;
                    }
                    Ended::Link(why) => {
                        note(&format!("tools: the link ended: {why}"));
                        wait = SHORTEST;
                    }
                }
            }
            Err(why) if why.kind() == io::ErrorKind::NotFound => {
                // No host holds the home: nothing to say each time.
                wait = (wait * 2).min(LONGEST);
            }
            Err(why) => {
                note(&format!("tools: no link to the host: {why}"));
                wait = (wait * 2).min(LONGEST);
            }
        }
        pause(wait, stop);
    }
}

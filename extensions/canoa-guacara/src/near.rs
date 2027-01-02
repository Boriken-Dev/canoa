//! The machines of the local network that say they share vaults. Anybody there can say so: what is heard is an address to suggest,
//! and the id a person gives for the machine is what it is then asked by.

use core::net::{IpAddr, SocketAddr};
use core::time::Duration;
use std::time::Instant;

use guacara::near::{Change, Look, Near, Network, look};

/// The longest name that is shown of a machine, in characters.
const MAX_NAME: usize = 64;
/// How long one wait for something new lasts at most.
const STEP: Duration = Duration::from_millis(250);

/// A machine that says it shares vaults.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Nearby {
    /// What it calls itself: one line of at most 64 characters.
    pub name: String,
    /// Where it says it listens, the address most likely to work from here first. Never empty.
    pub at: Vec<SocketAddr>,
}

impl Nearby {
    /// One that calls itself `name`, which is cut to one line, and listens `at` these.
    #[must_use]
    pub fn new(name: &str, at: Vec<SocketAddr>) -> Self {
        let line: String = name
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .filter(|c| !c.is_control() && !hides(*c))
            .collect();
        let line = line.split(' ').filter(|word| !word.is_empty());
        let line = line.collect::<Vec<_>>().join(" ");
        let name = line.chars().take(MAX_NAME).collect::<String>();
        Self {
            name: name.trim_end().to_owned(),
            at,
        }
    }

    /// The address to suggest, as an entry's settings take it.
    #[must_use]
    pub fn address(&self) -> Option<String> {
        self.at.first().map(|at| format!("tcp://{at}"))
    }

    /// Whether `address`, as an entry holds it, is one of this machine's: the same port at one of its addresses, or at its name.
    #[must_use]
    pub fn is_at(&self, address: &str) -> bool {
        let address = address.trim();
        // `desk:7722` names a machine and its port, not a scheme.
        let candidate = if address.contains("://") {
            std::borrow::Cow::Borrowed(address)
        } else {
            std::borrow::Cow::Owned(format!("tcp://{address}"))
        };
        let Ok(parsed) = guamo::ConnectionString::parse(&candidate, &guamo::Standard) else {
            return false;
        };
        let Some(host) = parsed.host() else {
            return false;
        };
        let Some(port) = host.port() else {
            return false;
        };
        let host = host.name();
        let mut here = self.at.iter().filter(|at| at.port() == port);
        match host.parse::<IpAddr>() {
            Ok(ip) => here.any(|at| at.ip() == ip),
            Err(_) => {
                let name = host.split('.').next().unwrap_or_default();
                here.next().is_some() && name.eq_ignore_ascii_case(&self.name)
            }
        }
    }
}

/// Whether `c` changes how the text around it is shown and is not seen itself.
const fn hides(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// Listens to the local network for `wait` and answers who says there that they share vaults, by name. Nothing is announced, and
/// nobody is connected to.
///
/// # Errors
///
/// Why the network could not be listened to.
pub fn nearby(wait: Duration) -> Result<Vec<Nearby>, String> {
    let until = Instant::now() + wait;
    let mut heard = look(&Network::default()).map_err(|error| error.to_string())?;
    gather(|| {
        let left = until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| Look::next(&mut heard, left.min(STEP)))
    })
}

/// What `next` says until it says no more.
fn gather<E: ToString>(
    mut next: impl FnMut() -> Option<Result<Option<Change>, E>>,
) -> Result<Vec<Nearby>, String> {
    let mut near: Vec<Near> = Vec::new();
    while let Some(change) = next() {
        match change.map_err(|error| error.to_string())? {
            Some(Change::Here(here)) => {
                near.retain(|each| each.id != here.id);
                near.push(here);
            }
            Some(Change::Gone(id)) => near.retain(|each| each.id != id),
            _ => {}
        }
    }
    let mut near: Vec<Nearby> = near
        .iter()
        .map(|each| {
            let at = each.addresses.iter();
            let at = at.map(|ip| SocketAddr::new(*ip, each.port)).collect();
            Nearby::new(&each.name, at)
        })
        .collect();
    near.sort_by(|a, b| (&a.name, &a.at).cmp(&(&b.name, &b.at)));
    Ok(near)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str) -> SocketAddr {
        address.parse().expect("an address")
    }

    #[test]
    fn a_strangers_name_is_one_short_line() {
        let named = |name: &str| Nearby::new(name, vec![at("192.0.2.7:7722")]).name;
        assert_eq!(named("desk"), "desk");
        assert_eq!(
            named(" your\nbank\r\n\tsays \u{202e}yes\u{7} "),
            "your bank says yes"
        );
        assert_eq!(named(&"é".repeat(500)), "é".repeat(64));
    }

    #[test]
    fn the_address_suggested_is_the_first_as_an_entry_takes_it() {
        let near = Nearby::new("desk", vec![at("192.0.2.7:7722"), at("[2001:db8::7]:7722")]);
        assert_eq!(near.address().as_deref(), Some("tcp://192.0.2.7:7722"));
        let six = Nearby::new("desk", vec![at("[2001:db8::7]:7722")]);
        assert_eq!(six.address().as_deref(), Some("tcp://[2001:db8::7]:7722"));
    }

    #[test]
    fn an_entry_is_at_a_machine_by_any_of_its_addresses_or_its_name_and_the_port() {
        let near = Nearby::new("Desk", vec![at("192.0.2.7:7722"), at("[2001:db8::7]:7722")]);
        for here in [
            "tcp://192.0.2.7:7722",
            "192.0.2.7:7722",
            "wss://192.0.2.7:7722/vaults",
            "tcp://[2001:db8:0::7]:7722",
            "tcp://desk:7722",
            "desk:7722",
            "tcp://DESK.example.org:7722",
        ] {
            assert!(near.is_at(here), "{here}");
        }
        for elsewhere in [
            "",
            "tcp://192.0.2.7:7723",
            "tcp://192.0.2.8:7722",
            "tcp://laptop:7722",
            "tcp://desk:7723",
            "tcp://desk",
            "pipe://desk",
            "serial://COM3",
        ] {
            assert!(!near.is_at(elsewhere), "{elsewhere}");
        }
    }

    #[test]
    fn a_failure_of_the_network_is_said_and_silence_is_nobody() {
        let mut silence = vec![Some(Ok::<_, String>(None)), None].into_iter();
        assert_eq!(gather(|| silence.next().flatten()), Ok(Vec::new()));
        let mut broken = vec![Some(Err("no route".to_owned()))].into_iter();
        assert_eq!(
            gather(|| broken.next().flatten()),
            Err("no route".to_owned())
        );
    }
}

//! The sign-in throttle: coqui-access-kit's, over the portal's limits.
//!
//! Two of the kit's throttles count: one for what names an account (a password, and every step after the first), one for what
//! names none until it is right (a certificate, a passkey). The kit counts each method's tries from an address apart; the second
//! holds a certificate's and a passkey's tries from one address to `max_failures_per_pair`, as the portal always has, where the
//! first holds a password's to `max_failures_per_address` across accounts and `max_failures_per_pair` for each.

use core::net::IpAddr;
use core::time::Duration;

use coqui_access_kit::table::SourceError;
use coqui_access_kit::throttle::{self, Limit, Origin, ThrottleLimits};

use super::settings::Settings;

/// What a try names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject<'a> {
    /// The account whose name was typed, or the one an earlier step named.
    Account(&'a str),
    /// A certificate, counted by the address it came from.
    Certificate,
    /// A passkey, counted by the address it came from: it names its account only once it is right.
    Passkey,
}

/// The portal's failed sign-ins, by address, account and person.
pub struct Throttle {
    named: throttle::Throttle,
    unnamed: throttle::Throttle,
    /// What the tests read of the portal's counting and how they move its clock.
    #[cfg(test)]
    probe: probe::Probe,
}

impl core::fmt::Debug for Throttle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Throttle").finish_non_exhaustive()
    }
}

/// A try that was let through: a failure until [`Throttle::succeeded`] or [`Throttle::not_judged`] says otherwise.
#[derive(Debug)]
#[must_use]
pub struct Attempt {
    attempt: throttle::Attempt,
    named: bool,
    /// How long the try waits before the accounts are asked: the account's failures, from anywhere, make it slower.
    pub wait: Duration,
    #[cfg(test)]
    id: u64,
}

/// A try at a step after the first, counted against the person until it is said not to have failed.
#[derive(Debug)]
#[must_use]
pub struct PersonTry(throttle::Attempt);

/// Why a try was refused, for the log alone: the visitor is told the same whatever it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    /// Which limit refused it.
    pub limit: Limit,
    /// How long until that limit lets a try through again, if nobody makes one before; another may still refuse then. `None` where
    /// the limit counts tries that may be other people's, which the wait would tell of.
    pub tell_in: Option<Duration>,
}

impl Refused {
    /// Whether the try was refused only because too many tries wait at once: it was not counted and nothing more should wait.
    #[must_use]
    pub fn busy(self) -> bool {
        self.limit == Limit::Held
    }
}

/// Whole seconds, a part of one counting as one: the kit counts in seconds.
fn seconds(span: Duration) -> u64 {
    span.as_secs() + u64::from(span.subsec_nanos() > 0)
}

fn count(limit: usize) -> u32 {
    u32::try_from(limit).unwrap_or(u32::MAX)
}

/// The kit's limits for `settings`, with `per_address` and `per_unknown` the budget of one address and of every visitor whose
/// address is not known.
fn limits(settings: &Settings, per_address: usize) -> ThrottleLimits {
    let mut limits = ThrottleLimits::DEFAULT;
    limits.window_s = seconds(settings.failure_window);
    limits.per_account = count(settings.max_failures_per_pair);
    limits.per_address = count(per_address);
    limits.per_unknown = count(per_address);
    // An account's failures from everywhere slow its tries and never refuse them: the portal tells no known device apart, so a
    // limit here would let strangers shut its person out.
    limits.per_account_all = u32::MAX;
    limits.slow_after = count(settings.slow_after_user_failures);
    limits.slow_s = seconds(settings.slow);
    limits.slow_most_s = limits.slow_s.saturating_mul(30);
    limits.per_person = count(settings.max_factor_failures_per_person);
    limits.per_person_day = count(settings.max_factor_failures_per_day);
    limits.day_s = seconds(settings.factor_day);
    limits
}

impl Throttle {
    /// The throttle `settings` describe: `failure_window`, `max_failures_per_pair`, `max_failures_per_address`,
    /// `slow_after_user_failures`, `slow`, `max_factor_failures_per_person`, `max_factor_failures_per_day` and `factor_day`,
    /// each in whole seconds; the kit's own defaults for the rest.
    #[must_use]
    pub fn new(settings: &Settings) -> Self {
        let named = throttle::Throttle::new(limits(settings, settings.max_failures_per_address));
        let unnamed = throttle::Throttle::new(limits(
            settings,
            settings
                .max_failures_per_pair
                .min(settings.max_failures_per_address),
        ));
        #[cfg(test)]
        let probe = probe::Probe::new(seconds(settings.failure_window));
        #[cfg(test)]
        let (named, unnamed) = (named.clock(probe.clock()), unnamed.clock(probe.clock()));
        Self {
            named,
            unnamed,
            #[cfg(test)]
            probe,
        }
    }

    /// Lets a try from `address` (`None` when it is not known) at `who` through, counted as a failure in the same step that
    /// checked the limits, or says which limit refused it. Asked before the accounts are, so a refused try costs the
    /// directory nothing.
    ///
    /// # Errors
    ///
    /// The limit, for the log.
    pub fn begin(&self, address: Option<IpAddr>, who: Subject<'_>) -> Result<Attempt, Refused> {
        let (throttle, subject, named) = match who {
            Subject::Account(name) => (&self.named, throttle::Subject::Account(name), true),
            Subject::Certificate => (&self.unnamed, throttle::Subject::Certificate, false),
            Subject::Passkey => (&self.unnamed, throttle::Subject::Passkey, false),
        };
        let attempt = throttle
            .begin(Origin::new(address), subject)
            .map_err(|refused| Refused {
                limit: refused.limit,
                tell_in: refused.tell_in(),
            })?;
        Ok(Attempt {
            wait: attempt.wait,
            attempt,
            named,
            #[cfg(test)]
            id: self.probe.counted(address),
        })
    }

    /// The try did not fail: its count is taken back, so a sign-in that works does not use up its address's tries.
    pub fn succeeded(&self, attempt: Attempt) {
        #[cfg(test)]
        self.probe.taken_back(attempt.id);
        if attempt.named {
            self.named.succeeded(attempt.attempt);
        } else {
            self.unnamed.succeeded(attempt.attempt);
        }
    }

    /// Nobody could judge the try (the accounts could not be asked, every slot was taken): its count is taken back.
    pub fn not_judged(&self, attempt: Attempt) {
        #[cfg(test)]
        self.probe.taken_back(attempt.id);
        if attempt.named {
            self.named.not_judged(attempt.attempt);
        } else {
            self.unnamed.not_judged(attempt.attempt);
        }
    }

    /// Lets a try at a step after the first, for the account whose owner text is `person`, through, or says which limit
    /// stopped it: the window's or the day's. Counted as a failure as it is let through, whoever it came from.
    ///
    /// # Errors
    ///
    /// The limit: `Limit::Person` or `Limit::PersonDay`.
    pub fn begin_person(&self, person: &str) -> Result<PersonTry, Refused> {
        self.named
            .begin_step(person)
            .map(PersonTry)
            .map_err(|refused| Refused {
                limit: refused.limit,
                tell_in: refused.tell_in(),
            })
    }

    /// The try at a later step did not fail: its count is taken back.
    pub fn person_succeeded(&self, attempt: PersonTry) {
        self.named.succeeded(attempt.0);
    }

    /// Forgets what was counted against `person`'s later steps: an administrator's unlock.
    ///
    /// # Errors
    ///
    /// The counts could not be cleared, and the person may still be refused.
    pub fn clear_person(&self, person: &str) -> Result<(), SourceError> {
        self.named.clear_person(person)
    }

    /// How many failures the portal counted from `address` (an IPv6 one by its /64; the unspecified address for every one not
    /// known) that stand in the window, every method together, for a test to read what a try counted.
    #[cfg(test)]
    pub(super) fn failures_from(&self, address: IpAddr) -> usize {
        self.probe.failures_from(address)
    }

    /// Moves the throttle's clock on by `seconds`, for a test to see a window pass without waiting for it.
    #[cfg(test)]
    pub(super) fn pass(&self, seconds: u64) {
        self.probe.pass(seconds);
    }
}

#[cfg(test)]
mod probe {
    //! The throttle's clock, which a test moves on, and a record of what the portal counted and took back, which a test reads.

    use alloc::sync::Arc;
    use core::net::IpAddr;
    use core::sync::atomic::{AtomicI64, AtomicU64, Ordering};
    use std::sync::{Mutex, PoisonError};

    pub(super) struct Probe {
        skew: Arc<AtomicI64>,
        window: i64,
        next: AtomicU64,
        tries: Mutex<Vec<(u64, IpAddr, i64)>>,
    }

    fn now(skew: &AtomicI64) -> i64 {
        let real = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
        real.saturating_add(skew.load(Ordering::SeqCst))
    }

    /// An IPv4 address as itself, IPv4-mapped included; an IPv6 one as its /64.
    fn key(address: IpAddr) -> IpAddr {
        match address.to_canonical() {
            IpAddr::V6(v6) => IpAddr::V6((v6.to_bits() & !u128::from(u64::MAX)).into()),
            other => other,
        }
    }

    impl Probe {
        pub(super) fn new(window: u64) -> Self {
            Self {
                skew: Arc::new(AtomicI64::new(0)),
                window: i64::try_from(window).unwrap_or(i64::MAX),
                next: AtomicU64::new(0),
                tries: Mutex::new(Vec::new()),
            }
        }

        pub(super) fn clock(&self) -> impl Fn() -> i64 + Send + Sync + 'static {
            let skew = self.skew.clone();
            move || now(&skew)
        }

        pub(super) fn pass(&self, seconds: u64) {
            self.skew
                .fetch_add(i64::try_from(seconds).unwrap_or(i64::MAX), Ordering::SeqCst);
        }

        pub(super) fn counted(&self, address: Option<IpAddr>) -> u64 {
            let id = self.next.fetch_add(1, Ordering::SeqCst);
            self.tries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                // An unknown address is counted as the unspecified one, which every such visitor shares.
                .push((
                    id,
                    address.map_or(IpAddr::V4(core::net::Ipv4Addr::UNSPECIFIED), key),
                    now(&self.skew),
                ));
            id
        }

        pub(super) fn taken_back(&self, id: u64) {
            self.tries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|(each, _, _)| *each != id);
        }

        pub(super) fn failures_from(&self, address: IpAddr) -> usize {
            let from = now(&self.skew).saturating_sub(self.window);
            self.tries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter(|(_, at, when)| *at == key(address) && *when > from)
                .count()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn throttle(change: impl FnOnce(&mut Settings)) -> Throttle {
        let mut settings = Settings {
            failure_window: Duration::from_secs(60),
            ..Settings::default()
        };
        change(&mut settings);
        Throttle::new(&settings)
    }

    fn at(address: &str) -> Option<IpAddr> {
        Some(address.parse().unwrap())
    }

    #[test]
    fn a_certificate_or_a_passkey_from_one_address_has_the_pairs_budget_and_no_account_is_touched()
    {
        let throttle = throttle(|settings| {
            settings.max_failures_per_pair = 2;
            settings.max_failures_per_address = 10;
        });
        let mut kept = Vec::new();
        for who in [Subject::Certificate, Subject::Passkey] {
            for _ in 0..2 {
                kept.push(throttle.begin(at("192.0.2.7"), who).unwrap());
            }
            assert!(throttle.begin(at("192.0.2.7"), who).is_err(), "{who:?}");
            kept.push(throttle.begin(at("192.0.2.8"), who).unwrap());
        }
        for name in ["certificate", "passkey", "192.0.2.7"] {
            assert!(
                throttle
                    .begin(at("192.0.2.7"), Subject::Account(name))
                    .is_ok(),
                "{name:?}"
            );
        }
        drop(kept);
    }

    #[test]
    fn an_account_from_one_address_has_the_pairs_budget_and_the_address_its_own() {
        let throttle = throttle(|settings| {
            settings.max_failures_per_pair = 2;
            settings.max_failures_per_address = 4;
        });
        let mut kept = Vec::new();
        for name in ["a", "a"] {
            kept.push(
                throttle
                    .begin(at("192.0.2.1"), Subject::Account(name))
                    .unwrap(),
            );
        }
        assert!(
            throttle
                .begin(at("192.0.2.1"), Subject::Account("a"))
                .is_err()
        );
        for name in ["b", "c"] {
            kept.push(
                throttle
                    .begin(at("192.0.2.1"), Subject::Account(name))
                    .unwrap(),
            );
        }
        assert!(
            throttle
                .begin(at("192.0.2.1"), Subject::Account("d"))
                .is_err()
        );
        throttle.pass(60);
        assert!(
            throttle
                .begin(at("192.0.2.1"), Subject::Account("a"))
                .is_ok()
        );
        drop(kept);
    }

    #[test]
    fn a_success_takes_its_count_back() {
        let throttle = throttle(|settings| settings.max_failures_per_pair = 2);
        for _ in 0..5 {
            throttle.succeeded(
                throttle
                    .begin(at("192.0.2.1"), Subject::Account("a"))
                    .unwrap(),
            );
        }
        let first = throttle
            .begin(at("192.0.2.1"), Subject::Account("a"))
            .unwrap();
        assert_eq!(throttle.failures_from("192.0.2.1".parse().unwrap()), 1);
        throttle.not_judged(first);
        assert_eq!(throttle.failures_from("192.0.2.1".parse().unwrap()), 0);
    }

    #[test]
    fn a_persons_failures_stop_the_next_and_leave_the_window() {
        let throttle = throttle(|settings| settings.max_factor_failures_per_person = 2);
        let one = throttle.begin_person("1000:ana").unwrap();
        let _two = throttle.begin_person("1000:ana").unwrap();
        assert_eq!(
            throttle.begin_person("1000:ana").unwrap_err().limit,
            Limit::Person
        );
        assert!(throttle.begin_person("1001:person").is_ok());
        throttle.person_succeeded(one);
        assert!(throttle.begin_person("1000:ana").is_ok());
        throttle.clear_person("1000:ana").unwrap();
        assert!(throttle.begin_person("1000:ana").is_ok());
    }

    #[test]
    fn an_account_is_slowed_from_its_slow_after_failure_on_and_never_refused_for_others_failures() {
        let throttle = throttle(|settings| {
            settings.slow_after_user_failures = 2;
            settings.slow = Duration::from_secs(1);
            settings.max_failures_per_pair = 1000;
            settings.max_failures_per_address = 1000;
        });
        for n in 0..240u32 {
            let attempt = throttle
                .begin(
                    Some(IpAddr::from([198, 51, 100, u8::try_from(n % 250).unwrap()])),
                    Subject::Account("ana"),
                )
                .unwrap();
            // After two failures each try waits a second for every failure from the second on, at most thirty.
            let expected = u64::from(n.saturating_sub(1)).min(30);
            assert_eq!(attempt.wait, Duration::from_secs(expected), "try {n}");
            // Dropped, it stays a failure, and no longer counts as waiting.
            drop(attempt);
        }
        let person = throttle
            .begin(at("203.0.113.1"), Subject::Account("person"))
            .unwrap();
        assert!(person.wait.is_zero());
        throttle.pass(60);
        let after = throttle
            .begin(at("203.0.113.1"), Subject::Account("ana"))
            .unwrap();
        assert!(after.wait.is_zero());
    }

    #[test]
    fn an_address_has_its_budget_for_each_method_and_the_unknown_share_one() {
        let throttle = throttle(|settings| {
            settings.max_failures_per_pair = 2;
            settings.max_failures_per_address = 2;
        });
        let mut kept = Vec::new();
        for name in ["a", "b"] {
            kept.push(
                throttle
                    .begin(at("192.0.2.9"), Subject::Account(name))
                    .unwrap(),
            );
        }
        assert!(
            throttle
                .begin(at("192.0.2.9"), Subject::Account("c"))
                .is_err()
        );
        assert!(
            throttle
                .begin(at("192.0.2.9"), Subject::Certificate)
                .is_ok()
        );
        for name in ["a", "b"] {
            kept.push(throttle.begin(None, Subject::Account(name)).unwrap());
        }
        assert!(throttle.begin(None, Subject::Account("c")).is_err());
        assert_eq!(
            throttle.failures_from(core::net::Ipv4Addr::UNSPECIFIED.into()),
            2
        );
        drop(kept);
    }

    #[test]
    fn a_part_of_a_second_is_a_second() {
        assert_eq!(seconds(Duration::from_millis(150)), 1);
        assert_eq!(seconds(Duration::from_secs(2)), 2);
        assert_eq!(seconds(Duration::ZERO), 0);
    }
}

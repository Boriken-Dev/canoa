//! The account readers of the coqui-acp crates (Claude's and Codex's plan limits and models, a key's gateway, Antigravity's
//! login) build their HTTP client through one hook. It is installed here so each read leaves by [`Network::current`]: the route
//! of the account the host is running the call for ([`Network::within`], in `accounts/routed.rs`), else the host's own.

use canoa::network::Network;
use coqui_acp_api::reader::{self, ureq};
use core::cell::Cell;
use ureq::middleware::{Middleware, MiddlewareNext};

/// The only HTTP error information carried out of an allowance read.
#[derive(Clone, Copy)]
pub(crate) struct UsageResponse {
    pub(crate) status: u16,
    pub(crate) retry_at: Option<i64>,
}

std::thread_local! {
    /// What this thread's allowance read was answered; empty outside [`observe_usage`].
    static USAGE_RESPONSE:Cell<Option<Option<UsageResponse>>> = const { Cell::new(None) };
}

struct Restore(Option<Option<UsageResponse>>);

impl Drop for Restore {
    fn drop(&mut self) {
        USAGE_RESPONSE.set(self.0);
    }
}

pub(crate) fn observe_usage<T>(ask: impl FnOnce() -> T) -> (T, Option<UsageResponse>) {
    install();
    let _restore = Restore(USAGE_RESPONSE.replace(Some(None)));
    (ask(), USAGE_RESPONSE.get().flatten())
}

struct UsageStatus;

fn retry_time(text: &str, now: i64) -> Option<i64> {
    let text = text.trim();
    text.parse::<u64>()
        .ok()
        .map(|seconds| now.saturating_add(i64::try_from(seconds).unwrap_or(i64::MAX)))
        .or_else(|| crate::utc::parse_http_date(text).and_then(|at| i64::try_from(at).ok()))
}

impl Middleware for UsageStatus {
    fn handle(
        &self,
        request: ureq::http::Request<ureq::SendBody>,
        next: MiddlewareNext<'_>,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let response = next.handle(request)?;
        let status = response.status().as_u16();
        if let Some(previous) = USAGE_RESPONSE.get()
            && status >= 400
            && previous.is_none_or(|had| had.status != 429)
        {
            let retry_at = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|text| retry_time(text, reader::now_seconds()));
            USAGE_RESPONSE.set(Some(Some(UsageResponse { status, retry_at })));
        }
        Ok(response)
    }
}

/// The client a read is made with, from the network in force on this thread.
fn agent(config: ureq::config::Config) -> Result<ureq::Agent, String> {
    // The shared usage readers set these request options on an otherwise default configuration. Ureq attaches middleware
    // on its builder, so carry those options across when observing their responses.
    let config = if USAGE_RESPONSE.get().is_some() {
        ureq::config::Config::builder()
            .http_status_as_error(config.http_status_as_error())
            .https_only(config.https_only())
            .max_redirects(config.max_redirects())
            .max_redirects_will_error(config.max_redirects_will_error())
            .timeout_global(config.timeouts().global)
            .user_agent(config.user_agent().clone())
            .middleware(UsageStatus)
            .build()
    } else {
        config
    };
    Network::current()
        .agent(config)
        .map_err(|error| error.to_string())
}

/// Installs the hook for the process. Done once; a second call changes nothing.
pub(crate) fn install() {
    // An error here means it is already installed, with this same function.
    let _ = reader::install_agent(agent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usage_reading_keeps_the_name_its_reader_gave() {
        let config = || {
            ureq::config::Config::builder()
                .user_agent("acme/cli/1.2.3")
                .build()
        };
        let before = USAGE_RESPONSE.replace(Some(None));
        let observed = agent(config());
        USAGE_RESPONSE.set(before);
        let observed = observed.expect("an agent");
        assert_eq!(
            format!("{:?}", observed.config().user_agent()),
            format!("{:?}", config().user_agent())
        );
    }
}

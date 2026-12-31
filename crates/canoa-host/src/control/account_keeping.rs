//! `accounts/keep` and `accounts/free`: where an account's login is kept and who may use it together, written as
//! `[host.accounts.NAME]`, and the end of somebody's hold on it.

use canoa::config_store::{Changes, ConfigStore, Op};
use coqui_acp_api::guatiao::{FromValue, Value as Guatiao};
use serde::Serialize;

use super::params::{Refusal, refusal};
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::accounts::commands::{self, Cfg};

/// What `accounts/keep` takes: the whole of it, so what is absent or null is taken out of canoa.cfg.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct KeepParams {
    /// The account.
    account: String,
    /// The entry of `[secrets.providers]` that keeps its login.
    vault: Option<String>,
    /// The item of that entry, by its id.
    item: Option<String>,
    /// How many may use the login at once.
    uses_at_once: Option<u64>,
    /// Whether sessions run on copies that cannot renew the login.
    session_copies: Option<bool>,
}

/// What `accounts/keep` answers.
#[derive(Debug, Serialize)]
pub(super) struct Kept {
    account: String,
    restart: bool,
}

/// What `accounts/free` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct FreeParams {
    /// The account.
    account: String,
    /// The hold to end, by the id `accounts/list` gives.
    holder: String,
}

/// What `accounts/free` answers.
#[derive(Debug, Serialize)]
pub(super) struct Freed {
    freed: bool,
}

/// `accounts/keep`: in force from the account's next session.
pub(super) fn keep(
    store: &dyn ConfigStore,
    cfg: Cfg<'_>,
    params: KeepParams,
) -> Result<Kept, Refusal> {
    let KeepParams {
        account,
        vault,
        item,
        uses_at_once,
        session_copies,
    } = params;
    if !cfg.config.accounts.contains_key(&account) {
        return Err((NOT_FOUND, format!("no account called {account}")));
    }
    if uses_at_once == Some(0) {
        return Err((
            BAD_PARAMS,
            "uses_at_once is 1 or more: leave it out for what the login itself says".to_owned(),
        ));
    }
    let named = |text: Option<String>| text.filter(|text| !text.is_empty());
    let vault = named(vault);
    if let Some(vault) = &vault
        && !crate::accounts::vaults(cfg.config, cfg.home.dir()).contains(vault)
    {
        return Err((
            NOT_FOUND,
            format!("no entry {vault} of [secrets.providers] keeps logins"),
        ));
    }
    let values = [
        ("vault", vault.as_deref().map(Guatiao::from)),
        ("item", named(item).as_deref().map(Guatiao::from)),
        ("uses_at_once", uses_at_once.map(Guatiao::from)),
        (
            "session_copies",
            session_copies.filter(|copies| *copies).map(Guatiao::from),
        ),
    ];
    let ops = values.into_iter().map(|(key, value)| {
        let key = ["host", "accounts", account.as_str(), key];
        value.map_or_else(|| Op::remove(key), |value| Op::set(key, value))
    });
    store
        .change(Changes::of(ops.collect()), &crate::reach::host())
        .map_err(|error| (REFUSED, error.to_string()))?;
    Ok(Kept {
        account,
        restart: false,
    })
}

/// `accounts/free`.
pub(super) fn free(cfg: Cfg<'_>, params: &FreeParams) -> Result<Freed, Refusal> {
    commands::free_with(cfg, &params.account, &params.holder).map_err(|failed| refusal(&failed))?;
    Ok(Freed { freed: true })
}

//! Which scopes may read a secret of the host's store, on the control channel: `secret_shares/list` and `secret_shares/set`. A secret is
//! the one `{secret:ID}` and a `password_secret` name; the people who own it (an account whose settings name it) need no line, and
//! `[host.secrets.ID] share_with` adds the others. The value is never in either method.

use canoa::config_store::{Changes, ConfigStore, Op, value_of};
use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

use super::params::Refusal;
use super::{BAD_PARAMS, REFUSED};
use crate::config::{Config, RouteConfig};

/// What `secret_shares/set` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct SetParams {
    /// The secret's id, without `accounts/secret:` or the braces.
    pub(super) id: String,
    /// The scopes besides its owners that may read it; empty takes the grant away.
    pub(super) share_with: Vec<String>,
}

/// One secret that is shared.
#[derive(Debug, Serialize)]
struct Shared<'a> {
    id: &'a str,
    share_with: &'a [String],
}

/// A secret's table as canoa.cfg holds it.
#[derive(Serialize)]
struct SecretTable<'a> {
    share_with: &'a [String],
}

/// `secret_shares/list`.
#[derive(Debug, Serialize)]
pub(super) struct Listed<'a> {
    shared: Vec<Shared<'a>>,
}

/// `secret_shares/set`.
#[derive(Debug, Serialize)]
pub(super) struct SetAnswer {
    id: String,
    share_with: Vec<String>,
    restart: bool,
}

/// `secret_shares/list` `{}`: the secrets the person shared, with the scopes each is shared with.
pub(super) fn list(config: &Config) -> Listed<'_> {
    Listed {
        shared: config
            .secrets_shared
            .iter()
            .filter(|(_, secret)| !secret.share_with.is_empty())
            .map(|(id, secret)| Shared {
                id,
                share_with: &secret.share_with,
            })
            .collect(),
    }
}

/// Sharing a secret with a scope it was not shared with names it anew, which takes a key that may read secrets; taking a scope
/// away does not.
// typed-boundary: free-form the params are read by `set`; only the two members are looked at here
pub(super) fn check_named(config: &Config, params: &Value) -> Result<(), Refusal> {
    let held = params["id"]
        .as_str()
        .and_then(|id| config.secrets_shared.get(id));
    let widens = params["share_with"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|scope| {
            !held.is_some_and(|secret| secret.share_with.iter().any(|each| each == scope))
        });
    if widens {
        return Err((
            REFUSED,
            canoa::destination::Refused {
                secret: "id".to_owned(),
                setting: "share_with".to_owned(),
                why: canoa::destination::Why::Named,
            }
            .wire(),
        ));
    }
    Ok(())
}

/// `secret_shares/set` `{"id", "share_with"}`: writes `[host.secrets.ID]`, or takes it away when `share_with` is empty. The host reads
/// it when it starts.
pub(super) fn set(
    store: &dyn ConfigStore,
    SetParams { id, share_with }: SetParams,
) -> Result<SetAnswer, Refusal> {
    if let Some(why) = canoa::config_store::id_problem(&id) {
        return Err((BAD_PARAMS, why));
    }
    if let Some(bad) = share_with
        .iter()
        .find(|scope| !RouteConfig::scope_ok(scope))
    {
        return Err((
            BAD_PARAMS,
            format!(
                "share_with names {bad}, which is none of host, account:NAME, account:*, session:ID, session:* or *"
            ),
        ));
    }
    let op = if share_with.is_empty() {
        Op::remove(["host", "secrets", id.as_str()])
    } else {
        let body = serde_json::to_value(SecretTable {
            share_with: &share_with,
        })
        .map_err(|error| (REFUSED, error.to_string()))?;
        Op::set(["host", "secrets", id.as_str()], value_of(&body))
    };
    store
        .change(Changes::of(vec![op]), &crate::reach::host())
        .map_err(|error| (REFUSED, error.to_string()))?;
    Ok(SetAnswer {
        id,
        share_with,
        restart: true,
    })
}

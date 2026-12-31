//! Whether an account's way of signing in can run the program its source uses.

use std::ffi::OsStr;

use coqui_acp_api::{AccountProvider, HARNESS_LOGIN, LoginMethodInfo, OPEN_URL};

use crate::accounts::commands::Signing;
use crate::accounts::providers::Listed;
use crate::cli::Failed;
use crate::config::{Config, EntryKind};

pub(crate) fn requires_program(listed: &Listed, method: &LoginMethodInfo) -> bool {
    listed.harness.as_deref().is_some_and(|harness| {
        listed.offer.kinds.iter().any(|kind| {
            kind.id == method.produces
                && (kind.id == HARNESS_LOGIN
                    || (kind.state_dir && !kind.key)
                    || crate::bundled::checks_key_through_program(harness, &kind.id))
        })
    })
}

pub(crate) fn missing_program<'a>(config: &Config, listed: &'a Listed) -> Option<&'a str> {
    let harness = listed.harness.as_deref()?;
    let preset = super::preset_of_harness(harness);
    let configured = config.entries.iter().find_map(|entry| match &entry.kind {
        EntryKind::Harness {
            harness: id,
            executable,
            settings,
            ..
        } if id == harness => {
            let executable = executable
                .as_deref()
                .or_else(|| settings.as_ref()?.text("executable").map(OsStr::new));
            Some(executable)
        }
        _ => None,
    });
    let missing = match configured {
        Some(executable) => super::harness_program_missing(harness, executable),
        None => preset.is_some_and(|preset| {
            super::entries(config)
                .iter()
                .find(|source| source.entry.name == preset.name)
                .map_or_else(
                    || super::harness_program_missing(harness, None),
                    |source| !source.missing.is_empty(),
                )
        }),
    };
    missing.then_some(preset.map_or(listed.title.as_str(), |preset| preset.name))
}

pub(crate) fn check(
    config: &Config,
    listed: &Listed,
    method: &LoginMethodInfo,
) -> Result<(), Failed> {
    if requires_program(listed, method)
        && let Some(program) = missing_program(config, listed)
    {
        return Err(Failed::run(format!("{program} is not installed")));
    }
    Ok(())
}

/// Names the provider when its method says that it will open a page.
pub(crate) fn address_program(signing: &Signing<'_>, method: &str) -> Option<String> {
    let named = |provider: &dyn AccountProvider| {
        let offer = provider.offers().ok()?;
        let method = offer.logins.iter().find(|each| each.id == method)?;
        if method.steps.iter().any(|step| step == OPEN_URL) {
            provider
                .describe()
                .ok()
                .map(|description| description.title)
        } else {
            None
        }
    };
    named(signing.provider).or_else(|| {
        signing
            .makers
            .login_provider(method)
            .and_then(|provider| named(&*provider))
    })
}

#[cfg(test)]
#[test]
fn an_account_cannot_start_a_sign_in_through_a_missing_program() {
    use crate::accounts::commands::{Cfg, add_with, login_with};
    use crate::home::Home;
    use crate::network::tests::Dir;

    let dir = Dir::new("missing-sign-in-program");
    let home = Home::at(dir.0.clone());
    let missing = dir.0.join("missing-program");
    let executable = missing.to_string_lossy().replace('\\', "/");
    let config = Config::from_str_in(
        &format!(
            "[host.agents.Grok]\nharness = 'grok'\nexecutable = '{executable}'\n\
             [secrets.providers.team]\nprovider = 'file'\n\
             [host.accounts.shared]\nkind = 'xai-api-key'\nid = 'a'\nvault = 'team'\n"
        ),
        &dir.0,
    )
    .expect("a configuration");
    for method in ["device", "api-key"] {
        let Err(failure) = add_with(
            Cfg {
                config_path: &dir.0.join(canoa::brand::CONFIG_FILE),
                config: &config,
                home: &home,
            },
            "work",
            "grok_accounts",
            Some(method),
            &serde_json::Map::new(),
            &mut |_, _, _| Err(Failed::run("the stand-in was asked to sign in")),
        ) else {
            panic!("the program is missing")
        };
        assert_eq!(failure.why, "Grok is not installed");
    }
    // Signing in again to an account whose login a vault keeps is refused as early: the vault is not opened.
    let Err(failure) = login_with(
        Cfg {
            config_path: &dir.0.join(canoa::brand::CONFIG_FILE),
            config: &config,
            home: &home,
        },
        "shared",
        None,
        &serde_json::Map::new(),
        &mut |_, _, _| Err(Failed::run("the stand-in was asked to sign in")),
    ) else {
        panic!("the program is missing")
    };
    assert_eq!(failure.why, "Grok is not installed");
    assert!(!dir.0.join("accounts").exists());
}

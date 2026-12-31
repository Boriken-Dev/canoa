//! Antigravity CLI (`agy`): the build the publisher's manifest names for the platform, checked against the manifest's SHA-512.
//! The publisher serves only the newest build, so a plan that pins another version is refused.

#![forbid(unsafe_code)]

extern crate alloc;

mod usage;

pub use coqui_acp_harness::vendors::antigravity::{AgySettings, AntigravityAccounts, SIGN_IN};
pub use usage::{AgyUsage, NOT_SIGNED_IN};

use alloc::collections::BTreeMap;
use alloc::string::String;

use canoa::preset::{ContextDelivery, SourcePreset};
use canoa::search::InstallDirs;
use canoa::store::catalog::RELEASES_FORMAT;
use canoa::store::extension::{CatalogWords, DefaultCatalog};
use canoa::store::recipe::{Recipe, Release, UnpackStep};
use canoa::store::{MANAGER_NATIVE, MANAGER_UNKNOWN, Platform, StoreInfo, Updatable};
use canoa::vendor::{
    AccessTarget, AgentVendor, ModeTitle, ModelEffort, SkillsDelivery, SkillsRequest,
    StandardTitle, VendorInfo,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::{LimitHit, infer_limit};
use coqui_acp_harness::Target;

use canoa::store::recipe::{dotted, measured_platforms, path_has, serves_when};

const MANIFESTS: &str =
    "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests";
/// How an access setting is said in Antigravity's own words, under the AOS harness id `antigravity`.
pub const ACCESS: Target = coqui_acp_harness::vendors::antigravity::TARGET;

/// Where its own installer leaves it beyond `PATH` on each platform, which the Store's copy and the source preset both look in.
const INSTALL: InstallDirs = InstallDirs {
    windows: &["%LOCALAPPDATA%/agy/bin"],
    linux: &["~/.local/bin"],
    macos: &["~/.local/bin"],
};
/// How the host starts Antigravity when `canoa.cfg` does not name it.
pub const PRESET: SourcePreset = SourcePreset::new("Antigravity", "agy")
    .agent("antigravity")
    .harness("antigravity")
    .args(&["acp"])
    .search(INSTALL)
    .usage("antigravity")
    .context(
        ContextDelivery::STANDARD
            .with_system_prompt_capability(&["_meta", "antigravity", "systemPrompt"])
            .with_instruction_file("AGENTS.md")
            .with_prompt_briefing(),
    );

/// Antigravity's mark: SVG paths in the vendor's own colours, or in the text's where it has none of its own.
pub const MARK: &str = include_str!("../mark.svg");

/// Who Antigravity is, as the host and the application show it: its name, mark, vendor, credential standards and the names it reports.
#[derive(Default, Debug, Clone, Copy, coqui_acp_api::guatiao::Provider)]
#[provider(AgentVendor, id = "antigravity_vendor", crate = ::coqui_acp_api::guatiao)]
pub struct AgyVendor;

impl AgentVendor for AgyVendor {
    fn describe(&self) -> Result<VendorInfo, ProviderError> {
        let mut info = VendorInfo::new("antigravity", "Antigravity");
        info.program = Some("Antigravity".to_owned());
        info.vendor = Some("google".to_owned());
        info.aos = Some("antigravity".to_owned());
        info.model_variable = None;
        info.standards = vec![
            StandardTitle::new("antigravity", "Antigravity"),
            StandardTitle::new("gemini-api", "Gemini API"),
        ];
        info.names = vec!["Antigravity ACP Server".to_owned()];
        info.modes = vec![
            ModeTitle::new("default", "Manual"),
            ModeTitle::new("accept-edits", "Accept edits"),
            ModeTitle::new("plan", "Plan"),
        ];
        info.endpoints = vec!["https://generativelanguage.googleapis.com/".to_owned()];
        info.mark = Some(MARK.to_owned());
        info.look = None;
        Ok(info)
    }

    fn skills_delivery(
        &self,
        request: SkillsRequest,
    ) -> Result<Option<SkillsDelivery>, ProviderError> {
        Ok(request.additional_directories.then(|| {
            let mut delivery = SkillsDelivery::new(
                ".agents/skills",
                "a directory of skills Antigravity reads, through ACP additionalDirectories",
            );
            delivery.directory = true;
            delivery
        }))
    }

    fn access_target(&self) -> Result<Option<AccessTarget>, ProviderError> {
        Ok(Some(AccessTarget::new("antigravity", true)))
    }

    fn limit_notice(&self, said: String) -> Result<Option<LimitHit>, ProviderError> {
        Ok(quota_notice(&said))
    }

    fn model_effort(&self, id: String) -> Result<Option<ModelEffort>, ProviderError> {
        Ok(model_effort(&id))
    }

    fn skills_not_taken(&self) -> Result<Option<String>, ProviderError> {
        Ok(Some(
            "Antigravity reads skills from a session's additionalDirectories, and this agent does not say it takes them".to_owned(),
        ))
    }
}

/// The efforts `agy` writes at the end of a model's id in `agy models` and in a session's `models`, where the session's own
/// options take the model and the thought level apart.
const EFFORTS: [&str; 4] = ["low", "medium", "high", "xhigh"];

/// The model and effort of a listed id such as `gemini-4-neon-high`.
pub(crate) fn model_effort(id: &str) -> Option<ModelEffort> {
    let (model, effort) = id.rsplit_once('-')?;
    (!model.is_empty() && EFFORTS.contains(&effort)).then(|| ModelEffort::new(model, effort))
}

/// How `agy` starts the reply it writes when the login's quota is used up; it ends that turn as it ends any other.
const QUOTA_REACHED: &str = "Individual quota reached.";
/// The sign `agy` sets before it in some turns, with or without the selector that draws it in colour.
const WARNING: char = '\u{26a0}';
/// The sentence that follows it.
const UPGRADE: &str = "Please upgrade your subscription to increase your limits.";
/// The end of the sentence `agy` 1.6 starts the reply with when one allowance is used up and another is not: `5-hour third-party
/// usage limit reached.`, the allowance named by its length and its models.
const LIMIT_REACHED: &str = "usage limit reached.";
/// The longest name of an allowance before [`LIMIT_REACHED`], in bytes.
const ALLOWANCE_BYTES: usize = 48;
/// The advice that follows it: other models, or the wait.
const ADVICE: (&str, &str) = ("Switch to ", " or wait for your limit to reset.");

/// The limit `said` is `agy`'s own notice of. Only the notice from end to end is one, so a reply that quotes or discusses it
/// stays a reply.
fn quota_notice(said: &str) -> Option<LimitHit> {
    let said = said.trim();
    let said = said.strip_prefix(WARNING).map_or(said, |said| {
        said.trim_start_matches('\u{fe0f}').trim_start()
    });
    let (words, rest) = match said.strip_prefix(QUOTA_REACHED) {
        Some(rest) => {
            let rest = rest.trim_start();
            (QUOTA_REACHED, rest.strip_prefix(UPGRADE).unwrap_or(rest))
        }
        None => (LIMIT_REACHED, after_allowance(said)?),
    };
    let rest = rest.trim_start();
    let length = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'd' | b'h' | b'm' | b's'))
    };
    let notice = rest.is_empty()
        || rest
            .strip_prefix("Resets in ")
            .and_then(|rest| rest.strip_suffix('.'))
            .is_some_and(length);
    if !notice {
        return None;
    }
    infer_limit(said, &[words])
}

/// What follows the sentence that says which allowance is used up, and the advice after it.
fn after_allowance(said: &str) -> Option<&str> {
    let (allowance, rest) = said.split_once(LIMIT_REACHED)?;
    // One of a length: `5-hour`, `Weekly`, then the models it is of.
    let named = allowance.len() <= ALLOWANCE_BYTES
        && allowance.ends_with(' ')
        && !allowance.contains(['.', ':', '\n', '`', '"'])
        && allowance.split(' ').next().is_some_and(|length| {
            length.ends_with("-hour") || length.eq_ignore_ascii_case("weekly")
        });
    if !named {
        return None;
    }
    let rest = rest.trim_start();
    Some(
        rest.strip_prefix(ADVICE.0)
            .and_then(|rest| rest.split_once(ADVICE.1))
            .filter(|(models, _)| models.len() <= ALLOWANCE_BYTES && !models.contains('\n'))
            .map_or(rest, |(_, rest)| rest),
    )
}

/// Gemini CLI has no crate of its own: Google's agents are described here, so a program that reports itself as `gemini-cli` is
/// still known by its vendor, its registry id and its model variable.
#[derive(Default, Debug, Clone, Copy, coqui_acp_api::guatiao::Provider)]
#[provider(AgentVendor, id = "gemini_vendor", crate = ::coqui_acp_api::guatiao)]
pub struct GeminiVendor;

impl AgentVendor for GeminiVendor {
    fn describe(&self) -> Result<VendorInfo, ProviderError> {
        let mut info = VendorInfo::new("gemini", "Gemini");
        info.program = Some("Gemini CLI".to_owned());
        info.vendor = Some("google".to_owned());
        info.aos = Some("gemini-cli".to_owned());
        info.model_variable = Some("GEMINI_MODEL".to_owned());
        info.skills_folder = Some(".gemini/skills".to_owned());
        info.names = vec!["gemini-cli".to_owned()];
        info.endpoints = vec!["https://generativelanguage.googleapis.com/".to_owned()];
        Ok(info)
    }

    fn context_not_taken(&self) -> Result<Option<String>, ProviderError> {
        Ok(Some(
            "Gemini CLI takes no system prompt over ACP; GEMINI_SYSTEM_MD would replace its whole prompt".to_owned(),
        ))
    }

    fn skills_not_taken(&self) -> Result<Option<String>, ProviderError> {
        Ok(Some(
            "Gemini CLI reads skills only from its own, your home's and the project's skill directories".to_owned(),
        ))
    }
}

canoa::store_provider!(
    /// The Antigravity store: the program the recipe installs, offered with the agent's other providers.
    AgyStore,
    AgyRecipe,
    "agy_store"
);

// What this crate offers as a library the host links: handed to `Registry::register_local`, the same way a loaded library is
// read, so a bundled agent and an outside one are offered and chosen alike.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-antigravity",
    version = env!("CARGO_PKG_VERSION"),
    providers = [
        coqui_acp_harness::vendors::antigravity::AntigravityProvider,
        AntigravityAccounts,
        AgyVendor,
        GeminiVendor,
        AgyStore,
        AgyUsage,
        AgyReleases
    ]
);

mod source;

pub use source::{AgyReleases, AgyReleasesSettings, SOURCE, catalog_of};

/// Antigravity.
#[derive(Debug, Default, Clone, Copy)]
pub struct AgyRecipe;

impl Recipe for AgyRecipe {
    fn info(&self) -> StoreInfo {
        let mut info = StoreInfo::new("agy", "Antigravity", "Google");
        info.homepage = Some("https://antigravity.google".to_owned());
        info.serves = vec![serves_when("stdio", "harness", "antigravity")];
        info.platforms = measured_platforms();
        info.endpoints = vec![
            format!("{MANIFESTS}/"),
            "https://storage.googleapis.com/antigravity-public/antigravity-cli/".to_owned(),
        ];
        info.catalogs = Some(
            CatalogWords::new("source", "sources", "releases")
                .in_format(RELEASES_FORMAT)
                .registering([DefaultCatalog::generated("google", SOURCE, source::ORIGIN)]),
        );
        info
    }

    fn names(&self) -> &'static [&'static str] {
        &["agy"]
    }

    fn dirs(&self) -> &'static [&'static str] {
        INSTALL.here()
    }

    fn version_args(&self) -> &'static [&'static str] {
        &["--version"]
    }

    fn parse_version(&self, line: &str) -> Option<String> {
        dotted(line).filter(|v| line.trim() == v)
    }

    fn classify(&self, path: &str) -> (&'static str, Updatable) {
        if path_has(path, "agy/bin") || path_has(path, ".local/bin") {
            (
                MANAGER_NATIVE,
                Updatable::Elsewhere {
                    how: "agy update".to_owned(),
                },
            )
        } else {
            (
                MANAGER_UNKNOWN,
                Updatable::No {
                    why: "its origin is not known".to_owned(),
                },
            )
        }
    }

    fn launch_environment(&self) -> BTreeMap<String, String> {
        BTreeMap::from([("AGY_CLI_DISABLE_AUTO_UPDATE".to_owned(), "1".to_owned())])
    }

    fn adjust(&self, mut release: Release, platform: &Platform) -> Result<Release, ProviderError> {
        if platform.os != "windows" {
            // The download is an archive of one file, named `antigravity`; the program's own installer puts it down as `agy`.
            for part in &mut release.parts {
                part.unpack = Some(UnpackStep::new("tar.gz", "bin", 0, false).renamed("agy"));
            }
            release.launch = "bin/agy".to_owned();
        }
        Ok(release)
    }
}

mod texts;

pub use texts::SPANISH;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preset_starts_the_program_the_recipe_installs() {
        assert_eq!([PRESET.program], AgyRecipe.names());
    }

    #[test]
    fn a_listed_id_names_its_model_and_its_effort() {
        for (id, model, effort) in [
            ("gemini-4-neon-high", "gemini-4-neon", "high"),
            ("claude-sonnet-5-5-low", "claude-sonnet-5-5", "low"),
            ("gemini-4-hydrogen-xhigh", "gemini-4-hydrogen", "xhigh"),
        ] {
            assert_eq!(model_effort(id), Some(ModelEffort::new(model, effort)));
        }
        for id in [
            "gemini-4-neon",
            "claude-opus-5-5",
            "gemini-pro-orchestrator-neon",
            "-high",
            "high",
        ] {
            assert_eq!(model_effort(id), None, "{id}");
        }
    }

    #[test]
    fn the_quota_notice_is_a_limit_that_says_when_it_lifts() {
        let said = "Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 3h38m15s.";
        let hit = AgyVendor
            .limit_notice(said.to_owned())
            .expect("answers")
            .expect("a limit");
        assert_eq!(
            hit.retry_after,
            Some(core::time::Duration::from_secs(3 * 3600 + 38 * 60 + 15))
        );
        assert_eq!(hit.kind, Some(coqui_acp_api::LimitKind::UsageQuota));
        for bare in [
            "Individual quota reached.",
            "Individual quota reached. Resets in 45m.\n",
            "\n\u{26a0} Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 3h38m4s.\n",
            "\u{26a0}\u{fe0f} Individual quota reached.",
            "\u{26a0} 5-hour third-party usage limit reached. Switch to Gemini models or wait for your limit to reset. Resets in 4h48m41s.",
            "Weekly Gemini usage limit reached. Resets in 4d2h.",
        ] {
            assert!(
                AgyVendor
                    .limit_notice(bare.to_owned())
                    .expect("answers")
                    .is_some(),
                "{bare:?}"
            );
        }
    }

    #[test]
    fn a_reply_that_only_mentions_the_quota_is_a_reply() {
        for said in [
            "",
            "The log says: Individual quota reached. Resets in 3h.",
            "\u{26a0} The log says: Individual quota reached. Resets in 3h.",
            "Individual quota reached. is what agy prints when the login is used up.",
            "Individual quota reached. Resets in 3h38m15s. I added a test for that line.",
            "Individual quota reached. Resets in a while.",
            "The run ended: 5-hour third-party usage limit reached. Resets in 4h48m41s.",
            "Your 5-hour third-party usage limit reached. Resets in 4h48m41s.",
            "5-hour third-party usage limit reached. Switch to Gemini models or wait for your limit to reset. I went on with Gemini.",
        ] {
            assert_eq!(
                AgyVendor.limit_notice(said.to_owned()).expect("answers"),
                None,
                "{said:?}"
            );
        }
    }
}

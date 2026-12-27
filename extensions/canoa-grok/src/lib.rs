//! Grok: one binary per platform from the publisher's own storage. The publisher gives no checksum for it, so the plan says
//! the download is not verified and the person confirms that.

#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;

use canoa::preset::SourcePreset;
use canoa::search::InstallDirs;
use canoa::store::catalog::RELEASES_FORMAT;
use canoa::store::extension::{CatalogWords, DefaultCatalog};
use canoa::store::recipe::Recipe;
use canoa::store::{MANAGER_NATIVE, MANAGER_UNKNOWN, MANAGER_WINGET, StoreInfo, Updatable};
use canoa::vendor::{
    AccessTarget, AgentVendor, OwnMcpRequest, StandardTitle, Variable, VendorInfo, WithoutOwnMcp,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_harness::Target;

use canoa::store::recipe::{dotted, measured_platforms, path_has, serves_when};

/// How an access setting is said in Grok's own words, under the AOS harness id `grok`.
pub const ACCESS: Target = coqui_acp_harness::vendors::grok::TARGET;

/// Where its own installer leaves it beyond `PATH` on each platform, which the Store's copy and the source preset both look in.
const INSTALL: InstallDirs = InstallDirs {
    windows: &["~/.grok/bin"],
    linux: &["~/.grok/bin", "~/.local/bin"],
    macos: &["~/.grok/bin", "~/.local/bin"],
};
/// How the host starts Grok when `canoa.cfg` does not name it.
pub const PRESET: SourcePreset = SourcePreset::new("Grok", "grok")
    .agent("grok")
    .harness("grok")
    .args(&["agent", "stdio"])
    .search(INSTALL);

/// Grok's mark: SVG paths in the vendor's own colours, or in the text's where it has none of its own.
pub const MARK: &str = include_str!("../mark.svg");

/// Who Grok is, as the host and the application show it: its name, mark, vendor, credential standards and the names it reports.
#[derive(Default, Debug, Clone, Copy, coqui_acp_api::guatiao::Provider)]
#[provider(AgentVendor, id = "grok_vendor", crate = ::coqui_acp_api::guatiao)]
pub struct GrokVendor;

impl AgentVendor for GrokVendor {
    fn describe(&self) -> Result<VendorInfo, ProviderError> {
        let mut info = VendorInfo::new("grok", "Grok");
        info.program = Some("Grok".to_owned());
        info.vendor = Some("xai".to_owned());
        info.aos = Some("grok".to_owned());
        info.model_variable = None;
        info.standards = vec![
            StandardTitle::new("grok", "Grok"),
            StandardTitle::new("xai-api", "xAI API"),
        ];
        info.markers = vec!["grokShell".to_owned()];
        info.modes = vec![];
        info.endpoints = vec!["https://api.x.ai/".to_owned()];
        info.mark = Some(MARK.to_owned());
        info.look = None;
        Ok(info)
    }

    /// Grok can leave out the servers it takes from other programs' files and its managed ones. Nothing turns off, for one session,
    /// those of its own `config.toml`.
    fn without_own_mcp(
        &self,
        request: OwnMcpRequest,
    ) -> Result<Option<WithoutOwnMcp>, ProviderError> {
        drop(request);
        let off = ["CLAUDE", "CODEX", "CURSOR", "MANAGED"]
            .map(|from| Variable::new(format!("GROK_{from}_MCPS_ENABLED"), "false"));
        Ok(Some(
            WithoutOwnMcp::by_variables(off.to_vec()).but_some_start(),
        ))
    }

    fn access_target(&self) -> Result<Option<AccessTarget>, ProviderError> {
        Ok(Some(AccessTarget::new("grok", true)))
    }
}

canoa::store_provider!(
    /// The Grok store: the program the recipe installs, offered with the agent's other providers.
    GrokStore,
    GrokRecipe,
    "grok_store"
);

// What this crate offers as a library the host links: handed to `Registry::register_local`, the same way a loaded library is
// read, so a bundled agent and an outside one are offered and chosen alike.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-grok",
    version = env!("CARGO_PKG_VERSION"),
    providers = [
        coqui_acp_harness::vendors::grok::GrokProvider,
        coqui_acp_harness::vendors::grok::GrokAccounts,
        GrokVendor,
        GrokStore,
        GrokReleases
    ]
);

mod source;

pub use source::{CHANNELS, GrokReleases, GrokSettings, SOURCE, catalog_of};

/// Grok.
#[derive(Debug, Default, Clone, Copy)]
pub struct GrokRecipe;

impl Recipe for GrokRecipe {
    fn info(&self) -> StoreInfo {
        let mut info = StoreInfo::new("grok", "Grok", "xAI");
        info.serves = vec![serves_when("stdio", "harness", "grok")];
        info.platforms = measured_platforms();
        info.channels = CHANNELS.map(str::to_owned).to_vec();
        info.endpoints = vec![
            "https://x.ai/cli/".to_owned(),
            "https://storage.googleapis.com/grok-build-public-artifacts/".to_owned(),
        ];
        info.catalogs = Some(
            CatalogWords::new("source", "sources", "releases")
                .in_format(RELEASES_FORMAT)
                .registering([DefaultCatalog::generated("xai", SOURCE, source::ORIGIN)]),
        );
        info
    }

    fn names(&self) -> &'static [&'static str] {
        &["grok"]
    }

    fn dirs(&self) -> &'static [&'static str] {
        INSTALL.here()
    }

    fn version_args(&self) -> &'static [&'static str] {
        &["--version"]
    }

    fn parse_version(&self, line: &str) -> Option<String> {
        line.starts_with("grok ").then(|| dotted(line)).flatten()
    }

    fn classify(&self, path: &str) -> (&'static str, Updatable) {
        if path_has(path, "winget") {
            (
                MANAGER_WINGET,
                Updatable::Elsewhere {
                    how: "winget upgrade xAI.GrokBuild".to_owned(),
                },
            )
        } else if path_has(path, ".grok") || path_has(path, ".local/bin") {
            (
                MANAGER_NATIVE,
                Updatable::Elsewhere {
                    how: "grok update".to_owned(),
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
        BTreeMap::from([("GROK_DISABLE_AUTOUPDATER".to_owned(), "1".to_owned())])
    }
}

mod texts;

pub use texts::SPANISH;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preset_starts_the_program_the_recipe_installs() {
        assert_eq!([PRESET.program], GrokRecipe.names());
    }
}

use canoa::content::http::{at, component};
use canoa::content::{Refusal, RefusalKind, Target, scheme_of, without_query};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Forge {
    Github,
    Gitlab,
    Gitea,
}

#[derive(Debug)]
pub(crate) struct Address {
    pub(crate) forge: Forge,
    pub(crate) site: Url,
    pub(crate) api: Url,
    pub(crate) owner: String,
    pub(crate) repo: String,
    pub(crate) path: Vec<String>,
    pub(crate) reference: Option<String>,
}

impl Address {
    pub(crate) fn parse(target: &Target) -> Result<Self, Refusal> {
        let malformed = || {
            Refusal::new(
                RefusalKind::RefusedPlace,
                "write a forge URI with an owner, repository and optional path",
            )
        };
        let uri = &target.uri;
        let scheme = scheme_of(uri).ok_or_else(malformed)?;
        let bare = without_query(uri);
        let (_, path) = bare.split_once("://").ok_or_else(malformed)?;
        let mut parts = path.trim_end_matches('/').split('/');
        let first = parts.next().ok_or_else(malformed)?;
        let explicit = scheme == "repo"
            || (parts.clone().count() >= 2 && (first.contains(['.', ':']) || first == "localhost"));
        let host = if explicit {
            first
        } else {
            match scheme.as_str() {
                "github" | "github-release" => "github.com",
                "gitlab" => "gitlab.com",
                "gitea" => "codeberg.org",
                _ => return Err(malformed()),
            }
        };
        if host.contains(['@', '%', '\\']) || host.chars().any(char::is_whitespace) {
            return Err(malformed());
        }
        let site = Url::parse(&format!("https://{host}/")).map_err(|_| malformed())?;
        let domain = site.host_str().ok_or_else(malformed)?;
        let forge = match (scheme.as_str(), domain) {
            ("github" | "github-release", _) | ("repo", "github.com") => Forge::Github,
            ("gitlab", _) | ("repo", "gitlab.com") => Forge::Gitlab,
            ("gitea", _) | ("repo", "codeberg.org") => Forge::Gitea,
            _ => return Err(malformed()),
        };
        if (!matches!(domain, "github.com" | "gitlab.com" | "codeberg.org")
            || site.port().is_some())
            && !target.person
        {
            return Err(Refusal::new(
                RefusalKind::RefusedPlace,
                "a custom forge host must be named by the user",
            ));
        }
        let owner = component(if explicit {
            parts.next().ok_or_else(malformed)?
        } else {
            first
        })
        .filter(|value| !value.contains(['@', ':']))
        .ok_or_else(malformed)?;
        let repo = component(parts.next().ok_or_else(malformed)?).ok_or_else(malformed)?;
        let path = parts
            .map(component)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(malformed)?;
        let mut reference = None;
        if let Some((_, query)) = uri.split_once('?') {
            let mut pairs =
                url::form_urlencoded::parse(query.split('#').next().unwrap_or_default().as_bytes());
            let Some((key, value)) = pairs.next() else {
                return Err(malformed());
            };
            if scheme == "github-release"
                || key != "ref"
                || value.is_empty()
                || value.chars().any(char::is_control)
                || pairs.next().is_some()
            {
                return Err(malformed());
            }
            reference = Some(value.into_owned());
        }
        let api = match forge {
            Forge::Github if domain == "github.com" && site.port().is_none() => {
                Url::parse("https://api.github.com/").map_err(|_| malformed())?
            }
            Forge::Github => at(&site, &["api", "v3"]),
            Forge::Gitlab => at(&site, &["api", "v4"]),
            Forge::Gitea => at(&site, &["api", "v1"]),
        };
        Ok(Self {
            forge,
            site,
            api,
            owner,
            repo,
            path,
            reference,
        })
    }

    pub(crate) fn api(&self, suffix: &[&str]) -> Url {
        let repo = match self.forge {
            Forge::Gitlab => at(
                &self.api,
                &["projects", &format!("{}/{}", self.owner, self.repo)],
            ),
            _ => at(&self.api, &["repos", &self.owner, &self.repo]),
        };
        at(&repo, suffix)
    }
}

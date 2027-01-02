//! npm registry tarballs by package and revision.

use canoa::content::http::{Read, at, component, hex_digest};
use canoa::content::{
    ContentInfo, ContentSourceProvider, Delivery, Digest, ListAnswer, ListRequest, OpenAnswer,
    OpenRequest, Opened, Refusal, RefusalKind, ResolveAnswer, Resolved, SchemeInfo, Stat,
    StatAnswer, Target,
};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{Provider, Status};
use data_encoding::{BASE64, HEXLOWER};
use serde::Deserialize;
use url::Url;

const REGISTRY: &str = "https://registry.npmjs.org/";

/// The public npm registry as an `npm` content source.
#[derive(Debug, Default, Clone, Copy, Provider)]
#[provider(ContentSourceProvider, id = "npm", crate = ::coqui_acp_api::guatiao)]
pub struct NpmSource;

#[derive(Debug)]
struct Package {
    name: String,
    selector: String,
    fixed: bool,
}

impl Package {
    fn parse(uri: &str) -> Result<Self, Refusal> {
        let bad = || {
            Refusal::new(
                RefusalKind::RefusedPlace,
                "write npm://[@scope/]name with an optional tag or exact version",
            )
        };
        let parsed = guamo::Uri::parse(uri).map_err(|_| bad())?;
        if !parsed.scheme().eq_ignore_ascii_case("npm") || parsed.path().ends_with('/') {
            return Err(bad());
        }
        let authority = parsed.authority().ok_or_else(bad)?;
        let mut parts = parsed.components().map(|part| part.as_str());
        let name = match (parts.next(), parts.next()) {
            (Some(name), None) => {
                let scope = word(authority.strip_prefix('@').ok_or_else(bad)?).ok_or_else(bad)?;
                let name = word(name).ok_or_else(bad)?;
                format!("@{scope}/{name}")
            }
            (None, None) => word(authority).ok_or_else(bad)?,
            _ => return Err(bad()),
        };
        let mut selector = "latest".to_owned();
        let mut fixed = false;
        if let Some(query) = parsed.query() {
            let mut pairs = url::form_urlencoded::parse(query.as_bytes());
            let (key, value) = pairs.next().ok_or_else(bad)?;
            if pairs.next().is_some() {
                return Err(bad());
            }
            match key.as_ref() {
                "tag" if tag(&value) => {}
                "version" if semver::Version::parse(&value).is_ok() => fixed = true,
                _ => return Err(bad()),
            }
            selector = value.into_owned();
        }
        Ok(Self {
            name,
            selector,
            fixed,
        })
    }

    fn metadata(&self, read: &Read, registry: &Url) -> Result<Metadata, Refusal> {
        let url = at(registry, &[&self.name, &self.selector]);
        let (meta, _) = read.json::<Metadata>(&url)?;
        if meta.name != self.name
            || semver::Version::parse(&meta.version).is_err()
            || (self.fixed && meta.version != self.selector)
        {
            return Err(read.refusal(
                RefusalKind::BadReply,
                "the registry returned a different package or version",
            ));
        }
        Ok(meta)
    }

    fn resolve(&self, read: &Read, registry: &Url, target: &Target) -> Result<Resolved, Refusal> {
        let version = if self.fixed {
            self.selector.clone()
        } else {
            self.metadata(read, registry)?.version
        };
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("version", &version)
            .finish();
        let bare = guamo::Uri::parse(&target.uri)
            .map_err(|_| read.refusal(RefusalKind::RefusedPlace, "invalid npm URI"))?
            .without_query();
        Ok(Resolved::new(
            format!("{}?{query}", bare.as_str()),
            version,
            true,
        ))
    }
}

fn word(input: &str) -> Option<String> {
    component(input).filter(|word| {
        word.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'~'))
    })
}

fn tag(value: &str) -> bool {
    canoa::content::is_component(value)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'~'))
}

#[derive(Deserialize)]
struct Metadata {
    name: String,
    version: String,
    dist: Distribution,
}

#[derive(Deserialize)]
struct Distribution {
    tarball: String,
    integrity: Option<String>,
    shasum: Option<String>,
}

impl Metadata {
    fn stat(&self, fixed: bool) -> Stat {
        let mut stat = Stat::file();
        stat.immutable = fixed;
        stat.revision = Some(self.version.clone());
        stat.content_type = Some("application/gzip".to_owned());
        stat.ranges = true;
        if let Some(integrity) = self.dist.integrity.as_deref() {
            stat.digests.extend(
                integrity
                    .split_ascii_whitespace()
                    .filter_map(|hash| hash.strip_prefix("sha512-"))
                    .filter_map(|base64| BASE64.decode(base64.as_bytes()).ok())
                    .filter(|digest| digest.len() == 64)
                    .map(|digest| Digest::published("sha512", HEXLOWER.encode(&digest))),
            );
        }
        if let Some(sha) = self
            .dist
            .shasum
            .as_deref()
            .filter(|sha| hex_digest(sha, 40))
        {
            stat.digests
                .push(Digest::published("sha1", sha.to_ascii_lowercase()));
        }
        stat
    }

    fn open(self, read: &Read, registry: &Url, fixed: bool) -> Result<Opened, Refusal> {
        let url = Url::parse(&self.dist.tarball)
            .ok()
            .filter(|url| {
                url.origin() == registry.origin()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none()
            })
            .ok_or_else(|| {
                read.refusal(
                    RefusalKind::RefusedPlace,
                    "the tarball is outside the npm registry",
                )
            })?;
        let mut delivery = Delivery::at(url.as_str());
        if let Some(locator) = &mut delivery.locator {
            locator.ranges = true;
        }
        Ok(Opened::new(self.stat(fixed), delivery))
    }
}

fn with_registry<T>(
    target: &Target,
    run: impl FnOnce(&Package, &Read, &Url) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let package = Package::parse(&target.uri)?;
    let registry = Url::parse(REGISTRY)
        .map_err(|_| Refusal::new(RefusalKind::BadReply, "invalid npm registry endpoint"))?;
    let read = Read::new(&canoa::network::current(), target)?;
    run(&package, &read, &registry)
}

impl ContentSourceProvider for NpmSource {
    fn describe(&self) -> Result<ContentInfo, ProviderError> {
        let mut info = ContentInfo::new("npm", "npm registry").serving(
            SchemeInfo::new(
                "npm",
                "An npm package",
                "npm://[@scope/]name[?tag=TAG|version=V]",
            )
            .resolving()
            .ranging(),
        );
        info.endpoints = vec![REGISTRY.to_owned()];
        Ok(info)
    }

    fn stat(&self, target: Target, _reach: &dyn HostReach) -> Result<StatAnswer, ProviderError> {
        Ok(
            match with_registry(&target, |package, read, registry| {
                Ok(package.metadata(read, registry)?.stat(package.fixed))
            }) {
                Ok(stat) => StatAnswer::found(stat),
                Err(why) => StatAnswer::refused(why),
            },
        )
    }

    fn list(
        &self,
        _request: ListRequest,
        _reach: &dyn HostReach,
    ) -> Result<ListAnswer, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "an npm package URI denotes a tarball",
        ))
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<OpenAnswer, ProviderError> {
        Ok(
            match with_registry(&request.target, |package, read, registry| {
                package
                    .metadata(read, registry)?
                    .open(read, registry, package.fixed)
            }) {
                Ok(opened) => OpenAnswer::found(opened),
                Err(why) => OpenAnswer::refused(why),
            },
        )
    }

    fn resolve(
        &self,
        target: Target,
        _reach: &dyn HostReach,
    ) -> Result<ResolveAnswer, ProviderError> {
        Ok(
            match with_registry(&target, |package, read, registry| {
                package.resolve(read, registry, &target)
            }) {
                Ok(resolved) => ResolveAnswer::found(resolved),
                Err(why) => ResolveAnswer::refused(why),
            },
        )
    }
}

#[cfg(test)]
mod tests;

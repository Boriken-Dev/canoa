//! What a catalog generator reads with: the registry, limited to the places the entry's `source` and the generator's own
//! `endpoints` name, so a generator never opens a connection or a file by itself.

use canoa::content::{ContentHost, Listing, Refusal, RefusalKind, Resolved, Stat};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{Bytes, Status};

use super::{Content, shown};

/// How many entries one `list` of a generator returns at most.
const MOST_ENTRIES: u32 = 10_000;

/// One place a generator may read: a URI (plain local paths become `file:` at the door).
#[derive(Clone, Debug)]
pub(super) struct Place {
    base: Option<guamo::Uri>,
    /// Whether the person wrote it (the entry's `source`), as opposed to a place the generator declares.
    written: bool,
}

fn parse_uri(uri: &str) -> Result<guamo::Uri, guamo::Error> {
    if guamo::scheme_of(uri).is_some() {
        guamo::Uri::parse(uri)
    } else {
        guamo::Uri::from_path(std::path::Path::new(uri))
    }
}

impl Place {
    /// A place the generator declares.
    pub(super) fn declared(endpoint: &str) -> Self {
        Self {
            base: parse_uri(endpoint).ok(),
            written: false,
        }
    }

    /// The entry's `source`, which the person wrote: it and everything below it.
    pub(super) fn written(source: &str) -> Self {
        Self {
            base: parse_uri(source).ok().map(|uri| uri.without_query()),
            written: true,
        }
    }

    fn reaches(&self, uri: &guamo::Uri) -> bool {
        self.base.as_ref().is_some_and(|base| uri.is_under(base))
    }
}

/// The registry as a generator sees it.
pub(super) struct HostReach {
    content: Content,
    places: Vec<Place>,
}

impl HostReach {
    pub(super) const fn new(content: Content, places: Vec<Place>) -> Self {
        Self { content, places }
    }

    /// Whether the person wrote the place `uri` is in, or an error saying the generator may not read it.
    fn allowed(&self, uri: &str) -> Result<bool, ProviderError> {
        let parsed = parse_uri(uri).map_err(|why| {
            error(&Refusal::new(
                RefusalKind::RefusedPlace,
                format!("{}: {why}", shown(uri)),
            ))
        })?;
        self.places
            .iter()
            .find(|place| place.reaches(&parsed))
            .map(|place| place.written)
            .ok_or_else(|| {
                error(&Refusal::new(
                    RefusalKind::RefusedPlace,
                    format!("{} is not a place this generator reads", shown(uri)),
                ))
            })
    }
}

/// A refusal as the error a generator's call answers with.
fn error(refusal: &Refusal) -> ProviderError {
    let status = match refusal.kind {
        RefusalKind::NotFound => Status::GUATIAO_ERR_NOT_FOUND,
        RefusalKind::TooLarge | RefusalKind::BadReply | RefusalKind::RefusedPlace => {
            Status::GUATIAO_ERR_BAD_VALUE
        }
        _ => Status::GUATIAO_ERR_INTERNAL,
    };
    ProviderError::new(status, &refusal.why)
}

impl ContentHost for HostReach {
    fn stat(&self, uri: &str) -> Result<Stat, ProviderError> {
        let person = self.allowed(uri)?;
        self.content.stat(uri, person).map_err(|why| error(&why))
    }

    fn list(&self, uri: &str, max_entries: u32) -> Result<Listing, ProviderError> {
        let person = self.allowed(uri)?;
        self.content
            .list(uri, person, max_entries.min(MOST_ENTRIES))
            .map_err(|why| error(&why))
    }

    fn open_text(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        let person = self.allowed(uri)?;
        self.content
            .open_text(uri, person, max_bytes)
            .map_err(|why| error(&why))
    }

    fn open_json(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        let text = self.open_text(uri, max_bytes)?;
        serde_json::from_str::<serde_json::Value>(&text).map_err(|_| {
            error(&Refusal::new(
                RefusalKind::BadReply,
                format!("{} is not JSON", shown(uri)),
            ))
        })?;
        Ok(text)
    }

    fn open_bytes(&self, uri: &str, max_bytes: u64) -> Result<Bytes, ProviderError> {
        let person = self.allowed(uri)?;
        self.content
            .open_bytes(uri, person, max_bytes)
            .map(Bytes)
            .map_err(|why| error(&why))
    }

    fn resolve(&self, uri: &str) -> Result<Resolved, ProviderError> {
        let person = self.allowed(uri)?;
        self.content.resolve(uri, person).map_err(|why| error(&why))
    }

    fn child(&self, base: &str, name: &str) -> Result<String, ProviderError> {
        parse_uri(base)
            .and_then(|uri| uri.child(name))
            .map(|child| child.as_str().to_owned())
            .map_err(|why| ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &why.to_string()))
    }

    fn post_json(&self, uri: &str, body: &str, max_bytes: u64) -> Result<String, ProviderError> {
        self.allowed(uri)?;
        let max_bytes = max_bytes.min(self.content.most_bytes());
        if body.len() as u64 > self.content.most_bytes()
            || serde_json::from_str::<serde_json::Value>(body).is_err()
        {
            return Err(canoa::status::bad_value(
                "the query is too large or is not JSON",
            ));
        }
        let endpoint = guamo::Uri::parse(uri).map_or_else(
            |_| uri.to_owned(),
            |parsed| parsed.without_query().as_str().to_owned(),
        );
        self.content
            .built
            .fetching
            .tools(vec![endpoint])
            .loopback_http(true)
            .post_json(uri, body, max_bytes)
    }
}

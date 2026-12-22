//! Forwarded certificate parsing, matcher building, and pinned certificate enrolment for the portal.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use coqui_access::guatiao::Value;
use coqui_access::guatiao::library::Registry;
use coqui_access::{AccountInfo, AccountPut, Accounts as AccountKind, Directory, Lookup};
use coqui_access_kit::matcher::{MatchRule, Matcher, MatcherConfig};
use coqui_peer_tls::CertificateFields;

use super::super::settings::Settings;
use super::super::signin::{CertificateStatus, PinError, PinState, Presented, valid_user};
use super::Link;

/// The group a pinned certificate's record carries to name the user id its account had when it was pinned, so that an account
/// deleted and made again under the same name does not inherit the pin.
pub(super) const UID_MARKER: &str = "uid:";

/// The most certificates (leaf first) and bytes a forwarded header may carry.
pub(super) const MAX_CHAIN: usize = 8;
pub(super) const MAX_HEADER: usize = 16 * 1024;

/// Where enrolled certificates are kept: a certificate provider's account kind, and its directory to say whose one is.
pub(super) struct PinStore {
    pub(super) accounts: Arc<dyn AccountKind>,
    pub(super) directory: Arc<dyn Directory>,
    /// The files the provider's configuration keeps its records in, their locks and the folder they are made in.
    pub(super) files: Vec<std::path::PathBuf>,
}

/// The matcher `settings` describe: its rules, or coqui-access's defaults when it gives none.
pub(super) fn build_matcher(settings: &Settings) -> Result<Matcher, String> {
    let Some(rules) = &settings.matcher else {
        return Ok(Matcher::default());
    };
    let mut config = MatcherConfig::default();
    config.rule = rules
        .iter()
        .map(|rule| {
            let mut built = MatchRule::new(rule.by.clone(), rule.template.clone());
            if let Some(domain) = &rule.domain {
                built = built.domain(domain.clone());
            }
            if let Some(pins) = &rule.pins {
                built = built.pins(pins.clone());
            }
            built
        })
        .collect();
    Matcher::new(config).map_err(|error| format!("matcher: {error}"))
}

/// Whether a pin's groups name `uid` as the account's user id, or name none (a pin made by hand).
pub(super) fn marker_fits(groups: &[String], uid: u32) -> bool {
    groups
        .iter()
        .find_map(|group| group.strip_prefix(UID_MARKER))
        .is_none_or(|marker| marker == uid.to_string())
}

pub(super) fn pin_store(
    registry: &Registry,
    id: &str,
    config: &Value,
    link: &Link,
    files: Vec<std::path::PathBuf>,
) -> Result<PinStore, String> {
    let built = |why: String| format!("authenticators: {id}: {why}");
    let accounts: Arc<dyn AccountKind> = Arc::new(
        registry
            .offer::<dyn AccountKind>(id)
            .ok_or_else(|| built("no provider has that id".to_owned()))?
            .map_err(|_| {
                built("it keeps no accounts, so it cannot hold enrolled certificates".to_owned())
            })?
            .instantiate(config)
            .map_err(|error| built(error.to_string()))?,
    );
    let directory = link.directory.clone().ok_or_else(|| {
        built("it has no directory, so it cannot say whose a certificate is".to_owned())
    })?;
    Ok(PinStore {
        accounts,
        directory,
        files,
    })
}

pub(super) fn leaf_fields(der: &[u8]) -> Option<CertificateFields> {
    CertificateFields::parse(der).ok()
}

/// Whether now is before the certificate's first day or after its last.
pub(super) fn outside_validity(fields: &CertificateFields) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        });
    now < fields.not_before || now > fields.not_after
}

/// The certificates (DER, leaf first) in the one `header` of `headers`. The value is told by its content: base64 DER, comma
/// separated (HAProxy's `ssl_c_der,base64`), or PEM, plain, with its lines folded by a tab or by spaces (nginx's
/// `$ssl_client_cert`), or percent-encoded (nginx's `$ssl_client_escaped_cert`). `None` for no header, two, one over
/// `MAX_HEADER` bytes as sent, one that does not decode or holds too many certificates.
pub(super) fn forwarded_chain(headers: &[(String, String)], header: &str) -> Option<Vec<Vec<u8>>> {
    let mut found = headers.iter().filter(|(name, _)| name == header);
    let (_, value) = found.next()?;
    if found.next().is_some() || value.len() > MAX_HEADER {
        return None;
    }
    let text = if value.contains('%') {
        percent_decode(value)?
    } else {
        value.clone()
    };
    let chain = if text.contains("-----BEGIN") {
        pem_chain(&text)?
    } else {
        text.split(',')
            .map(|part| data_encoding::BASE64.decode(part.trim().as_bytes()).ok())
            .collect::<Option<Vec<_>>>()?
    };
    if chain.is_empty() || chain.len() > MAX_CHAIN || chain.iter().any(Vec::is_empty) {
        return None;
    }
    Some(chain)
}

/// `text` with each `%XX` turned into its byte; `None` for a `%` without two hex digits or a result that is not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte == b'%' {
            let pair = bytes.get(at + 1..at + 3)?;
            let hex = core::str::from_utf8(pair).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The DER of each `CERTIFICATE` block of `text`, in order. Only whitespace may stand between blocks, and whitespace inside
/// a block is dropped, so line breaks, tab-indented continuation lines and a header folded onto one line all read alike.
fn pem_chain(text: &str) -> Option<Vec<Vec<u8>>> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let mut rest = text;
    let mut chain = Vec::new();
    while let Some(start) = rest.find(BEGIN) {
        if !rest[..start].trim().is_empty() {
            return None;
        }
        let body = &rest[start + BEGIN.len()..];
        let stop = body.find(END)?;
        let encoded: String = body[..stop]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        chain.push(data_encoding::BASE64.decode(encoded.as_bytes()).ok()?);
        rest = &body[stop + END.len()..];
        if chain.len() > MAX_CHAIN {
            return None;
        }
    }
    rest.trim().is_empty().then_some(chain)
}

pub(super) fn presented(headers: &[(String, String)], header: &str) -> Option<Presented> {
    let chain = forwarded_chain(headers, header)?;
    let fields = leaf_fields(chain.first()?)?;
    let expired = outside_validity(&fields);
    let map = fields.to_map();
    let first = |key: &str| map.get(key).and_then(|values| values.first()).cloned();
    Some(Presented {
        subject: first("subject").unwrap_or_default(),
        fingerprint: first("fingerprint")?,
        expired,
    })
}

impl PinStore {
    pub(super) fn status(
        &self,
        header: &str,
        user: &str,
        uid: u32,
        headers: &[(String, String)],
    ) -> CertificateStatus {
        let presented = presented(headers, header).map(|presented| {
            let state = match self.directory.lookup(Lookup {
                by: "certificate".to_owned(),
                value: presented.fingerprint.clone(),
                ..Lookup::default()
            }) {
                Ok(Some(person)) if person.name == user && marker_fits(&person.groups, uid) => {
                    PinState::Yours
                }
                // Another name's, or this name's from before the account was made again: neither signs this account in.
                Ok(Some(person)) if person.name != user => PinState::Another,
                _ => PinState::Unpinned,
            };
            (presented, state)
        });
        let (pinned, disabled) = self.accounts.accounts().map_or((false, false), |all| {
            all.iter()
                .find(|account| account.name == user)
                .map_or((false, false), |account| {
                    let disabled = account.disabled == Some(true);
                    (!disabled && marker_fits(&account.groups, uid), disabled)
                })
        });
        CertificateStatus {
            presented,
            pinned,
            disabled,
        }
    }

    pub(super) fn pin(
        &self,
        header: &str,
        user: &str,
        uid: u32,
        headers: &[(String, String)],
    ) -> Result<(), PinError> {
        let presented = presented(headers, header).ok_or(PinError::NoCertificate)?;
        if presented.expired {
            return Err(PinError::Expired);
        }
        if !valid_user(user) {
            return Err(PinError::Failed("not an account name".to_owned()));
        }
        let all = self
            .accounts
            .accounts()
            .map_err(|error| PinError::Failed(error.to_string()))?;
        unreadable_refused(&all, user)?;
        // A pin an administrator disabled is theirs to lift: removing it and enrolling again would lift it from here.
        if all
            .iter()
            .any(|account| account.name == user && account.disabled == Some(true))
        {
            return Err(PinError::Disabled);
        }
        match self.directory.lookup(Lookup {
            by: "certificate".to_owned(),
            value: presented.fingerprint.clone(),
            ..Lookup::default()
        }) {
            Ok(Some(person)) if person.name != user => return Err(PinError::Taken),
            Err(error) => return Err(PinError::Failed(error.to_string())),
            _ => {}
        }
        // The provider adds a pin to an account that has one. Enrolling means this certificate is the account's only one, so the
        // record goes first: a failure after that leaves the account with no pin, never with the old one.
        if all.iter().any(|account| account.name == user) {
            self.accounts
                .remove(user.to_owned())
                .map_err(|error| PinError::Failed(error.to_string()))?;
        }
        self.accounts
            .put(AccountPut {
                name: user.to_owned(),
                secret: Some(presented.fingerprint),
                groups: Some(vec![format!("{UID_MARKER}{uid}")]),
                ..AccountPut::default()
            })
            .map(drop)
            .map_err(|error| PinError::Failed(error.to_string()))
    }

    pub(super) fn unpin(&self, user: &str) -> Result<bool, PinError> {
        let all = self
            .accounts
            .accounts()
            .map_err(|error| PinError::Failed(error.to_string()))?;
        unreadable_refused(&all, user)?;
        let Some(found) = all.iter().find(|account| account.name == user) else {
            return Ok(false);
        };
        if found.disabled == Some(true) {
            return Err(PinError::Disabled);
        }
        self.accounts
            .remove(user.to_owned())
            .map(|()| true)
            .map_err(|error| PinError::Failed(error.to_string()))
    }
}

/// Refuses to change the pin of `user` while the provider holds a record under that name it cannot read: it may be a pin an
/// administrator disabled, and only an administrator replaces it (`canoa portal certificates remove`).
fn unreadable_refused(all: &[AccountInfo], user: &str) -> Result<(), PinError> {
    if all
        .iter()
        .any(|account| account.name == user && account.is_unreadable())
    {
        tracing::warn!(
            "the certificate kept under {user} cannot be read: it is not replaced until an administrator removes it (canoa portal certificates list)"
        );
        return Err(PinError::Failed(format!(
            "the certificate kept under {user} cannot be read"
        )));
    }
    Ok(())
}

/// One record of the certificate store as an administrator's listing shows it: never a fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PinEntry {
    /// The name the record is kept under: the account's, or the key of one that cannot be read.
    pub user: String,
    /// An administrator disabled it.
    pub disabled: bool,
    /// The provider holds it and cannot read it.
    pub unreadable: bool,
}

impl PinStore {
    /// Every record, for an administrator's listing.
    pub(super) fn list(&self) -> Result<Vec<PinEntry>, String> {
        Ok(self
            .accounts
            .accounts()
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|account| PinEntry {
                disabled: account.disabled == Some(true),
                unreadable: account.is_unreadable(),
                user: account.name,
            })
            .collect())
    }

    /// Takes the record kept under `name` away, disabled, unreadable or not: an administrator's. `false` when there was none.
    pub(super) fn remove(&self, name: &str) -> Result<bool, String> {
        match self.accounts.remove(name.to_owned()) {
            Ok(()) => Ok(true),
            Err(error) if error.status == coqui_access::guatiao::Status::GUATIAO_ERR_NOT_FOUND => {
                Ok(false)
            }
            Err(error) => Err(error.to_string()),
        }
    }
}

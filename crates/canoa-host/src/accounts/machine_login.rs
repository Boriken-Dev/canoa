//! Compares the CLI's file-backed login with an account in the host's credential store.

use data_encoding::BASE64URL_NOPAD;
use serde::Deserialize;
use zeroize::Zeroizing;

use canoa_claude::acp::accounts as claude;
use canoa_codex::acp::accounts as codex;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum LoginFile {
    Claude,
    Codex,
}

impl LoginFile {
    pub(super) fn of(harness: &str, kind: &str) -> Option<Self> {
        match (harness, kind) {
            ("claude", claude::LOGIN | claude::CONSOLE) => Some(Self::Claude),
            ("codex", codex::CHATGPT) => Some(Self::Codex),
            _ => None,
        }
    }

    pub(super) const fn credential(self) -> &'static str {
        match self {
            Self::Claude => claude::FILE_KEY,
            Self::Codex => codex::FILE_KEY,
        }
    }

    #[cfg(not(test))]
    pub(super) fn read(self) -> Option<Zeroizing<String>> {
        use std::io::Read as _;

        const FILE_LIMIT: u64 = 1 << 20;
        let path = match self {
            Self::Claude => canoa_claude::acp::config_dir(&Default::default(), false)?
                .join(claude::CREDENTIALS_FILE),
            Self::Codex => {
                use canoa_codex::acp::signed_in::{Store, home_of, store_of};
                let home = home_of(&coqui_acp_api::Environment::new())?;
                if store_of(&home) != Store::File {
                    return None;
                }
                home.join(codex::AUTH_FILE)
            }
        };
        let mut text = Zeroizing::new(String::new());
        std::fs::File::open(path)
            .ok()?
            .take(FILE_LIMIT + 1)
            .read_to_string(&mut text)
            .ok()?;
        (text.len() as u64 <= FILE_LIMIT).then_some(text)
    }

    #[cfg(test)]
    pub(super) fn read(self) -> Option<Zeroizing<String>> {
        None
    }

    pub(super) fn matches(self, local: &str, saved: &str) -> bool {
        match self {
            Self::Claude => claude_matches(local, saved).unwrap_or(false),
            Self::Codex => codex_matches(local, saved).unwrap_or(false),
        }
    }
}

#[derive(Deserialize)]
struct ClaudeFile<'a> {
    #[serde(rename = "claudeAiOauth", borrow)]
    oauth: ClaudeOauth<'a>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeOauth<'a> {
    access_token: Option<&'a str>,
    refresh_token: Option<&'a str>,
}

fn claude_matches(local: &str, saved: &str) -> Option<bool> {
    let local = serde_json::from_str::<ClaudeFile<'_>>(local).ok()?.oauth;
    let saved = serde_json::from_str::<ClaudeFile<'_>>(saved).ok()?.oauth;
    Some(
        same(local.refresh_token, saved.refresh_token)
            || same(local.access_token, saved.access_token),
    )
}

#[derive(Deserialize)]
struct CodexFile<'a> {
    #[serde(borrow)]
    tokens: CodexTokens<'a>,
}

#[derive(Deserialize)]
struct CodexTokens<'a> {
    account_id: Option<&'a str>,
    access_token: Option<&'a str>,
    refresh_token: Option<&'a str>,
    id_token: Option<&'a str>,
}

fn codex_matches(local: &str, saved: &str) -> Option<bool> {
    let local = serde_json::from_str::<CodexFile<'_>>(local).ok()?.tokens;
    let saved = serde_json::from_str::<CodexFile<'_>>(saved).ok()?.tokens;
    if local.account_id != saved.account_id {
        return Some(false);
    }
    if same(local.refresh_token, saved.refresh_token)
        || same(local.access_token, saved.access_token)
    {
        return Some(true);
    }
    // A workspace id can be shared by several users. Match the subject within that workspace.
    if !same(local.account_id, saved.account_id) {
        return Some(false);
    }
    let local = id_claims(local.id_token?)?;
    let saved = id_claims(saved.id_token?)?;
    let local = serde_json::from_slice::<Subject<'_>>(&local).ok()?;
    let saved = serde_json::from_slice::<Subject<'_>>(&saved).ok()?;
    Some(same(Some(local.sub), Some(saved.sub)))
}

#[derive(Deserialize)]
struct Subject<'a> {
    sub: &'a str,
}

fn id_claims(token: &str) -> Option<Zeroizing<Vec<u8>>> {
    let payload = token.split('.').nth(1)?;
    BASE64URL_NOPAD
        .decode(payload.as_bytes())
        .ok()
        .map(Zeroizing::new)
}

fn same(left: Option<&str>, right: Option<&str>) -> bool {
    matches!((left, right), (Some(left), Some(right)) if !left.is_empty() && coqui_access_kit::secret::same(left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credential_matches_only_an_equal_one() {
        assert!(same(Some("abc"), Some("abc")));
        assert!(!same(Some("abc"), Some("abd")));
        assert!(!same(Some("abc"), Some("ab")));
        assert!(!same(Some(""), Some("")));
        assert!(!same(None, Some("abc")));
    }

    #[test]
    fn matching_machine_logins_use_claude_credential_identity() {
        let login = |access: &str, refresh: &str| {
            serde_json::json!({"claudeAiOauth": {"accessToken": access, "refreshToken": refresh}})
                .to_string()
        };
        let local = login("first", "one");
        assert!(LoginFile::Claude.matches(&local, &login("renewed", "one")));
        assert!(!LoginFile::Claude.matches(&local, &login("other", "two")));
        assert!(!LoginFile::Claude.matches(&login("", ""), &login("", "")));
    }

    #[test]
    fn matching_machine_logins_use_codex_user_and_workspace() {
        let login = |access: &str, subject: &str, workspace: &str| {
            let claims = serde_json::json!({"sub": subject}).to_string();
            let token = format!(
                "header.{}.signature",
                BASE64URL_NOPAD.encode(claims.as_bytes())
            );
            serde_json::json!({"tokens": {"account_id": workspace, "access_token": access, "id_token": token}})
                .to_string()
        };
        let local = login("first", "one", "team");
        assert!(LoginFile::Codex.matches(&local, &login("renewed", "one", "team")));
        assert!(!LoginFile::Codex.matches(&local, &login("other", "two", "team")));
        assert!(!LoginFile::Codex.matches(&local, &login("elsewhere", "one", "personal")));
        assert!(!LoginFile::Codex.matches("{}", "{}"));
    }
}

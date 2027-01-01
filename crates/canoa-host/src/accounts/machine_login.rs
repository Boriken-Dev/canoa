//! Compares the CLI's file-backed login with an account in the host's credential store.

use std::path::Path;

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

    /// The machine's own login, as far as it can be read: its credentials file and who it belongs to.
    ///
    /// Only Claude and Codex are compared. Antigravity keeps its login in the operating system's keyring and names the
    /// person only by an email address, which is never enough to call two logins one; Pi's `auth.json` holds a token per
    /// provider and no account id. A harness with no stable id of its own stays two entries.
    #[cfg(not(test))]
    pub(super) fn machine(self) -> Machine {
        Machine {
            file: self.read(),
            who: match self {
                Self::Claude => claude_who_of_machine(),
                // A Codex login kept in the keyring is not read: the codex crate only asks whether the entry exists.
                Self::Codex => None,
            },
        }
    }

    #[cfg(test)]
    pub(super) fn machine(self) -> Machine {
        Machine {
            file: None,
            who: None,
        }
    }

    /// Who the account signed in through Canoa is, from what its harness wrote in the account's own state folder.
    fn who_in(self, state_dir: &Path) -> Option<Who> {
        match self {
            Self::Claude => claude_who(&state_dir.join(CLAUDE_STATE)),
            Self::Codex => None,
        }
    }

    #[cfg(not(test))]
    fn read(self) -> Option<Zeroizing<String>> {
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

    fn matches(self, local: &str, saved: &str) -> bool {
        match self {
            Self::Claude => claude_matches(local, saved).unwrap_or(false),
            Self::Codex => codex_matches(local, saved).unwrap_or(false),
        }
    }
}

/// What the machine's login is, read once for a listing.
pub(super) struct Machine {
    file: Option<Zeroizing<String>>,
    who: Option<Who>,
}

impl Machine {
    #[cfg(test)]
    fn new(file: Option<&str>, who: Option<Who>) -> Self {
        Self {
            file: file.map(|text| Zeroizing::new(text.to_owned())),
            who,
        }
    }

    /// Whether the account whose saved credential is `saved` and whose harness runs in `state_dir` is signed in as the
    /// machine is. The same person decides it, not the tokens: each refresh replaces them, and a sign-in made through
    /// Canoa is a grant of its own. Equal tokens still count, for an account whose harness has not written its state yet.
    pub(super) fn matches(&self, file: LoginFile, saved: Option<&str>, state_dir: &Path) -> bool {
        if let (Some(local), Some(saved)) = (&self.file, saved)
            && file.matches(local, saved)
        {
            return true;
        }
        matches!((&self.who, file.who_in(state_dir)), (Some(local), Some(saved)) if *local == saved)
    }
}

/// The account and organization a login belongs to. Never shown or logged: only compared.
#[derive(PartialEq, Eq)]
struct Who {
    account: String,
    organization: Option<String>,
}

/// Where Claude Code keeps who is signed in, in a configuration folder.
const CLAUDE_STATE: &str = ".claude.json";
/// The state file also holds the project history and can be large.
const STATE_LIMIT: u64 = 32 << 20;

#[derive(Deserialize)]
struct ClaudeState {
    #[serde(rename = "oauthAccount")]
    oauth: Option<ClaudeAccount>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeAccount {
    account_uuid: Option<String>,
    organization_uuid: Option<String>,
}

fn claude_who(path: &Path) -> Option<Who> {
    use std::io::Read as _;

    let mut text = Zeroizing::new(String::new());
    std::fs::File::open(path)
        .ok()?
        .take(STATE_LIMIT + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > STATE_LIMIT {
        return None;
    }
    let account = serde_json::from_str::<ClaudeState>(&text).ok()?.oauth?;
    Some(Who {
        account: account.account_uuid.filter(|id| !id.is_empty())?,
        organization: account.organization_uuid.filter(|id| !id.is_empty()),
    })
}

/// Claude Code keeps the state beside the credentials when `CLAUDE_CONFIG_DIR` names the folder, and otherwise in
/// `.claude.json` of the home, next to the default `.claude` folder.
#[cfg(not(test))]
fn claude_who_of_machine() -> Option<Who> {
    let dir = canoa_claude::acp::config_dir(&Default::default(), false)?;
    claude_who(&dir.join(CLAUDE_STATE)).or_else(|| {
        let named = std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|dir| !dir.is_empty());
        if named {
            return None;
        }
        claude_who(&dir.parent()?.join(CLAUDE_STATE))
    })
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

    fn state_folder(name: &str, state: Option<&str>) -> std::path::PathBuf {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-machine-login-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(state) = state {
            std::fs::write(dir.join(CLAUDE_STATE), state).unwrap();
        }
        dir
    }

    fn claude_state(account: &str, organization: &str) -> String {
        serde_json::json!({
            "numStartups": 3,
            "oauthAccount": {"accountUuid": account, "organizationUuid": organization, "emailAddress": "x@example.com"}
        })
        .to_string()
    }

    fn claude_tokens(access: &str, refresh: &str) -> String {
        serde_json::json!({"claudeAiOauth": {"accessToken": access, "refreshToken": refresh}})
            .to_string()
    }

    fn machine_who(account: &str, organization: &str) -> Option<Who> {
        Some(Who {
            account: account.to_owned(),
            organization: Some(organization.to_owned()),
        })
    }

    #[test]
    fn a_claude_account_is_the_machines_login_when_the_person_is_the_same_whatever_the_tokens() {
        let machine = Machine::new(
            Some(&claude_tokens("machine-access", "machine-refresh")),
            machine_who("acct-1", "org-1"),
        );
        let saved = claude_tokens("rotated-access", "rotated-refresh");
        let same = state_folder("same", Some(&claude_state("acct-1", "org-1")));
        assert!(machine.matches(LoginFile::Claude, Some(&saved), &same));
        // Either side refreshing changes the tokens and nothing else.
        let renewed = Machine::new(
            Some(&claude_tokens("newer", "newer")),
            machine_who("acct-1", "org-1"),
        );
        assert!(renewed.matches(LoginFile::Claude, Some(&saved), &same));
        let other_org = state_folder("org", Some(&claude_state("acct-1", "org-2")));
        assert!(!machine.matches(LoginFile::Claude, Some(&saved), &other_org));
        let other_account = state_folder("acct", Some(&claude_state("acct-2", "org-1")));
        assert!(!machine.matches(LoginFile::Claude, Some(&saved), &other_account));
        for dir in [same, other_org, other_account] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn an_account_that_says_nobody_matches_only_by_equal_tokens() {
        let machine = Machine::new(
            Some(&claude_tokens("a", "same-refresh")),
            machine_who("acct-1", "org-1"),
        );
        let empty = state_folder("empty", None);
        let blank = state_folder("blank", Some(r#"{"oauthAccount":{"accountUuid":""}}"#));
        assert!(!machine.matches(
            LoginFile::Claude,
            Some(&claude_tokens("b", "other")),
            &empty
        ));
        assert!(!machine.matches(
            LoginFile::Claude,
            Some(&claude_tokens("b", "other")),
            &blank
        ));
        assert!(machine.matches(
            LoginFile::Claude,
            Some(&claude_tokens("b", "same-refresh")),
            &empty
        ));
        let nobody = Machine::new(Some(&claude_tokens("a", "r")), None);
        let same = state_folder("nobody", Some(&claude_state("acct-1", "org-1")));
        assert!(!nobody.matches(LoginFile::Claude, Some(&claude_tokens("b", "s")), &same));
        for dir in [empty, blank, same] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_codex_account_matches_the_machine_by_user_and_workspace_not_by_tokens() {
        let login = |access: &str, subject: &str, workspace: &str| {
            let claims = serde_json::json!({"sub": subject}).to_string();
            let token = format!("h.{}.s", BASE64URL_NOPAD.encode(claims.as_bytes()));
            serde_json::json!({"tokens": {"account_id": workspace, "access_token": access, "refresh_token": access, "id_token": token}})
                .to_string()
        };
        let machine = Machine::new(Some(&login("one", "user", "team")), None);
        let nowhere = std::path::Path::new("no-such-state");
        assert!(machine.matches(
            LoginFile::Codex,
            Some(&login("two", "user", "team")),
            nowhere
        ));
        assert!(!machine.matches(
            LoginFile::Codex,
            Some(&login("two", "other", "team")),
            nowhere
        ));
        // A login in the keyring is not read, so the machine has no file to compare.
        let keyring = Machine::new(None, None);
        assert!(!keyring.matches(
            LoginFile::Codex,
            Some(&login("two", "user", "team")),
            nowhere
        ));
    }
}

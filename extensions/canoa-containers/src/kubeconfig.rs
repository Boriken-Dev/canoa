//! A kubeconfig: which cluster, with what trust and what login. The file is YAML (or JSON, which is YAML's flow style, as
//! `kubectl config view -o json` writes it), read into the fields below; the rest of the file is ignored.

use std::path::{Path, PathBuf};

use data_encoding::BASE64;
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::api::Bearer;

/// What a client needs to reach a cluster's API server.
#[derive(Debug)]
pub struct Connection {
    /// The server's URL.
    pub server: String,
    /// The certificate authority the server is trusted by, as PEM.
    pub ca_pem: Option<Vec<u8>>,
    /// The client certificate chain and its key, as PEM.
    pub client: Option<(Vec<u8>, Vec<u8>)>,
    /// The token to send.
    pub bearer: Option<Bearer>,
    /// Whether the server's certificate is checked: false when the cluster says `insecure-skip-tls-verify: true`. Whether that is
    /// allowed is the policy's to say (`kubernetes.verify_server`).
    pub verify_server: bool,
}

/// The fields of a kubeconfig this client reads; the rest of the file is ignored.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Config {
    current_context: Option<String>,
    clusters: Vec<Named<ClusterEntry>>,
    contexts: Vec<Named<ContextEntry>>,
    users: Vec<Named<UserEntry>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Named<T> {
    name: String,
    #[serde(alias = "cluster", alias = "context", alias = "user")]
    body: Option<T>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct ClusterEntry {
    server: Option<String>,
    certificate_authority: Option<String>,
    certificate_authority_data: Option<String>,
    insecure_skip_tls_verify: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ContextEntry {
    cluster: Option<String>,
    user: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct UserEntry {
    client_certificate: Option<String>,
    client_certificate_data: Option<String>,
    client_key: Option<String>,
    client_key_data: Option<String>,
    token: Option<String>,
    #[serde(rename = "tokenFile")]
    token_file: Option<String>,
    exec: Option<IgnoredAny>,
    auth_provider: Option<IgnoredAny>,
    username: Option<IgnoredAny>,
}

fn named<'a, T>(list: &'a [Named<T>], name: &str, what: &str) -> Result<&'a Named<T>, String> {
    list.iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| format!("the kubeconfig has no {what} named `{name}`"))
}

fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|s| !s.is_empty())
}

/// A certificate or key given as `NAME-data` (base64) or `NAME` (a file, relative to the kubeconfig's folder).
fn material(
    data: &Option<String>,
    file: &Option<String>,
    name: &str,
    folder: &Path,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(data) = text(data) {
        return BASE64
            .decode(data.as_bytes())
            .map(Some)
            .map_err(|_| format!("{name}-data is not base64"));
    }
    let Some(file) = text(file) else {
        return Ok(None);
    };
    let path: PathBuf = if Path::new(file).is_absolute() {
        file.into()
    } else {
        folder.join(file)
    };
    std::fs::read(&path)
        .map(Some)
        .map_err(|error| format!("{name}: {} cannot be read: {error}", path.display()))
}

/// The connection a kubeconfig's context (the current one when `context` is `None`) names.
///
/// # Errors
///
/// Why the file cannot be used: unreadable, not a kubeconfig, a context or cluster it lacks, a login this client does not do.
pub fn load(path: &Path, context: Option<&str>) -> Result<Connection, String> {
    let shown = path.display();
    let text_of = std::fs::read_to_string(path).map_err(|error| format!("{shown}: {error}"))?;
    let config: Config = serde_saphyr::from_str(&text_of)
        .map_err(|why| format!("{shown}: not a kubeconfig: {why}"))?;
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let wanted = match context {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => text(&config.current_context)
            .ok_or_else(|| format!("{shown}: no current-context, and `context` names none"))?
            .to_owned(),
    };
    let found =
        named(&config.contexts, &wanted, "context").map_err(|why| format!("{shown}: {why}"))?;
    let empty = ContextEntry::default();
    let context = found.body.as_ref().unwrap_or(&empty);
    let cluster_name = text(&context.cluster)
        .ok_or_else(|| format!("{shown}: context `{wanted}` names no cluster"))?;
    let cluster = named(&config.clusters, cluster_name, "cluster")
        .map_err(|why| format!("{shown}: {why}"))?
        .body
        .as_ref()
        .ok_or_else(|| format!("{shown}: cluster `{cluster_name}` has no server"))?;
    let server = text(&cluster.server)
        .ok_or_else(|| format!("{shown}: cluster `{cluster_name}` has no server"))?
        .to_owned();
    let ca_pem = material(
        &cluster.certificate_authority_data,
        &cluster.certificate_authority,
        "certificate-authority",
        folder,
    )
    .map_err(|why| format!("{shown}: {why}"))?;
    let user_name =
        text(&context.user).ok_or_else(|| format!("{shown}: context `{wanted}` names no user"))?;
    let empty_user = UserEntry::default();
    let user = named(&config.users, user_name, "user")
        .map_err(|why| format!("{shown}: {why}"))?
        .body
        .as_ref()
        .unwrap_or(&empty_user);
    let certificate = material(
        &user.client_certificate_data,
        &user.client_certificate,
        "client-certificate",
        folder,
    )
    .map_err(|why| format!("{shown}: {why}"))?;
    let key = material(
        &user.client_key_data,
        &user.client_key,
        "client-key",
        folder,
    )
    .map_err(|why| format!("{shown}: {why}"))?;
    let client = match (certificate, key) {
        (Some(certificate), Some(key)) => Some((certificate, key)),
        (None, None) => None,
        _ => {
            return Err(format!(
                "{shown}: user `{user_name}` has a client certificate or a key, not both"
            ));
        }
    };
    let bearer = if let Some(token) = text(&user.token) {
        Some(Bearer::Token(token.to_owned()))
    } else {
        text(&user.token_file).map(|file| {
            Bearer::File(if Path::new(file).is_absolute() {
                file.into()
            } else {
                folder.join(file)
            })
        })
    };
    if bearer.is_none() && client.is_none() {
        let why = if user.exec.is_some() || user.auth_provider.is_some() {
            "its login runs a program (exec or auth-provider), which this client does not do: use a service account's token, a client certificate or a token file"
        } else if user.username.is_some() {
            "a user name and password are not carried out"
        } else {
            "it holds no token, token file or client certificate"
        };
        return Err(format!("{shown}: user `{user_name}`: {why}"));
    }
    Ok(Connection {
        server,
        ca_pem,
        client,
        bearer,
        verify_server: cluster.insecure_skip_tls_verify != Some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KUBECONFIG: &str = "\
apiVersion: v1
kind: Config
# a comment
current-context: kind
clusters:
- cluster:
    certificate-authority-data: Y2EtcGVt
    server: https://127.0.0.1:6443
  name: kind-cluster
- cluster:
    server: 'https://other.example'
  name: other
contexts:
- context:
    cluster: kind-cluster
    user: admin
  name: kind
users:
- name: admin
  user:
    client-certificate-data: Y2VydA==
    client-key-data: a2V5
- name: robot
  user:
    token: \"abc.def\"   # a token
";

    fn written(name: &str, text: &str) -> (PathBuf, PathBuf) {
        let folder =
            std::env::temp_dir().join(format!("canoa-kubeconfig-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("config");
        std::fs::write(&file, text).expect("write");
        (folder, file)
    }

    #[test]
    fn json_and_yaml_say_the_same() {
        let yaml: Config = serde_saphyr::from_str(KUBECONFIG).expect("yaml");
        assert_eq!(yaml.current_context.as_deref(), Some("kind"));
        assert_eq!(yaml.clusters.len(), 2);
        let json = r#"{"current-context": "kind", "clusters": [{"name": "other", "cluster": {"server": "https://other.example"}}]}"#;
        let from_json: Config = serde_saphyr::from_str(json).expect("json");
        assert_eq!(
            from_json.clusters[0]
                .body
                .as_ref()
                .and_then(|c| c.server.as_deref()),
            Some("https://other.example")
        );
        assert_eq!(
            yaml.users[1].body.as_ref().and_then(|u| u.token.as_deref()),
            Some("abc.def")
        );
    }

    #[test]
    fn what_is_not_a_kubeconfig_is_refused_naming_the_file() {
        for text in ["a: [1\n", "clusters: 3\n", "- just\n- a list\n"] {
            let (folder, file) = written("bad", text);
            let why = load(&file, None).expect_err(text);
            assert!(why.contains(&file.display().to_string()), "{text}: {why}");
            std::fs::remove_file(&file).expect("remove");
            std::fs::remove_dir(&folder).expect("remove folder");
        }
        let why = load(Path::new("no-such-kubeconfig"), None).expect_err("missing");
        assert!(why.contains("no-such-kubeconfig"), "{why}");
    }

    #[test]
    fn a_context_is_followed_to_its_cluster_and_user() {
        let folder = std::env::temp_dir().join(format!("canoa-kubeconfig-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("config");
        std::fs::write(&file, KUBECONFIG).expect("write");
        let connection = load(&file, None).expect("load");
        assert_eq!(connection.server, "https://127.0.0.1:6443");
        assert_eq!(connection.ca_pem.as_deref(), Some(&b"ca-pem"[..]));
        assert_eq!(connection.client, Some((b"cert".to_vec(), b"key".to_vec())));
        assert!(connection.bearer.is_none());
        assert!(connection.verify_server);
        let why = load(&file, Some("nowhere")).expect_err("no such context");
        assert!(why.contains("nowhere"), "{why}");
        std::fs::remove_file(&file).expect("remove");
        std::fs::remove_dir(&folder).expect("remove folder");
    }

    #[test]
    fn a_login_that_runs_a_program_is_refused_and_skipped_verification_is_a_fact_of_the_connection()
    {
        let folder =
            std::env::temp_dir().join(format!("canoa-kubeconfig-x-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("config");
        std::fs::write(
            &file,
            "current-context: c\ncontexts:\n- name: c\n  context: {\"cluster\": \"k\", \"user\": \"u\"}\nclusters:\n- name: k\n  cluster:\n    server: https://x:1\nusers:\n- name: u\n  user:\n    exec:\n      command: aws\n",
        )
        .expect("write");
        let why = load(&file, None).expect_err("exec");
        assert!(why.contains("exec"), "{why}");
        std::fs::write(
            &file,
            "current-context: c\ncontexts:\n- name: c\n  context:\n    cluster: k\n    user: u\nclusters:\n- name: k\n  cluster:\n    server: https://x:1\n    insecure-skip-tls-verify: true\nusers:\n- name: u\n  user:\n    token: t\n",
        )
        .expect("write");
        let skipped = load(&file, None).expect("a kubeconfig that asks for no check is read");
        assert!(!skipped.verify_server);
        std::fs::remove_file(&file).expect("remove");
        std::fs::remove_dir(&folder).expect("remove folder");
    }
}

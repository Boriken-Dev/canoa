//! A kubeconfig: which cluster, with what trust and what login. The file is YAML (or JSON, which `kubectl config view -o json`
//! writes), and no YAML reader is in the build, so the block-style subset a kubeconfig is written in is read here: maps, lists,
//! quoted and plain text, comments. Anything else (flow style, block text, anchors) is refused naming its line, and nothing is
//! guessed.

use std::path::{Path, PathBuf};

use data_encoding::BASE64;
use serde_json::{Map, Value};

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
}

#[derive(Clone, Debug)]
struct Line {
    number: usize,
    indent: usize,
    text: String,
}

fn strip_comment(text: &str) -> &str {
    let mut quote = None;
    let mut previous = ' ';
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '\'' | '"') if previous == ' ' || previous == '-' || previous == ':' => {
                quote = Some(c);
            }
            (Some(open), c) if c == open => quote = None,
            (None, '#') if previous == ' ' || at == 0 => return &text[..at],
            _ => {}
        }
        previous = c;
    }
    text
}

fn lines_of(text: &str) -> Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    for (number, raw) in text.lines().enumerate() {
        let number = number + 1;
        let content = strip_comment(raw).trim_end();
        if content.trim().is_empty() || content.trim() == "---" || content.starts_with('%') {
            continue;
        }
        let indent = content.len() - content.trim_start_matches(' ').len();
        if content[indent..].starts_with('\t') {
            return Err(format!("line {number}: a tab indents"));
        }
        lines.push(Line {
            number,
            indent,
            text: content[indent..].to_owned(),
        });
    }
    Ok(lines)
}

fn scalar(text: &str, number: usize) -> Result<Value, String> {
    let text = text.trim();
    let bytes = text.as_bytes();
    match bytes.first() {
        Some(b'"') => {
            if text.len() >= 2 && text.ends_with('"') {
                serde_json::from_str::<String>(text)
                    .map(Value::String)
                    .map_err(|_| format!("line {number}: a quoted text this reader cannot read"))
            } else {
                Err(format!("line {number}: a quoted text that does not end"))
            }
        }
        Some(b'\'') => {
            if text.len() >= 2 && text.ends_with('\'') {
                Ok(Value::String(text[1..text.len() - 1].replace("''", "'")))
            } else {
                Err(format!("line {number}: a quoted text that does not end"))
            }
        }
        Some(b'{' | b'[') => serde_json::from_str(text)
            .map_err(|_| format!("line {number}: flow style is not read; write it in block style")),
        Some(b'|' | b'>' | b'&' | b'*' | b'!') => Err(format!(
            "line {number}: block text, anchors and tags are not read"
        )),
        _ => Ok(match text {
            "" | "~" | "null" => Value::Null,
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            other => Value::String(other.to_owned()),
        }),
    }
}

/// The `key` and what follows `:` of a map entry, or `None` when the text is not one.
fn entry(text: &str) -> Option<(&str, &str)> {
    if text.starts_with(['"', '\'']) {
        let quote = text.chars().next()?;
        let end = text[1..].find(quote)? + 1;
        let rest = text[end + 1..].strip_prefix(':')?;
        return Some((&text[..=end], rest.trim_start()));
    }
    let at = text
        .find(": ")
        .or_else(|| text.strip_suffix(':').map(str::len))?;
    Some((text[..at].trim(), text[at + 1..].trim_start()))
}

fn key_of(text: &str, number: usize) -> Result<String, String> {
    match scalar(text, number)? {
        Value::String(text) => Ok(text),
        other => Ok(other.to_string()),
    }
}

fn block(lines: &mut Vec<Line>, at: &mut usize, indent: usize) -> Result<Value, String> {
    let first = lines[*at].clone();
    if first.text == "-" || first.text.starts_with("- ") {
        let mut items = Vec::new();
        while *at < lines.len() && lines[*at].indent == indent {
            let line = lines[*at].clone();
            if line.text != "-" && !line.text.starts_with("- ") {
                break;
            }
            let rest = line.text[1..].trim_start().to_owned();
            if rest.is_empty() {
                *at += 1;
                match lines.get(*at) {
                    Some(next) if next.indent > indent => {
                        let inner = next.indent;
                        items.push(block(lines, at, inner)?);
                    }
                    _ => items.push(Value::Null),
                }
            } else if entry(&rest).is_some() {
                // `- key: value`: the item is a map whose first entry sits where the text after the dash does.
                let shift = line.text.len() - rest.len();
                lines[*at] = Line {
                    number: line.number,
                    indent: indent + shift,
                    text: rest,
                };
                let inner = indent + shift;
                items.push(block(lines, at, inner)?);
            } else {
                items.push(scalar(&rest, line.number)?);
                *at += 1;
            }
        }
        return Ok(Value::Array(items));
    }
    let mut map = Map::new();
    while *at < lines.len() && lines[*at].indent == indent {
        let line = lines[*at].clone();
        if line.text == "-" || line.text.starts_with("- ") {
            break;
        }
        let Some((key, rest)) = entry(&line.text) else {
            return Err(format!("line {}: not a `key: value` entry", line.number));
        };
        let key = key_of(key, line.number)?;
        *at += 1;
        let value = if rest.is_empty() {
            match lines.get(*at) {
                Some(next) if next.indent > indent => {
                    let inner = next.indent;
                    block(lines, at, inner)?
                }
                Some(next)
                    if next.indent == indent
                        && (next.text == "-" || next.text.starts_with("- ")) =>
                {
                    block(lines, at, indent)?
                }
                _ => Value::Null,
            }
        } else {
            scalar(rest, line.number)?
        };
        if map.insert(key.clone(), value).is_some() {
            return Err(format!("line {}: `{key}` twice", line.number));
        }
    }
    Ok(Value::Object(map))
}

/// Reads `text` as the JSON or block-style YAML a kubeconfig is.
///
/// # Errors
///
/// The line that is not read.
pub fn parse(text: &str) -> Result<Value, String> {
    if text.trim_start().starts_with('{') {
        return serde_json::from_str(text).map_err(|error| format!("not JSON: {error}"));
    }
    let mut lines = lines_of(text)?;
    if lines.is_empty() {
        return Err(String::from("it is empty"));
    }
    let indent = lines[0].indent;
    let mut at = 0;
    let value = block(&mut lines, &mut at, indent)?;
    if at < lines.len() {
        return Err(format!("line {}: not where it belongs", lines[at].number));
    }
    Ok(value)
}

fn named<'a>(list: &'a Value, key: &str, name: &str, what: &str) -> Result<&'a Value, String> {
    list.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|entry| entry.get("name").and_then(Value::as_str) == Some(name))
        .ok_or_else(|| format!("the kubeconfig has no {what} named `{name}`"))
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// A certificate or key given as `NAME-data` (base64) or `NAME` (a file, relative to the kubeconfig's folder).
fn material(value: &Value, name: &str, folder: &Path) -> Result<Option<Vec<u8>>, String> {
    if let Some(data) = text(value, &format!("{name}-data")) {
        return BASE64
            .decode(data.as_bytes())
            .map(Some)
            .map_err(|_| format!("{name}-data is not base64"));
    }
    let Some(file) = text(value, name) else {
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
    let config = parse(&text_of).map_err(|why| format!("{shown}: {why}"))?;
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let wanted = match context {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => text(&config, "current-context")
            .ok_or_else(|| format!("{shown}: no current-context, and `context` names none"))?
            .to_owned(),
    };
    let found =
        named(&config, "contexts", &wanted, "context").map_err(|why| format!("{shown}: {why}"))?;
    let context = found.get("context").unwrap_or(&Value::Null);
    let cluster_name = text(context, "cluster")
        .ok_or_else(|| format!("{shown}: context `{wanted}` names no cluster"))?;
    let cluster = named(&config, "clusters", cluster_name, "cluster")
        .map_err(|why| format!("{shown}: {why}"))?
        .get("cluster")
        .unwrap_or(&Value::Null);
    let server = text(cluster, "server")
        .ok_or_else(|| format!("{shown}: cluster `{cluster_name}` has no server"))?
        .to_owned();
    if cluster.get("insecure-skip-tls-verify") == Some(&Value::Bool(true)) {
        return Err(format!(
            "{shown}: insecure-skip-tls-verify is not carried out: name the cluster's certificate authority"
        ));
    }
    let ca_pem = material(cluster, "certificate-authority", folder)
        .map_err(|why| format!("{shown}: {why}"))?;
    let user_name = text(context, "user")
        .ok_or_else(|| format!("{shown}: context `{wanted}` names no user"))?;
    let user = named(&config, "users", user_name, "user")
        .map_err(|why| format!("{shown}: {why}"))?
        .get("user")
        .unwrap_or(&Value::Null);
    let certificate =
        material(user, "client-certificate", folder).map_err(|why| format!("{shown}: {why}"))?;
    let key = material(user, "client-key", folder).map_err(|why| format!("{shown}: {why}"))?;
    let client = match (certificate, key) {
        (Some(certificate), Some(key)) => Some((certificate, key)),
        (None, None) => None,
        _ => {
            return Err(format!(
                "{shown}: user `{user_name}` has a client certificate or a key, not both"
            ));
        }
    };
    let bearer = if let Some(token) = text(user, "token") {
        Some(Bearer::Token(token.to_owned()))
    } else {
        text(user, "tokenFile").map(|file| {
            Bearer::File(if Path::new(file).is_absolute() {
                file.into()
            } else {
                folder.join(file)
            })
        })
    };
    if bearer.is_none() && client.is_none() {
        let why = if user.get("exec").is_some() || user.get("auth-provider").is_some() {
            "its login runs a program (exec or auth-provider), which this client does not do: use a service account's token, a client certificate or a token file"
        } else if user.get("username").is_some() {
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn a_kubeconfig_in_block_style_is_read() {
        let value = parse(KUBECONFIG).expect("read");
        assert_eq!(value["current-context"], "kind");
        assert_eq!(
            value["clusters"][0]["cluster"]["server"],
            "https://127.0.0.1:6443"
        );
        assert_eq!(
            value["clusters"][1]["cluster"]["server"],
            "https://other.example"
        );
        assert_eq!(value["users"][1]["user"]["token"], "abc.def");
        assert_eq!(value["users"][0]["name"], "admin");
    }

    #[test]
    fn json_and_yaml_say_the_same() {
        let value = parse(KUBECONFIG).expect("read");
        let again = parse(&value.to_string()).expect("json");
        assert_eq!(value, again);
        assert_eq!(
            parse("a:\n  - b\n  - c: 1\n    d: true\n"),
            Ok(json!({"a": ["b", {"c": "1", "d": true}]}))
        );
    }

    #[test]
    fn what_is_not_read_is_refused_with_its_line() {
        for (text, line) in [
            ("a: |\n  text\n", "line 1"),
            ("a: &x 1\n", "line 1"),
            ("a: 1\na: 2\n", "line 2"),
            ("a:\n\tb: 1\n", "line 2"),
        ] {
            let why = parse(text).expect_err(text);
            assert!(why.contains(line), "{text}: {why}");
        }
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
        let why = load(&file, Some("nowhere")).expect_err("no such context");
        assert!(why.contains("nowhere"), "{why}");
        std::fs::remove_file(&file).expect("remove");
        std::fs::remove_dir(&folder).expect("remove folder");
    }

    #[test]
    fn a_login_that_runs_a_program_or_skips_verification_is_refused() {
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
        let why = load(&file, None).expect_err("insecure");
        assert!(why.contains("insecure-skip-tls-verify"), "{why}");
        std::fs::remove_file(&file).expect("remove");
        std::fs::remove_dir(&folder).expect("remove folder");
    }
}

//! The host's record of the turns it made of its own: which words, in which session, were whose answer. Only the host writes the
//! mark that says so ([`TURN_META`]), so a history an agent replays, which never carries it, is marked again from here. The words
//! themselves are not kept: a row holds their digest.

use alloc::borrow::Cow;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_db::Value as Key;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};

use crate::host_db::{HostDb, seconds};

/// The `_meta` key that says a turn is the host's own: `{service, refs}`.
pub(crate) const TURN_META: &str = "dev.boriken.canoa/turn";

/// One turn the host made, in one session of one entry.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct HostTurn {
    /// The entry that runs the session.
    pub(crate) entry: String,
    /// The session's id.
    pub(crate) session: String,
    /// The SHA-256 of the words, trimmed, in hexadecimal.
    pub(crate) digest: String,
    /// The service that made the turn.
    pub(crate) service: String,
    /// What the turn is about, one to a line.
    pub(crate) refs: String,
    /// When, in Unix seconds.
    pub(crate) at: i64,
}

/// The mark as a turn's `_meta` carries it.
#[derive(Serialize)]
struct Mark<'a> {
    service: &'a str,
    refs: Vec<&'a str>,
}

/// One turn of the host's among a recorded history's prompts, as `history/export` tells it.
#[derive(Serialize)]
pub(crate) struct Told {
    /// The words, as the prompt's text blocks hold them.
    text: String,
    service: String,
    refs: Vec<String>,
}

impl HostTurn {
    fn mark(&self) -> Mark<'_> {
        Mark {
            service: &self.service,
            refs: self.refs.lines().collect(),
        }
    }
}

fn digest(text: &str) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(text.trim().as_bytes()))
}

/// Keeps that `text` was a turn of the host's. A record that cannot be written costs the mark on a replay and nothing else.
pub(crate) fn keep(
    db: &HostDb,
    entry: &str,
    session: &str,
    text: &str,
    service: &str,
    refs: &[String],
) {
    let row = HostTurn {
        entry: entry.to_string(),
        session: session.to_string(),
        digest: digest(text),
        service: service.to_string(),
        refs: refs.join("\n"),
        at: seconds(),
    };
    let written = db.store().write(|tx| {
        tx.put(&db.tables().host_turns, &row)?;
        Ok::<_, coqui_db::Error>(())
    });
    if let Err(error) = written {
        tracing::warn!("a turn of the host's could not be kept: {error}");
    }
}

/// The turn of the host's that said `text` in this session, if it made one.
pub(crate) fn find(db: &HostDb, entry: &str, session: &str, text: &str) -> Option<HostTurn> {
    let key = [
        Key::from(entry.to_string()),
        Key::from(session.to_string()),
        Key::from(digest(text)),
    ];
    db.store()
        .read(|tx| tx.get(&db.tables().host_turns, &key))
        .map_err(|error| tracing::warn!("the host's turns could not be read: {error}"))
        .ok()
        .flatten()
        .map(|stored| stored.row)
}

/// The turns of the host's among the prompts of one page of a recorded history, each with its words as the prompt holds them.
pub(crate) fn among(db: &HostDb, entry: &str, session: &str, history: &str) -> Vec<Told> {
    #[derive(Deserialize)]
    struct Line {
        method: String,
        params: Sent,
    }
    #[derive(Deserialize)]
    struct Sent {
        prompt: Vec<Block>,
    }
    #[derive(Deserialize)]
    struct Block {
        text: Option<String>,
    }

    let mut turns = Vec::new();
    for line in history.lines() {
        let Ok(line) = serde_json::from_str::<Line>(line) else {
            continue;
        };
        if line.method != "session/prompt" {
            continue;
        }
        let texts: Vec<&str> = line
            .params
            .prompt
            .iter()
            .filter_map(|block| block.text.as_deref())
            .collect();
        if let Some(turn) = texts.iter().find_map(|text| find(db, entry, session, text)) {
            turns.push(Told {
                text: texts.join("\n"),
                refs: turn.refs.lines().map(ToString::to_string).collect(),
                service: turn.service,
            });
        }
    }
    turns
}

/// A `session/update` that is a chunk of the person's, as far as the record needs it read.
#[derive(Deserialize)]
struct Chunk {
    method: String,
    params: ChunkParams,
}

#[derive(Deserialize)]
struct ChunkParams {
    #[serde(rename = "sessionId")]
    session: String,
    update: ChunkUpdate,
}

#[derive(Deserialize)]
struct ChunkUpdate {
    #[serde(rename = "sessionUpdate")]
    kind: String,
    content: ChunkContent,
}

#[derive(Deserialize)]
struct ChunkContent {
    text: String,
}

/// An agent's replay of the person's words with the mark put back where the record says they were a turn of the host's.
// typed-boundary: free-form the agent's ACP line passes on whole, with one member added
pub(crate) fn remark<'a>(db: &HostDb, entry: &str, message: &'a [u8]) -> Cow<'a, [u8]> {
    // Most of an agent's messages are its own words.
    if !message
        .windows(b"user_message_chunk".len())
        .any(|window| window == b"user_message_chunk")
    {
        return Cow::Borrowed(message);
    }
    let Ok(mut value) = serde_json::from_slice::<Value>(message) else {
        return Cow::Borrowed(message);
    };
    let Ok(chunk) = Chunk::deserialize(&value) else {
        return Cow::Borrowed(message);
    };
    if chunk.method != "session/update" || chunk.params.update.kind != "user_message_chunk" {
        return Cow::Borrowed(message);
    }
    let Some(turn) = find(
        db,
        entry,
        &chunk.params.session,
        &chunk.params.update.content.text,
    ) else {
        return Cow::Borrowed(message);
    };
    let Ok(mark) = serde_json::to_value(turn.mark()) else {
        return Cow::Borrowed(message);
    };
    let Some(content) = value
        .pointer_mut("/params/update/content")
        .and_then(Value::as_object_mut)
    else {
        return Cow::Borrowed(message);
    };
    let meta = content
        .entry("_meta")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(meta) = meta.as_object_mut() else {
        return Cow::Borrowed(message);
    };
    meta.insert(TURN_META.to_string(), mark);
    serde_json::to_vec(&value).map_or(Cow::Borrowed(message), Cow::Owned)
}

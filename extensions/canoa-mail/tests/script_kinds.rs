//! The description of the kinds `canoa-mail` defines (`mail_backend` and `mailbox`) and of their models, which the extension's SDKs
//! for Python and JavaScript are written from. Regenerate the files with
//! `CANOA_WRITE_KINDS=1 cargo test -p canoa-mail --test script_kinds`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::path::PathBuf;

use canoa_mail::mail_backend::{
    Attachment, BackendInfo, Change, Draft, Folder, MailBackendVtable, MailboxVtable, Message,
    OpenMailbox, Page, Person, PreparedAccount, Query, Summary, ValidateRequest,
};
use coqui_acp_api::guatiao::Schema;
use guatiao_serde::Serializable;
use serde_json::Value as Json;

fn file(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn pretty(value: &Json) -> String {
    let mut text = serde_json::to_string_pretty(value).expect("written");
    text.push('\n');
    text
}

fn committed(path: &str, fresh: &Json) {
    let path = file(path);
    if std::env::var_os("CANOA_WRITE_KINDS").is_some() {
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("directory");
        std::fs::write(&path, pretty(fresh)).expect("the file is written");
    }
    let committed = std::fs::read_to_string(&path).expect("the file is committed");
    let committed: Json = serde_json::from_str(&committed).expect("the committed file is JSON");
    assert!(&committed == fresh, "regenerate {}", path.display());
}

fn schema_of<T: Schema>() -> Json {
    let value = T::schema().expect("a model describes itself");
    serde_json::to_value(Serializable::from(&value)).expect("a schema is JSON")
}

#[test]
fn the_committed_description_is_what_this_build_describes() {
    // The reach's kinds come with the kinds whose slots are lent one, as in Canoa's own documents.
    let text = format!(
        "{{\"kinds\":[{},{},{}]}}",
        MailBackendVtable::description(),
        MailboxVtable::description(),
        canoa::reach::descriptions(),
    );
    let document: Json = serde_json::from_str(&text).expect("a kind's description is JSON");
    committed("include/canoa-mail.kinds.json", &document);
}

#[test]
fn the_committed_schemas_are_what_this_build_describes() {
    let models = [
        ("BackendInfo", schema_of::<BackendInfo>()),
        ("ValidateRequest", schema_of::<ValidateRequest>()),
        ("PreparedAccount", schema_of::<PreparedAccount>()),
        ("OpenMailbox", schema_of::<OpenMailbox>()),
        ("Person", schema_of::<Person>()),
        ("Summary", schema_of::<Summary>()),
        ("Attachment", schema_of::<Attachment>()),
        ("Message", schema_of::<Message>()),
        ("Folder", schema_of::<Folder>()),
        ("Query", schema_of::<Query>()),
        ("Page", schema_of::<Page>()),
        ("Draft", schema_of::<Draft>()),
        ("Change", schema_of::<Change>()),
    ];
    let schemas = Json::Object(
        models
            .into_iter()
            .map(|(name, schema)| (name.to_owned(), schema))
            .collect(),
    );
    committed("include/canoa-mail.schemas.json", &schemas);
}

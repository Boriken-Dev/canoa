//! The `sdk_provider` kind: the contract outside providers are built against, and the built-in `server` held to it.
//! Regenerate the description files with `CANOA_SDK_WRITE_KINDS=1 cargo test -p canoa --features sdk --test sdk`.
#![cfg(feature = "sdk")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use canoa::reach::HostReach;
use std::path::PathBuf;

use canoa::sdk::contract::{self, Fixtures};
use canoa::sdk::testing::Route;
use canoa::sdk::{
    Audio, AudioStreamVtable, Auth, BodyChunk, BodyHead, Capability, ChatMessage, ChatReply,
    ChatRequest, EmbedReply, EmbedRequest, Header, HttpReply, HttpRequest, LentBodyVtable,
    LentHttpVtable, Multipart, OpenRequest, Ranked, RerankReply, RerankRequest, SdkInfo,
    SdkProviderVtable, SdkVtable, Server, SpeakChunk, SpeakReply, SpeakRequest, TranscribeReply,
    TranscribeRequest,
};
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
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

fn committed(path: &str, fresh: &str) {
    let path = file(path);
    if std::env::var_os("CANOA_SDK_WRITE_KINDS").is_some() {
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("directory");
        std::fs::write(&path, fresh).expect("the file is written");
    }
    let committed = std::fs::read_to_string(&path).expect("the file is committed");
    // Compared as documents: another crate's `preserve_order` in the build changes the order a JSON object is written in.
    let (committed, fresh): (Json, Json) = (
        serde_json::from_str(&committed).expect("the committed file is JSON"),
        serde_json::from_str(fresh).expect("the fresh text is JSON"),
    );
    assert!(committed == fresh, "regenerate {}", path.display());
}

fn schema_of<T: Schema>() -> Json {
    let value = T::schema().expect("a model describes itself");
    serde_json::to_value(Serializable::from(&value)).expect("a schema is JSON")
}

#[test]
fn the_committed_description_is_what_this_build_describes() {
    let document = format!(
        "{{\"kinds\":[{},{},{},{},{},{}]}}",
        SdkProviderVtable::description(),
        SdkVtable::description(),
        AudioStreamVtable::description(),
        LentHttpVtable::description(),
        LentBodyVtable::description(),
        canoa::reach::descriptions()
    );
    committed(
        "include/canoa.sdk_provider.kinds.json",
        &pretty(&serde_json::from_str(&document).expect("a kind's description is JSON")),
    );
}

#[test]
fn the_committed_schemas_are_what_this_build_describes() {
    let schemas: serde_json::Map<String, Json> = [
        ("Capability", schema_of::<Capability>()),
        ("Auth", schema_of::<Auth>()),
        ("SdkInfo", schema_of::<SdkInfo>()),
        ("OpenRequest", schema_of::<OpenRequest>()),
        ("Header", schema_of::<Header>()),
        ("HttpRequest", schema_of::<HttpRequest>()),
        ("HttpReply", schema_of::<HttpReply>()),
        ("BodyHead", schema_of::<BodyHead>()),
        ("BodyChunk", schema_of::<BodyChunk>()),
        ("ChatMessage", schema_of::<ChatMessage>()),
        ("ChatRequest", schema_of::<ChatRequest>()),
        ("ChatReply", schema_of::<ChatReply>()),
        ("EmbedRequest", schema_of::<EmbedRequest>()),
        ("EmbedReply", schema_of::<EmbedReply>()),
        ("RerankRequest", schema_of::<RerankRequest>()),
        ("Ranked", schema_of::<Ranked>()),
        ("RerankReply", schema_of::<RerankReply>()),
        ("Audio", schema_of::<Audio>()),
        ("TranscribeRequest", schema_of::<TranscribeRequest>()),
        ("TranscribeReply", schema_of::<TranscribeReply>()),
        ("SpeakRequest", schema_of::<SpeakRequest>()),
        ("SpeakReply", schema_of::<SpeakReply>()),
        ("SpeakChunk", schema_of::<SpeakChunk>()),
    ]
    .into_iter()
    .map(|(name, schema)| (name.to_owned(), schema))
    .collect();
    committed(
        "include/canoa.sdk_provider.schemas.json",
        &pretty(&Json::Object(schemas)),
    );
}

#[test]
fn a_description_survives_the_trip_through_a_value() {
    let mut info = SdkInfo::new("acme", "Acme");
    info.standards = vec!["acme-api".to_owned()];
    info.credential = "api_key".to_owned();
    info.auth = Auth::header("x-api-key");
    info.capabilities = vec![Capability::new("chat")];
    let value = info.to_value().expect("a value");
    assert_eq!(SdkInfo::from_value(&value).expect("read back"), info);
}

/// The answers a server that speaks the OpenAI shape gives, recorded as the shape documents them.
pub fn server_routes() -> Vec<Route> {
    vec![
        Route::new(
            "GET",
            "/v1/models",
            200,
            r#"{"object":"list","data":[{"id":"emb-1","object":"model"},{"id":"chat-1","object":"model"}]}"#,
        ),
        Route::new(
            "POST",
            "/v1/chat/completions",
            200,
            r#"{"choices":[{"message":{"role":"assistant","content":"hi"}}],"usage":{"prompt_tokens":3,"completion_tokens":1}}"#,
        ),
        Route::new(
            "POST",
            "/v1/embeddings",
            200,
            r#"{"data":[{"index":1,"embedding":[0.5,0.5]},{"index":0,"embedding":[1,0]}],"usage":{"prompt_tokens":2}}"#,
        ),
        Route::new(
            "POST",
            "/v1/rerank",
            200,
            r#"{"results":[{"index":1,"relevance_score":0.9},{"index":0,"relevance_score":0.2}]}"#,
        ),
        Route::new(
            "POST",
            "/v1/audio/transcriptions",
            200,
            r#"{"text":"hello"}"#,
        ),
        Route::new("POST", "/v1/audio/speech", 200, "pcm-bytes"),
    ]
}

#[test]
fn the_server_provider_passes_the_contract_at_an_address_with_and_without_v1() {
    for address in ["http://127.0.0.1:60570", "http://127.0.0.1:60570/v1/"] {
        let mut routes = server_routes();
        if address.ends_with("/v1/") {
            for route in &mut routes {
                route.path = route.path.trim_start_matches("/v1").to_owned();
            }
        }
        let fixtures = Fixtures {
            address: address.to_owned(),
            settings: r#"{"capabilities":["embed","chat"]}"#.to_owned(),
            routes,
            model: "chat-1".to_owned(),
        };
        contract::run(&Server, &fixtures).unwrap_or_else(|why| panic!("{address}: {why}"));
    }
}

#[test]
fn the_server_asks_for_paths_only_and_sends_no_key() {
    use canoa::sdk::testing::Recorded;
    use canoa::sdk::{LentHttp as _, SdkProvider as _};
    let (http, asked) = Recorded::new(server_routes());
    let sdk = Server
        .open(
            OpenRequest::new("http://127.0.0.1:1", "{}"),
            http.into_object(),
            &canoa::reach::NoReach,
        )
        .expect("opens");
    sdk.models().expect("listed");
    let requests = asked.requests();
    assert_eq!(requests[0].path, "/v1/models");
    assert!(requests.iter().all(|request| {
        request
            .headers
            .iter()
            .all(|header| !header.name.eq_ignore_ascii_case("authorization"))
    }));
}

/// A provider whose description the host cannot offer, as the control for the contract.
#[derive(Default, Debug, Clone, Copy, coqui_acp_api::guatiao::Provider)]
#[provider(canoa::sdk::SdkProvider, id = "bad", crate = ::coqui_acp_api::guatiao)]
struct Bad;

impl canoa::sdk::SdkProvider for Bad {
    fn describe(&self) -> Result<SdkInfo, coqui_acp_api::guatiao::library::ProviderError> {
        Ok(SdkInfo::new("Not-A-Word", "Bad"))
    }

    fn open(
        &self,
        _request: OpenRequest,
        _http: coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::LentHttp>,
        _reach: &dyn HostReach,
    ) -> Result<
        coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::Sdk>,
        coqui_acp_api::guatiao::library::ProviderError,
    > {
        unreachable!("the contract stops at the description")
    }
}

#[test]
fn a_provider_the_host_cannot_offer_fails_the_contract() {
    let fixtures = Fixtures {
        address: "http://h".to_owned(),
        settings: "{}".to_owned(),
        routes: server_routes(),
        model: "m".to_owned(),
    };
    let why = contract::run(&Bad, &fixtures).expect_err("refused");
    assert!(why.contains("cannot be offered"), "{why}");
}

#[test]
fn a_server_stamps_the_capabilities_the_person_declared_on_its_models() {
    use canoa::sdk::testing::Recorded;
    use canoa::sdk::{LentHttp as _, SdkProvider as _, models_for};
    let (http, _) = Recorded::new(server_routes());
    let sdk = Server
        .open(
            OpenRequest::new("http://h", r#"{"capabilities":["embed"]}"#),
            http.into_object(),
            &canoa::reach::NoReach,
        )
        .expect("opens");
    let models = sdk.models().expect("listed").models;
    assert_eq!(models_for(&models, "embed").offered.len(), 2);
    assert!(models_for(&models, "chat").offered.is_empty());
    let (http, _) = Recorded::new(server_routes());
    let sdk = Server
        .open(
            OpenRequest::new("http://h", "{}"),
            http.into_object(),
            &canoa::reach::NoReach,
        )
        .expect("opens");
    let models = sdk.models().expect("listed").models;
    assert_eq!(
        models_for(&models, "embed").unreported.len(),
        2,
        "a server that declares nothing reports nothing, and its models are kept apart"
    );
}

#[test]
fn a_servers_settings_are_read_as_its_struct_and_a_wrong_type_names_the_member() {
    use canoa::sdk::testing::Recorded;
    use canoa::sdk::{LentHttp as _, SdkProvider as _};
    let open = |settings: &str| {
        let (http, _) = Recorded::new(Vec::new());
        Server.open(
            OpenRequest::new("http://127.0.0.1:1", settings),
            http.into_object(),
            &canoa::reach::NoReach,
        )
    };
    assert!(open("").is_ok() && open("{}").is_ok());
    assert!(open(r#"{"capabilities":["chat"]}"#).is_ok());
    let why = open(r#"{"capabilities":"chat"}"#).map(|_| ()).unwrap_err();
    assert!(why.to_string().contains("capabilities"), "{why}");
}

#[test]
fn audio_crosses_as_bytes_and_a_transcribe_request_survives_the_trip() {
    let mut request = TranscribeRequest::new(Audio::pcm(16_000, vec![0, 1, 2, 255]));
    request.vocabulary = vec!["canoa".to_owned()];
    let value = request.to_value().expect("a value");
    assert_eq!(
        TranscribeRequest::from_value(&value).expect("read back"),
        request
    );
    let reply = SpeakReply::new(Audio::pcm(22_050, vec![9; 8]));
    let value = reply.to_value().expect("a value");
    assert_eq!(SpeakReply::from_value(&value).expect("read back"), reply);
}

#[test]
fn a_request_and_a_reply_carry_bytes_that_are_not_text() {
    let request =
        HttpRequest::post_bytes("/audio/x", "application/octet-stream", vec![0, 159, 255]);
    let value = request.to_value().expect("a value");
    assert_eq!(HttpRequest::from_value(&value).expect("read back"), request);
    assert_eq!(request.body.as_ref().expect("a body").0, [0, 159, 255]);
    let reply = HttpReply::new(200, vec![255, 254, 0]).with_content_type("audio/pcm");
    let value = reply.to_value().expect("a value");
    assert_eq!(HttpReply::from_value(&value).expect("read back"), reply);
    assert_eq!(HttpReply::new(200, "{\"a\":1}").text(), "{\"a\":1}");
    assert_eq!(
        HttpRequest::post_json("/x", "{}").body.expect("a body").0,
        b"{}"
    );
}

#[test]
fn a_streamed_body_crosses_as_a_head_and_chunks_of_bytes_that_are_not_text() {
    use canoa::sdk::LentHttp as _;
    use canoa::sdk::testing::Recorded;
    let head = BodyHead::new(200).with_content_type("audio/pcm");
    let value = head.to_value().expect("a value");
    assert_eq!(BodyHead::from_value(&value).expect("read back"), head);
    let chunk = BodyChunk::of(vec![0, 159, 255]);
    let value = chunk.to_value().expect("a value");
    assert_eq!(BodyChunk::from_value(&value).expect("read back"), chunk);
    assert_eq!(BodyChunk::end().data, None);

    let (http, asked) = Recorded::new(vec![Route::new(
        "POST",
        "/audio/speech",
        200,
        vec![1, 2, 3, 4, 5],
    )]);
    let body = http
        .pieces(2)
        .stream(HttpRequest::post_json("/audio/speech", "{}"))
        .expect("a body");
    assert_eq!(body.head().expect("the head").status, 200);
    let mut seen = Vec::new();
    while let Some(data) = body.next().expect("a chunk").data {
        seen.push(data.0);
    }
    assert_eq!(seen, [vec![1, 2], vec![3, 4], vec![5]]);
    assert_eq!(asked.requests().len(), 1);
}

#[test]
fn a_multipart_form_holds_its_parts_in_order_and_ends_with_the_last_boundary() {
    let form =
        Multipart::new("B")
            .text("model", "m")
            .file("file", "a\"b.wav", "audio/wav", &[1, 0, 255]);
    assert_eq!(form.content_type(), "multipart/form-data; boundary=B");
    let body = form.finish();
    let expected: Vec<u8> = [
        &b"--B\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nm\r\n"[..],
        b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a%22b.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
        &[1, 0, 255],
        b"\r\n--B--\r\n",
    ]
    .concat();
    assert_eq!(body, expected);
}

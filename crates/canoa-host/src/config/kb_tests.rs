//! `[host.kb]`: the table the knowledge tools read, as the host's configuration reads it.

use serde_json::json;

#[test]
fn the_configuration_names_a_knowledge_embedder_a_ranker_and_the_servers_they_use_or_none() {
    let raw = |text: &str| crate::Config::from_str_in(text, std::path::Path::new("."));
    let both = raw(
        "[sdk.local]\nprovider = \"server\"\naddress = \"http://127.0.0.1:60570\"\nkey_env = \"LOCAL_KEY\"\ncapabilities = [\"embed\", \"chat\"]\n\
         [assist.embed]\nuse = \"local\"\nfallback = [\"openai:work\"]\n\
         [host.kb]\nchunk_bytes = 512\nprovider_seconds = 7\n\
         [host.kb.embedder]\nuse = \"default\"\nmodel = \"m\"\ndimensions = 256\n\
         [host.kb.ranker]\nuse = \"local\"\nmodel = \"q\"\ncandidates = 6\ntimeout_seconds = 9\npassage_chars = 300\n\
         [host.kb.search]\nuse = \"company\"\n",
    )
    .unwrap();
    let embedder = both.kb.embedder.as_ref().unwrap();
    assert_eq!(
        (
            embedder.choice.as_str(),
            embedder.model.as_str(),
            embedder.dimensions
        ),
        ("default", "m", Some(256))
    );
    let ranker = both.kb.ranker.as_ref().unwrap();
    assert_eq!(
        (
            ranker.choice.as_str(),
            ranker.model.as_str(),
            ranker.candidates,
            ranker.timeout_seconds,
            ranker.passage_chars
        ),
        ("local", "q", Some(6), Some(9), Some(300))
    );
    assert_eq!(both.kb.search.as_ref().unwrap().choice, "company");
    assert_eq!(both.kb.provider_seconds, Some(7));
    let table = &both.assist.sdk["local"];
    assert_eq!(
        (
            table.provider.as_str(),
            table.address.as_deref(),
            table.key_env.as_deref()
        ),
        ("server", Some("http://127.0.0.1:60570"), Some("LOCAL_KEY"))
    );
    assert_eq!(table.settings["capabilities"], json!(["embed", "chat"]));
    let embed = &both.assist.operations["embed"];
    assert_eq!(embed.choice.as_deref(), Some("local"));
    assert_eq!(embed.fallback, ["openai:work"]);

    assert!(
        raw("[host.kb]\ntools = false\n")
            .unwrap()
            .kb
            .embedder
            .is_none()
    );
    let omitted = raw("[host.kb.embedder]\nmodel = \"m\"\n").unwrap();
    assert_eq!(omitted.kb.embedder.unwrap().choice, "default");
    assert!(
        raw("[host.kb.embedder]\nuse = \"x\"\n").is_err(),
        "an embedder needs its model"
    );
    assert!(raw("[host.kb.embedder]\nmodel = \"m\"\ndimensions = 0\n").is_err());
    assert!(
        raw("[host.kb.ranker]\nuse = \"x\"\n").is_err(),
        "a ranker needs its model"
    );
    assert!(raw("[host.kb.ranker]\nmodel = \"q\"\ncandidates = 0\n").is_err());
    assert!(raw("[host.kb.ranker]\nmodel = \"q\"\ntimeout_seconds = 0\n").is_err());
    assert!(raw("[host.kb.ranker]\nmodel = \"q\"\npassage_chars = 0\n").is_err());
    assert!(raw("[host.kb]\nchunk_bytes = 2\n").is_err());
    assert!(raw("[host.kb]\nsurprise = 1\n").is_err());
    // The keys before the rename are refused like any other unknown key.
    assert!(raw("[host.kb]\nembeddings = \"http://127.0.0.1:1\"\nmodel = \"m\"\n").is_err());
    assert!(raw("[host.kb]\nllm_endpoint = \"http://127.0.0.1:1\"\n").is_err());
    assert!(
        raw("[sdk.x]\naddress = \"http://h\"\n").is_err(),
        "an offer names its provider"
    );
    assert!(raw("[sdk.x]\nprovider = \"server\"\naddress = \"ftp://h\"\n").is_err());
    assert!(raw("[sdk.Bad Name]\nprovider = \"server\"\n").is_err());
    assert!(raw("[assist.embed]\nuse = \"\"\n").is_err());
    assert!(raw("[assist.embed]\nsurprise = 1\n").is_err());

    let profiles =
        raw("[overlays.team]\nkb = \"index\"\n[overlays.plain]\nkb = \"files\"\n[overlays.none]\n")
            .unwrap();
    let choice = &profiles.local_profiles.kb_choice;
    assert_eq!(choice.get("team"), Some(&true));
    assert_eq!(choice.get("plain"), Some(&false));
    assert_eq!(choice.get("none"), None);
    assert!(raw("[overlays.team]\nkb = \"sometimes\"\n").is_err());
}

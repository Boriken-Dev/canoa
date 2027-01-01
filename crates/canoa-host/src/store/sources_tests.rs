use canoa::content::{
    CatalogGeneratorProvider, ContentHost, GenerateRequest, GeneratorInfo, SourceUse,
};
use canoa::reach::HostReach;
use std::sync::{Arc, Mutex};

use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use guatiao_intake::Form;
use serde_json::json;

use super::Sources;

/// The catalog labels the stand-in generators fail for. A label, not one switch, since tests that use the stand-ins run at once.
static DOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Makes the stand-in generators fail, or work again, for a catalog of this label.
pub(crate) fn standin_down(label: &str, down: bool) {
    let mut labels = DOWN.lock().unwrap_or_else(|e| e.into_inner());
    labels.retain(|l| l != label);
    if down {
        labels.push(label.to_owned());
    }
}

fn is_down(label: &str) -> bool {
    DOWN.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|l| l == label)
}

/// A generator an extension would add, serving only the Skills type.
#[derive(Default, Provider)]
#[provider(CatalogGeneratorProvider, id = "standin", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Standin;

/// What the stand-in generator asks for.
#[derive(ToValue, FromValue, Schema, Form)]
#[allow(dead_code, reason = "only its description is read")]
struct TeamValues {
    /// Which team's list
    #[schema(title = "Team name")]
    team: String,
    #[schema(title = "Seats")]
    seats: Option<u32>,
}

impl CatalogGeneratorProvider for Standin {
    fn describe(&self) -> Result<GeneratorInfo, ProviderError> {
        let mut info = GeneratorInfo::new("standin", "A stand-in");
        info.types = vec!["skills".to_owned()];
        info.source = SourceUse::Absent;
        info.asking::<TeamValues>()
    }

    fn generate(
        &self,
        request: GenerateRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _host: Object<dyn ContentHost>,
        reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        crate::reach::seen::note("catalog_generator", reach);
        if is_down(&request.label) {
            return Err(canoa::status::internal("the stand-in is down"));
        }
        Ok(format!(
            "# {} {} {}\n",
            request.kind, request.label, request.fields
        ))
    }
}

/// A generator serving every type, which writes a catalog of overlays.
#[derive(Default, Provider)]
#[provider(CatalogGeneratorProvider, id = "everywhere", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Everywhere;

impl CatalogGeneratorProvider for Everywhere {
    fn describe(&self) -> Result<GeneratorInfo, ProviderError> {
        let mut info = GeneratorInfo::new("everywhere", "Every type");
        info.source = SourceUse::Absent;
        Ok(info)
    }

    fn generate(
        &self,
        request: GenerateRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _host: Object<dyn ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        if is_down(&request.label) {
            return Err(canoa::status::internal("the stand-in is down"));
        }
        Ok(format!(
            "name = \"From {}\"\n\n[overlays.made]\nsource = \"git+https://example.org/made.git@main\"\n",
            request.label
        ))
    }
}

/// A generator serving Skills and MCP servers, which answers in the form each documents.
#[derive(Default, Provider)]
#[provider(CatalogGeneratorProvider, id = "lister", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Lister;

impl CatalogGeneratorProvider for Lister {
    fn describe(&self) -> Result<GeneratorInfo, ProviderError> {
        let mut info = GeneratorInfo::new("lister", "A lister");
        info.types = vec!["skills".to_owned(), "mcps".to_owned()];
        info.source = SourceUse::Absent;
        Ok(info)
    }

    fn generate(
        &self,
        request: GenerateRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _host: Object<dyn ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        if is_down(&request.label) {
            return Err(canoa::status::internal("the stand-in is down"));
        }
        Ok(if request.kind == "skills" {
            json!({"skills": [{"name": "from-extension", "description": "Listed by an extension.", "source": "owner/repo"}]})
        } else {
            json!({"servers": [{"server": {"name": "io.example/ext", "description": "Listed by an extension."}}]})
        }
        .to_string())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-sources",
    version = "0",
    providers = [Standin, Everywhere, Lister]
);

/// The built-in sources and the stand-in, as a host with that extension loaded holds them.
pub(crate) fn with_standin() -> Sources {
    let mut registry = Registry::new(canoa::brand::PROGRAM, "0");
    let loading = registry
        .register_local("standin", library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    let mut sources = Sources::built_in();
    sources
        .add(Some("standin_ext"), Arc::new(registry))
        .expect("added");
    sources
}

#[test]
fn a_generator_an_extension_adds_is_listed_with_its_extension_and_the_form_it_describes() {
    let sources = with_standin();
    let content = sources.content();
    let found = content
        .generators()
        .find(|(info, _)| info.id == "standin")
        .expect("listed");
    assert_eq!(found.1, Some("standin_ext"));
    assert_eq!(found.0.types, ["skills"]);
    let team = crate::forms::Doc::maybe(found.0.schema.as_ref())
        .doc()
        .expect("a schema");
    let member = team.property("team").expect("team");
    assert_eq!(member.title(), Some("Team name"));
    assert_eq!(member.description(), Some("Which team's list"));
    assert_eq!(team.required(), ["team"]);
    assert!(
        content
            .generators()
            .any(|(info, _)| info.id == "everywhere" && info.serves("overlays"))
    );
}

#[test]
fn a_generator_is_asked_only_for_a_type_it_serves() {
    let content = with_standin().content().clone();
    let request =
        |kind: &str| GenerateRequest::new(kind, "mine", None, json!({"team": "a"}).to_string());
    assert!(
        content
            .generate("standin", request("skills"), &[])
            .expect("served")
            .starts_with("# skills mine")
    );
    let refused = content
        .generate("standin", request("overlays"), &[])
        .expect_err("not served");
    assert!(refused.contains("does not serve"), "{refused}");
    assert!(
        content
            .generate("nobody", request("skills"), &[])
            .expect_err("none")
            .contains("no catalog generator")
    );
}

fn run(fields: serde_json::Value) -> Result<String, String> {
    Sources::built_in().content().generate(
        "command",
        GenerateRequest::new("overlays", "made", None, fields.to_string()),
        &[],
    )
}

#[cfg(windows)]
fn say(text: &str) -> Vec<String> {
    vec!["cmd".into(), "/C".into(), format!("echo {text}")]
}

#[cfg(not(windows))]
fn say(text: &str) -> Vec<String> {
    vec!["sh".into(), "-c".into(), format!("echo {text}")]
}

#[cfg(windows)]
fn fail(text: &str) -> Vec<String> {
    vec![
        "cmd".into(),
        "/C".into(),
        format!("echo {text} 1>&2 & exit 3"),
    ]
}

#[cfg(not(windows))]
fn fail(text: &str) -> Vec<String> {
    vec!["sh".into(), "-c".into(), format!("echo {text} >&2; exit 3")]
}

#[test]
fn the_command_generator_serves_every_type_with_the_form_it_asks() {
    let sources = Sources::built_in();
    let (info, extension) = sources
        .content()
        .generators()
        .find(|(info, _)| info.id == "command")
        .expect("command");
    assert!(extension.is_none());
    assert!(info.types.is_empty(), "it serves every type");
    assert!(
        [
            "overlays",
            "extensions",
            "skills",
            "mcps",
            "a_type_an_extension_added"
        ]
        .iter()
        .all(|kind| info.serves(kind))
    );
    let command = crate::forms::Doc::maybe(info.schema.as_ref())
        .doc()
        .expect("a schema");
    let names: Vec<&str> = command.properties().map(|(key, _)| key).collect();
    assert_eq!(names, ["command", "cwd", "file", "timeout"]);
    assert_eq!(command.required(), ["command"]);
    let program = command.property("command").expect("command");
    assert_eq!(
        crate::forms::json_of(program.extra("type").expect("a type")),
        Ok(json!("array"))
    );
}

#[test]
fn the_command_generator_answers_with_what_the_program_prints() {
    let said = run(json!({"command": say("name = made")})).expect("printed");
    assert_eq!(said.trim(), "name = made");
}

#[test]
fn the_command_generator_reads_a_file_the_program_names_from_its_folder() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-source-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("out.toml"), "name = \"from a file\"\n").expect("file");
    let folder = dir.to_string_lossy().into_owned();
    let said = run(json!({"command": say("ignored"), "cwd": folder, "file": "out.toml"}))
        .expect("read the file");
    assert_eq!(said.trim(), "name = \"from a file\"");
    let _ = std::fs::remove_file(dir.join("out.toml"));
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn a_program_that_fails_is_reported_with_the_end_of_what_it_said() {
    let why = run(json!({"command": fail("it broke here")})).expect_err("failed");
    assert!(why.contains("it broke here"), "{why}");
    assert!(why.contains("ended with"), "{why}");
}

#[test]
fn a_program_that_is_missing_or_names_no_command_or_runs_too_long_is_reported() {
    let missing = run(json!({"command": ["canoa-no-such-program-anywhere"]})).expect_err("none");
    assert!(missing.contains("could not start"), "{missing}");
    assert!(
        run(json!({}))
            .expect_err("no command")
            .contains("program, then its arguments")
    );
    assert!(run(json!({"command": []})).is_err());
    assert!(run(json!({"command": say("x"), "timeout": "soon"})).is_err());
    #[cfg(windows)]
    let slow = vec!["ping", "-n", "30", "127.0.0.1"];
    #[cfg(not(windows))]
    let slow = vec!["sleep", "30"];
    let why = run(json!({"command": slow, "timeout": 1})).expect_err("stopped");
    assert!(why.contains("was stopped after 1 s"), "{why}");
}

#[test]
fn a_program_that_prints_what_is_not_text_or_nothing_is_refused_with_its_name() {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-source-binary-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("out.bin"), [0xff_u8, 0xfe]).expect("file");
    let folder = dir.to_string_lossy().into_owned();
    let not_text =
        run(json!({"command": say("x"), "cwd": folder, "file": "out.bin"})).expect_err("binary");
    assert!(not_text.contains("is not text"), "{not_text}");
    std::fs::write(dir.join("out.bin"), "").expect("empty");
    let nothing =
        run(json!({"command": say("x"), "cwd": folder, "file": "out.bin"})).expect_err("empty");
    assert!(nothing.contains("printed no catalog"), "{nothing}");
    let _ = std::fs::remove_file(dir.join("out.bin"));
    let _ = std::fs::remove_dir(&dir);
}

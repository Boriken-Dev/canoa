//! What the loaded libraries contribute: read from stand-in extensions, as an extension of canoa.cfg would offer them.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use super::*;
use canoa::config_store::value_of;
use canoa::contribution::{Contribution, ContributionInfo};
use canoa::panel_tab::{PanelTab, RenderRequest, Shows, SurfaceAction, TabInfo, TailRequest};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use serde_json::json;

macro_rules! extension {
    ($name:ident, $id:literal, $title:literal, $make:expr) => {
        #[derive(Default, Debug, Provider)]
        #[provider(ExtensionContribution, id = $id, crate = ::coqui_acp_api::guatiao)]
        struct $name;

        impl ExtensionContribution for $name {
            fn describe(&self) -> Result<ContributionInfo, ProviderError> {
                Ok(ContributionInfo::new($id, $title))
            }

            fn contribute(
                &self,
                request: ContributeRequest,
                _reach: &dyn HostReach,
            ) -> Result<Contribution, ProviderError> {
                let make: fn(&ContributeRequest, &mut Contribution) = $make;
                let mut contribution = Contribution::new();
                make(&request, &mut contribution);
                Ok(contribution)
            }
        }
    };
}

/// A tab the services of the stand-ins are.
#[derive(Default, Debug, Provider)]
#[provider(PanelTab, id = "hub_tab", crate = ::coqui_acp_api::guatiao)]
struct HubTab;

impl PanelTab for HubTab {
    fn render(&self, _: RenderRequest, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn act(&self, _: SurfaceAction, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn describe(&self) -> Result<TabInfo, ProviderError> {
        Ok(TabInfo::new("hub", "Hub", Shows::Log))
    }

    fn tail(&self, _request: TailRequest, _reach: &dyn HostReach) -> Result<String, ProviderError> {
        Ok("hub\n".to_owned())
    }
}

#[derive(Default, Debug, Provider)]
#[provider(PanelTab, id = "other_tab", crate = ::coqui_acp_api::guatiao)]
struct OtherTab;

impl PanelTab for OtherTab {
    fn render(&self, _: RenderRequest, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn act(&self, _: SurfaceAction, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn describe(&self) -> Result<TabInfo, ProviderError> {
        Ok(TabInfo::new("other", "Other", Shows::Log))
    }

    fn tail(&self, _request: TailRequest, _reach: &dyn HostReach) -> Result<String, ProviderError> {
        Ok("other\n".to_owned())
    }
}

extension!(Alpha, "alpha", "Alpha", |request, c| {
    c.env.push(EnvOp::new(
        "ALPHA_VAR",
        EnvAction::Set,
        Some("from-alpha".into()),
    ));
    c.env.push(EnvOp::new(
        "ALPHA_LIST",
        EnvAction::Prepend,
        Some("/alpha".into()),
    ));
    let mut everywhere = EnvOp::new("ALPHA_EVERYWHERE", EnvAction::Set, Some("alpha".into()));
    everywhere.places = vec!["*".into()];
    c.env.push(everywhere);
    let mut agents_only = EnvOp::new("ALPHA_AGENT", EnvAction::Set, Some("agent".into()));
    agents_only.scope = vec!["agents".into()];
    c.env.push(agents_only);
    c.defaults = value_of(&json!({"host": {"max_message_bytes": 4096}, "sessions": {"keep": 11}}));
    c.enforced = value_of(&json!({"host": {"store": {"verify_copies": true}}}));
    c.shared = value_of(&json!({"endpoint": "127.0.0.1:9", "mine": request_flag(request)}));
    let mut service = ServiceDecl::new("hub", "panel_tab", "hub_tab");
    service.title = Some("The hub".into());
    c.services.push(service);
    // A declaration whose provider the library does not have is left out, not fatal.
    c.services
        .push(ServiceDecl::new("ghost", "panel_tab", "no_such_provider"));
});

fn request_flag(request: &ContributeRequest) -> bool {
    canoa::config_store::json_of(&request.settings)
        .is_some_and(|own| own.get("flag") == Some(&json!(true)))
}

extension!(Beta, "beta", "Beta", |_, c| {
    c.env.push(EnvOp::new(
        "ALPHA_LIST",
        EnvAction::Prepend,
        Some("/beta".into()),
    ));
    let mut claude = EnvOp::new("BETA_CLAUDE", EnvAction::Set, Some("1".into()));
    claude.scope = vec!["harness:claude-code".into()];
    c.env.push(claude);
    c.defaults = value_of(&json!({"sessions": {"keep": 22}}));
    c.enforced = value_of(&json!({"host": {"store": {"verify_copies": false}}}));
    c.services
        .push(ServiceDecl::new("hub", "panel_tab", "other_tab"));
});

// Says what it may not (what decides which libraries load) and a table the host would refuse.
extension!(Gamma, "gamma", "Gamma", |_, c| {
    c.defaults = value_of(&json!({
        "host": {"extensions": {"x": {"library": "x.dll"}}, "providers": {}, "disabled": {"notifier": ["n"]}, "max_message_bytes": 1000},
    }));
    c.enforced = value_of(&json!({"host": {"web": {"no_such_key": 1}}}));
    c.env.push(EnvOp::new("GAMMA", EnvAction::Set, None));
});

mod library_a {
    use super::{Alpha, HubTab};
    coqui_acp_api::guatiao::local_providers!(
        id = "ext-alpha",
        version = "1.0.0",
        providers = [Alpha, HubTab]
    );
}
mod library_b {
    use super::{Beta, OtherTab};
    coqui_acp_api::guatiao::local_providers!(
        id = "ext-beta",
        version = "1.0.0",
        providers = [Beta, OtherTab]
    );
}
mod library_c {
    use super::Gamma;
    coqui_acp_api::guatiao::local_providers!(
        id = "ext-gamma",
        version = "1.0.0",
        providers = [Gamma]
    );
}

fn registries() -> Vec<(String, Arc<Registry>)> {
    let mut one = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    assert!(
        one.register_local("ext-alpha", library_a::library)
            .expect("registers")
            .loaded()
            .is_some()
    );
    let mut two = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    assert!(
        two.register_local("ext-beta", library_b::library)
            .expect("registers")
            .loaded()
            .is_some()
    );
    let mut three = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    assert!(
        three
            .register_local("ext-gamma", library_c::library)
            .expect("registers")
            .loaded()
            .is_some()
    );
    vec![
        ("alpha".to_owned(), Arc::new(one)),
        ("beta".to_owned(), Arc::new(two)),
        ("gamma".to_owned(), Arc::new(three)),
    ]
}

pub(crate) fn collected(
    settings: &IndexMap<String, Json>,
    choice: &IndexMap<String, String>,
) -> Collected {
    Collected::collect(
        &registries(),
        &crate::disabled::Disabled::default(),
        settings,
        choice,
    )
}

#[test]
fn a_secret_is_text_until_a_process_starts_and_then_the_store_says_what_it_is() {
    let by_id = marked(EnvOp::from_secret("A", EnvAction::Set, "pw"));
    assert_eq!(by_id.value.as_deref(), Some("{secret:pw}"));
    assert!(by_id.secret.is_none() && by_id.template.is_none());
    let templated = marked(EnvOp::from_template(
        "A",
        EnvAction::Set,
        "u:{secret:pw}@h:{port}",
    ));
    assert_eq!(templated.value.as_deref(), Some("u:{secret:pw}@h:{port}"));
    assert!(names_a_secret("u:{secret:pw}") && !names_a_secret("{plain} {port}"));

    let book = crate::stored_secrets::Memory::of(&[("pw", "s3cret")]);
    let _named = crate::stored_secrets::naming(book);
    assert_eq!(
        start_value("x", "A", "u:{secret:pw}@h").as_deref(),
        Some("u:s3cret@h")
    );
    assert_eq!(
        start_value("x", "A", "{\"json\": 1} {port}").as_deref(),
        Some("{\"json\": 1} {port}"),
        "braces that name no secret are the value's own"
    );
    assert_eq!(
        start_value("x", "A", "{secret:none}"),
        None,
        "a variable whose secret the store lacks is left out"
    );
}

#[test]
fn a_digest_moves_when_a_published_layer_comes_and_goes() {
    let got = collected(&IndexMap::new(), &IndexMap::new());
    let before = got.digest();
    let published = Published {
        extension: "alpha".to_owned(),
        title: "Alpha".to_owned(),
        daemon: "d".to_owned(),
        env: vec![EnvOp::new("P", EnvAction::Set, Some("1".into()))],
        defaults: json!({"ext": {"alpha": {"endpoint": "127.0.0.1:1"}}}),
        enforced: json!({}),
    };
    got.publish("alpha/d", Some(published));
    assert_ne!(got.digest(), before);
    let ids: Vec<String> = got
        .layers(LayerRole::Defaults)
        .into_iter()
        .map(|layer| layer.id)
        .collect();
    assert_eq!(ids.last().map(String::as_str), Some("ext-defaults:alpha.d"));
    assert!(
        got.env_groups()
            .iter()
            .any(|(extension, ops)| extension == "alpha" && ops.iter().any(|op| op.name == "P"))
    );
    got.publish("alpha/d", None);
    assert_eq!(got.digest(), before);
}

#[test]
fn each_extension_gives_a_defaults_and_an_enforced_layer_with_its_shared_values_under_its_id() {
    let mut settings = IndexMap::new();
    settings.insert("alpha".to_owned(), json!({"flag": true}));
    let got = collected(&settings, &IndexMap::new());
    let below = got.layers(LayerRole::Defaults);
    let ids: Vec<&str> = below.iter().map(|layer| layer.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "ext-defaults:alpha",
            "ext-defaults:beta",
            "ext-defaults:gamma"
        ]
    );
    assert_eq!(below[0].label, "defaults of Alpha");
    assert_eq!(below[0].extension, "alpha");
    assert_eq!(below[0].document["ext"]["alpha"]["endpoint"], "127.0.0.1:9");
    assert_eq!(
        below[0].document["ext"]["alpha"]["mine"], true,
        "the person's own [ext.alpha] reaches the contribution"
    );
    let above = got.layers(LayerRole::Enforced);
    let ids: Vec<&str> = above.iter().map(|layer| layer.id.as_str()).collect();
    assert_eq!(
        ids,
        ["ext-enforced:alpha", "ext-enforced:beta"],
        "gamma's enforced table is one the host refuses, so it is left out and the rest stay"
    );
    assert_eq!(above[0].label, "set by Alpha");
}

#[test]
fn what_decides_which_libraries_load_is_never_taken_from_a_contribution() {
    let got = collected(&IndexMap::new(), &IndexMap::new());
    let gamma = &got.layers(LayerRole::Defaults)[2];
    assert_eq!(gamma.document, json!({"host": {"max_message_bytes": 1000}}));
}

#[test]
fn an_operation_without_its_value_is_left_out_and_the_others_stay() {
    let got = collected(&IndexMap::new(), &IndexMap::new());
    let names: Vec<String> = got
        .env_groups()
        .into_iter()
        .flat_map(|(_, ops)| ops.into_iter().map(|op| op.name))
        .collect();
    assert!(
        names.contains(&"ALPHA_VAR".to_owned()) && !names.contains(&"GAMMA".to_owned()),
        "{names:?}"
    );
}

#[test]
fn two_services_of_one_name_use_the_first_and_the_persons_word_chooses_the_other() {
    let got = collected(&IndexMap::new(), &IndexMap::new());
    let offers = got.services();
    assert_eq!(
        offers.len(),
        1,
        "a declaration whose provider is missing is dropped: {offers:?}"
    );
    assert_eq!(offers[0].extension, "alpha");
    assert_eq!(offers[0].provider, "hub_tab");
    assert_eq!(offers[0].title.as_deref(), Some("The hub"));
    assert!(got.service_offer("ghost").is_none());

    let mut choice = IndexMap::new();
    choice.insert("hub".to_owned(), "other_tab".to_owned());
    let chosen = collected(&IndexMap::new(), &choice);
    assert_eq!(chosen.service_offer("hub").expect("hub").extension, "beta");
}

#[test]
fn a_service_is_made_once_and_is_the_provider_as_its_kind() {
    let got = collected(&IndexMap::new(), &IndexMap::new());
    let tab = got.service::<dyn PanelTab>("hub").expect("a panel tab");
    assert_eq!(tab.describe().expect("describe").id, "hub");
    let again = got.service::<dyn PanelTab>("hub").expect("again");
    assert!(Arc::ptr_eq(&tab, &again), "one instance for the host");
    assert!(got.service::<dyn PanelTab>("nothing").is_err());
    assert!(
        got.service::<dyn ExtensionContribution>("hub").is_err(),
        "a service is a provider of the kind it declares and no other"
    );
}

#[test]
fn a_provider_that_the_person_turned_off_contributes_nothing() {
    let mut off = std::collections::BTreeMap::new();
    off.insert(
        "extension_contribution".to_owned(),
        vec!["alpha".to_owned()],
    );
    let got = Collected::collect(
        &registries(),
        &crate::disabled::Disabled::new(off),
        &IndexMap::new(),
        &IndexMap::new(),
    );
    assert!(
        got.layers(LayerRole::Defaults)
            .iter()
            .all(|layer| layer.extension != "alpha")
    );
    assert!(
        got.service_offer("hub")
            .is_some_and(|offer| offer.extension == "beta")
    );
}

#[test]
fn the_digest_moves_with_what_is_contributed() {
    let one = collected(&IndexMap::new(), &IndexMap::new());
    let same = collected(&IndexMap::new(), &IndexMap::new());
    assert_eq!(one.digest(), same.digest());
    let mut settings = IndexMap::new();
    settings.insert("alpha".to_owned(), json!({"flag": true}));
    assert_ne!(
        one.digest(),
        collected(&settings, &IndexMap::new()).digest()
    );
    assert_eq!(Collected::none().digest(), "");
}

#[test]
fn a_variable_an_extension_gives_is_a_layer_below_the_built_in_one_and_the_persons_own_stands_above_it()
 {
    let got = collected(&IndexMap::new(), &IndexMap::new());
    let mut layers = got.profile_layers(Some("claude-code"));
    let names: Vec<String> = layers.iter().map(|layer| layer.id.to_string()).collect();
    assert_eq!(names, ["extension:alpha", "extension:beta"], "{names:?}");
    // `ALPHA_AGENT` is for agent sessions, which this is; `ALPHA_LIST` is made by both, the second in front of the first.
    layers.push(Layer::new(
        LayerId::new(LayerKind::BuiltIn, ""),
        None,
        Profile::default(),
    ));
    let mut own = Profile::default();
    own.env.insert(
        "ALPHA_VAR".to_owned(),
        Change::Set(EnvValue::Value("mine".to_owned())),
    );
    layers.push(Layer::new(LayerId::new(LayerKind::User, ""), None, own));
    let effective = crate::profile::merge(&layers);
    let var = |name: &str| {
        effective
            .env
            .get(name)
            .map(|each| (each.layer.to_string(), each.value.clone()))
    };
    assert_eq!(
        var("ALPHA_AGENT"),
        Some((
            "extension:alpha".to_owned(),
            EnvValue::Value("agent".to_owned())
        ))
    );
    assert_eq!(
        var("ALPHA_VAR"),
        Some(("user".to_owned(), EnvValue::Value("mine".to_owned())))
    );
    let list = var("ALPHA_LIST").expect("the list");
    assert_eq!(list.0, "extension:beta");
    let EnvValue::Value(text) = list.1 else {
        panic!("a value")
    };
    let sep = if cfg!(windows) { ';' } else { ':' };
    let mut at = text.split(sep);
    assert_eq!(
        (at.next(), at.next()),
        (Some("/beta"), Some("/alpha")),
        "{text}"
    );
    // A variable for one harness is told to that harness's sessions only.
    assert!(var("BETA_CLAUDE").is_some());
    let other: Vec<Layer> = got.profile_layers(Some("codex"));
    assert!(
        other
            .iter()
            .all(|layer| !layer.profile.env.contains_key("BETA_CLAUDE"))
    );
    assert!(
        got.profile_layers(None)
            .iter()
            .all(|layer| !layer.profile.env.contains_key("BETA_CLAUDE"))
    );
}

#[test]
fn the_persons_host_env_is_read_in_the_forms_a_profile_takes() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-hostenv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    let file = dir.join("secret.txt");
    std::fs::write(&file, "from a file\n").expect("write");
    let mut table = IndexMap::new();
    let mut put = |name: &str, each: HostEnv| {
        table.insert(name.to_owned(), each);
    };
    put(
        "A",
        HostEnv {
            value: Some("one".into()),
            ..HostEnv::default()
        },
    );
    put(
        "B",
        HostEnv {
            from_file: Some(file.display().to_string()),
            ..HostEnv::default()
        },
    );
    put(
        "C",
        HostEnv {
            remove: true,
            ..HostEnv::default()
        },
    );
    put(
        "D",
        HostEnv {
            from_env: Some("CANOA_SURELY_NOT_SET_VARIABLE".into()),
            ..HostEnv::default()
        },
    );
    put(
        "E",
        HostEnv {
            prepend: Some("/p".into()),
            append: Some("/q".into()),
            ..HostEnv::default()
        },
    );
    let ops = host_env_ops(&table);
    let shown: Vec<(String, EnvAction, Option<String>)> = ops
        .into_iter()
        .map(|op| (op.name, op.action, op.value))
        .collect();
    assert_eq!(
        shown,
        [
            ("A".to_owned(), EnvAction::Set, Some("one".to_owned())),
            (
                "B".to_owned(),
                EnvAction::Set,
                Some("from a file".to_owned())
            ),
            ("C".to_owned(), EnvAction::Remove, None),
            ("E".to_owned(), EnvAction::Prepend, Some("/p".to_owned())),
            ("E".to_owned(), EnvAction::Append, Some("/q".to_owned())),
        ],
        "a variable of the host's that is not set leaves its name alone"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_provider_asks_the_reach_for_the_services_and_for_what_the_configuration_holds() {
    use canoa::reach::HostReach as _;
    let _named = naming(Arc::new(collected(&IndexMap::new(), &IndexMap::new())));
    let reach = crate::reach::host();
    let offers = reach.services().expect("services");
    assert_eq!(offers.len(), 1);
    assert_eq!(
        (
            offers[0].name.as_str(),
            offers[0].kind.as_str(),
            offers[0].provider.as_str(),
            offers[0].extension.as_str()
        ),
        ("hub", "panel_tab", "hub_tab", "alpha")
    );
    assert_eq!(reach.service("hub").expect("hub"), offers[0]);
    let missing = reach.service("nothing").expect_err("no such service");
    assert!(missing.to_string().starts_with("not_found"), "{missing}");

    let shared = reach.config("ext.alpha.endpoint").expect("shared");
    assert_eq!(shared.json.as_deref(), Some("\"127.0.0.1:9\""));
    assert_eq!(shared.layer.as_deref(), Some("ext-defaults:alpha"));
    let fixed = reach.config("host.store.verify_copies").expect("enforced");
    assert_eq!(fixed.json.as_deref(), Some("false"));
    assert_eq!(fixed.layer.as_deref(), Some("ext-enforced:beta"));
    assert_eq!(
        reach.config("nowhere.at.all").expect("none"),
        canoa::reach::ConfigHeld::none()
    );
    assert!(reach.config("").is_err());
}

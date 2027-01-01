use coqui_acp_api::guatiao::schema::{SchemaRef, validate_map};
use coqui_acp_api::guatiao::{Alloc, Schema as _, ToValue as _, TryAsRef};

use super::Settings;
use crate::portal::tests::settings_of;

fn text_of<'a>(map: &'a coqui_acp_api::guatiao::Map, key: &str) -> Option<&'a str> {
    TryAsRef::<str>::try_as_ref(map.get(key)?)
}

#[test]
fn a_table_of_canoa_cfg_is_read_as_the_file_was() {
    let settings = settings_of(
        "idle_seconds = 5\n[[authenticators]]\nprovider = \"coqui_access_system\"\n[authenticators.config]\nbind_password_env = \"LDAP_PASSWORD\"\n",
    )
    .unwrap();
    assert_eq!(settings.idle.as_secs(), 5);
    assert_eq!(settings.authenticators.len(), 1);
    assert_eq!(
        text_of(&settings.authenticators[0].config, "bind_password_env"),
        Some("LDAP_PASSWORD")
    );
}

#[test]
fn a_secret_written_out_in_a_providers_config_is_refused_and_a_variable_is_not() {
    for text in [
        "[[authenticators]]\nprovider = \"p\"\n[authenticators.config]\nbind_password = \"hunter2\"\n",
        "[[authenticators]]\nprovider = \"p\"\n[authenticators.config.ldap]\napi_token = \"abc\"\n",
        "[sign_in_policy.config]\nsecret = \"x\"\n",
    ] {
        let refused = settings_of(text).expect_err(text);
        assert!(refused.contains("environment variable"), "{refused}");
        assert!(
            !refused.contains("hunter2"),
            "a value is never printed: {refused}"
        );
    }
    let fine = "[[authenticators]]\nprovider = \"p\"\n[authenticators.config]\nbind_password_env = \"X\"\nkey_file = \"/etc/k\"\nhost = \"ldap\"\n";
    settings_of(fine).unwrap();
}

#[test]
fn the_root_helper_and_the_portal_must_say_the_same_min_uid_and_groups() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-helper-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let helper = dir.join("canoa-instance");
    std::fs::write(
        &helper,
        "#!/bin/sh\nMIN_UID=1000\nPREFIX=canoa\nALLOWED_GROUPS=\"b a\"\n",
    )
    .unwrap();
    let named = |path: &std::path::Path| {
        let mut instances = super::InstanceSettings::default();
        instances
            .settings
            .set("systemctl", path.to_string_lossy().into_owned());
        instances
    };
    let mut settings = Settings {
        instances: named(&helper),
        min_uid: 1000,
        groups: vec!["a".to_owned(), "b".to_owned()],
        ..Settings::default()
    };
    settings.check_helper().unwrap();
    settings.min_uid = 500;
    assert!(settings.check_helper().unwrap_err().starts_with("min_uid"));
    settings.min_uid = 1000;
    settings.groups = vec!["a".to_owned()];
    assert!(settings.check_helper().unwrap_err().starts_with("groups"));
    settings.instances = named(&dir.join("systemctl"));
    settings.check_helper().unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_empty_file_is_the_defaults() {
    assert_eq!(settings_of("").unwrap(), Settings::default());
}

#[test]
fn what_the_file_says_replaces_the_default_and_the_rest_stays() {
    let settings = settings_of(
        "idle_seconds = 5\nhosts = [\"Canoa.Example\"]\nlisten = \"127.0.0.1:0\"\nmax_hosts = 3",
    )
    .unwrap();
    assert_eq!(settings.idle.as_secs(), 5);
    assert_eq!(settings.hosts, ["canoa.example"]);
    assert_eq!(settings.max_hosts, 3);
    assert_eq!(settings.max_failures_per_pair, 3);
    assert!(settings.socket.is_some());
}

#[test]
fn the_instance_controller_is_the_systems_unless_the_file_names_another_and_keeps_its_own_settings()
{
    let defaults = Settings::default().instances;
    assert_eq!(defaults.controller, "system");
    assert!(defaults.library.is_none() && defaults.settings.is_empty());
    let settings = settings_of(
        "[instances]\ncontroller = \"other\"\nlibrary = \"/opt/other.so\"\n[instances.settings]\nunit = \"canoa@{user}.service\"\nelevate = [\"sudo\", \"-n\"]",
    )
    .unwrap();
    assert_eq!(settings.instances.controller, "other");
    assert_eq!(
        settings.instances.library.as_deref(),
        Some(std::path::Path::new("/opt/other.so"))
    );
    assert_eq!(
        text_of(&settings.instances.settings, "unit"),
        Some("canoa@{user}.service")
    );
}

#[test]
fn a_channel_is_pinged_every_twenty_seconds_unless_the_file_says_otherwise() {
    assert_eq!(Settings::default().ping.as_secs(), 20);
    assert_eq!(settings_of("ping_seconds = 5").unwrap().ping.as_secs(), 5);
    assert!(settings_of("ping_seconds = 0").unwrap().ping.is_zero());
}

#[test]
fn the_second_step_and_matcher_settings_read_and_default() {
    let defaults = Settings::default();
    assert_eq!(
        (
            defaults.pending.as_secs(),
            defaults.max_pending_tries,
            defaults.max_factor_failures_per_person,
            defaults.matcher.is_none()
        ),
        (300, 5, 5, true)
    );
    let settings = settings_of(
        "pending_seconds = 60\nmax_pending_tries = 2\nmax_factor_failures_per_person = 3\nmatcher = [{ by = \"name\", template = \"{san.upn|local}\", domain = \"corp.example\" }]",
    )
    .unwrap();
    assert_eq!(
        (
            settings.pending.as_secs(),
            settings.max_pending_tries,
            settings.max_factor_failures_per_person
        ),
        (60, 2, 3)
    );
    let rules = settings.matcher.unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].domain.as_deref(), Some("corp.example"));
}

#[test]
fn the_authenticators_default_to_the_system_and_read_in_order_with_their_configuration() {
    assert_eq!(
        Settings::default()
            .authenticators
            .iter()
            .map(|entry| entry.provider.as_str())
            .collect::<Vec<_>>(),
        ["coqui_access_system"]
    );
    let settings = settings_of(
        r#"authenticators = [
            { provider = "coqui_access_mtls", library = "/opt/canoa/libmtls.so", config = { trust = "ca", ca_file = "x-client-cert" } },
            { provider = "coqui_access_system" },
        ]"#,
    )
    .unwrap();
    let ids: Vec<_> = settings
        .authenticators
        .iter()
        .map(|e| e.provider.as_str())
        .collect();
    assert_eq!(ids, ["coqui_access_mtls", "coqui_access_system"]);
    assert_eq!(
        text_of(&settings.authenticators[0].config, "ca_file"),
        Some("x-client-cert")
    );
    // A configuration's values are for the provider; the log and a panic never carry them.
    let shown = format!("{:?}", settings.authenticators[0]);
    assert!(shown.contains("ca_file") && !shown.contains("x-client-cert"));
}

#[test]
fn a_listen_beyond_loopback_an_unknown_key_and_a_zero_limit_are_refused() {
    for text in [
        "listen = \"0.0.0.0:7890\"",
        "pasword = 1",
        "max_sessions = 0",
        "max_passkey_ceremonies = 0",
        "max_hosts = 0",
        "max_failures_per_pair = 0",
        "[instances]\ncontroller = \"\"",
        "[instances]\nlibrary = \"relative.so\"",
        "[instances]\nunit = \"canoa.service\"",
        "unit = \"canoa@{user}.service\"",
        "socket_dir = \"/run/canoa\"",
        "systemctl = \"systemctl\"",
        "elevate = []",
        "pam_service = \"../x\"",
        "account_check = \"on\"",
        "idle_seconds = 0",
        "matcher_directory = \"x\"",
        "pending_seconds = 0",
        "max_pending_tries = 0",
        "max_factor_failures_per_person = 0",
        "matcher = [{ by = \"name\" }]",
        "matcher = [{ by = \"name\", template = \"{san.upn}\", extra = 1 }]",
        "min_uid = 0",
        "authenticators = []",
        "authenticators = [{ provider = \"\" }]",
        "authenticators = [{ provider = \"x\", library = \"x.so\" }]",
        "authenticators = [{ provider = \"x\", extra = 1 }]",
        "socket = \"relative.sock\"",
    ] {
        assert!(settings_of(text).is_err(), "{text}");
    }
}

/// A table that sets a key of every shape the portal reads.
const EVERYTHING: &str = r#"
socket = "/run/canoa/portal.sock"
socket_group = "proxy"
listen = "127.0.0.1:7890"
site = "/srv/site"
brand = "/srv/brand.json"
base_path = "/canoa/"
adjust_contrast = false
pam_service = "canoa"
account_check = "off"
min_uid = 2000
groups = ["people"]
certificate_header = "X-Client-Cert"
libraries_any_owner = true
enrol_seconds = 61
pending_seconds = 62
max_pending_tries = 3
max_factor_failures_per_person = 4
max_factor_failures_per_day = 21
factor_day_seconds = 3600
hosts = ["canoa.example"]
trusted_proxies = ["10.0.0.1", "::1"]
client_address_header = "x-real-ip"
session_seconds = 3600
idle_seconds = 600
start_seconds = 30
pair_seconds = 9
max_failures_per_pair = 2
max_failures_per_address = 11
slow_after_user_failures = 5
slow_seconds = 3
failure_window_seconds = 900
failure_floor_seconds = 1
max_connections = 100
max_sign_ins = 4
max_sessions = 200
max_passkey_ceremonies = 300
max_sessions_per_user = 2
max_hosts = 8
max_relays_per_user = 4
max_message_bytes = 1048576
ping_seconds = 15
request_seconds = 5
keep_alive_seconds = 20
max_requests = 500
office = true
office_frames = ["https://addin.example"]
office_handoff_seconds = 30
matcher = [{ by = "name", template = "{san.upn|local}", domain = "corp.example" }]

[instances]
controller = "docker"
library = "/opt/docker.so"
map = "when_possible"
rights = "sudo"
storage = "instance"
storage_bytes = 1048576
cpu_millis = 1000
memory_bytes = 536870912
pids = 128
[instances.settings]
image = "registry.example/canoa"
[instances.settings.nested]
count = 2
[instances.identity]
source = "generated"
outer_base = 3000000000
map_size = 1000
people = 100

[[authenticators]]
provider = "coqui_access_system"
[[authenticators]]
provider = "coqui_access_mtls"
library = "/opt/mtls.so"
enrol = true
[authenticators.config]
trust = "pinned"
ca_file = "/etc/ca.pem"

[sign_in_policy]
provider = "coqui_signin_rules"
[[sign_in_policy.config.rule]]
allow = [["password"]]
"#;

#[test]
fn the_portal_schema_accepts_what_it_writes() {
    let schema = Settings::schema().expect("the schema");
    let schema = SchemaRef::new(&schema).expect("a schema of an object");
    for settings in [
        Settings::default(),
        settings_of(EVERYTHING).expect("every key"),
    ] {
        let written = settings.to_value_in(Alloc::rust()).expect("written");
        validate_map(schema, &written).expect("the schema accepts what the settings write");
        assert_eq!(
            Settings::from_value(&written).expect("read back"),
            settings,
            "what is written reads back"
        );
    }
}

#[test]
fn every_key_of_the_portal_is_read_and_the_durations_keep_their_names() {
    let settings = settings_of(EVERYTHING).unwrap();
    assert_eq!(
        (
            settings.enrol.as_secs(),
            settings.pending.as_secs(),
            settings.factor_day.as_secs(),
            settings.slow.as_secs(),
            settings.office_handoff.as_secs(),
            settings.max_message,
        ),
        (61, 62, 3600, 3, 30, 1_048_576)
    );
    assert_eq!(settings.certificate_header, "x-client-cert");
    assert_eq!(settings.listen.map(|listen| listen.port()), Some(7890));
    assert_eq!(settings.trusted_proxies.len(), 2);
    assert_eq!(settings.instances.map, super::MapMode::WhenPossible);
    assert_eq!(
        settings.instances.identity.source,
        super::IdSource::Generated
    );
    assert!(settings.authenticators[1].enrol);
    assert_eq!(
        settings
            .sign_in_policy
            .as_ref()
            .map(|entry| entry.provider.as_str()),
        Some("coqui_signin_rules")
    );
}

#[test]
fn a_sign_in_policy_that_names_no_provider_is_the_rules_provider() {
    let settings = settings_of("[sign_in_policy.config]\nrule = []").unwrap();
    assert_eq!(
        settings.sign_in_policy.map(|entry| entry.provider),
        Some(crate::portal::policy::RULES.to_owned())
    );
    let refused = settings_of("[sign_in_policy]\nenrol = true").unwrap_err();
    assert!(refused.contains("sign_in_policy"), "{refused}");
}

#[test]
fn a_key_the_portal_does_not_know_is_refused_without_its_text() {
    let refused = settings_of("sk-ant-oat01-SECRETSECRET = 1").unwrap_err();
    assert!(!refused.contains("SECRETSECRET"), "{refused}");
    let refused = settings_of("[instances.identity]\nsk-ant-oat01-SECRETSECRET = 1").unwrap_err();
    assert!(
        refused.contains("instances.identity") && !refused.contains("SECRETSECRET"),
        "{refused}"
    );
    assert!(!refused.contains("did you mean"), "{refused}");
    let refused = settings_of("idle_seconds = \"sk-ant-oat01-SECRETSECRET\"").unwrap_err();
    assert!(
        refused.contains("idle_seconds") && !refused.contains("SECRETSECRET"),
        "{refused}"
    );
}

#[test]
fn a_key_the_portal_does_not_know_is_told_by_the_closest_one_it_does() {
    let refused = settings_of("idl_seconds = 5").unwrap_err();
    assert!(
        refused.contains("did you mean `idle_seconds`?") && !refused.contains("idl_seconds"),
        "{refused}"
    );
    let refused = settings_of("[instances]\ncontroler = \"system\"").unwrap_err();
    assert!(
        refused.starts_with("instances: ") && refused.contains("did you mean `controller`?"),
        "{refused}"
    );
    let refused = settings_of("zzz = 1").unwrap_err();
    assert!(!refused.contains("did you mean"), "{refused}");
}

#[test]
fn a_secret_is_found_in_a_table_below_a_providers_config() {
    let refused = settings_of(
        "[[authenticators]]\nprovider = \"p\"\n[authenticators.config.ldap.bind]\npassword = \"hunter2\"\n",
    )
    .unwrap_err();
    assert!(
        refused.contains("ldap.bind.password") && !refused.contains("hunter2"),
        "{refused}"
    );
}

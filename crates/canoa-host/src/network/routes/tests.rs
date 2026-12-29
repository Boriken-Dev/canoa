//! The routes of the host over loopback stand-ins: a proxy that wants a login and a TLS server behind it. No test installs the
//! process's network: each makes its own state from a configuration and opens leases in it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::fs;
use std::sync::Arc;

use super::*;
use crate::network::standins::{Ca, ClientAuth, StandInProxy, TlsServer};
use crate::network::tests::{Dir, USER};
use crate::store::tools::{HttpTransport, ToolsLimits, Transport};

/// The name the server answers for.
const NAME: &str = "origin.example.test";

/// The password the stand-in proxy wants: the value of a variable every test process has, so a route can name it as its password's
/// variable without any test setting an environment variable.
fn password() -> String {
    std::env::var("CARGO_PKG_NAME").expect("cargo sets it")
}

fn config(dir: &Dir, text: &str) -> Config {
    Config::from_str_in(text, &dir.0).expect("parses")
}

fn state(dir: &Dir, text: &str) -> State {
    State::of(&config(dir, text))
}

/// A server that answers for [`NAME`], and the proxy that is its only way out: loopback is never sent through a proxy, so the name
/// is one the proxy alone resolves.
struct Behind {
    _origin: TlsServer,
    proxy: StandInProxy,
    dir: Dir,
    ca_file: String,
}

fn behind(name: &str) -> Behind {
    let ca = Ca::new("Test CA");
    let server = ca.issue_server(&[NAME]);
    let origin = TlsServer::start(
        &server,
        &[],
        ClientAuth::Off,
        Arc::new(|_, _| b"hello".to_vec()),
    );
    let proxy = StandInProxy::start(USER, &password(), Some(origin.addr));
    let dir = Dir::new(name);
    let ca_file = dir.0.join("ca.pem");
    fs::write(&ca_file, ca.pem()).expect("writes");
    Behind {
        _origin: origin,
        proxy,
        dir,
        ca_file: ca_file.to_string_lossy().replace('\\', "/"),
    }
}

fn get(network: Arc<Network>) -> Result<String, String> {
    use std::io::Read as _;
    let mut reply = HttpTransport::on(network)
        .get(&format!("https://{NAME}/x"), &ToolsLimits::default())
        .map_err(|error| format!("{error:?}"))?;
    let mut text = String::new();
    reply
        .body
        .read_to_string(&mut text)
        .map_err(|error| error.to_string())?;
    Ok(text)
}

fn corp(world: &Behind) -> String {
    format!(
        "[network.routes.corp]\nprovider = \"manual\"\n\
         settings = {{ all_proxy = \"http://{}\", no_proxy = [], user = \"{USER}\", password_env = \"CARGO_PKG_NAME\", ca_file = \"{}\" }}\n",
        world.proxy.addr, world.ca_file
    )
}

#[test]
fn the_host_carries_every_built_in_route_and_names_them() {
    let ids: Vec<String> = RouteCatalog::built_in()
        .list()
        .into_iter()
        .map(|each| each.id)
        .collect();
    let mut ids = ids;
    ids.sort();
    assert_eq!(ids, ["command", "direct", "manual", "pac", "system"]);
    let dir = Dir::new("names");
    assert_eq!(
        names(&config(&dir, "[network.routes.a]\nprovider = \"manual\"\n")),
        ["system", "direct", "a"]
    );
}

#[test]
fn a_manual_route_sends_a_request_through_its_proxy_with_its_login() {
    let world = behind("manual");
    let state = state(&world.dir, &corp(&world));
    let held = held(&state, "corp", "host").expect("opens");
    assert_eq!(get(Arc::clone(&held.network)), Ok("hello".to_owned()));
    assert_eq!(
        world.proxy.allowed(USER, &password()),
        [format!("{NAME}:443")]
    );
}

#[test]
fn a_manual_route_logs_in_with_a_password_the_hosts_store_holds_and_fails_naming_the_secret_when_it_does_not()
 {
    let world = behind("stored");
    let text = format!(
        "[network.routes.corp]\nprovider = \"manual\"\n\
         settings = {{ all_proxy = \"http://{}\", no_proxy = [], user = \"{USER}\", password_secret = \"corp_proxy_pw\", ca_file = \"{}\" }}\n",
        world.proxy.addr, world.ca_file
    );
    let state = state(&world.dir, &text);
    let lacking = held(&state, "corp", "host")
        .map(|_| ())
        .expect_err("the store holds no such secret");
    assert!(lacking.why.contains("corp_proxy_pw"), "{}", lacking.why);
    assert!(!lacking.why.contains(&password()), "{}", lacking.why);
    let _named = crate::stored_secrets::naming(crate::stored_secrets::Memory::of(&[(
        "corp_proxy_pw",
        &password(),
    )]));
    let held = held(&state, "corp", "host").expect("opens with the password from the store");
    assert_eq!(get(Arc::clone(&held.network)), Ok("hello".to_owned()));
    assert_eq!(
        world.proxy.allowed(USER, &password()),
        [format!("{NAME}:443")]
    );
}

#[test]
fn a_route_names_a_password_variable_or_a_stored_secret_and_not_both() {
    let world = behind("both");
    let text = format!(
        "[network.routes.corp]\nprovider = \"manual\"\n\
         settings = {{ all_proxy = \"http://{}\", user = \"{USER}\", password_env = \"CARGO_PKG_NAME\", password_secret = \"corp_proxy_pw\" }}\n",
        world.proxy.addr
    );
    let state = state(&world.dir, &text);
    let _named = crate::stored_secrets::naming(crate::stored_secrets::Memory::of(&[(
        "corp_proxy_pw",
        &password(),
    )]));
    let both = held(&state, "corp", "host")
        .map(|_| ())
        .expect_err("two passwords");
    assert!(both.why.contains("not both"), "{}", both.why);
}

#[test]
fn the_host_and_an_account_leave_by_their_own_routes() {
    let world = behind("account");
    let text = format!(
        "{}[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"corp\"\n[host.accounts.plain]\nkind = \"k\"\nid = \"id-2\"\n",
        corp(&world)
    );
    let state = state(&world.dir, &text);
    // The host's route is the system's: it has no proxy of its own, so a request of its own would not be sent to this one.
    assert_eq!(state.default, "system");
    let account = network_of_account(&state, "id-1")
        .expect("opens")
        .expect("the account names a route");
    assert_eq!(get(account), Ok("hello".to_owned()));
    assert_eq!(world.proxy.allowed(USER, &password()).len(), 1);
    // An account that names none leaves by the host's route.
    assert!(network_of_account(&state, "id-2").expect("none").is_none());
}

#[test]
fn routes_with_equal_settings_share_a_lease_and_others_do_not() {
    let world = behind("share");
    let text = format!(
        "{}[network.routes.twin]\nprovider = \"manual\"\n\
         settings = {{ all_proxy = \"http://{}\", no_proxy = [], user = \"{USER}\", password_env = \"CARGO_PKG_NAME\", ca_file = \"{}\" }}\n\
         [network.routes.other]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://127.0.0.1:9\" }}\n",
        corp(&world),
        world.proxy.addr,
        world.ca_file
    );
    let state = state(&world.dir, &text);
    let first = held(&state, "corp", "host").expect("opens");
    let again = held(&state, "corp", "account:a").expect("opens");
    let twin = held(&state, "twin", "session:1").expect("opens");
    let other = held(&state, "other", "host").expect("opens");
    assert!(Arc::ptr_eq(&first, &again));
    assert!(Arc::ptr_eq(&first, &twin));
    assert!(!Arc::ptr_eq(&first, &other));
}

#[test]
fn a_route_the_host_lacks_or_a_provider_refuses_fails_in_words() {
    let dir = Dir::new("failures");
    let state = state(
        &dir,
        "[network.routes.empty]\nprovider = \"manual\"\n\
         [network.routes.lost]\nprovider = \"manual\"\nsettings = { all_proxy = \"p:1\", user = \"u\", password_env = \"CANOA_NO_SUCH_VARIABLE_FOR_TESTS\" }\n\
         [network.routes.nothing]\nprovider = \"no-such-provider\"\n",
    );
    let ghost = held(&state, "ghost", "host")
        .map(|_| ())
        .expect_err("no such route");
    assert_eq!(ghost.kind, FailureKind::Settings);
    assert!(ghost.to_string().contains("ghost"));
    let empty = held(&state, "empty", "host")
        .map(|_| ())
        .expect_err("names no proxy");
    assert!(empty.why.contains("name a proxy"), "{}", empty.why);
    let lost = held(&state, "lost", "host")
        .map(|_| ())
        .expect_err("the variable is not set");
    assert!(
        lost.why.contains("CANOA_NO_SUCH_VARIABLE_FOR_TESTS"),
        "{}",
        lost.why
    );
    assert!(!lost.why.contains("password is"), "{}", lost.why);
    let nothing = held(&state, "nothing", "host")
        .map(|_| ())
        .expect_err("no provider");
    assert!(nothing.why.contains("no-such-provider"), "{}", nothing.why);
}

#[test]
fn the_direct_route_goes_straight_and_the_system_route_follows_the_system() {
    let dir = Dir::new("builtins");
    let state = state(&dir, "");
    let direct = held(&state, "direct", "host").expect("opens");
    assert!(direct.network.goes_direct("https://example.test/"));
    assert_eq!(direct.status.description, "with no proxy");
    let system = held(&state, "system", "host").expect("opens");
    assert_eq!(system.status.description, "following the system");
}

#[test]
fn a_pac_script_chooses_the_proxy_of_a_route() {
    let world = behind("pac");
    let script = world.dir.0.join("proxy.pac");
    fs::write(
        &script,
        format!(
            "function FindProxyForURL(url, host) {{ return \"PROXY {}\"; }}\n",
            world.proxy.addr
        ),
    )
    .expect("writes");
    let text = format!(
        "[network.routes.script]\nprovider = \"pac\"\nsettings = {{ location = \"proxy.pac\", no_proxy = [], user = \"{USER}\", password_env = \"CARGO_PKG_NAME\", ca_file = \"{}\" }}\n",
        world.ca_file
    );
    let state = state(&world.dir, &text);
    let held = held(&state, "script", "host").expect("opens");
    assert_eq!(get(Arc::clone(&held.network)), Ok("hello".to_owned()));
    assert!(!world.proxy.allowed(USER, &password()).is_empty());
}

#[test]
fn a_manual_route_judges_its_settings_with_nothing_started() {
    let catalog = RouteCatalog::built_in();
    let dir = Dir::new("judging");
    let config = config(&dir, "");
    let json = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
    assert!(problems_of(&catalog, &config, "manual", &json(r#"{"all_proxy":"p:1"}"#)).is_empty());
    assert!(!problems_of(&catalog, &config, "manual", &json("{}")).is_empty());
    assert!(
        !problems_of(
            &catalog,
            &config,
            "manual",
            &json(r#"{"all_proxy":"p:1","ca_file":"missing.pem"}"#)
        )
        .is_empty()
    );
    assert!(
        !problems_of(
            &catalog,
            &config,
            "manual",
            &json(r#"{"all_proxy":"p:1","other":1}"#)
        )
        .is_empty()
    );
    assert!(!problems_of(&catalog, &config, "pac", &json("{}")).is_empty());
    assert!(!problems_of(&catalog, &config, "command", &json("{}")).is_empty());
}

/// The program a `command` route starts is this test binary, told by its last argument where to listen (the stand-in of the session
/// tests, which returns at once when run by a person).
fn stand_in_command() -> serde_json::Value {
    let exe = std::env::current_exe().expect("this program");
    serde_json::json!({"command": [
        exe.to_string_lossy(),
        "--exact",
        "network::session::tests::stand_in_proxy_program",
        "{listen}"
    ]})
}

#[test]
fn a_command_route_starts_its_program_where_it_is_told_to_listen_and_stops_it_with_its_lease() {
    use std::net::{SocketAddr, TcpStream};
    use std::time::{Duration, Instant};

    use canoa::network_route::OpenRequest;

    let catalog = RouteCatalog::built_in();
    let route = catalog
        .instance("command", &stand_in_command())
        .expect("a route");
    assert_eq!(
        route.describe().expect("described").sharing,
        canoa::network_route::Sharing::PerSession,
        "a program is a session's own unless the route says it is shared"
    );
    let lease = route
        .open(OpenRequest::new("session:1"))
        .expect("starts and listens");
    let listen = lease
        .status()
        .expect("a status")
        .address
        .expect("where it listens");
    let target: SocketAddr = listen.parse().expect("the address it was told");
    assert!(TcpStream::connect_timeout(&target, Duration::from_secs(2)).is_ok());
    // The host's own requests for what holds it leave through the program too.
    let reach = lease.reach().expect("a reach");
    let network = Network::from_reach(&reach).expect("a network");
    let chosen = network
        .resolver()
        .lookup("https://api.example.test/")
        .expect("a route");
    assert!(format!("{chosen:?}").contains(&listen), "{chosen:?}");
    drop(lease);
    let started = Instant::now();
    while TcpStream::connect_timeout(&target, Duration::from_millis(200)).is_ok() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the program still listens after its lease ended"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_command_route_that_cannot_start_or_names_no_program_says_so() {
    use canoa::network_route::OpenRequest;

    let catalog = RouteCatalog::built_in();
    let missing = catalog
        .instance(
            "command",
            &serde_json::json!({"command": ["/no/such/program"]}),
        )
        .expect("a route");
    let Err(error) = missing.open(OpenRequest::new("host")) else {
        panic!("a program that does not exist was started");
    };
    assert!(
        error.message().contains("could not start"),
        "{}",
        error.message()
    );
    let none = catalog
        .instance("command", &serde_json::json!({}))
        .expect("a route");
    assert!(
        !none
            .check(OpenRequest::new("host"))
            .expect("judged")
            .problems
            .is_empty()
    );
    assert!(none.open(OpenRequest::new("host")).is_err());
}

/// A canoa.cfg with the route `name` made by the `command` provider over [`stand_in_command`], shared by sessions or each its own.
fn program_route(name: &str, shared: bool) -> String {
    let words = stand_in_command()["command"].to_string();
    format!(
        "[network.routes.{name}]\nprovider = \"command\"\nsettings = {{ command = {words}, shared = {shared}, start_seconds = {START} }}\n"
    )
}

/// How long these tests give a program to start: a limit a slow machine never reaches, since its passing is not what is tested.
const START: u64 = 600;

/// `[network]` with that same limit on how long a route may take to open, and `more` lines of the table.
fn network(more: &str) -> String {
    format!("[network]\nopen_seconds = {START}\n{more}")
}

fn listens(address: &str) -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let target: SocketAddr = address.parse().expect("an address");
    TcpStream::connect_timeout(&target, Duration::from_millis(300)).is_ok()
}

/// Waits for the program at `address` to accept a connection, or fails: one short connect can miss a program that
/// listens on a loaded machine, and a program that has stopped never answers within the wait.
fn listening(address: &str) -> bool {
    let started = std::time::Instant::now();
    while !listens(address) {
        if started.elapsed() > std::time::Duration::from_secs(120) {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    true
}

/// Waits for the program at `address` to stop listening, or fails.
fn ends(address: &str) {
    let started = std::time::Instant::now();
    while listens(address) {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(120),
            "the program still listens after its lease ended"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn address_of(held: &Held) -> String {
    held.status.address.clone().expect("where it listens")
}

#[test]
fn a_shared_route_is_one_program_for_every_session_and_ends_with_the_last() {
    let dir = Dir::new("pooled");
    let state = state(&dir, &[network(""), program_route("pool", true)].concat());
    let first = resolve_in(&state, "pool", "session:1").expect("opens");
    let second = resolve_in(&state, "pool", "session:2").expect("opens");
    assert!(Arc::ptr_eq(&first.network, &second.network));
    assert!(!first.per_session && !second.per_session);
    let address = address_of(&held(&state, "pool", "session:3").expect("found"));
    assert!(listening(&address));
    drop(first);
    assert!(listening(&address), "a session still uses it");
    drop(second);
    ends(&address);
}

#[test]
fn a_per_session_route_starts_a_program_for_each_session_and_ends_it_with_that_session() {
    let dir = Dir::new("own");
    let state = state(&dir, &[network(""), program_route("own", false)].concat());
    let first = resolve_in(&state, "own", "session:1").expect("opens");
    let second = resolve_in(&state, "own", "session:2").expect("opens");
    assert!(first.per_session && second.per_session);
    assert!(!Arc::ptr_eq(&first.network, &second.network));
    let one = address_of(&held(&state, "own", "session:1").expect("its own"));
    let two = address_of(&held(&state, "own", "session:2").expect("its own"));
    assert_ne!(one, two);
    assert!(listening(&one) && listening(&two));
    drop(first);
    ends(&one);
    assert!(listening(&two), "the other session's program is its own");
    drop(second);
    ends(&two);
}

/// Whether the pool keeps the lease of the program at `address` with no session holding it.
fn kept(address: &str) -> bool {
    super::KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|each| each.status.address.as_deref() == Some(address))
}

#[test]
fn a_shared_lease_is_kept_for_the_idle_time_after_its_last_session() {
    let dir = Dir::new("idle");
    // Settings no other test has, so that this test's lease is nobody else's to hold.
    let route = program_route("pool", true)
        .replace("shared = true", "shared = true, no_proxy = [\"idle.test\"]");
    let shared = |idle: u64| {
        let table = network(&format!("idle_seconds = {idle}\n"));
        state(&dir, &[table.as_str(), route.as_str()].concat())
    };

    // An idle time no run of this test reaches, so that what is kept is not a matter of how fast the machine is.
    let long = shared(3600);
    let session = resolve_in(&long, "pool", "session:1").expect("opens");
    let address = address_of(&held(&long, "pool", "session:1").expect("found"));
    drop(session);
    assert!(kept(&address), "kept for the next session");
    assert!(listening(&address), "and its program still runs");
    let next = resolve_in(&long, "pool", "session:2").expect("the same lease");
    assert_eq!(
        address_of(&held(&long, "pool", "session:2").expect("found")),
        address
    );
    drop(next);
    super::KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|each| each.status.address.as_deref() != Some(address.as_str()));
    ends(&address);

    // And once the idle time has passed it is let go with no one asking.
    let brief = shared(1);
    let session = resolve_in(&brief, "pool", "session:3").expect("opens");
    let address = address_of(&held(&brief, "pool", "session:3").expect("found"));
    drop(session);
    ends(&address);
    assert!(!kept(&address));
}

#[test]
fn sessions_whose_profiles_name_the_same_route_share_a_proxy_and_a_per_session_route_is_theirs_alone()
 {
    use canoa::profile_item::{RouteEffect, RouteRule};

    use crate::network::session::{Services, start_with};

    let proxy_of = |session: &crate::network::session::SessionNetwork| {
        session
            .variables
            .iter()
            .find(|(name, _)| name == "HTTPS_PROXY")
            .map(|(_, value)| value.clone())
            .expect("a proxy")
    };
    let dir = Dir::new("sessions");
    let state = state(
        &dir,
        &[
            network(""),
            program_route("pool", true),
            program_route("own", false),
        ]
        .concat(),
    );
    let ask = |route: &str| {
        let mut asked = RouteEffect::new();
        asked.routes = vec![RouteRule::new(route)];
        asked
    };
    let start = |route: &str, scope: &str| {
        start_with(&ask(route), None, &Services::default(), &|name| {
            resolve_in(&state, name.expect("a named route"), scope)
        })
        .expect("starts")
    };
    let (a, b) = (start("pool", "session:1"), start("pool", "session:2"));
    assert_eq!(proxy_of(&a), proxy_of(&b), "one program for both sessions");
    let (c, d) = (start("own", "session:3"), start("own", "session:4"));
    assert_ne!(proxy_of(&c), proxy_of(&d), "a program for each session");
    let address = |session: &crate::network::session::SessionNetwork| {
        proxy_of(session).trim_start_matches("http://").to_owned()
    };
    let (shared, third) = (address(&a), address(&c));
    drop(a);
    assert!(listening(&shared));
    drop(b);
    ends(&shared);
    drop(c);
    ends(&third);
    assert!(listening(&address(&d)));
}

#[test]
fn the_sole_certificate_switch_reaches_the_settings_of_every_route_it_opens() {
    let dir = Dir::new("sole");
    let routes = "[network.routes.a]\nprovider = \"manual\"\nsettings = { all_proxy = \"http://127.0.0.1:9\" }\n";
    let sent = |text: &str, route: &str| {
        let state = state(&dir, text);
        let held = held(&state, route, "host").expect("opens");
        held.settings.send_sole_certificate
    };
    for route in ["system", "direct", "a"] {
        assert!(!sent(routes, route), "{route} by default");
        assert!(
            !sent(
                &format!("[network]\nsend_sole_certificate = false\n{routes}"),
                route
            ),
            "{route} off"
        );
        assert!(
            sent(
                &format!("[network]\nsend_sole_certificate = true\n{routes}"),
                route
            ),
            "{route} on"
        );
    }
}

#[test]
fn the_failover_settings_reach_the_settings_of_every_route_it_opens() {
    let dir = Dir::new("failover");
    let routes = "[network.routes.a]\nprovider = \"manual\"\nsettings = { all_proxy = \"http://127.0.0.1:9\" }\n";
    let settings = |text: &str, route: &str| {
        let state = state(&dir, text);
        let held = held(&state, route, "host").expect("opens");
        (held.settings.failover, held.settings.bad_proxy_ttl)
    };
    for route in ["system", "direct", "a"] {
        assert_eq!(settings(routes, route), (None, None), "{route} by default");
        assert_eq!(
            settings(
                &format!("[network]\nfailover = false\nbad_proxy_ttl = 45\n{routes}"),
                route
            ),
            (Some(false), Some(Duration::from_secs(45))),
            "{route} set"
        );
    }
}

#[test]
fn a_session_started_after_a_route_was_edited_has_the_edited_one_while_an_older_session_goes_on() {
    use canoa::profile_item::{RouteEffect, RouteRule};

    use crate::network::session::tests::{ask, basic, connect};
    use crate::network::session::{Services, SessionNetwork, start_with};

    let (before, after) = (behind("edited-before"), behind("edited-after"));
    let bare = |world: &Behind| {
        format!(
            "[network.routes.corp]\nprovider = \"manual\"\n\
             settings = {{ all_proxy = \"http://{}\", no_proxy = [], user = \"{USER}\", password_env = \"CARGO_PKG_NAME\" }}\n",
            world.proxy.addr
        )
    };
    let start = |state: &State, scope: &str| {
        let mut asked = RouteEffect::new();
        asked.routes = vec![RouteRule::for_hosts("corp", vec![NAME.to_owned()])];
        start_with(&asked, None, &Services::default(), &|name| {
            resolve_in(state, name.unwrap_or("system"), scope)
        })
        .expect("starts")
    };
    let through = |session: &SessionNetwork| {
        let url = session
            .variables
            .iter()
            .find(|(name, _)| name == "HTTPS_PROXY")
            .map(|(_, value)| value.clone())
            .expect("a proxy");
        let (token, address) = url
            .strip_prefix("http://canoa:")
            .and_then(|rest| rest.split_once('@'))
            .expect("the session's own proxy");
        let (_stream, head) = ask(
            address.parse().expect("an address"),
            &connect(&format!("{NAME}:443"), Some(&basic(token))),
        );
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    };
    let carried = |world: &Behind| world.proxy.allowed(USER, &password()).len();

    let older = start(&state(&before.dir, &bare(&before)), "session:edit-1");
    through(&older);
    let newer = start(&state(&after.dir, &bare(&after)), "session:edit-2");
    through(&newer);
    assert_eq!(
        (carried(&before), carried(&after)),
        (1, 1),
        "the session started after the edit goes by the route as it is now"
    );
    through(&older);
    assert_eq!(
        (carried(&before), carried(&after)),
        (2, 1),
        "and the older one goes on as it began"
    );
}

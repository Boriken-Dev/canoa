//! The description of the kinds a library written in Python or JavaScript may serve (`agent_vendor`, `store_extension`, `model_store`,
//! `secret_provider`, `profile_item`, `settings_section`, `panel_tab`, `file_viewer`, `kb_provider`, `usage_reader`, `model_gateway` and
//! `account_provider` and `canoa_account_provider`), and their models' schemas: what such a library is built against. Regenerate the files with
//! `CANOA_WRITE_KINDS=1 cargo test -p canoa --features store,vendor,secret,profile-item,settings-section,panel-tab,file-viewer,kb-provider,usage,gateway,environment,config-store,notifier,network-route,approver,telemetry,instance-controller,reach,contribution,acp --test script_kinds`.
#![cfg(all(
    feature = "store",
    feature = "vendor",
    feature = "secret",
    feature = "profile-item",
    feature = "settings-section",
    feature = "panel-tab",
    feature = "file-viewer",
    feature = "kb-provider",
    feature = "usage",
    feature = "gateway",
    feature = "environment",
    feature = "config-store",
    feature = "notifier",
    feature = "network-route",
    feature = "approver",
    feature = "telemetry",
    feature = "instance-controller",
    feature = "reach",
    feature = "contribution",
    feature = "acp"
))]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::path::PathBuf;

use canoa::acp::CanoaAccountProviderVtable;
use canoa::approver::{
    Answer as ApproverAnswer, ApproverInfo, ApproverVtable, Authority, Choice, OptionRef,
    Request as ApproverRequest, SessionRef as ApproverSession, Step, Ticket, Tool as ApproverTool,
};
use canoa::config_store::{
    Changed, Changes, ConfigStoreVtable, Held as ConfigHeld, Key as ConfigKey, Layer, LayerInfo,
    LayerRole, Op, Snapshot, StoreInfo as ConfigStoreInfo,
};
use canoa::contribution::{
    ContributeRequest, Contribution, ContributionInfo, DaemonDecl, EnvAction, EnvOp,
    ExtensionContributionVtable, ServiceDecl,
};
use canoa::environment::exec::{ExecSourceVtable, ProcessVtable};
use canoa::environment::files::{DirReaderVtable, DirectoryVtable, FileVtable, FilesSourceVtable};
use canoa::environment::model::{
    Delivery as HostDelivery, DirEntryModel, EnvVar, ExecStart, FileStat, OpenModel, ProgramSpec,
    SourceInfo as HostSourceInfo, TerminalExit, TerminalOpen, TimeModel, VfsStat,
};
use canoa::environment::terminal::{TerminalSourceVtable, TerminalVtable};
use canoa::environment::{
    Call, CallAnswer, Capability, EnvironmentInfo, EnvironmentVtable, State as EnvironmentState,
};
use canoa::file_viewer::{FileViewerVtable, Shows as ViewerShows, ViewRequest, ViewerInfo};
use canoa::gateway::{GatewayInfo, GatewayLeaseVtable, GatewayRequest, ModelGatewayVtable};
use canoa::host_daemon::{
    DaemonPlan, DaemonRequest, HostDaemonVtable, Probe, Ready as DaemonReady, Restart,
};
use canoa::instance_controller::{
    Activity, ControllerInfo, IdMap, InstanceControllerVtable, Limits, Link, LinkSecret, Listed,
    Maps, Person, Reason, RemoveStorage, Start, Started, State as InstanceState,
    Status as InstanceStatus, StatusOf, Stop, StorageState,
};
use canoa::kb_provider::{
    KbDocument, KbHit, KbHits, KbProviderInfo, KbProviderVtable, KbReadRequest, KbSearchRequest,
};
use canoa::network_route::{
    Checked, HostVariable, LeaseStatus, LeaseVariable, NetworkRouteVtable, OpenRequest, Reach,
    RouteInfo, RouteLeaseVtable, Trust, Urls,
};
use canoa::notifier::{
    Action, Delivery, Notice, NotifierInfo, NotifierVtable, Reply, ReplyRequest, ReplyTo,
    SendRequest, SessionRef, Urgency, WithdrawRequest,
};
use canoa::panel_tab::{
    PanelTabVtable, Place, RenderRequest, Shows, SurfaceAction, TabInfo, TailRequest,
};
use canoa::profile_item::{
    ApplyRequest, ClientCertificateHost, ItemEffect, ItemInfo, ProfileItemVtable, RouteEffect,
    RouteRule, Setting, Variable,
};
use canoa::reach::{
    ConfigHeld as ReachHeld, Header, HostReachVtable, HttpHead, HttpReply, HttpRequest, Listing,
    PlaceInfo, ReachExchangeVtable, ReachScope, ServiceOffer, WriteModel,
};
use canoa::secret_provider::{
    Held, Keeping, Lock, Named, Names, ProviderInfo, SecretProviderVtable, Unlocking, VaultMark,
};
use canoa::settings_section::{SectionInfo, SettingsSectionVtable, Stored};
use canoa::setup::{Need, NeedKind};
use canoa::store::extension::{
    CatalogWords, DefaultCatalog, ExtensionInfo, ExtensionType, StoreExtensionVtable,
};
use canoa::store::models::{
    Fact, ModelAct, ModelActed, ModelKeep, ModelKept, ModelList, ModelQuery, ModelRow,
    ModelSettings, ModelStoreInfo, ModelStoreVtable, RowAction, RowEngine, RowVariant, Section,
    ServedModel, ServiceQuery, ServiceReport, SpeechRun, SpeechService, SpeechUse,
};
use canoa::telemetry::{
    Attr, Batch, ExporterInfo, LogRecord, Metric, MetricKind, Point, Signals, Span,
    TelemetryExporterVtable,
};
use canoa::usage_reader::{
    Failure, ProcessMembersVtable, ReaderInfo, Reading, Retry, UsageReaderVtable,
    UsageReadingVtable,
};
use canoa::vendor::{
    AccessTarget, AgentVendorVtable, DeliveredFile, EntrySettingsRequest, GatewayRoute,
    HistoryAnswer, HistoryRequest, HookCommand, HookSupport, HookSupportRequest, HooksDelivery,
    HooksRequest, LoginFile, ModeTitle, ModelEffort, OwnMcpRequest, PluginDelivery, SessionFile,
    SessionListing, SessionsRequest, ShellAdvice, ShellRequest, SkillsDelivery, SkillsRequest,
    StandardTitle, Variable as VendorVariable, VendorInfo, WithoutOwnMcp,
};
use coqui_acp_api::guatiao::Schema;
use coqui_acp_api::{
    AccountKeeperVtable, AccountKindInfo, AccountLoss, AccountModelsQuery, AccountOffer,
    AccountProviderInfo, AccountProviderVtable, AccountRenewal, AccountUsage, AccountUsageQuery,
    AccountWatchVtable, Bucket, EndpointSlot, LoginAnswer, LoginForm, LoginMethodInfo,
    LoginOutcome, LoginPrompterVtable, LoginRequest, ModelInfo, ModelListing, OpenUrl,
    ProcessSpawnerVtable, RenewReport, RenewRequest, SessionCopy, SessionCopyRequest,
    SignedInCheck, SignedInQuery, SignedInState, SpawnedProcessVtable, UnknownKind, WatchRequest,
};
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
    // Compared as documents: another crate's `preserve_order` in the build changes the order a JSON object is written in.
    let committed: Json = serde_json::from_str(&committed).expect("the committed file is JSON");
    assert!(&committed == fresh, "regenerate {}", path.display());
}

fn schema_of<T: Schema>() -> Json {
    let value = T::schema().expect("a model describes itself");
    serde_json::to_value(Serializable::from(&value)).expect("a schema is JSON")
}

fn schemas(models: Vec<(&str, Json)>) -> Json {
    Json::Object(
        models
            .into_iter()
            .map(|(name, schema)| (name.to_owned(), schema))
            .collect(),
    )
}

fn with_reach(description: &str) -> String {
    format!("{description},{}", canoa::reach::descriptions())
}

fn document(description: &str) -> Json {
    serde_json::from_str(&format!("{{\"kinds\":[{description}]}}"))
        .expect("a kind's description is JSON")
}

#[test]
fn the_committed_vendor_description_is_what_this_build_describes() {
    committed(
        "include/canoa.vendor.kinds.json",
        &document(&AgentVendorVtable::description()),
    );
}

#[test]
fn the_committed_vendor_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.vendor.schemas.json",
        &schemas(vec![
            ("VendorInfo", schema_of::<VendorInfo>()),
            ("StandardTitle", schema_of::<StandardTitle>()),
            ("ModeTitle", schema_of::<ModeTitle>()),
            ("ModelEffort", schema_of::<ModelEffort>()),
            ("Variable", schema_of::<VendorVariable>()),
            ("LoginFile", schema_of::<LoginFile>()),
            ("ShellRequest", schema_of::<ShellRequest>()),
            ("ShellAdvice", schema_of::<ShellAdvice>()),
            ("SessionsRequest", schema_of::<SessionsRequest>()),
            ("SessionFile", schema_of::<SessionFile>()),
            ("SessionListing", schema_of::<SessionListing>()),
            ("HistoryRequest", schema_of::<HistoryRequest>()),
            ("HistoryAnswer", schema_of::<HistoryAnswer>()),
            ("DeliveredFile", schema_of::<DeliveredFile>()),
            ("PluginDelivery", schema_of::<PluginDelivery>()),
            ("SkillsRequest", schema_of::<SkillsRequest>()),
            ("SkillsDelivery", schema_of::<SkillsDelivery>()),
            ("HookCommand", schema_of::<HookCommand>()),
            ("HooksRequest", schema_of::<HooksRequest>()),
            ("HooksDelivery", schema_of::<HooksDelivery>()),
            ("HookSupportRequest", schema_of::<HookSupportRequest>()),
            ("HookSupport", schema_of::<HookSupport>()),
            ("AccessTarget", schema_of::<AccessTarget>()),
            ("GatewayRoute", schema_of::<GatewayRoute>()),
            ("EntrySettingsRequest", schema_of::<EntrySettingsRequest>()),
            ("OwnMcpRequest", schema_of::<OwnMcpRequest>()),
            ("WithoutOwnMcp", schema_of::<WithoutOwnMcp>()),
        ]),
    );
}

#[test]
fn the_committed_extension_description_is_what_this_build_describes() {
    committed(
        "include/canoa.store_extension.kinds.json",
        &document(&StoreExtensionVtable::description()),
    );
}

#[test]
fn the_committed_extension_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.store_extension.schemas.json",
        &schemas(vec![
            ("ExtensionInfo", schema_of::<ExtensionInfo>()),
            ("ExtensionType", schema_of::<ExtensionType>()),
            ("CatalogWords", schema_of::<CatalogWords>()),
            ("DefaultCatalog", schema_of::<DefaultCatalog>()),
        ]),
    );
}

#[test]
fn the_committed_model_store_description_is_what_this_build_describes() {
    // The spawner every call but `describe` is handed is described beside it, as the other kinds that name it do.
    committed(
        "include/canoa.model_store.kinds.json",
        &document(&with_reach(&format!(
            "{},{},{}",
            ModelStoreVtable::description(),
            ProcessSpawnerVtable::description(),
            SpawnedProcessVtable::description()
        ))),
    );
}

#[test]
fn the_committed_model_store_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.model_store.schemas.json",
        &schemas(vec![
            ("ModelStoreInfo", schema_of::<ModelStoreInfo>()),
            ("ModelSettings", schema_of::<ModelSettings>()),
            ("SpeechService", schema_of::<SpeechService>()),
            ("ModelQuery", schema_of::<ModelQuery>()),
            ("ModelList", schema_of::<ModelList>()),
            ("ModelRow", schema_of::<ModelRow>()),
            ("RowAction", schema_of::<RowAction>()),
            ("RowEngine", schema_of::<RowEngine>()),
            ("RowVariant", schema_of::<RowVariant>()),
            ("Section", schema_of::<Section>()),
            ("Fact", schema_of::<Fact>()),
            ("SpeechUse", schema_of::<SpeechUse>()),
            ("ModelAct", schema_of::<ModelAct>()),
            ("ModelActed", schema_of::<ModelActed>()),
            ("ModelKeep", schema_of::<ModelKeep>()),
            ("ModelKept", schema_of::<ModelKept>()),
            ("ServiceQuery", schema_of::<ServiceQuery>()),
            ("ServiceReport", schema_of::<ServiceReport>()),
            ("ServedModel", schema_of::<ServedModel>()),
            ("SpeechRun", schema_of::<SpeechRun>()),
        ]),
    );
}

#[test]
fn the_committed_config_store_description_is_what_this_build_describes() {
    committed(
        "include/canoa.config_store.kinds.json",
        &document(&with_reach(&ConfigStoreVtable::description())),
    );
}

#[test]
fn the_committed_config_store_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.config_store.schemas.json",
        &schemas(vec![
            ("StoreInfo", schema_of::<ConfigStoreInfo>()),
            ("LayerInfo", schema_of::<LayerInfo>()),
            ("LayerRole", schema_of::<LayerRole>()),
            ("Snapshot", schema_of::<Snapshot>()),
            ("Layer", schema_of::<Layer>()),
            ("Key", schema_of::<ConfigKey>()),
            ("Held", schema_of::<ConfigHeld>()),
            ("Changes", schema_of::<Changes>()),
            ("Op", schema_of::<Op>()),
            ("Changed", schema_of::<Changed>()),
        ]),
    );
}

#[test]
fn the_committed_instance_controller_description_is_what_this_build_describes() {
    committed(
        "include/canoa.instance_controller.kinds.json",
        &document(&with_reach(&InstanceControllerVtable::description())),
    );
}

#[test]
fn the_committed_instance_controller_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.instance_controller.schemas.json",
        &schemas(vec![
            ("ControllerInfo", schema_of::<ControllerInfo>()),
            ("Maps", schema_of::<Maps>()),
            ("Person", schema_of::<Person>()),
            ("IdMap", schema_of::<IdMap>()),
            ("Limits", schema_of::<Limits>()),
            ("LinkSecret", schema_of::<LinkSecret>()),
            ("Start", schema_of::<Start>()),
            ("Started", schema_of::<Started>()),
            ("Link", schema_of::<Link>()),
            ("Stop", schema_of::<Stop>()),
            ("StatusOf", schema_of::<StatusOf>()),
            ("Status", schema_of::<InstanceStatus>()),
            ("State", schema_of::<InstanceState>()),
            ("StorageState", schema_of::<StorageState>()),
            ("Activity", schema_of::<Activity>()),
            ("Reason", schema_of::<Reason>()),
            ("Listed", schema_of::<Listed>()),
            ("RemoveStorage", schema_of::<RemoveStorage>()),
        ]),
    );
}

#[test]
fn the_committed_secret_description_is_what_this_build_describes() {
    // The spawner every call but `describe` is handed is described beside it, as the other kinds that name it do.
    committed(
        "include/canoa.secret.kinds.json",
        &document(&with_reach(&format!(
            "{},{},{}",
            SecretProviderVtable::description(),
            ProcessSpawnerVtable::description(),
            SpawnedProcessVtable::description()
        ))),
    );
}

#[test]
fn the_committed_secret_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.secret.schemas.json",
        &schemas(vec![
            ("ProviderInfo", schema_of::<ProviderInfo>()),
            ("Named", schema_of::<Named>()),
            ("Keeping", schema_of::<Keeping>()),
            ("Held", schema_of::<Held>()),
            ("Names", schema_of::<Names>()),
            ("VaultMark", schema_of::<VaultMark>()),
            ("Lock", schema_of::<Lock>()),
            ("Unlocking", schema_of::<Unlocking>()),
        ]),
    );
}

#[test]
fn the_committed_profile_item_description_is_what_this_build_describes() {
    committed(
        "include/canoa.profile_item.kinds.json",
        &document(&with_reach(&ProfileItemVtable::description())),
    );
}

#[test]
fn the_committed_profile_item_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.profile_item.schemas.json",
        &schemas(vec![
            ("ItemInfo", schema_of::<ItemInfo>()),
            ("ApplyRequest", schema_of::<ApplyRequest>()),
            ("ItemEffect", schema_of::<ItemEffect>()),
            ("Variable", schema_of::<Variable>()),
            ("Setting", schema_of::<Setting>()),
            ("RouteEffect", schema_of::<RouteEffect>()),
            ("RouteRule", schema_of::<RouteRule>()),
            (
                "ClientCertificateHost",
                schema_of::<ClientCertificateHost>(),
            ),
        ]),
    );
}

#[test]
fn the_committed_settings_section_description_is_what_this_build_describes() {
    committed(
        "include/canoa.settings_section.kinds.json",
        &document(&with_reach(&SettingsSectionVtable::description())),
    );
}

#[test]
fn the_committed_settings_section_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.settings_section.schemas.json",
        &schemas(vec![
            ("SectionInfo", schema_of::<SectionInfo>()),
            ("Stored", schema_of::<Stored>()),
        ]),
    );
}

#[test]
fn the_committed_notifier_description_is_what_this_build_describes() {
    committed(
        "include/canoa.notifier.kinds.json",
        &document(&with_reach(&NotifierVtable::description())),
    );
}

#[test]
fn the_committed_notifier_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.notifier.schemas.json",
        &schemas(vec![
            ("NotifierInfo", schema_of::<NotifierInfo>()),
            ("SendRequest", schema_of::<SendRequest>()),
            ("Notice", schema_of::<Notice>()),
            ("SessionRef", schema_of::<SessionRef>()),
            ("Action", schema_of::<Action>()),
            ("ReplyTo", schema_of::<ReplyTo>()),
            ("Urgency", schema_of::<Urgency>()),
            ("Delivery", schema_of::<Delivery>()),
            ("ReplyRequest", schema_of::<ReplyRequest>()),
            ("Reply", schema_of::<Reply>()),
            ("WithdrawRequest", schema_of::<WithdrawRequest>()),
        ]),
    );
}

#[test]
fn the_committed_panel_tab_description_is_what_this_build_describes() {
    committed(
        "include/canoa.panel_tab.kinds.json",
        &document(&with_reach(&PanelTabVtable::description())),
    );
}

#[test]
fn the_committed_panel_tab_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.panel_tab.schemas.json",
        &schemas(vec![
            ("TabInfo", schema_of::<TabInfo>()),
            ("TailRequest", schema_of::<TailRequest>()),
            ("RenderRequest", schema_of::<RenderRequest>()),
            ("SurfaceAction", schema_of::<SurfaceAction>()),
            ("Place", schema_of::<Place>()),
            ("Shows", schema_of::<Shows>()),
        ]),
    );
}

#[test]
fn the_committed_file_viewer_description_is_what_this_build_describes() {
    committed(
        "include/canoa.file_viewer.kinds.json",
        &document(&with_reach(&FileViewerVtable::description())),
    );
}

#[test]
fn the_committed_file_viewer_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.file_viewer.schemas.json",
        &schemas(vec![
            ("ViewerInfo", schema_of::<ViewerInfo>()),
            ("ViewRequest", schema_of::<ViewRequest>()),
            ("Shows", schema_of::<ViewerShows>()),
        ]),
    );
}

#[test]
fn the_committed_usage_description_is_what_this_build_describes() {
    // The host's process table, which `open` is handed, and the reading it answers with are described beside the reader.
    committed(
        "include/canoa.usage.kinds.json",
        &document(&with_reach(&format!(
            "{},{},{}",
            UsageReaderVtable::description(),
            UsageReadingVtable::description(),
            ProcessMembersVtable::description()
        ))),
    );
}

#[test]
fn the_committed_usage_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.usage.schemas.json",
        &schemas(vec![
            ("ReaderInfo", schema_of::<ReaderInfo>()),
            ("Reading", schema_of::<Reading>()),
            ("Failure", schema_of::<Failure>()),
            ("Retry", schema_of::<Retry>()),
        ]),
    );
}

#[test]
fn the_committed_gateway_description_is_what_this_build_describes() {
    committed(
        "include/canoa.gateway.kinds.json",
        &document(&with_reach(&format!(
            "{},{},{},{}",
            ModelGatewayVtable::description(),
            GatewayLeaseVtable::description(),
            ProcessSpawnerVtable::description(),
            SpawnedProcessVtable::description()
        ))),
    );
}

#[test]
fn the_committed_gateway_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.gateway.schemas.json",
        &schemas(vec![
            ("GatewayInfo", schema_of::<GatewayInfo>()),
            ("GatewayRequest", schema_of::<GatewayRequest>()),
        ]),
    );
}

#[test]
fn the_committed_network_route_description_is_what_this_build_describes() {
    committed(
        "include/canoa.network_route.kinds.json",
        &document(&format!(
            "{},{}",
            NetworkRouteVtable::description(),
            RouteLeaseVtable::description()
        )),
    );
}

#[test]
fn the_committed_network_route_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.network_route.schemas.json",
        &schemas(vec![
            ("RouteInfo", schema_of::<RouteInfo>()),
            ("HostVariable", schema_of::<HostVariable>()),
            ("OpenRequest", schema_of::<OpenRequest>()),
            ("Checked", schema_of::<Checked>()),
            ("Reach", schema_of::<Reach>()),
            ("Urls", schema_of::<Urls>()),
            ("LeaseVariable", schema_of::<LeaseVariable>()),
            ("Trust", schema_of::<Trust>()),
            ("LeaseStatus", schema_of::<LeaseStatus>()),
        ]),
    );
}

#[test]
fn the_committed_account_provider_description_is_what_this_build_describes() {
    committed(
        "include/canoa.account_provider.kinds.json",
        &document(&format!(
            "{},{},{},{},{},{}",
            AccountProviderVtable::description(),
            AccountWatchVtable::description(),
            AccountKeeperVtable::description(),
            LoginPrompterVtable::description(),
            ProcessSpawnerVtable::description(),
            SpawnedProcessVtable::description()
        )),
    );
}

#[test]
fn the_committed_account_provider_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.account_provider.schemas.json",
        &account_schemas(),
    );
}

#[test]
fn the_committed_canoa_account_provider_description_is_what_this_build_describes() {
    committed(
        "include/canoa.acp.kinds.json",
        &document(&with_reach(&format!(
            "{},{},{},{},{},{}",
            CanoaAccountProviderVtable::description(),
            AccountWatchVtable::description(),
            AccountKeeperVtable::description(),
            LoginPrompterVtable::description(),
            ProcessSpawnerVtable::description(),
            SpawnedProcessVtable::description()
        ))),
    );
}

#[test]
fn the_committed_canoa_account_provider_schemas_are_what_this_build_describes() {
    committed("include/canoa.acp.schemas.json", &account_schemas());
}

/// The models of the account kinds: the same for coqui-acp's `account_provider` and for Canoa's, which only adds the reach.
fn account_schemas() -> Json {
    schemas(vec![
        ("AccountProviderInfo", schema_of::<AccountProviderInfo>()),
        ("AccountOffer", schema_of::<AccountOffer>()),
        ("AccountKindInfo", schema_of::<AccountKindInfo>()),
        ("EndpointSlot", schema_of::<EndpointSlot>()),
        ("LoginMethodInfo", schema_of::<LoginMethodInfo>()),
        ("LoginRequest", schema_of::<LoginRequest>()),
        ("LoginOutcome", schema_of::<LoginOutcome>()),
        ("LoginForm", schema_of::<LoginForm>()),
        ("LoginAnswer", schema_of::<LoginAnswer>()),
        ("OpenUrl", schema_of::<OpenUrl>()),
        ("RenewRequest", schema_of::<RenewRequest>()),
        ("RenewReport", schema_of::<RenewReport>()),
        ("SessionCopyRequest", schema_of::<SessionCopyRequest>()),
        ("SessionCopy", schema_of::<SessionCopy>()),
        ("WatchRequest", schema_of::<WatchRequest>()),
        ("AccountRenewal", schema_of::<AccountRenewal>()),
        ("AccountLoss", schema_of::<AccountLoss>()),
        ("AccountUsageQuery", schema_of::<AccountUsageQuery>()),
        ("AccountUsage", schema_of::<AccountUsage>()),
        ("Bucket", schema_of::<Bucket>()),
        ("AccountModelsQuery", schema_of::<AccountModelsQuery>()),
        ("ModelListing", schema_of::<ModelListing>()),
        ("ModelInfo", schema_of::<ModelInfo>()),
        ("UnknownKind", schema_of::<UnknownKind>()),
        ("SignedInQuery", schema_of::<SignedInQuery>()),
        ("SignedInState", schema_of::<SignedInState>()),
        ("SignedInCheck", schema_of::<SignedInCheck>()),
    ])
}

#[test]
fn the_committed_environment_description_is_what_this_build_describes() {
    let kinds = [
        EnvironmentVtable::description(),
        ExecSourceVtable::description(),
        ProcessVtable::description(),
        FilesSourceVtable::description(),
        DirectoryVtable::description(),
        DirReaderVtable::description(),
        FileVtable::description(),
        TerminalSourceVtable::description(),
        TerminalVtable::description(),
    ];
    committed(
        "include/canoa.environment.kinds.json",
        &document(&kinds.join(",")),
    );
}

#[test]
fn the_committed_environment_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.environment.schemas.json",
        &schemas(vec![
            ("EnvironmentInfo", schema_of::<EnvironmentInfo>()),
            ("Capability", schema_of::<Capability>()),
            ("State", schema_of::<EnvironmentState>()),
            ("Call", schema_of::<Call>()),
            ("CallAnswer", schema_of::<CallAnswer>()),
            ("SourceInfo", schema_of::<HostSourceInfo>()),
            ("EnvVar", schema_of::<EnvVar>()),
            ("ProgramSpec", schema_of::<ProgramSpec>()),
            ("ExecStart", schema_of::<ExecStart>()),
            ("TerminalOpen", schema_of::<TerminalOpen>()),
            ("TerminalExit", schema_of::<TerminalExit>()),
            ("Delivery", schema_of::<HostDelivery>()),
            ("TimeModel", schema_of::<TimeModel>()),
            ("FileStat", schema_of::<FileStat>()),
            ("DirEntryModel", schema_of::<DirEntryModel>()),
            ("OpenModel", schema_of::<OpenModel>()),
            ("VfsStat", schema_of::<VfsStat>()),
        ]),
    );
}

#[test]
fn the_committed_approver_description_is_what_this_build_describes() {
    committed(
        "include/canoa.approver.kinds.json",
        &document(&with_reach(&ApproverVtable::description())),
    );
}

#[test]
fn the_committed_telemetry_exporter_description_is_what_this_build_describes() {
    committed(
        "include/canoa.telemetry.kinds.json",
        &document(&with_reach(&TelemetryExporterVtable::description())),
    );
}

#[test]
fn the_committed_approver_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.approver.schemas.json",
        &schemas(vec![
            ("ApproverInfo", schema_of::<ApproverInfo>()),
            ("Request", schema_of::<ApproverRequest>()),
            ("SessionRef", schema_of::<ApproverSession>()),
            ("Tool", schema_of::<ApproverTool>()),
            ("OptionRef", schema_of::<OptionRef>()),
            ("Answer", schema_of::<ApproverAnswer>()),
            ("Ticket", schema_of::<Ticket>()),
            ("Authority", schema_of::<Authority>()),
            ("Choice", schema_of::<Choice>()),
            ("Step", schema_of::<Step>()),
        ]),
    );
}

#[test]
fn the_committed_telemetry_exporter_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.telemetry.schemas.json",
        &schemas(vec![
            ("ExporterInfo", schema_of::<ExporterInfo>()),
            ("Signals", schema_of::<Signals>()),
            ("Attr", schema_of::<Attr>()),
            ("Span", schema_of::<Span>()),
            ("MetricKind", schema_of::<MetricKind>()),
            ("Point", schema_of::<Point>()),
            ("Metric", schema_of::<Metric>()),
            ("LogRecord", schema_of::<LogRecord>()),
            ("Batch", schema_of::<Batch>()),
        ]),
    );
}

#[test]
fn the_committed_reach_description_is_what_this_build_describes() {
    // The objects it hands out are described beside it: a process, a file and a terminal are the environment's kinds, none of which
    // refers to itself, so a binding that cannot load the environment's own document loads this one.
    let kinds = [
        HostReachVtable::description(),
        ReachExchangeVtable::description(),
        canoa::egress::EgressVtable::description(),
        ProcessVtable::description(),
        FileVtable::description(),
        TerminalVtable::description(),
    ];
    committed(
        "include/canoa.reach.kinds.json",
        &document(&kinds.join(",")),
    );
}

#[test]
fn the_committed_reach_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.reach.schemas.json",
        &schemas(vec![
            ("ReachScope", schema_of::<ReachScope>()),
            ("PlaceInfo", schema_of::<PlaceInfo>()),
            ("WriteModel", schema_of::<WriteModel>()),
            ("Listing", schema_of::<Listing>()),
            ("Header", schema_of::<Header>()),
            ("HttpRequest", schema_of::<HttpRequest>()),
            ("HttpHead", schema_of::<HttpHead>()),
            ("HttpReply", schema_of::<HttpReply>()),
            ("EnvVar", schema_of::<EnvVar>()),
            ("ProgramSpec", schema_of::<ProgramSpec>()),
            ("ExecStart", schema_of::<ExecStart>()),
            ("TerminalOpen", schema_of::<TerminalOpen>()),
            ("TerminalExit", schema_of::<TerminalExit>()),
            ("Delivery", schema_of::<HostDelivery>()),
            ("TimeModel", schema_of::<TimeModel>()),
            ("FileStat", schema_of::<FileStat>()),
            ("DirEntryModel", schema_of::<DirEntryModel>()),
            ("OpenModel", schema_of::<OpenModel>()),
            ("ServiceOffer", schema_of::<ServiceOffer>()),
            ("ConfigHeld", schema_of::<ReachHeld>()),
            ("EgressInfo", schema_of::<canoa::egress::EgressInfo>()),
        ]),
    );
}

#[test]
fn the_committed_contribution_description_is_what_this_build_describes() {
    committed(
        "include/canoa.contribution.kinds.json",
        &document(&with_reach(&ExtensionContributionVtable::description())),
    );
}

#[test]
fn the_committed_contribution_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.contribution.schemas.json",
        &schemas(vec![
            ("ContributionInfo", schema_of::<ContributionInfo>()),
            ("ContributeRequest", schema_of::<ContributeRequest>()),
            ("EnvAction", schema_of::<EnvAction>()),
            ("EnvOp", schema_of::<EnvOp>()),
            ("ServiceDecl", schema_of::<ServiceDecl>()),
            ("NeedKind", schema_of::<NeedKind>()),
            ("Need", schema_of::<Need>()),
            ("DaemonDecl", schema_of::<DaemonDecl>()),
            ("Contribution", schema_of::<Contribution>()),
        ]),
    );
}

#[test]
fn the_committed_host_daemon_description_is_what_this_build_describes() {
    committed(
        "include/canoa.host_daemon.kinds.json",
        &document(&with_reach(&HostDaemonVtable::description())),
    );
}

#[test]
fn the_committed_host_daemon_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.host_daemon.schemas.json",
        &schemas(vec![
            ("DaemonRequest", schema_of::<DaemonRequest>()),
            ("Probe", schema_of::<Probe>()),
            ("Ready", schema_of::<DaemonReady>()),
            ("Restart", schema_of::<Restart>()),
            ("DaemonPlan", schema_of::<DaemonPlan>()),
        ]),
    );
}

#[test]
fn the_committed_kb_provider_description_is_what_this_build_describes() {
    committed(
        "include/canoa.kb_provider.kinds.json",
        &document(&with_reach(&KbProviderVtable::description())),
    );
}

#[test]
fn the_committed_kb_provider_schemas_are_what_this_build_describes() {
    committed(
        "include/canoa.kb_provider.schemas.json",
        &schemas(vec![
            ("KbProviderInfo", schema_of::<KbProviderInfo>()),
            ("KbSearchRequest", schema_of::<KbSearchRequest>()),
            ("KbHit", schema_of::<KbHit>()),
            ("KbHits", schema_of::<KbHits>()),
            ("KbReadRequest", schema_of::<KbReadRequest>()),
            ("KbDocument", schema_of::<KbDocument>()),
        ]),
    );
}

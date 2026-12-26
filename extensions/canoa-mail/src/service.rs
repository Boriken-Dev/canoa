//! The two providers this library offers: the `mail` session service (its tools, its control methods) and the `mail` section of
//! Settings.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and locks are std's"
)]

use canoa::reach::HostReach;
use coqui_acp_api::mcp::ToolResult;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::mail_backend::{BackendInfo, MailError};
use canoa::session_service::{
    Context, ControlCall, ControlReply, Outcome, Refusal, Resume, ServiceHost, ServiceInfo,
    SessionService, SkillFile, ToolCall,
};
use canoa::settings_section::{Collection, SectionInfo, SettingsSection};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{
    FromValue, Map as GuatiaoMap, Provider, ToValue, Value as GuatiaoValue,
};
use guatiao_serde::Serde;
use serde_json::{Map, Value};

use crate::accounts::{self, Failed, NewAccount, Row};
use crate::config::{MailConfig, SERVICE};
use crate::mailboxes::{BackendCatalog, Mailboxes, Opened, open_account};
use crate::texts;
use crate::tools::{self, MailTools, SERVER_NAME, SKILL_NAME};

/// Changes to the service's table are made one at a time, so two accounts added together do not undo one another.
static WRITES: Mutex<()> = Mutex::new(());

/// The mail service: the person's own mailboxes, to an agent's sessions.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SessionService, id = "mail", crate = ::coqui_acp_api::guatiao)]
pub struct MailService;

/// The mailboxes opened so far, by host: registries are made again as often as the host loads them, and a mailbox that holds a
/// token or a connection should outlive them.
pub(crate) fn opened() -> &'static Arc<Opened> {
    static OPENED: OnceLock<Arc<Opened>> = OnceLock::new();
    OPENED.get_or_init(Arc::default)
}

fn host_of(context: &Context) -> Result<Arc<dyn ServiceHost>, ProviderError> {
    canoa::session_service::host(context)
        .ok_or_else(|| ProviderError::from(MailError::Bad("this host is gone".to_owned())))
}

fn config_of(host: &dyn ServiceHost) -> Result<MailConfig, String> {
    MailConfig::parse(&host.config(SERVICE)?)
}

impl MailService {
    fn boxes(&self, context: &Context) -> Result<Mailboxes, String> {
        let host = host_of(context).map_err(|error| error.to_string())?;
        let config = config_of(&*host)?;
        Ok(Mailboxes::from_config(
            &config,
            host,
            &context.host,
            Arc::clone(opened()),
        ))
    }
}

impl SessionService for MailService {
    fn describe(&self) -> Result<ServiceInfo, ProviderError> {
        let mut info = ServiceInfo::new(SERVICE, "Mail");
        info.server = Some(SERVER_NAME.to_owned());
        info.tools = MailTools::infos().map_err(|why| ProviderError::from(MailError::Bad(why)))?;
        info.skill = Some(SKILL_NAME.to_owned());
        info.skill_files = tools::skill_files()
            .into_iter()
            .map(|(path, text)| SkillFile::new(path, text))
            .collect();
        Ok(info)
    }

    fn offered(
        &self,
        context: Context,
        _reach: &dyn HostReach,
        _assistant: bool,
    ) -> Result<bool, ProviderError> {
        let Ok(host) = host_of(&context) else {
            return Ok(false);
        };
        Ok(config_of(&*host).is_ok_and(|config| config.offers_tools()))
    }

    fn call(
        &self,
        context: Context,
        call: ToolCall,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        Ok(match self.boxes(&context) {
            Ok(boxes) => MailTools::new(boxes).call(&call),
            Err(why) => failed_call(&why),
        })
    }

    fn resume(
        &self,
        context: Context,
        resume: Resume,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        Ok(match self.boxes(&context) {
            Ok(boxes) => MailTools::new(boxes).resume(&resume.tool, &resume.state, resume.answer),
            Err(why) => failed_call(&why),
        })
    }

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let host = host_of(&context)?;
        Ok(match self.run(&host, &context, &call) {
            Ok(reply) | Err(reply) => reply,
        })
    }
}

/// A control method's refusal, as the reply that says it.
type Refused = ControlReply;

fn failed_call(why: &str) -> Outcome {
    let text = tools::clean(why, 600, false);
    Outcome::answered(&ToolResult::refused(text))
}

fn refusal(failed: &Failed, language: &str) -> Refused {
    ControlReply::refused(
        if failed.usage {
            Refusal::BadParams
        } else {
            Refusal::Refused
        },
        failed.in_language(language),
    )
}

fn bad(why: impl Into<String>) -> Refused {
    ControlReply::refused(Refusal::BadParams, why)
}

fn refused(why: impl Into<String>) -> Refused {
    ControlReply::refused(Refusal::Refused, why)
}

/// A parameter that names an account: text that is not blank, trimmed.
fn named(value: Option<String>) -> Result<String, Refused> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .ok_or_else(|| bad("name is a string"))
}

/// What `mail/accounts` takes: nothing.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NoParams {}

/// What `mail/test` and `mail/remove` take.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NameParams {
    name: Option<String>,
}

/// What `mail/allow_send` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AllowParams {
    name: Option<String>,
    allow: Option<bool>,
}

/// What `mail/add` takes: the account's members, and its backend's settings given under `settings` or beside them.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AddParams {
    may_keep_at_destination: Option<bool>,
    name: Option<String>,
    backend: Option<String>,
    id: Option<String>,
    password_env: Option<String>,
    timeout_secs: Option<u64>,
    settings: Option<Serde<Map<String, Value>>>,
    /// Every member of the call: those that are not the account's own are settings of its backend.
    #[map(flatten)]
    beside: Serde<Map<String, Value>>,
}

/// The members of `mail/add`'s call that are the account's own, and so are not settings of its backend.
const ACCOUNT_MEMBERS: [&str; 8] = [
    "may_keep_at_destination",
    "language",
    "name",
    "backend",
    "id",
    "password_env",
    "timeout_secs",
    "settings",
];

/// The account a call to `mail/add` or `mail/edit` describes: its backend, its own members and the backend's settings.
fn new_account(parsed: AddParams) -> Result<NewAccount, Refused> {
    let backend = parsed
        .backend
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| bad("backend is a string"))?;
    let mut settings = parsed.settings.map(|s| s.0).unwrap_or_default();
    for (k, v) in parsed.beside.0 {
        if !ACCOUNT_MEMBERS.contains(&k.as_str()) {
            settings.entry(k).or_insert(v);
        }
    }
    Ok(NewAccount {
        backend,
        id: parsed.id,
        password_env: parsed.password_env,
        timeout_secs: parsed.timeout_secs,
        settings,
    })
}

/// What `mail/accounts` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AccountsReply {
    accounts: Vec<Row>,
    backends: Vec<BackendInfo>,
    tools: bool,
}

/// What `mail/add` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AddReply {
    account: Option<Row>,
}

/// What `mail/test` answers: the sign-in worked and the mailbox has folders, or it did not and why.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct TestReply {
    ok: bool,
    folders: Option<u64>,
    message: Option<String>,
    problem: Option<String>,
}

/// What `mail/allow_send` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AllowReply {
    allowed: bool,
    ok: bool,
    problem: Option<String>,
}

/// What `mail/remove` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct RemoveReply {
    removed: bool,
}

fn not_called(name: &str, language: &str) -> Refused {
    ControlReply::refused(
        Refusal::NotFound,
        texts::said(
            language,
            "no mail account is called {name}",
            &[("name", name)],
        ),
    )
}

impl MailService {
    /// Answers one of the methods: `accounts`, `add`, `test`, `allow_send`, `remove`.
    fn run(
        &self,
        host: &Arc<dyn ServiceHost>,
        context: &Context,
        call: &ControlCall,
    ) -> Result<ControlReply, Refused> {
        let language = language_of(call);
        let _one = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
        let config = config_of(&**host).map_err(refused)?;
        match call.method.as_str() {
            "accounts" => {
                call.params::<NoParams>()?;
                let catalog = BackendCatalog::of(&**host);
                Ok(localized(
                    &language,
                    ControlReply::ok_with(&AccountsReply {
                        accounts: accounts::rows(&config, &catalog, &**host),
                        backends: accounts::backends(&catalog),
                        tools: config.tools != Some(false),
                    }),
                ))
            }
            "add" => {
                let parsed: AddParams = call.params()?;
                let name = parsed
                    .name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| bad("name is a string"))?;
                let new = new_account(parsed)?;
                let catalog = BackendCatalog::of(&**host);
                accounts::add(&**host, &config, &catalog, &name, &new)
                    .map_err(|failed| refusal(&failed, &language))?;
                opened().forget(&context.host);
                let config = config_of(&**host).map_err(refused)?;
                let account = accounts::rows(&config, &catalog, &**host)
                    .into_iter()
                    .find(|row| row.name == name);
                Ok(localized(
                    &language,
                    ControlReply::ok_with(&AddReply { account }),
                ))
            }
            "edit" => {
                let parsed: AddParams = call.params()?;
                let rule = if parsed.may_keep_at_destination == Some(true) {
                    canoa::destination::Keep::Destination
                } else {
                    canoa::destination::Keep::Settings
                };
                let name = parsed
                    .name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| bad("name is a string"))?;
                let new = new_account(parsed)?;
                let catalog = BackendCatalog::of(&**host);
                accounts::edit(rule, &**host, &config, &catalog, &name, &new)
                    .map_err(|failed| refusal(&failed, &language))?;
                opened().forget(&context.host);
                let config = config_of(&**host).map_err(refused)?;
                let account = accounts::rows(&config, &catalog, &**host)
                    .into_iter()
                    .find(|row| row.name == name);
                Ok(localized(
                    &language,
                    ControlReply::ok_with(&AddReply { account }),
                ))
            }
            "test" => {
                let name = named(call.params::<NameParams>()?.name)?;
                let account = config
                    .accounts
                    .get(&name)
                    .ok_or_else(|| not_called(&name, &language))?;
                let catalog = BackendCatalog::of(&**host);
                let outcome = open_account(&catalog, account, &**host)
                    .and_then(|backend| backend.folders().map_err(MailError::from));
                Ok(ControlReply::ok_with(&match outcome {
                    Ok(folders) => TestReply {
                        ok: true,
                        folders: Some(u64::try_from(folders.len()).unwrap_or(u64::MAX)),
                        message: Some(match folders.len() {
                            1 => texts::said(&language, "Signed in. 1 folder.", &[]),
                            count => texts::said(
                                &language,
                                "Signed in. {count} folders.",
                                &[("count", &count.to_string())],
                            ),
                        }),
                        problem: None,
                    },
                    Err(error) => TestReply {
                        ok: false,
                        folders: None,
                        message: None,
                        problem: Some(tools::clean(&error.to_string(), 600, false)),
                    },
                }))
            }
            "allow_send" => {
                let params: AllowParams = call.params()?;
                let name = named(params.name)?;
                let allow = params.allow.unwrap_or(true);
                let catalog = BackendCatalog::of(&**host);
                accounts::allow_send(&**host, &config, &catalog, &name, allow)
                    .map_err(|failed| refusal(&failed, &language))?;
                // The mailbox is opened again with the new sign-in, which asks for the permission and so shows at once whether it was given.
                opened().forget(&context.host);
                let config = config_of(&**host).map_err(refused)?;
                let account = config
                    .accounts
                    .get(&name)
                    .ok_or_else(|| not_called(&name, &language))?;
                let outcome = open_account(&catalog, account, &**host)
                    .and_then(|backend| backend.folders().map_err(MailError::from));
                Ok(ControlReply::ok_with(&AllowReply {
                    allowed: allow,
                    ok: outcome.is_ok(),
                    problem: outcome
                        .err()
                        .map(|error| tools::clean(&error.to_string(), 600, false)),
                }))
            }
            "remove" => {
                let name = named(call.params::<NameParams>()?.name)?;
                accounts::remove(&**host, &config, &name)
                    .map_err(|failed| refusal(&failed, &language))?;
                opened().forget(&context.host);
                Ok(ControlReply::ok_with(&RemoveReply { removed: true }))
            }
            _ => Err(ControlReply::refused(
                Refusal::NotFound,
                "this service has no such method",
            )),
        }
    }
}

/// The page of Settings the mail accounts are on, the section `mail`; its provider id differs from the service's, since a registry
/// holds one provider for each id. Its accounts are the service's own methods, so it asks for no form.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SettingsSection, id = "mail_section", crate = ::coqui_acp_api::guatiao)]
pub struct MailSection;

impl SettingsSection for MailSection {
    fn describe(&self) -> Result<SectionInfo, ProviderError> {
        let mut info = SectionInfo::new("mail", "Mail");
        info.group = Some("Agents".to_owned());
        info.icon = Some("mail".to_owned());
        info.help = Some(texts::help());
        let mut mailboxes = Collection::new(
            "mail/accounts",
            "mail/add",
            "mail/remove",
            "accounts",
            "backends",
            "backend",
        );
        mailboxes.test = Some("mail/test".to_owned());
        mailboxes.edit = Some("mail/edit".to_owned());
        mailboxes.add_label = Some("Add mailbox".to_owned());
        mailboxes.empty = Some("No mailbox".to_owned());
        mailboxes.empty_help = Some("Agents have no mail to use until one is added.".to_owned());
        mailboxes.kind_label = Some("Backend".to_owned());
        mailboxes.test_label = Some("Test sign-in".to_owned());
        mailboxes.remove_note = Some(texts::remove_note());
        info.collection = Some(mailboxes);
        info.keywords = Some(texts::KEYWORDS.to_owned());
        info.texts = Some(texts::all().clone());
        Ok(info)
    }

    fn read(&self, _reach: &dyn HostReach) -> Result<GuatiaoValue, ProviderError> {
        Ok(GuatiaoValue::from(GuatiaoMap::new()))
    }

    fn write(&self, _values: GuatiaoValue, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        Ok(())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-mail",
    version = env!("CARGO_PKG_VERSION"),
    providers = [MailService, MailSection, crate::notifier::MailNotifier]
);

/// What every control method may be given beside its own parameters.
#[derive(FromValue, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Asked {
    language: Option<String>,
}

/// The language a control call asks to be answered in (`language` among its parameters, as `es`), or none, which is English.
fn language_of(call: &ControlCall) -> String {
    call.params::<Asked>()
        .ok()
        .and_then(|asked| asked.language)
        .unwrap_or_default()
}

/// A reply whose texts are said in `language` (see `texts::localize`).
fn localized(language: &str, mut reply: ControlReply) -> ControlReply {
    if let Some(result) = reply.result.take() {
        reply.result = Some(texts::localize(&result, language));
    }
    reply
}

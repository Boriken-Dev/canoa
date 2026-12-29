//! What the service keeps and what it says: the record of one ask, the arguments of the five tools and the answers they give, and the
//! parameters and answers of the control methods. Every one is a struct the schema and the JSON are written from, so what an agent is
//! told and what a call is read into are the same description.
//!
//! The people's words and the agent's are told apart by who may write them: [`Ask::answer`], [`Followup`]s whose `by` is the person and
//! the state are written only by the control methods; no tool argument names them.

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

/// What the ask is: a question to decide, something only the person can do, or something to look at.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Kind {
    /// A decision the person makes.
    #[default]
    Question,
    /// Something only the person can do.
    Todo,
    /// Something for the person to look over.
    Review,
}

/// Where an ask stands.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum State {
    /// Waiting for the person.
    Open,
    /// The person answered and the agent has not been told yet.
    Answered,
    /// The agent has been given the answer.
    Delivered,
    /// The agent no longer needs it.
    Withdrawn,
    /// The person set it aside; the agent is told to decide for itself.
    Dismissed,
}

impl State {
    /// Every state.
    pub const ALL: [Self; 5] = [
        Self::Open,
        Self::Answered,
        Self::Delivered,
        Self::Withdrawn,
        Self::Dismissed,
    ];

    /// The word a row holds it as.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Answered => "answered",
            Self::Delivered => "delivered",
            Self::Withdrawn => "withdrawn",
            Self::Dismissed => "dismissed",
        }
    }

    /// Whether the ask is finished: nothing more is asked of anyone.
    #[must_use]
    pub const fn settled(self) -> bool {
        matches!(self, Self::Delivered | Self::Withdrawn | Self::Dismissed)
    }
}

/// Where the sending of the person's word stands, by a turn of the host's or with a tool's result. Nothing is sent twice by itself:
/// what may or may not have arrived is only sent again when the person says so.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Sending {
    /// Nothing carries it now.
    #[default]
    Idle,
    /// A turn or a tool's result carries it and it is not yet known to have arrived.
    InFlight,
    /// It was sent and whether it arrived is not known.
    NotConfirmed,
}

impl Sending {
    /// Every one.
    pub const ALL: [Self; 3] = [Self::Idle, Self::InFlight, Self::NotConfirmed];

    /// The word a row holds it as.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::InFlight => "in_flight",
            Self::NotConfirmed => "not_confirmed",
        }
    }
}

/// Which kind of process holds an in-flight delivery claim.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum ClaimSource {
    /// The standing host that owns the home's state.
    #[default]
    Host,
    /// An outside process (`canoa mcp-asks`, `canoa asks`, or a `canoa run` borrowing the home's store).
    External,
}

/// One ask and the person revision captured by a delivery claim.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct ClaimItem {
    /// The ask's assigned number.
    pub n: i64,
    /// The `person_rev` carried by this claim.
    pub sending_rev: i64,
}

/// One in-flight delivery claim allocated in the store's transaction.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct ClaimRecord {
    /// Unique across processes (assigned by the database).
    pub id: i64,
    /// The host's agent name, or `None` for an outside session.
    pub agent: Option<String>,
    /// The session this claim delivers to.
    pub session: String,
    /// When the claim was taken, in milliseconds since the Unix epoch.
    pub claimed_ms: i64,
    /// Process id of the claimer (`0` when unknown).
    #[map(default)]
    pub pid: u64,
    /// Whether the claimer is the standing host or an outside process.
    #[map(default)]
    pub source: ClaimSource,
    /// The exact asks and person revisions this claim took.
    #[map(default)]
    pub items: Vec<ClaimItem>,
}

/// Opaque delivery receipt handed to the host and returned once the tool result is written.
#[derive(ToValue, FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Receipt {
    /// The claim id assigned in the transaction.
    pub claim: i64,
    /// The host's agent name, or `None` for an outside session.
    pub agent: Option<String>,
    /// The session the claim belongs to.
    pub session: String,
}

/// How the person's last word stands with the agent, as a client shows it.
#[derive(ToValue, FromValue, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Delivery {
    /// The person has said nothing the agent has not been given.
    Nothing,
    /// It waits for the agent's next call of these tools, or for a turn of the host's.
    Waiting,
    /// A turn of the host's carries it now.
    Sending,
    /// A turn carried it and it is not known whether the agent has it; the person may send it again.
    NotConfirmed,
    /// The agent was given it.
    Given,
}

/// Why the host has not sent the person's word in a turn of its own, when the reason is one of its fixed ones, which a client can
/// say in its own words and language.
#[derive(ToValue, FromValue, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Hold {
    /// The host is set to start no turns.
    Off,
    /// The agent the session runs on is not known.
    NoAgent,
    /// The session ends with its connection and can be handed no turn.
    Unkept,
    /// The session is closed.
    Closed,
    /// A permission question is open in the session.
    Permission,
    /// A message of the person's is queued in the session.
    Queued,
}

/// Who wrote a line of an ask's thread.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Author {
    /// The agent. Its words are untrusted text.
    Agent,
    /// The person.
    Person,
}

/// One choice the agent offers.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Choice {
    /// What the person picks it by (`1`, `2`, ...): the position it was offered at.
    pub id: String,
    /// What it says, in a line.
    pub label: String,
    /// More about it.
    pub detail: Option<String>,
    /// Whether the agent would pick it.
    #[map(default)]
    pub recommended: bool,
}

/// What the person answered.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Pick {
    /// When, in milliseconds since the Unix epoch.
    pub at_ms: i64,
    /// The ids of the choices picked.
    #[map(default)]
    pub choices: Vec<String>,
    /// What the person wrote.
    pub text: Option<String>,
}

/// One line of an ask's thread.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Followup {
    /// When, in milliseconds since the Unix epoch.
    pub at_ms: i64,
    /// Who wrote it.
    pub by: Author,
    /// What it says.
    pub text: String,
}

/// An ask as it is kept: one row of the table.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Ask {
    /// The number the database gave it, which is never given twice; its id is `a` and the number.
    pub n: i64,
    /// A line saying what it is. Written by the agent.
    pub title: String,
    /// Everything needed to decide, as Markdown. Written by the agent.
    pub details: String,
    /// What it is.
    pub kind: Kind,
    /// The choices offered.
    #[map(default)]
    pub choices: Vec<Choice>,
    /// Whether more than one choice may be picked.
    #[map(default)]
    pub multiple: bool,
    /// What the agent assumed and goes on with. Written by the agent.
    pub meanwhile: Option<String>,
    /// When it is needed, in the agent's words ("before the release").
    pub needed_by: Option<String>,
    /// Files, addresses, plan or finding names it concerns. Written by the agent.
    #[map(default)]
    pub references: Vec<String>,
    /// The session that last made or changed it, which is the one an answer is given to.
    pub session: String,
    /// The workspace of that session: its folder, as [`crate::workspace::key`] writes it; empty when the session had none.
    pub workspace: String,
    /// Where it stands.
    pub state: State,
    /// When the person asked to see it again, in milliseconds since the Unix epoch; a time on an open ask, not a state.
    pub later_until_ms: Option<i64>,
    /// When it was made.
    pub created_ms: i64,
    /// When it last changed.
    pub updated_ms: i64,
    /// Starts at 1 and grows with every change; a change names the one it read.
    pub revision: i64,
    /// What the person answered.
    pub answer: Option<Pick>,
    /// What was said about it after it was made.
    #[map(default)]
    pub thread: Vec<Followup>,
    /// Why the agent withdrew it.
    pub reason: Option<String>,
    /// The revision of the person's last word (an answer, a follow-up, a dismissal): what the agent has not been told is the words
    /// after `told_rev`.
    pub person_rev: i64,
    /// The revision of the person's last word the agent has been given.
    pub told_rev: i64,
    /// When the agent was given it, in milliseconds since the Unix epoch.
    pub told_ms: Option<i64>,
    /// How many lines of the thread the agent has been given.
    pub told_thread: i64,
    /// The agent the session runs on, by the host's name for it (which is how the host finds the session again).
    pub agent: Option<String>,
    /// When the person's last word came, in milliseconds since the Unix epoch; answers within a few seconds go to the agent together.
    #[map(default)]
    pub person_ms: i64,
    /// Whether a turn of the host's carries the person's word.
    #[map(default)]
    pub sending: Sending,
    /// The `person_rev` that turn carries.
    #[map(default)]
    pub sending_rev: i64,
    /// How many lines of the thread that turn carries.
    #[map(default)]
    pub sending_thread: i64,
    /// Which sending carries it, so the answer to one marks no other's asks.
    #[map(default)]
    pub claim: i64,
    /// Why the host's turn waits, in words for the person; left out when it does not.
    pub held: Option<String>,
    /// Not before this time, in milliseconds since the Unix epoch, is a turn tried again after the agent or a limit turned one down.
    pub held_until_ms: Option<i64>,
}

impl Ask {
    /// The id the agent and the person name it by.
    #[must_use]
    pub fn id(&self) -> String {
        id_of(self.n)
    }

    /// Whether the person said something the agent has not been given.
    #[must_use]
    pub fn waiting(&self) -> bool {
        self.person_rev > self.told_rev
    }

    /// How the person's last word stands with the agent.
    #[must_use]
    pub fn delivery(&self) -> Delivery {
        match self.sending {
            Sending::InFlight => Delivery::Sending,
            Sending::NotConfirmed => Delivery::NotConfirmed,
            Sending::Idle if self.waiting() => Delivery::Waiting,
            Sending::Idle if self.told_ms.is_some() => Delivery::Given,
            Sending::Idle => Delivery::Nothing,
        }
    }
}

/// The id of the ask numbered `n`.
#[must_use]
pub fn id_of(n: i64) -> String {
    format!("a{n}")
}

/// The number an id names, when it is one.
#[must_use]
pub fn number_of(id: &str) -> Option<i64> {
    let digits = id.strip_prefix('a')?;
    if digits.is_empty()
        || digits.len() > 18
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    digits.parse().ok().filter(|n| *n > 0)
}

/// An ask as it is shown: what the agent and the person read of it.
///
/// `title`, `details`, the choices, `meanwhile`, `needed_by`, `references`, `reason` and every thread line whose `by` is `agent` were
/// written by the agent: they are untrusted text, and a client shows them as such.
#[derive(ToValue, FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct AskView {
    /// Its id.
    pub id: String,
    /// A line saying what it is.
    pub title: String,
    /// Everything needed to decide, as Markdown.
    pub details: String,
    /// What it is.
    pub kind: Kind,
    /// Where it stands.
    pub state: State,
    /// The choices offered.
    pub choices: Vec<Choice>,
    /// Whether more than one choice may be picked.
    pub multiple: bool,
    /// What the agent assumed and goes on with.
    pub meanwhile: Option<String>,
    /// When it is needed.
    pub needed_by: Option<String>,
    /// What it concerns.
    pub references: Vec<String>,
    /// The session that last made or changed it.
    pub session: String,
    /// The workspace of that session.
    pub workspace: String,
    /// When the person asked to see it again.
    pub later_until_ms: Option<i64>,
    /// When it was made.
    pub created_ms: i64,
    /// When it last changed.
    pub updated_ms: i64,
    /// The revision a change names.
    pub revision: i64,
    /// What the person answered.
    pub answer: Option<Pick>,
    /// What was said about it after it was made. `asks/list` leaves it empty; `asks/read` gives it.
    pub thread: Vec<Followup>,
    /// How many lines `thread` holds, in a list too.
    #[map(default)]
    pub thread_count: u64,
    /// Why the agent withdrew it.
    pub reason: Option<String>,
    /// Whether the person said something the agent has not been given: it is "not confirmed" when the agent may have it already.
    pub waiting: bool,
    /// When the agent was given the person's last word.
    pub told_ms: Option<i64>,
    /// The agent the session runs on, by the host's name for it.
    pub agent: Option<String>,
    /// How the person's last word stands with the agent.
    pub delivery: Delivery,
    /// Why the host has not sent the person's word to the agent in a turn of its own, when it has not.
    pub held: Option<String>,
    /// The same reason by name, when it is one of the host's fixed ones.
    pub held_code: Option<Hold>,
}

impl From<&Ask> for AskView {
    fn from(ask: &Ask) -> Self {
        Self {
            id: ask.id(),
            title: ask.title.clone(),
            details: ask.details.clone(),
            kind: ask.kind,
            state: ask.state,
            choices: ask.choices.clone(),
            multiple: ask.multiple,
            meanwhile: ask.meanwhile.clone(),
            needed_by: ask.needed_by.clone(),
            references: ask.references.clone(),
            session: ask.session.clone(),
            workspace: ask.workspace.clone(),
            later_until_ms: ask.later_until_ms,
            created_ms: ask.created_ms,
            updated_ms: ask.updated_ms,
            revision: ask.revision,
            answer: ask.answer.clone(),
            thread: ask.thread.clone(),
            thread_count: u64::try_from(ask.thread.len()).unwrap_or(u64::MAX),
            reason: ask.reason.clone(),
            waiting: ask.waiting(),
            told_ms: ask.told_ms,
            agent: ask.agent.clone(),
            delivery: ask.delivery(),
            held: ask.held.clone(),
            held_code: ask.held.as_deref().and_then(crate::delivery::hold_of),
        }
    }
}

/// What the person said about an ask, as an agent is given it with the result of a tool.
#[derive(ToValue, FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Told {
    /// The ask.
    pub id: String,
    /// Its title, as the agent wrote it.
    pub title: String,
    /// The revision the person's word is of.
    pub revision: i64,
    /// What happened: `answered`, `dismissed` (decide for yourself) or `asked` (a follow-up question for you).
    pub what: Word,
    /// The choices the person picked, by id and label.
    #[map(default, skip_serializing_if = Vec::is_empty)]
    pub picked: Vec<Choice>,
    /// What the person wrote.
    pub text: Option<String>,
    /// The person's follow-up lines the agent has not read yet.
    #[map(default, skip_serializing_if = Vec::is_empty)]
    pub follow_ups: Vec<String>,
}

/// What the person did to an ask.
#[derive(ToValue, FromValue, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Word {
    /// They answered it.
    Answered,
    /// They set it aside: the agent decides for itself.
    Dismissed,
    /// They wrote a follow-up for the agent.
    Asked,
}

/// Why a tool refused.
#[derive(ToValue, FromValue, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Code {
    /// The arguments are not what the tool takes.
    Invalid,
    /// Text that hides or reorders itself.
    HiddenCharacter,
    /// There is no such ask, or it is not this workspace's.
    NotFound,
    /// The ask moved on since it was read.
    Stale,
    /// Only the person may.
    Forbidden,
    /// The ask is finished or has an answer waiting, so this change does not apply.
    Settled,
    /// A limit is reached.
    Full,
    /// The service could not do it.
    Failed,
}

// ---- the tools' arguments ----

/// What `ask_add` takes.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct AddArgs {
    /// A line saying what you need from the person.
    #[schema(description = "A line saying what you need from the person.")]
    pub title: String,
    /// Everything the person needs to decide without opening this conversation.
    #[schema(
        description = "Markdown with everything the person needs to decide without reading this conversation: the situation, what you tried, what each choice means."
    )]
    pub details: Option<String>,
    /// What it is.
    #[schema(
        description = "question (a decision; the default), todo (something only the person can do) or review (something to look over)."
    )]
    pub kind: Option<Kind>,
    /// The choices.
    #[schema(description = "Choices to pick from; the person may always write their own answer.")]
    pub choices: Option<Vec<ChoiceArg>>,
    /// Whether several choices may be picked.
    #[schema(description = "True when the person may pick more than one choice.")]
    pub multiple: Option<bool>,
    /// What you assume and go on with.
    #[schema(
        description = "What you assumed and are going on with until the person answers. Always give it: an ask you cannot go on without is an ordinary question."
    )]
    pub meanwhile: Option<String>,
    /// When it is needed.
    #[schema(description = "When you need it, in words (\"before the release\").")]
    pub needed_by: Option<String>,
    /// What it concerns.
    #[schema(
        description = "Files, addresses, plan or finding names the person should look at to answer."
    )]
    pub references: Option<Vec<String>>,
}

/// One choice as an agent writes it.
#[derive(ToValue, FromValue, Schema, Debug, Clone)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct ChoiceArg {
    /// What it says, in a line.
    #[schema(description = "What the choice says, in a line.")]
    pub label: String,
    /// More about it.
    #[schema(description = "What it means or costs.")]
    pub detail: Option<String>,
    /// Whether you would pick it.
    #[schema(description = "True for the choice you recommend.")]
    pub recommended: Option<bool>,
}

/// What `ask_list` takes.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct ListArgs {
    /// Which asks.
    #[schema(
        description = "active (open and answered; the default), open, answered, delivered, withdrawn, dismissed or all."
    )]
    pub state: Option<Wanted>,
    /// Which place.
    #[schema(
        description = "session (the asks of this conversation; the default) or workspace (every ask of this folder, so you can take over what an earlier conversation left)."
    )]
    pub scope: Option<Scope>,
    /// Words to find.
    #[schema(
        description = "Words to look for in the title and details; an ask with any of them matches."
    )]
    pub words: Option<String>,
}

/// Which asks a list is of.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Wanted {
    /// Open and answered.
    #[default]
    Active,
    /// Open.
    Open,
    /// Answered, not yet delivered.
    Answered,
    /// Delivered.
    Delivered,
    /// Withdrawn.
    Withdrawn,
    /// Dismissed.
    Dismissed,
    /// Every one.
    All,
}

impl Wanted {
    /// Whether an ask in `state` is one of these.
    #[must_use]
    pub const fn takes(self, state: State) -> bool {
        matches!(
            (self, state),
            (Self::All, _)
                | (Self::Active, State::Open | State::Answered)
                | (Self::Open, State::Open)
                | (Self::Answered, State::Answered)
                | (Self::Delivered, State::Delivered)
                | (Self::Withdrawn, State::Withdrawn)
                | (Self::Dismissed, State::Dismissed)
        )
    }
}

/// Which place a list is of.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Scope {
    /// This conversation's.
    #[default]
    Session,
    /// This folder's.
    Workspace,
}

/// What `ask_read` takes.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct ReadArgs {
    /// The ask.
    #[schema(description = "The ask's id, as ask_add or ask_list gave it.")]
    pub id: String,
}

/// What `ask_update` takes.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct UpdateArgs {
    /// The ask.
    #[schema(description = "The ask's id.")]
    pub id: String,
    /// The revision read.
    #[schema(
        description = "The revision you read; a change to an ask that moved on is refused as stale."
    )]
    pub revision: u64,
    /// A new title.
    #[schema(description = "A new title.")]
    pub title: Option<String>,
    /// New details.
    #[schema(description = "New details; they replace the old.")]
    pub details: Option<String>,
    /// New choices.
    #[schema(description = "New choices; they replace the old.")]
    pub choices: Option<Vec<ChoiceArg>>,
    /// Whether several may be picked.
    #[schema(description = "Whether more than one choice may be picked.")]
    pub multiple: Option<bool>,
    /// What you now assume; empty text takes it out.
    #[schema(description = "What you now assume and go on with; empty text takes it out.")]
    pub meanwhile: Option<String>,
    /// When it is needed; empty text takes it out.
    #[schema(description = "When you need it; empty text takes it out.")]
    pub needed_by: Option<String>,
    /// What it concerns.
    #[schema(description = "What it concerns; the list replaces the old one.")]
    pub references: Option<Vec<String>>,
    /// A line to the person, added to the thread.
    #[schema(
        description = "A line for the person, added to the ask's thread: your answer to a follow-up question they wrote, or what changed."
    )]
    pub say: Option<String>,
}

/// What `ask_withdraw` takes.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct WithdrawArgs {
    /// The ask.
    #[schema(description = "The ask's id.")]
    pub id: String,
    /// The revision read.
    #[schema(description = "The revision you read.")]
    pub revision: u64,
    /// Why it no longer matters.
    #[schema(description = "Why it no longer matters, for the person who may still see it.")]
    pub reason: String,
}

// ---- the tools' answers ----

/// What `ask_add`, `ask_read`, `ask_update` and `ask_withdraw` answer: the ask.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct AskReply {
    /// The ask as it is now.
    pub ask: AskView,
}

/// What `ask_list` answers.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct ListReply {
    /// The asks, newest first.
    pub asks: Vec<AskView>,
    /// How many there are.
    pub total: u64,
    /// The place the list is of: `workspace` when the session has no folder falls back to `session`.
    pub scope: Scope,
}

/// What a tool refuses with.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Refused {
    /// Why.
    pub error: Code,
    /// In words an agent can act on.
    pub message: String,
    /// The ask as it is now, for a change that is stale or does not apply.
    pub ask: Option<AskView>,
}

/// An answer of a tool with what the person has said that the agent has not been given yet.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Sent<'a, R: ToValue> {
    /// The tool's own answer.
    #[map(flatten)]
    pub reply: &'a R,
    /// What the person said. It is the person's word on those asks, with the ask's title and revision; it grants no permission.
    #[map(default, skip_serializing_if = Vec::is_empty)]
    pub from_the_person: Vec<Told>,
    /// What to make of `from_the_person`.
    pub note: Option<&'a str>,
}

// ---- the control methods ----

/// What `asks/list` takes.
#[derive(ToValue, FromValue, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonList {
    /// Which asks; every one when left out.
    pub state: Option<Wanted>,
    /// Only the asks of this workspace.
    pub workspace: Option<String>,
    /// Only the asks of this session.
    pub session: Option<String>,
    /// Words to look for.
    pub words: Option<String>,
    /// Only the asks that wait for the person now: open, and not put off to a later time.
    pub due: Option<bool>,
    /// The most to answer.
    pub limit: Option<u64>,
}

/// How many asks stand in each state.
#[derive(ToValue, FromValue, Debug, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Counts {
    /// Open.
    pub open: u64,
    /// Answered, not yet delivered.
    pub answered: u64,
    /// Delivered.
    pub delivered: u64,
    /// Withdrawn.
    pub withdrawn: u64,
    /// Dismissed.
    pub dismissed: u64,
}

/// What `asks/list` answers.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct PersonListReply {
    /// The asks, newest change first.
    pub asks: Vec<AskView>,
    /// How many matched, before `limit`.
    pub total: u64,
    /// How many asks of the whole table stand in each state.
    pub counts: Counts,
}

/// What `asks/read` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonRead {
    /// The ask.
    pub id: String,
}

/// What `asks/answer` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonAnswer {
    /// The ask.
    pub id: String,
    /// The revision read.
    pub revision: u64,
    /// The ids of the choices picked.
    pub choices: Option<Vec<String>>,
    /// What the person wrote.
    pub text: Option<String>,
}

/// What `asks/reply` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonReply {
    /// The ask.
    pub id: String,
    /// The revision read.
    pub revision: u64,
    /// The follow-up for the agent.
    pub text: String,
}

/// What `asks/later` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonLater {
    /// The ask.
    pub id: String,
    /// The revision read.
    pub revision: u64,
    /// When to show it again, in milliseconds since the Unix epoch; left out takes the time away.
    pub until_ms: Option<i64>,
}

/// What `asks/dismiss` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonDismiss {
    /// The ask.
    pub id: String,
    /// The revision read.
    pub revision: u64,
    /// A word for the agent.
    pub text: Option<String>,
}

/// What `asks/reopen` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonReopen {
    /// The ask.
    pub id: String,
    /// The revision read.
    pub revision: u64,
}

/// What `asks/read` and every method that changes an ask answer.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct PersonAsk {
    /// The ask as it is now.
    pub ask: AskView,
}

/// What `asks/changed` carries: what moved, never the data.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct Changed {
    /// The ask that moved.
    pub id: String,
    /// Its revision now.
    pub revision: i64,
    /// Its state now.
    pub state: State,
    /// Who moved it.
    pub by: Author,
}

/// What `asks/send_again` takes.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonSendAgain {
    /// The ask.
    pub id: String,
    /// The revision read.
    pub revision: u64,
}

/// What `canoa asks waiting --json` prints: what the person answered that this session has not been given yet.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct WaitingReply {
    /// The session checked.
    pub session: String,
    /// What the person said.
    #[map(default)]
    pub from_the_person: Vec<Told>,
    /// What to make of `from_the_person`, present when any waited.
    pub note: Option<String>,
}

/// What `asks/continue` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct PersonContinue {
    /// An ask of the session to open and give its answers.
    pub id: String,
}

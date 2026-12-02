//! What the mail tools take and answer, as the structs their schemas and their JSON come from: one arguments struct a tool is
//! described by and read into, and one struct a result is written from.
//!
//! The descriptions are the agent's: they say what a field is for and what its default is, since the agent has nothing else to
//! read.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

use crate::shapes::{Bounded, Texts};

/// The most results one search or related call returns.
pub(crate) const MAX_LIMIT: u64 = 100;
/// The most messages one change names: the person is shown each.
pub(crate) const MAX_IDS: u64 = 50;
/// The most body characters a call may ask for.
pub(crate) const MAX_BODY: u64 = 200_000;
/// The most a search may skip.
pub(crate) const MAX_OFFSET: u64 = 1_000_000;

/// Message ids from these tools.
pub(crate) type Ids = Texts<1, MAX_IDS>;
/// Addresses or category names.
pub(crate) type Names = Texts<0, 0>;

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ListArgs {
    #[schema(
        description = "The mail account's name from mail_list. Optional when there is only one."
    )]
    pub(crate) account: Option<String>,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SearchArgs {
    #[schema(description = "Words or the server's query syntax, matched against the message.")]
    pub(crate) query: Option<String>,
    #[schema(description = "A sender's name or address.")]
    pub(crate) from: Option<String>,
    #[schema(description = "A recipient's name or address.")]
    pub(crate) to: Option<String>,
    #[schema(description = "Words in the subject.")]
    pub(crate) subject: Option<String>,
    #[schema(
        description = "A folder's path or name from mail_list, or inbox, sent, drafts, archive, deleted, junk. Default: every folder."
    )]
    pub(crate) folder: Option<String>,
    #[schema(description = "Received on or after this date (YYYY-MM-DD).")]
    pub(crate) after: Option<String>,
    #[schema(description = "Received on or before this date (YYYY-MM-DD).")]
    pub(crate) before: Option<String>,
    pub(crate) has_attachment: Option<bool>,
    pub(crate) unread: Option<bool>,
    pub(crate) flagged: Option<bool>,
    #[schema(description = "Default 25.")]
    pub(crate) limit: Option<Bounded<1, MAX_LIMIT>>,
    #[schema(description = "Skip this many, to read the next page.")]
    pub(crate) offset: Option<Bounded<0, MAX_OFFSET>>,
    #[schema(
        description = "The mail account's name from mail_list. Optional when there is only one."
    )]
    pub(crate) account: Option<String>,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ReadArgs {
    #[schema(description = "A message id from these tools. Give this, or message_id, or item_id.")]
    pub(crate) id: Option<String>,
    #[schema(
        description = "The message's Internet message id (its Message-ID header, like <abc@example.com>), which a mail program such as Outlook reports for the message it is showing. Searched in every account, or in `account`; the first account that has it answers."
    )]
    pub(crate) message_id: Option<String>,
    #[schema(
        description = "The message's item id as the mail server names it (an Exchange item id in its EWS form), searched like message_id. An Internet message id is the dependable name; use this one only when it is all you have."
    )]
    pub(crate) item_id: Option<String>,
    #[schema(description = "With message_id or item_id: look only in this account.")]
    pub(crate) account: Option<String>,
    #[schema(description = "Read the conversation, up to 20 messages.")]
    pub(crate) thread: Option<bool>,
    #[schema(description = "The most body characters of each message. Default 20000.")]
    pub(crate) max_chars: Option<Bounded<100, MAX_BODY>>,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct RelatedArgs {
    #[schema(description = "A message id from these tools. Give this, or message_id, or item_id.")]
    pub(crate) id: Option<String>,
    #[schema(
        description = "The message's Internet message id (its Message-ID header, like <abc@example.com>), which a mail program such as Outlook reports for the message it is showing. Searched in every account, or in `account`; the first account that has it answers."
    )]
    pub(crate) message_id: Option<String>,
    #[schema(
        description = "The message's item id as the mail server names it (an Exchange item id in its EWS form), searched like message_id. An Internet message id is the dependable name; use this one only when it is all you have."
    )]
    pub(crate) item_id: Option<String>,
    #[schema(description = "With message_id or item_id: look only in this account.")]
    pub(crate) account: Option<String>,
    #[schema(description = "Default 20.")]
    pub(crate) limit: Option<Bounded<1, MAX_LIMIT>>,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct DraftArgs {
    #[schema(description = "Addresses, for a new message.")]
    pub(crate) to: Option<Names>,
    pub(crate) cc: Option<Names>,
    pub(crate) bcc: Option<Names>,
    #[schema(description = "For a new message.")]
    pub(crate) subject: Option<String>,
    #[schema(description = "Plain text. For a reply, what you add above the quoted message.")]
    pub(crate) body: String,
    #[schema(description = "A message id to reply to.")]
    pub(crate) reply_to: Option<String>,
    #[schema(description = "With reply_to: reply to everyone.")]
    pub(crate) reply_all: Option<bool>,
    #[schema(
        description = "The mail account's name from mail_list. Optional when there is only one."
    )]
    pub(crate) account: Option<String>,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct MoveArgs {
    #[schema(
        description = "Message ids from mail_search, mail_related or mail_read. All from one account."
    )]
    pub(crate) ids: Ids,
    #[schema(
        description = "A folder's path or name from mail_list, or inbox, sent, drafts, archive, deleted, junk."
    )]
    pub(crate) folder: String,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ArchiveArgs {
    #[schema(
        description = "Message ids from mail_search, mail_related or mail_read. All from one account."
    )]
    pub(crate) ids: Ids,
}

/// A follow-up flag.
#[derive(FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub(crate) enum FlagArg {
    Flagged,
    Complete,
    #[map(rename = "none")]
    Cleared,
}

#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct UpdateArgs {
    #[schema(
        description = "Message ids from mail_search, mail_related or mail_read. All from one account."
    )]
    pub(crate) ids: Ids,
    #[schema(description = "true marks them read, false unread.")]
    pub(crate) read: Option<bool>,
    #[schema(description = "Follow-up flag.")]
    pub(crate) flag: Option<FlagArg>,
    pub(crate) add_categories: Option<Names>,
    pub(crate) remove_categories: Option<Names>,
}

/// A name and address as the agent reads them.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct PersonRow {
    pub(crate) name: Option<String>,
    pub(crate) address: String,
}

/// One message as a list shows it.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SummaryRow {
    pub(crate) id: String,
    pub(crate) subject: String,
    pub(crate) from: Option<PersonRow>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) to: Vec<PersonRow>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) cc: Vec<PersonRow>,
    pub(crate) received: Option<String>,
    pub(crate) unread: bool,
    pub(crate) has_attachments: bool,
    pub(crate) flagged: bool,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) categories: Vec<String>,
    pub(crate) preview: Option<String>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct FolderRow {
    pub(crate) path: String,
    pub(crate) messages: Option<u64>,
    pub(crate) unread: Option<u64>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AccountRow {
    pub(crate) name: String,
    pub(crate) backend: String,
    pub(crate) folders: Option<Vec<FolderRow>>,
    pub(crate) error: Option<String>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ListReply {
    pub(crate) accounts: Vec<AccountRow>,
}

/// An account a search could not read, and why.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SearchError {
    pub(crate) account: String,
    pub(crate) why: String,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SearchReply {
    pub(crate) results: Vec<SummaryRow>,
    pub(crate) more: bool,
    pub(crate) total: Option<u64>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) errors: Vec<SearchError>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AttachmentRow {
    pub(crate) name: String,
    pub(crate) size: Option<u64>,
    pub(crate) content_type: Option<String>,
}

/// One message read whole.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct MessageRow {
    #[map(flatten)]
    pub(crate) summary: SummaryRow,
    pub(crate) truncated: bool,
    pub(crate) body: String,
    pub(crate) attachments: Vec<AttachmentRow>,
    pub(crate) message_id: Option<String>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ThreadReply {
    pub(crate) thread: Vec<MessageRow>,
    pub(crate) older_not_shown: u64,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct RelatedRow {
    #[map(flatten)]
    pub(crate) summary: SummaryRow,
    pub(crate) related_by: Vec<String>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct RelatedReply {
    pub(crate) to: SummaryRow,
    pub(crate) results: Vec<RelatedRow>,
}

#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct DraftReply {
    pub(crate) saved: bool,
    pub(crate) sent: bool,
    pub(crate) draft: SummaryRow,
    #[map(rename = "where")]
    pub(crate) place: String,
}

/// A change that was made.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ChangedReply {
    pub(crate) changed: bool,
    pub(crate) messages: u64,
    pub(crate) what: Vec<String>,
}

/// A change the person did not allow.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct DeclinedReply {
    pub(crate) changed: bool,
    pub(crate) declined: bool,
    pub(crate) why: String,
}

/// An answer with the note every answer carries.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Noted<'a, R: ToValue> {
    #[map(flatten)]
    pub(crate) reply: &'a R,
    pub(crate) note: &'a str,
}

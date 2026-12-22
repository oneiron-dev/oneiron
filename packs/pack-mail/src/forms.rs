//! The pack's forms: the bodies of its rows, and the arguments and outputs of its verbs (inside the core's frame,
//! `core_pack_api::ActInput::args`), encoded with postcard. The core never reads them; [`names`] are their names
//! in the declaration.

use core_pack_api::Recipient;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("mail.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("mail.form.connect_args");
    pub const ACCOUNT_REF: Name = Name::new("mail.form.account_ref");
    pub const ACCOUNT_SEEN: Name = Name::new("mail.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("mail.form.accounts");
    pub const THREAD_QUERY: Name = Name::new("mail.form.thread_query");
    pub const THREADS: Name = Name::new("mail.form.threads");
    pub const THREAD_REF: Name = Name::new("mail.form.thread_ref");
    pub const MESSAGES: Name = Name::new("mail.form.messages");
    pub const FIND_QUERY: Name = Name::new("mail.form.find_query");
    pub const SEARCH_ARGS: Name = Name::new("mail.form.search_args");
    pub const SEARCH_OUTPUT: Name = Name::new("mail.form.search_output");
    pub const FOUND: Name = Name::new("mail.form.found");
    pub const ATTACHMENT_REF: Name = Name::new("mail.form.attachment_ref");
    pub const ATTACHMENT_BYTES: Name = Name::new("mail.form.attachment_bytes");
    pub const DRAFT_ARGS: Name = Name::new("mail.form.draft_args");
    pub const DRAFT_OUTPUT: Name = Name::new("mail.form.draft_output");
    pub const DRAFT_PARTS: Name = Name::new("mail.form.draft_parts");
    pub const OUTGOING_REF: Name = Name::new("mail.form.outgoing_ref");
    pub const DRAFT_VIEW: Name = Name::new("mail.form.draft_view");
    pub const SEND_ARGS: Name = Name::new("mail.form.send_args");
    pub const SEND_OUTPUT: Name = Name::new("mail.form.send_output");
    /// The contract's own form: `core_pack_api::OutcomeTold`.
    pub const OUTCOME_TOLD: Name = Name::new("mail.form.outcome_told");
    pub const FETCH_OUTPUT: Name = Name::new("mail.form.fetch_output");
    pub const IMPORT_ARGS: Name = Name::new("mail.form.import_args");
    pub const IMPORT_OUTPUT: Name = Name::new("mail.form.import_output");
    /// The contract's own forms of a request and its answer: `core_pack_api::RequestFrame`, `FarAnswer`.
    pub const REQUEST_FRAME: Name = Name::new("mail.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("mail.form.far_answer");
}

// ---------------------------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------------------------

/// `mail.account`: one connected account. `login` is the HANDLE of its kept login, an id; the pack never holds
/// the value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub address: String,
    pub service: Name,
    pub login: Id,
    pub connected: bool,
}

/// `mail.cursor`: where the copy of one account stands. Committed with the changes it covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CursorRow {
    /// The service's anchor, taken before any listing: the changes after it are read by the change feed.
    pub anchor: Option<String>,
    /// The page of the listing the copy is on; `None` with `listed`: the listing is done.
    pub page: Option<String>,
    pub listed: bool,
    /// The copy rests until this moment (the service answered "too many requests", or a quota window is spent).
    pub rests_until: Option<Moment>,
    /// The start of the minute the pace counts in, and the units spent in it.
    pub minute_from: Moment,
    pub minute_units: u64,
    /// The start of the day the pace counts in, and the units and bytes spent in it.
    pub day_from: Moment,
    pub day_units: u64,
    pub day_bytes: u64,
    /// The word the account's last step ended in when the service refused it; `None` after a step that went through.
    pub refused_with: Option<Name>,
    /// How many messages the service said the mailbox holds when the copy took its anchor, and how many the copy
    /// has landed since.
    pub mailbox_holds: Option<u64>,
    pub landed: u64,
    /// Set while a listing follows a lost anchor, and through the settling after it: the moment the anchor was lost.
    /// (This row is written positionally, as all rows of the pack are: a field is always written, never skipped
    /// when it is empty, or the fields after it would be read in its place.)
    pub relist_since: Option<Moment>,
    /// Set while the copies that listing did not name are settled: the last id asked of the service (empty at
    /// the start of the settling).
    pub settled_to: Option<String>,
    /// Where the copy stands inside the page of the change feed it is on, when one window of the pace did not pay
    /// for the whole page: how many of the page's added messages and how many of its label changes are applied
    /// and committed. Both are zero at the start of a page.
    pub feed_done: (u32, u32),
}

/// The labelled state of one message's copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyState {
    /// The service holds the message and the vault holds its copy.
    Present,
    /// The service deleted the message; the vault keeps the copy, labelled.
    DeletedAtService,
    /// The service deleted the message and the copy was forgotten with it.
    Forgotten,
    /// The service deleted the message and the pack asked the core to delete the copy: the Owner's word is awaited
    /// (a delete is one-way), and the delete happens when he gives it.
    ForgetAsked,
}

/// `mail.message_state`: by account and the service's id of the message, by account and a fingerprint of what the
/// message says, and by the id of a record that another took the place of. No content: ids and a label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageStateRow {
    /// The record the message landed as.
    pub record: Id,
    pub state: CopyState,
    /// When the state was last learned.
    pub learned: Moment,
}

/// The life of an outgoing message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutgoingState {
    Drafted,
    /// The send was admitted and journalled; its outcome is not heard yet.
    Sending,
    Sent,
    Failed,
    /// Nobody could confirm the send: it may have happened. The pack does not send it again.
    NotConfirmed,
    Discarded,
}

/// `mail.outgoing`: one outgoing message, keyed by its id. It holds ids, a state and moments and no content: the
/// words, the subject and the recipients are in the record of its current draft revision, where an erase reaches
/// them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingRow {
    pub account: Id,
    /// The handle of the account's kept login when the current revision was drafted: what an approval covers of
    /// the account. A send under another login is refused.
    pub login: Id,
    /// The number of the current draft revision, and the record that revision is.
    pub revision: u32,
    pub draft: Id,
    /// The message this one answers (its record), when it is a reply.
    pub answers: Option<Id>,
    pub state: OutgoingState,
    /// The act that sent it and the number of its request, once it is sending.
    pub sent_under: Option<(Id, u32)>,
    /// The RFC Message-ID the send carries (without angle brackets), made for the sending act.
    pub message_id: Option<String>,
    /// What the mail service named the sent message and its thread.
    pub provider_id: Option<String>,
    pub provider_thread: Option<String>,
    /// The word a failed send ended with.
    pub failed_with: Option<Name>,
    pub settled_at: Option<Moment>,
}

/// `mail.search_log`: one use of the search across every mailbox, keyed by the act. No word of the query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchLogRow {
    pub by: Id,
    pub at: Moment,
    pub hits: u32,
}

/// `mail.import`: how far the import of one archive has come, by account and the archive's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportRow {
    /// The offset in the archive the next step starts from.
    pub next: u64,
    pub landed: u64,
}

// ---------------------------------------------------------------------------------------------
// Arguments and outputs
// ---------------------------------------------------------------------------------------------

/// `mail.account.connect`: the account's address, its service and the id of its kept login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectArgs {
    pub address: String,
    pub service: Name,
    pub login: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRef {
    pub account: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub account: Id,
    pub address: String,
    pub service: Name,
    pub connected: bool,
    /// The word the account's last copy step was refused with (a login the service refuses, an answer that does
    /// not read); `None` when the last step went through or none ran yet.
    pub refused_with: Option<Name>,
    /// How many messages the copy has landed, and an estimate of the minutes the rest of the copy takes at the
    /// pace in force (the mailbox's size as the service said it at the first step); `None` before that step.
    pub landed: u64,
    pub copy_minutes_left: Option<u64>,
}

/// `mail.thread.list`: the newest threads at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ThreadQuery {
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSeen {
    pub thread: String,
    pub subject: String,
    pub messages: u32,
    pub newest: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRef {
    pub thread: String,
}

/// One message as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSeen {
    pub message: Id,
    pub thread: String,
    pub from: String,
    pub subject: String,
    pub date: Option<Moment>,
    pub text: String,
    pub attachments: Vec<AttachmentSeen>,
}

/// The description of one attachment of a message: no bytes. `part` says where in the message the bytes are, for
/// a later read of them from the service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentSeen {
    pub part: String,
    pub name: String,
    pub content_type: String,
    pub len: u64,
}

/// `mail.message.find`: the words to search for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindQuery {
    pub words: String,
    pub count: Option<u32>,
}

/// `mail.attachment.read`: one attachment of one message, by the part its description names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRef {
    pub message: Id,
    pub part: String,
}

/// `mail.message.search`: a query in the mail service's own search language, for one account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchArgs {
    pub account: Id,
    pub query: String,
    pub count: Option<u32>,
}

/// What a search of the service did: how many messages the service found, and how many of them landed now.
/// The messages themselves are read with `mail.message.find`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SearchOutput {
    pub found: u32,
    pub landed: u32,
    pub already_here: u32,
    /// The search did not finish: the service answered "too many requests", or the minute's units were spent
    /// before the listing or while its messages landed. The account rests until this moment, and `found` is then no
    /// count of what the service holds.
    pub rests_until: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageFound {
    pub message: MessageSeen,
    pub score: f32,
}

/// `mail.draft.put`: a new outgoing message (`outgoing: None`) or the next revision of one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftArgs {
    pub outgoing: Option<Id>,
    pub account: Id,
    pub recipients: Vec<Recipient>,
    pub subject: String,
    pub text: String,
    pub answers: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftOutput {
    pub outgoing: Id,
    pub revision: u32,
}

/// `mail.draft.put_parts` takes it and `mail.draft.read_parts` answers it: the parts of one revision of a draft.
/// As an input, `revision` is the revision the caller read (another is refused) and the parts are those of the
/// NEXT revision, which keeps the words; as an output, it is the current revision and its parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftParts {
    pub outgoing: Id,
    pub revision: u32,
    pub calendar: Option<CalendarPart>,
    pub attachments: Vec<AttachedFile>,
}

/// What an invitation's calendar text asks of the one who reads it (RFC 5546), as the wire's `method` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CalendarMethod {
    Request,
    Cancel,
    Reply,
}

impl CalendarMethod {
    /// The method as the `Content-Type` of the part writes it.
    pub fn wire(self) -> &'static str {
        match self {
            CalendarMethod::Request => "REQUEST",
            CalendarMethod::Cancel => "CANCEL",
            CalendarMethod::Reply => "REPLY",
        }
    }

    pub fn of_wire(name: &str) -> Option<CalendarMethod> {
        match name {
            "REQUEST" => Some(CalendarMethod::Request),
            "CANCEL" => Some(CalendarMethod::Cancel),
            "REPLY" => Some(CalendarMethod::Reply),
            _ => None,
        }
    }
}

/// The one calendar part of a draft: sent as a `text/calendar` alternative beside the text, its bytes as handed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarPart {
    pub method: CalendarMethod,
    /// The calendar text (UTF-8).
    pub text: Vec<u8>,
    /// The rows the caller made the text from (rows its act is shown); empty for text that came from no row of
    /// the vault. The erase of one of them takes the draft's parts, and a send approved with them does not leave.
    /// It is the caller's word: nothing checks it against the bytes (NOTES.md, "The sources of a part").
    pub written_from: Vec<RowKey>,
}

/// One attachment of a draft.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachedFile {
    pub name: String,
    /// `type/subtype`, no parameter.
    pub media_type: String,
    pub bytes: Vec<u8>,
    /// The rows the caller made the bytes from, as [`CalendarPart::written_from`].
    pub written_from: Vec<RowKey>,
}

/// The parts of one revision of a draft as they are stored in the table `mail.draft_parts`: at the key of the
/// outgoing message's id followed by the revision record's id, written from that record and from the parts'
/// `written_from`. Only the current revision's row stands (a new revision deletes the earlier one in its batch);
/// the revision's record names it by [`PartsRow::hash`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PartsRow {
    pub calendar: Option<CalendarPart>,
    pub attachments: Vec<AttachedFile>,
}

impl PartsRow {
    pub fn is_empty(&self) -> bool {
        self.calendar.is_none() && self.attachments.is_empty()
    }

    /// Every row the parts were written from, once each, in key order.
    pub fn sources(&self) -> Vec<RowKey> {
        let all = self.calendar.iter().flat_map(|c| &c.written_from).chain(self.attachments.iter().flat_map(|f| &f.written_from));
        all.cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    }

    /// The hash a revision names its parts by: of every byte, name, type, method and source of them.
    pub fn hash(&self) -> Id {
        Id::of(crate::purposes::DRAFT, &[b"parts", &postcard::to_allocvec(self).unwrap_or_default()])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingRef {
    pub outgoing: Id,
}

/// `mail.draft.read`: the outgoing message as it stands. `version` is the version of its row: a send names it, so
/// that an approval covers exactly these words and recipients.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftView {
    pub outgoing: Id,
    pub version: Id,
    pub revision: u32,
    /// The record the current revision is, and the version of that record's row: what an approval covers of the
    /// words. A send names both versions.
    pub draft: Id,
    pub draft_version: Id,
    pub state: OutgoingState,
    pub recipients: Vec<Recipient>,
    pub subject: String,
    pub text: String,
    pub message_id: Option<String>,
    pub provider_id: Option<String>,
    /// The method of the calendar part the current revision carries, if it carries one; with `files`, what an
    /// approval of that revision covers beside its words (the bytes: `mail.draft.read_parts`).
    pub calendar_method: Option<CalendarMethod>,
    /// Each file the current revision carries, in the order it is sent (their count is the length).
    pub files: Vec<FileShown>,
}

/// One file of a draft as an approval shows it: its name, its media type and its size in bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileShown {
    pub name: String,
    pub media_type: String,
    pub size: u64,
}

/// `mail.message.send`: the outgoing message and the version of its row that is approved. The recipients are in
/// the frame (`ActInput::recipients`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendArgs {
    pub outgoing: Id,
    pub version: Id,
    /// The version of the draft revision's record that is approved (`DraftView::draft_version`).
    pub draft_version: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendOutput {
    pub outgoing: Id,
    pub message_id: String,
}

/// What one run of the fetch job did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FetchOutput {
    pub accounts: u32,
    pub landed: u32,
    pub already_here: u32,
    pub skipped: u32,
    /// The accounts whose step the mail service refused, each with the word it ended in.
    pub refused: Vec<(Id, Name)>,
}

/// `mail.archive.import`: one bounded stretch of an mbox archive, as the host reads it, for one account. The host
/// names the archive and says where in it the stretch starts; a stretch holds whole messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportArgs {
    pub account: Id,
    pub archive: String,
    pub from: u64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportOutput {
    pub landed: u32,
    pub already_here: u32,
    /// The messages larger than the Setting `mail.import.bounds` lets in (its entry `message`): not landed.
    pub too_large: u32,
    /// The messages of the stretch that do not read as mail: not landed.
    pub unreadable: u32,
    /// Where the next stretch starts.
    pub next: u64,
}

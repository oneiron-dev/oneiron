//! The **mail** pack: a person's mail accounts copied into the vault's Memory, found, drafted and sent.
//!
//! The one decision it hides: what a piece of mail is in the vault. A message is a record of Memory's (found by the
//! core's search, reached by an erase), a draft is a record for each revision, and an outgoing message is a row with
//! a life of its own that the outcome of its send settles.
//!
//! A host adds the pack with two calls: [`declaration`] (the data the core carries it by) and [`body`] (the compiled
//! body). The pack builds the RFC 5322 bytes of a send and the description of each request ([`wire::gmail`], a
//! module of this one pack); the Grant, the ask, the bound envelope, the one send, the login and its renewal are the
//! core's. The pack holds no client, no socket and no credential.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`ports`] and [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration item by item; `body/` is one module per group of verbs; `parse/` is the pure
//! readers and writers of mail bytes; `wire/` is the pure shapes of a mail service's requests and answers.

mod body;
mod declaration;
pub mod forms;
pub mod parse;
pub mod wire;

#[cfg(test)]
mod tests;

pub use body::{MailBody, account_id};
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("mail");

/// Its kinds of row, and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A connected account: its address, its service and the id of its kept login (never a value).
    pub const ACCOUNT: Name = Name::new("mail.account");
    /// Where the copy of an account stands: the service's anchor, the page it is on, what it has spent.
    pub const CURSOR: Name = Name::new("mail.cursor");
    /// A message that landed: a record of Memory's shape, in Memory's record table. The descriptions of its
    /// attachments (name, type, length; no bytes) are a field of the record, so an erase takes them with it.
    pub const MESSAGE: Name = Name::new("mail.message");
    /// The labelled state of one message's copy, by account and the service's id: it holds no content, so it stays
    /// when the message is erased and a refetch does not land the message again.
    pub const MESSAGE_STATE: Name = Name::new("mail.message_state");
    /// One revision of a draft: a record of Memory's shape.
    pub const DRAFT: Name = Name::new("mail.draft");
    /// An outgoing message: its current revision, its recipients, its send and the send's settlement.
    pub const OUTGOING: Name = Name::new("mail.outgoing");
    /// The parts of one revision of a draft (its calendar part, its files), keyed by the outgoing message's id and
    /// the revision record's id; only the current revision's stands. It goes with the erase of the outgoing row, of
    /// the revision's record and of a row a part was written from.
    pub const DRAFT_PARTS: Name = Name::new("mail.draft_parts");
    /// How far the import of one mail archive has come.
    pub const IMPORT: Name = Name::new("mail.import");
    /// One use of the search across every mailbox: who, when and how many hits. No word of the query.
    pub const SEARCH_LOG: Name = Name::new("mail.search_log");

    pub const TABLE_ACCOUNT: Name = Name::new("mail.account");
    pub const TABLE_CURSOR: Name = Name::new("mail.cursor");
    pub const TABLE_MESSAGE_STATE: Name = Name::new("mail.message_state");
    pub const TABLE_OUTGOING: Name = Name::new("mail.outgoing");
    pub const TABLE_DRAFT_PARTS: Name = Name::new("mail.draft_parts");
    pub const TABLE_IMPORT: Name = Name::new("mail.import");
    pub const TABLE_SEARCH_LOG: Name = Name::new("mail.search_log");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const ACCOUNT_CONNECT: Name = Name::new("mail.account.connect");
    pub const ACCOUNT_DISCONNECT: Name = Name::new("mail.account.disconnect");
    pub const ACCOUNT_LIST: Name = Name::new("mail.account.list");
    pub const THREAD_LIST: Name = Name::new("mail.thread.list");
    pub const THREAD_READ: Name = Name::new("mail.thread.read");
    pub const MESSAGE_FIND: Name = Name::new("mail.message.find");
    /// Asks the mail service for the messages a query finds and lands those the vault does not hold yet: how
    /// mail comes in for an account whose copy is "search only".
    pub const MESSAGE_SEARCH: Name = Name::new("mail.message.search");
    pub const DRAFT_PUT: Name = Name::new("mail.draft.put");
    pub const DRAFT_READ: Name = Name::new("mail.draft.read");
    pub const DRAFT_DISCARD: Name = Name::new("mail.draft.discard");
    /// Sets the parts of a draft (one calendar part, attachments): the next revision, with the same words.
    pub const DRAFT_PUT_PARTS: Name = Name::new("mail.draft.put_parts");
    /// The parts of the current revision of a draft: what an approval of that revision covers beside its words.
    pub const DRAFT_READ_PARTS: Name = Name::new("mail.draft.read_parts");
    /// The send verb: one revision of one outgoing message leaves to the recipients its frame names.
    pub const MESSAGE_SEND: Name = Name::new("mail.message.send");
    /// The entry that hears the outcome of a send. Only the core calls it.
    pub const MESSAGE_OUTCOME: Name = Name::new("mail.message.outcome");
    /// The bytes of one attachment, read from the mail service when it is opened. The vault keeps none of them.
    pub const ATTACHMENT_READ: Name = Name::new("mail.attachment.read");
    /// The search across every mailbox the caller's scope reaches, in every place. Off until the Owner switches
    /// `mail.search.organisation_wide` on; each use is logged in the commit that answers it.
    pub const SEARCH_ORGANISATION: Name = Name::new("mail.search.organisation");
    /// The import of a mail archive the host hands over as bounded bytes.
    pub const ARCHIVE_IMPORT: Name = Name::new("mail.archive.import");
}

/// The job that runs one bounded fetch step for every connected account. It is also a verb of this name.
pub const JOB_FETCH: Name = Name::new("mail.fetch");

/// Its effects. None is guarded: the guard before a send is Check-in's class of the send verb.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ACCOUNT_ROWS: Name = Name::new("mail.account_rows");
    pub const MESSAGE_ROWS: Name = Name::new("mail.message_rows");
    pub const DRAFT_ROWS: Name = Name::new("mail.draft_rows");
    pub const SEND: Name = Name::new("mail.send");
    pub const SEARCH_LOG_ROWS: Name = Name::new("mail.search_log_rows");
}

/// The port through which a request to the mail service leaves, and its operations. The base host fills it.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const SERVICE: Name = Name::new("mail.service");
    /// The service's anchor for an account (Gmail: the profile's history id). A read outside.
    pub const ANCHOR: Name = Name::new("mail.service.anchor");
    /// One page of a listing of message ids. A read outside.
    pub const LIST: Name = Name::new("mail.service.list");
    /// One message, whole. A read outside.
    pub const GET: Name = Name::new("mail.service.get");
    /// The changes since an anchor. A read outside.
    pub const HISTORY: Name = Name::new("mail.service.history");
    /// One send. An effect outside; the far side can be asked what became of it by its Message-ID.
    pub const SEND: Name = Name::new("mail.service.send");
}

/// Its Setting keys. Every number the old code held as a constant is one of these, with that number as its default.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How far one connected account is trusted as a SOURCE, `standard` until it is set: a name at the account's own
    /// row. NORMAL, and no permission: no fetch or send reads it.
    pub const SOURCE_LEVEL: Name = Name::new("mail.source.level");
    /// The cadence of the fetch job.
    pub const FETCH_EVERY: Name = Name::new("mail.fetch.every");
    /// What is copied of an account: all of it, the recent part, or only what a search finds.
    pub const COPY_KEEP: Name = Name::new("mail.copy.keep");
    /// How many days back a copy of the recent part reaches.
    pub const COPY_RECENT_DAYS: Name = Name::new("mail.copy.recent_days");
    /// The service's labels whose mail the copy leaves out (Trash and spam). A search that asks for it lands it.
    pub const COPY_SKIP_LABELS: Name = Name::new("mail.copy.skip_labels");
    /// How many messages one fetch step lists and reads.
    pub const COPY_PAGE_SIZE: Name = Name::new("mail.copy.page_size");
    /// Whether a copy is forgotten when the service deletes its message; off: the copy is kept and labelled.
    pub const COPY_FORGET_WHEN_SERVICE_DELETES: Name = Name::new("mail.copy.forget_when_service_deletes");
    /// The pace of a copy: the service's quota units a minute the change feed may spend, and the copy's share.
    pub const PACE_UNITS_A_MINUTE: Name = Name::new("mail.pace.units_a_minute");
    pub const PACE_COPY_UNITS_A_MINUTE: Name = Name::new("mail.pace.copy_units_a_minute");
    /// What one request of each sort costs of the service's quota, in its units: the pace counts these.
    pub const PACE_REQUEST_UNITS: Name = Name::new("mail.pace.request_units");
    /// The megabytes a day a copy may read.
    pub const PACE_MEGABYTES_A_DAY: Name = Name::new("mail.pace.megabytes_a_day");
    /// The units a day one copying account may spend.
    pub const PACE_UNITS_A_DAY: Name = Name::new("mail.pace.units_a_day");
    /// How long a copy rests after the service answers "too many requests".
    pub const PACE_REST_AFTER_RATE_LIMIT_MS: Name = Name::new("mail.pace.rest_after_rate_limit_ms");
    /// How many threads or messages a read gives when the caller names no number.
    pub const LIST_DEFAULT_COUNT: Name = Name::new("mail.list.default_count");
    /// The bounds of the parser, a map: `depth` (the nesting, 32), and `parts` of one message and `fields` of one part,
    /// which are not set. An entry the map does not name is no bound.
    pub const PARSE_BOUNDS: Name = Name::new("mail.parse.bounds");
    /// The bounds of one send, a map: the bytes of its `subject` and of its `body`, the `references` it carries. None is
    /// set: a send is as long as it was written.
    pub const SEND_BOUNDS: Name = Name::new("mail.send.bounds");
    /// The bounds of an archive's import, a map: the bytes of one `message` and of one `line`. None is set.
    pub const IMPORT_BOUNDS: Name = Name::new("mail.import.bounds");
    /// The most recipients a reply names by itself; past it the reply is refused, never cut.
    pub const REPLY_MAX_RECIPIENTS: Name = Name::new("mail.reply.max_recipients");
    /// Whether an Owner's whole-vault export carries the members' own mailboxes. Starts RISKY.
    pub const EXPORT_MEMBERS_MAILBOXES: Name = Name::new("mail.export.members_mailboxes");
    /// Whether the search across every mailbox (`mail.search.organisation`) is open. Starts RISKY, and off.
    pub const SEARCH_ORGANISATION_WIDE: Name = Name::new("mail.search.organisation_wide");
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    pub const ACCOUNT: Purpose = Purpose::new("mail.account");
    pub const OUTGOING: Purpose = Purpose::new("mail.outgoing");
    /// The origin of a message's record: the account and the id its service (or its archive) names it by.
    pub const MESSAGE: Purpose = Purpose::new("mail.message");
    /// The origin of a draft revision's record: the outgoing message and the revision's number.
    pub const DRAFT: Purpose = Purpose::new("mail.draft");
    /// The fingerprint two copies of one message share: its RFC Message-ID and its words.
    pub const CONTENT: Purpose = Purpose::new("mail.content");
    /// The Message-ID of a send is drawn from its act and its revision under `parse::MESSAGE_ID`; the boundary of a
    /// send with an HTML alternative under `parse::BODY_BOUNDARY`.
    pub const ALL: &[Purpose] = &[ACCOUNT, OUTGOING, MESSAGE, DRAFT, CONTENT, crate::parse::MESSAGE_ID, crate::parse::BODY_BOUNDARY];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The arguments do not read as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("mail.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("mail.no_such_entry");
    pub const NO_SUCH_ACCOUNT: Name = Name::new("mail.no_such_account");
    pub const ACCOUNT_EXISTS: Name = Name::new("mail.account_exists");
    pub const NOT_CONNECTED: Name = Name::new("mail.not_connected");
    pub const BAD_ADDRESS: Name = Name::new("mail.bad_address");
    pub const NO_SUCH_OUTGOING: Name = Name::new("mail.no_such_outgoing");
    /// No message with that id is shown here, the service no longer has it, or it has no such attachment.
    pub const NO_SUCH_ATTACHMENT: Name = Name::new("mail.no_such_attachment");
    /// The outgoing message was written by another act since the version a send names (a new revision, a
    /// discard): the send is not made under the earlier approval.
    pub const DRAFT_CHANGED: Name = Name::new("mail.draft_changed");
    /// The account's kept login is another than the one the draft was written under: the send is not made under
    /// the earlier approval; a new revision is drafted under the account as it is.
    pub const ACCOUNT_CHANGED: Name = Name::new("mail.account_changed");
    /// The message a reply answers is not there any more: the reply is not sent without it.
    pub const ANSWERED_MESSAGE_GONE: Name = Name::new("mail.answered_message_gone");
    /// The outgoing message is not in a state the verb acts on (a sent one is not sent again).
    pub const WRONG_STATE: Name = Name::new("mail.wrong_state");
    pub const NO_RECIPIENT: Name = Name::new("mail.no_recipient");
    /// A message's bytes do not read as mail.
    pub const MESSAGE_UNREADABLE: Name = Name::new("mail.message_unreadable");
    /// The mail service's answer does not read as its declared form.
    pub const ANSWER_UNREADABLE: Name = Name::new("mail.answer_unreadable");
    /// The mail service answered with a server's error (a 500, a 503): it passes, and the account does not rest.
    pub const SERVICE_ERROR: Name = Name::new("mail.service_error");
    /// The kept login opens another mailbox than the one the account names: nothing of it is copied.
    pub const WRONG_MAILBOX: Name = Name::new("mail.wrong_mailbox");
    /// The mail service refused the kept login.
    pub const LOGIN_REFUSED: Name = Name::new("mail.login_refused");
    /// The mail service says its anchor is too old: the copy starts again from a listing.
    pub const ANCHOR_TOO_OLD: Name = Name::new("mail.anchor_too_old");
    /// The search across every mailbox is off: the Setting `mail.search.organisation_wide` lets it through.
    pub const ORGANISATION_SEARCH_OFF: Name = Name::new("mail.organisation_search_off");
    /// A search of the service whose parentheses do not balance: it would close the group the wire puts it in.
    pub const BAD_QUERY: Name = Name::new("mail.bad_query");
    /// The mail service answered "too many requests": the copy rests.
    pub const RATE_LIMITED: Name = Name::new("mail.rate_limited");
    /// The mail service answered a send with a success that names no message: the send is not confirmed.
    pub const SENT_NOT_PROVED: Name = Name::new("mail.sent_not_proved");
    /// Not carried yet: IMAP and SMTP need an account-bound session the seams do not have.
    pub const WIRE_NOT_CARRIED: Name = Name::new("mail.wire_not_carried");
    /// A draft names more attachments than one draft carries.
    pub const TOO_MANY_ATTACHMENTS: Name = Name::new("mail.too_many_attachments");
    /// One part of a draft (its calendar text, or one file) is larger than one part may be.
    pub const PART_TOO_LARGE: Name = Name::new("mail.part_too_large");
    /// The parts of a draft are together larger than one draft carries.
    pub const PARTS_TOO_LARGE: Name = Name::new("mail.parts_too_large");
    /// A file name that is empty, too long, or holds a control character or a path separator.
    pub const BAD_FILE_NAME: Name = Name::new("mail.bad_file_name");
    /// A media type that is not `type/subtype` in ASCII and nothing more.
    pub const BAD_MEDIA_TYPE: Name = Name::new("mail.bad_media_type");
    /// A calendar text that is empty or not UTF-8.
    pub const BAD_CALENDAR_TEXT: Name = Name::new("mail.bad_calendar_text");
    pub const ERROR_WORDS: &[Name] = &[
        TOO_MANY_ATTACHMENTS, PART_TOO_LARGE, PARTS_TOO_LARGE, BAD_FILE_NAME, BAD_MEDIA_TYPE, BAD_CALENDAR_TEXT,
        INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_ACCOUNT, ACCOUNT_EXISTS, NOT_CONNECTED, BAD_ADDRESS, NO_SUCH_OUTGOING,
        NO_SUCH_ATTACHMENT,
        WRONG_STATE, NO_RECIPIENT, MESSAGE_UNREADABLE, ANSWER_UNREADABLE, SERVICE_ERROR,
        LOGIN_REFUSED, WRONG_MAILBOX, ANCHOR_TOO_OLD, BAD_QUERY, ORGANISATION_SEARCH_OFF, RATE_LIMITED, WIRE_NOT_CARRIED,
        SENT_NOT_PROVED, DRAFT_CHANGED, ACCOUNT_CHANGED, ANSWERED_MESSAGE_GONE,
    ];
}

/// The first mail service, by the name an account row holds.
pub const SERVICE_GMAIL: Name = Name::new("mail.gmail");

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> MailBody {
    MailBody::new()
}

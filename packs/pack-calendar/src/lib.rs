//! The **calendar** pack: what an event is in the vault and how the same event is known across systems.
//!
//! The one decision it hides: an event is ONE kind, whether it was found in talk, made by hand or read from a
//! calendar service. It is an Entity of Memory's with a document (its summary and description); every fact of it
//! (its origin, its time as it was said, its zone, its rule, its attendees, its status, its passports) is a Claim
//! about it. Occurrences and busy time are worked out at each read and never stored.
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. Each service's wire is a connector pack
//! behind the port [`ports::WIRE`]; an invitation leaves through mail's send verb. The pack holds no client, no
//! socket and no credential.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`ports`] and [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration item by item; `forms.rs` is every form; `body/` is one module per group of
//! verbs; the other modules are pure (values in, values out) and are listed in `PORTED.md`.

mod body;
mod declaration;
pub mod forms;

pub mod busy;
pub mod calendar_error;
pub mod claim_checks;
pub mod claim_text;
pub mod claim_values;
pub mod disclosure_rung;
pub mod event_facts;
pub mod ics;
pub mod import_values;
pub mod occurrences;
pub mod passport_decision;
pub mod series;
pub mod tz;
pub mod windows_zones;

#[cfg(test)]
mod tests;

pub use body::CalendarBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("calendar");

/// Its kinds of row. A claim's kind and its predicate are one name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An event: an Entity of Memory's with a text document (the summary, then the description).
    pub const EVENT: Name = Name::new("calendar.event");
    /// Where the event came from: `dreamer`, `native` or `imported`. Written in the commit that makes the event.
    pub const ORIGIN: Name = Name::new("calendar.origin");
    pub const TIME_KIND: Name = Name::new("calendar.time_kind");
    pub const WALL_TIME: Name = Name::new("calendar.wall_time");
    pub const TZ: Name = Name::new("calendar.tz");
    pub const RRULE: Name = Name::new("calendar.rrule");
    pub const SERIES_MASTER: Name = Name::new("calendar.series_master");
    pub const SERIES_EXCEPTION: Name = Name::new("calendar.series_exception");
    pub const SUCCESSOR: Name = Name::new("calendar.successor");
    pub const ATTENDEE: Name = Name::new("calendar.attendee");
    pub const MEETING_LINK: Name = Name::new("calendar.meeting_link");
    /// Confirmed or cancelled, with its basis: said by the organiser, absent from a whole view, or changed here.
    pub const STATUS: Name = Name::new("calendar.status");
    /// How one system knows the event: system, UID, revision, content hash, direction, when seen, present or not.
    pub const PASSPORT: Name = Name::new("calendar.passport");
    /// The claims of an event, in the order a read folds them.
    pub const CLAIMS: [Name; 12] = [ORIGIN, TIME_KIND, WALL_TIME, TZ, RRULE, SERIES_MASTER, SERIES_EXCEPTION, SUCCESSOR, ATTENDEE, MEETING_LINK, STATUS, PASSPORT];
    /// The calendar text of one event as it came or as it was sent, byte for byte: a row keyed by the event's
    /// stored id, then `/text/`, then the system; it goes with the event's erase.
    pub const SOURCE_TEXT: Name = Name::new("calendar.source_text");
    /// One calendar at one service: the connector pack that speaks to it, its mode, its cursor.
    pub const ACCOUNT: Name = Name::new("calendar.account");
    /// One push of one event to one account's calendar: ids, a state and moments, no word of the event. Keyed by
    /// the event's stored id, then the account's; written from the event, so it goes with the event's erase.
    pub const PUSH_STATE: Name = Name::new("calendar.push_state");
    /// One invitation of one event through one mail account: mail's outgoing message, the SEQUENCE and the content
    /// hash of the text, the version of the event it was written from, a moment. No word of the event. Keyed by
    /// the event's stored id, then the mail account's; written from the event, so it goes with the event's erase.
    pub const INVITE_STATE: Name = Name::new("calendar.invite_state");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const READ: Name = Name::new("calendar.read");
    /// How each system knows one event: its passports, admitted or waiting.
    pub const PASSPORT_READ: Name = Name::new("calendar.passport.read");
    pub const OCCURRENCES: Name = Name::new("calendar.occurrences");
    pub const BUSY: Name = Name::new("calendar.busy");
    /// The occurrences of a window with their titles and times, and nothing else of an event.
    pub const TITLES: Name = Name::new("calendar.titles");
    pub const EVENT_PUT: Name = Name::new("calendar.event.put");
    pub const EVENT_CANCEL: Name = Name::new("calendar.event.cancel");
    pub const IMPORT: Name = Name::new("calendar.import");
    /// What waits for the review of one source, with the version a settle names.
    pub const REVIEW_LIST: Name = Name::new("calendar.review.list");
    pub const REVIEW_SETTLE: Name = Name::new("calendar.review.settle");
    pub const ACCOUNT_ATTACH: Name = Name::new("calendar.account.attach");
    pub const ACCOUNT_DETACH: Name = Name::new("calendar.account.detach");
    /// Holds an attached account out of service: its pull is disarmed until its attach takes it up again.
    pub const ACCOUNT_PAUSE: Name = Name::new("calendar.account.pause");
    /// One pull of one attached account through its connector. Also the job armed for each account.
    pub const PULL: Name = Name::new("calendar.pull");
    /// The event as it stands, written to the calendar of one account that is attached both ways: a send.
    pub const PUSH: Name = Name::new("calendar.push");
    /// The look-up that settles a push whose outcome is not known. Also the job armed for each push.
    pub const PUSH_SETTLE: Name = Name::new("calendar.push.settle");
    /// The pack's own work that hands the text of one committed push to the connector: one piece for each
    /// approved push, tried by the core. Only the core calls it.
    pub const PUSH_WRITE: Name = Name::new("calendar.push.write");
    /// The pack's own work that settles what a pull or the look-up of a push landed waiting from an account whose
    /// import Setting reads as set: only what Memory approved. Only the core calls it.
    pub const PULL_SETTLE: Name = Name::new("calendar.pull.settle");
    /// The send verb of an invitation: one revision of one event to the recipients its frame names. It writes a
    /// draft of mail's with the calendar text as its part, written from the event, and calls mail's own send.
    pub const INVITE_SEND: Name = Name::new("calendar.invite.send");
}

/// Its effects: the rows of the pack, a read of a far calendar, and a text handed to a connector to write there.
/// What leaves the vault leaves through mail's send verb or a connector.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("calendar.rows");
    /// A read of the far calendar through the port `calendar.wire`: what a pull does beside writing rows.
    pub const WIRE_READ: Name = Name::new("calendar.wire_read");
    /// What a push hands to the connector to write at the service: the text of an event, shown to whoever reads
    /// that calendar there. Guarded: a push is a send.
    pub const SENT_OUTSIDE: Name = Name::new("calendar.sent_outside");
    /// The text of a push that was approved and committed, handed to the connector's own entry by a try of the
    /// pack's work. The send was judged at `calendar.push`, where the guarded effect is named; what leaves the
    /// vault leaves by the connector's entry, which the Gate judges by itself.
    pub const WIRE_HANDED: Name = Name::new("calendar.wire_handed");
}

/// The port a connector pack fills, one pack for each account (the account's row names it), and its six members.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const WIRE: Name = Name::new("calendar.wire");
    pub const DISCOVER: Name = Name::new("calendar.wire.discover");
    pub const LIST: Name = Name::new("calendar.wire.list");
    pub const FETCH: Name = Name::new("calendar.wire.fetch");
    pub const PUT: Name = Name::new("calendar.wire.put");
    pub const REMOVE: Name = Name::new("calendar.wire.remove");
    pub const LOOK_UP: Name = Name::new("calendar.wire.look_up");
}

/// Its Setting keys: the least and the most seconds between two pulls of one account, and whether an invitation
/// asks for an agreement.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How far one connected account is trusted as a SOURCE, `standard` until it is set: a name at the account's own
    /// row. NORMAL, and no permission: it settles no import, and no pull or push reads it.
    pub const SOURCE_LEVEL: Name = Name::new("calendar.source.level");
    pub const PULL_EVERY_SECS_MIN: Name = Name::new("calendar.pull.every_secs_min");
    pub const PULL_EVERY_SECS_MAX: Name = Name::new("calendar.pull.every_secs_max");
    /// The import Setting, one value at each account's row, off by default: the standing admission the Owner
    /// gives himself when he connects a calendar. Set by him, the account's events come in settled, with no
    /// review of each; not set, they wait for `calendar.review.settle`. Declared exactly as the core's helper does.
    pub const IMPORT_SETTLES: Name = Name::new("calendar.import.settles");
    /// On (the default): an invitation goes only to a contact the pack can show an agreement of. Off: to whoever
    /// the caller names.
    pub const INVITE_REQUIRES_AGREEMENT: Name = Name::new("calendar.invite.requires_agreement");
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The origin of an event: its place and its UID.
    pub const UID: Purpose = Purpose::new("calendar.uid");
    /// The id of an account: its place, its connector and the system it imports under.
    pub const ACCOUNT: Purpose = Purpose::new("calendar.account");
    /// The last part of the key of an event's kept calendar text: the system it came from.
    pub const TEXT: Purpose = Purpose::new("calendar.text");
    /// The version of one source's waiting list: the events and the claims that wait.
    pub const REVIEW: Purpose = Purpose::new("calendar.review");
    /// The mark of the window a page's cursor was given for.
    pub const CURSOR: Purpose = Purpose::new("calendar.cursor");
    /// The name of an event found in talk that names no UID: the set of the records it was found in.
    pub const EVIDENCE: Purpose = Purpose::new("calendar.evidence");
    /// The mark an account's row keeps of the address its person is invited by.
    pub const OWN_ADDRESS: Purpose = Purpose::new("calendar.own_address");
    /// The one piece of work of one approved push: the push's key and the act that committed it.
    pub const PUSH_WORK: Purpose = Purpose::new("calendar.push_work");
    /// The exact envelope of one invitation: every recipient's role and address.
    pub const ENVELOPE: Purpose = Purpose::new("calendar.envelope");
    /// The one piece of work that settles what one act landed waiting from one account: the account and the act.
    pub const PULL_SETTLE_WORK: Purpose = Purpose::new("calendar.pull_settle_work");
    pub const ALL: &[Purpose] = &[UID, ACCOUNT, TEXT, REVIEW, CURSOR, EVIDENCE, OWN_ADDRESS, PUSH_WORK, ENVELOPE, PULL_SETTLE_WORK];
}

/// The words a refusal of this pack can end in, and the words of its receipts.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const INPUT_UNREADABLE: Name = Name::new("calendar.input_unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("calendar.no_such_entry");
    /// A put that names no origin: every event has exactly one.
    pub const ORIGIN_REQUIRED: Name = Name::new("calendar.origin_required");
    pub const NO_SUCH_EVENT: Name = Name::new("calendar.no_such_event");
    pub const NO_SUCH_ACCOUNT: Name = Name::new("calendar.no_such_account");
    /// A value of an event does not keep the rules of its claim (a zone, a wall time, a rule, a bound).
    pub const BAD_VALUE: Name = Name::new("calendar.bad_value");
    /// The calendar text does not read, or is over a ceiling of the parser.
    pub const TEXT_UNREADABLE: Name = Name::new("calendar.text_unreadable");
    /// The connector refused the kept login: the account is paused.
    pub const LOGIN_REFUSED: Name = Name::new("calendar.login_refused");
    /// The connector's answer does not read as the port's form.
    pub const WIRE_UNREADABLE: Name = Name::new("calendar.wire_unreadable");
    /// Another attached account at this place imports under the system: an account does not take it.
    pub const SYSTEM_TAKEN: Name = Name::new("calendar.system_taken");
    /// An attached account of a WIDER place imports under the system: a place inside does not take it.
    pub const SYSTEM_TAKEN_WIDER: Name = Name::new("calendar.system_taken_wider");
    /// An attached account of a place INSIDE this one imports under the system: the wider place does not take it.
    pub const SYSTEM_TAKEN_NARROWER: Name = Name::new("calendar.system_taken_narrower");
    /// The account is attached with another configuration: a new configuration is a new account.
    pub const ACCOUNT_EXISTS: Name = Name::new("calendar.account_exists");
    /// The connector could not answer now (the service is busy or failing): the pull is asked again later.
    pub const WIRE_LATER: Name = Name::new("calendar.wire_later");
    /// One series takes more recurrence steps than a read walks BEFORE the first second of a page (a counted rule
    /// far from its start): the read names the ceiling. A series that is dense inside a page does not refuse the
    /// read: the page ends where the budget ended, with a cursor.
    pub const SERIES_TOO_DENSE: Name = Name::new("calendar.series_too_dense");
    /// The event was written by a person, and the caller is none: what a person stated is replaced only by a
    /// person's act. An agent proposes the change to its person, or puts an event of its own.
    pub const PERSONS_WORD: Name = Name::new("calendar.persons_word");
    /// The account sits at a place inside the call's place: a pull runs at the account's own place.
    pub const ACCOUNT_ELSEWHERE: Name = Name::new("calendar.account_elsewhere");
    /// The list a settle names changed since it was read: nothing moves; the caller reads the list again.
    pub const REVIEW_CHANGED: Name = Name::new("calendar.review_changed");
    /// The account is attached read only: nothing is pushed to its calendar.
    pub const ACCOUNT_READ_ONLY: Name = Name::new("calendar.account_read_only");
    /// The account is paused: nothing is pushed to its calendar until its attach takes it up again.
    pub const ACCOUNT_PAUSED: Name = Name::new("calendar.account_paused");
    /// The outcome of the push before is not known yet: `calendar.push.settle` looks it up first. Nothing is sent
    /// a second time on a guess.
    pub const PUSH_PENDING: Name = Name::new("calendar.push_pending");
    /// The service holds a text of the event that the vault has not read (or holds none where the vault read one):
    /// the push would write over it. Pull first.
    pub const REVISION_BEHIND: Name = Name::new("calendar.revision_behind");
    pub const NO_SUCH_PUSH: Name = Name::new("calendar.no_such_push");
    /// The event's row has another version than the one the caller read and named: read it again.
    pub const EVENT_CHANGED: Name = Name::new("calendar.event_changed");
    /// A recipient of an invitation has no agreement the pack can show, and the Setting
    /// `calendar.invite.requires_agreement` is on: turn it off for this vault to invite whoever is named.
    pub const NO_AGREEMENT: Name = Name::new("calendar.no_agreement");
    /// Mail refused the draft or the send of an invitation, or its answer does not read: the why names mail's word.
    pub const MAIL_REFUSED: Name = Name::new("calendar.mail_refused");
    /// The word a pull's receipt ends in when the connector refused the kept login and the account is paused.
    pub const PAUSED_LOGIN_REFUSED: Name = Name::new("calendar.paused_login_refused");
    /// The word a settle's receipt ends in when the service holds the text that was pushed.
    pub const PUSHED: Name = Name::new("calendar.pushed");
    /// The word a settle's receipt ends in when the service holds another text of the event, or none.
    pub const CONFLICT: Name = Name::new("calendar.conflict");
    /// The word a try's receipt ends in when the event or the account changed after the push was approved:
    /// nothing was handed to the connector.
    pub const PUSH_WITHDRAWN: Name = Name::new("calendar.push_withdrawn");
    /// The destination holds another revision of the event than the one the push names: read the event's
    /// passports again and name what stands there.
    pub const DESTINATION_CHANGED: Name = Name::new("calendar.destination_changed");
    /// A cancel names a recipient no invitation of this event was handed to mail for: a cancel goes only to
    /// someone who was invited.
    pub const NOT_INVITED: Name = Name::new("calendar.not_invited");
    pub const RECEIPT_WORDS: &[Name] = &[PAUSED_LOGIN_REFUSED, PUSHED, CONFLICT, PUSH_WITHDRAWN];
    pub const ERROR_WORDS: &[Name] = &[INPUT_UNREADABLE, NO_SUCH_ENTRY, ORIGIN_REQUIRED, NO_SUCH_EVENT, NO_SUCH_ACCOUNT, BAD_VALUE, TEXT_UNREADABLE, LOGIN_REFUSED, WIRE_UNREADABLE, SYSTEM_TAKEN, SYSTEM_TAKEN_WIDER, SYSTEM_TAKEN_NARROWER, ACCOUNT_EXISTS, WIRE_LATER, SERIES_TOO_DENSE, PERSONS_WORD, ACCOUNT_ELSEWHERE, REVIEW_CHANGED, ACCOUNT_READ_ONLY, ACCOUNT_PAUSED, PUSH_PENDING, REVISION_BEHIND, NO_SUCH_PUSH, EVENT_CHANGED, NO_AGREEMENT, MAIL_REFUSED, DESTINATION_CHANGED, NOT_INVITED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> CalendarBody {
    CalendarBody::new()
}

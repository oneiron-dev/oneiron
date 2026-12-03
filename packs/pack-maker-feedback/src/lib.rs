//! The **maker-feedback** pack (`feedback`): what a vault tells the maker of something it runs, and what a maker's
//! vault takes in.
//!
//! The one decision it hides: in which form, on which switch and after which preview experience of a made thing
//! leaves the vault. Words leave only as kept bytes a person said yes to, for one maker; the automatic rungs hold
//! no words and go by a switch that is a Setting.
//!
//! A host adds the pack with two calls: [`declaration`] (the data the core carries it by) and [`body`] (the compiled
//! body). The pack builds the exact bytes of a send and the description of its request; the Grant, the ask, the
//! bound envelope, the one send and the maker's token are the core's. It holds no client, no socket, no credential.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`ports`] and [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration item by item; `forms.rs` the input and output forms; `body/` one module per
//! group of verbs; the other modules are the pure rules (values in, values out).

mod body;
pub mod bundle_codec;
pub mod code_host_issues;
mod declaration;
pub mod example_checks;
pub mod failure_taxonomy;
pub mod forms;
pub mod inbox_intake;
pub mod issue_signature;
pub mod near_duplicates;
pub mod replay_sources;
pub mod report_route;
pub mod verbatim_spans;

#[cfg(test)]
mod tests;

pub use body::{FeedbackBody, bundle_record_key, delivery_key, maker_of_hub};
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("feedback");

/// Its kinds of row, and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One count of rung 1: a class of failure from a closed list, the kind of agent, a time bucket, a count. A
    /// record of Memory's with no text field, written from the diagnostics it counts; it stays on the home machine.
    pub const COUNT: Name = Name::new("feedback.count");
    /// "Fixed" or "not fixed" for one case and one candidate fix (rung 2a). A record with no text field.
    pub const RESULT: Name = Name::new("feedback.result");
    /// One invented example and the result of the check against copied spans (rung 2b). A record, written from
    /// its case; it stays on the home machine until sent.
    pub const EXAMPLE: Name = Name::new("feedback.example");
    /// One signature for one issue and one maker (rung 3). A record with no text field, written from the issue.
    pub const SIGNATURE: Name = Name::new("feedback.signature");
    /// The exact bytes of a report after the filter, their digest, the maker and the issue (rung 4). A record of
    /// Memory's, written once from the issue: it goes with the issue's erase.
    pub const BUNDLE: Name = Name::new("feedback.bundle");
    /// The exact body of one automatic send, its digest, the maker and what it counted. A record written once
    /// from the rows it froze.
    pub const BATCH: Name = Name::new("feedback.batch");
    /// A digest of an interview in work (rung 5): an entity of Memory's with a text document the person edits.
    pub const INTERVIEW: Name = Name::new("feedback.interview");
    /// On a maker's vault: a note or a bundle that came in, how, and its digest. A record written for an outside
    /// source, found by its words.
    pub const ARRIVED: Name = Name::new("feedback.arrived");
    /// The state of the one send of a bundle, a batch or a digest: ids, a digest, a state and moments, no word of
    /// content. Keyed under its record's key (`<record>/delivery`), so the record's erase takes it.
    pub const DELIVERY: Name = Name::new("feedback.delivery_state");
    /// Where a maker is reached: the address an Owner bound and the handle of the maker's token (an id, never a
    /// value). An entity of Memory's with no document, so an erase reaches the address.
    // CHOICE[maker-5]: the design keeps the address on Memory's contact; as built no pack reads or writes a contact
    // (need G87), so the binding is an entity of this pack's kind whose origin is the maker's id.
    pub const MAKER: Name = Name::new("feedback.maker");
    /// The inbox's flood window of one hour: a start and counts by a keyed bucket of the sender's address. No
    /// address and no word; it is replaced when its hour is over.
    pub const FLOOD: Name = Name::new("feedback.flood");

    pub const TABLE_DELIVERY: Name = Name::new("feedback.delivery_state");
    pub const TABLE_FLOOD: Name = Name::new("feedback.flood");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// For an issue, the maker of its subject, from where the subject came from; local when the owner made it.
    pub const ROUTE: Name = Name::new("feedback.route");
    /// Builds the bytes of a report for its maker, runs the filter, keeps the bundle.
    pub const PREVIEW: Name = Name::new("feedback.preview");
    /// The kept bytes of one bundle, as a send would carry them: what the yes is given to.
    pub const BUNDLE_READ: Name = Name::new("feedback.bundle.read");
    /// Closes a bundle that was not sent.
    pub const BUNDLE_DROP: Name = Name::new("feedback.bundle.drop");
    /// Sends one kept bundle to its maker: one send for one act; the digest binds the bytes.
    pub const SEND: Name = Name::new("feedback.send");
    /// The entry that hears the outcome of a send. Only the core calls it.
    pub const SEND_SETTLE: Name = Name::new("feedback.send.settle");
    /// A new act that sends again a send proved not delivered; or, by an Owner who says so, one whose outcome
    /// stayed unknown.
    pub const RETRY: Name = Name::new("feedback.retry");
    pub const INTERVIEW_OPEN: Name = Name::new("feedback.interview.open");
    pub const INTERVIEW_SUBMIT: Name = Name::new("feedback.interview.submit");
    /// The person's yes to one digest; sends it.
    pub const INTERVIEW_SETTLE: Name = Name::new("feedback.interview.settle");
    pub const INTERVIEW_CLOSE: Name = Name::new("feedback.interview.close");
    /// Names, for a maker, the address and the handle of a token an Owner put by the core's own verb.
    pub const MAKER_BIND: Name = Name::new("feedback.maker.bind");
    /// Takes the address off a maker: a later send to that maker waits until it is bound again.
    pub const MAKER_UNBIND: Name = Name::new("feedback.maker.unbind");
    /// Lands what came in from outside as `feedback.arrived`.
    pub const TAKE: Name = Name::new("feedback.take");
    pub const ARRIVED_LIST: Name = Name::new("feedback.arrived.list");
    pub const SENT_LIST: Name = Name::new("feedback.sent.list");
    /// The entry that hears a case, an issue and a correction record. Only the core calls it.
    pub const HEAR: Name = Name::new("feedback.hear");
}

/// The job that freezes and sends the automatic batch, one for each maker. It is also a verb of this name.
pub const JOB_EXPORT: Name = Name::new("feedback.export");

/// Its effects. The guard before a send is Check-in's class of the sending verbs.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// A request to a maker's bound address.
    pub const DELIVERY: Name = Name::new("feedback.delivery");
    pub const ROWS: Name = Name::new("feedback.rows");
}

/// The port through which a send to a maker leaves, and its operation. The base host fills it with the broker.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const DELIVERY: Name = Name::new("feedback.delivery");
    /// One POST of one frozen body to the maker's bound address. An effect outside.
    pub const POST: Name = Name::new("feedback.delivery.post");
}

/// Its Setting keys. Every number the old code held as a constant is one of these, with that number as its default.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Rungs 1, 2a and 2b. Off: nothing of them is assembled and a frozen batch is retired. RISKY.
    pub const IMPROVE: Name = Name::new("feedback.improve");
    /// Rung 3, a dial of its own. RISKY.
    pub const SIGNATURES: Name = Name::new("feedback.signatures");
    /// Off: a send to a maker goes over an encrypted connection only. RISKY.
    pub const SEND_PLAIN_HTTP: Name = Name::new("feedback.send.plain_http");
    /// The longest run of words an invented example may share with the real talk. RISKY.
    pub const EXAMPLE_SPAN_WORDS: Name = Name::new("feedback.example.span_words");
    /// The longest whole line, in words, it may share. RISKY.
    pub const EXAMPLE_LINE_WORDS: Name = Name::new("feedback.example.line_words");
    /// The cadence of the automatic batch.
    pub const EXPORT_EVERY: Name = Name::new("feedback.export.every");
    /// Results and examples in one batch; the rest go with the next.
    pub const EXPORT_RECORDS: Name = Name::new("feedback.export.records");
    /// Whether this vault takes in feedback from outside.
    pub const INBOX_OPEN: Name = Name::new("feedback.inbox.open");
    /// Notes taken from one sender in one hour.
    pub const INBOX_FLOOD_PER_SENDER: Name = Name::new("feedback.inbox.flood.per_sender");
    /// Notes taken from everyone in one hour.
    pub const INBOX_FLOOD_ALL: Name = Name::new("feedback.inbox.flood.all");
    /// Per mille: how near two notes must be to be shown as one.
    pub const DUPLICATE_NEAR: Name = Name::new("feedback.duplicate.near");
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A maker's id: the hub its things come from.
    pub const MAKER: Purpose = Purpose::new("feedback.maker");
    /// The origin of a bundle's record: the issue, the maker and the act that previewed it.
    pub const BUNDLE: Purpose = Purpose::new("feedback.bundle");
    /// The origin of what arrived: the act that took it in.
    pub const ARRIVED: Purpose = Purpose::new("feedback.arrived");
    /// The origin of a batch's record: the maker and the act that froze it.
    pub const BATCH: Purpose = Purpose::new("feedback.batch");
    /// The origin of an interview: the maker, the person and the act that opened it.
    pub const INTERVIEW: Purpose = Purpose::new("feedback.interview");
    /// The digest of the exact bytes of a send (a bundle of the second encoding, a batch, an interview digest).
    pub const DIGEST: Purpose = Purpose::new("feedback.digest");
    /// The keyed bucket of a sender's address in the flood window.
    pub const SENDER: Purpose = Purpose::new("feedback.sender");
    pub const ALL: &[Purpose] = &[MAKER, BUNDLE, ARRIVED, BATCH, INTERVIEW, DIGEST, SENDER];
}

/// The words a receipt or a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The maker's host answered and took it.
    pub const SENT: Name = Name::new("feedback.sent");
    /// The send waits for a person's yes.
    pub const HELD: Name = Name::new("feedback.held");
    /// No answer, or an answer that proves nothing: it is never sent again by itself.
    pub const UNCERTAIN: Name = Name::new("feedback.uncertain");
    /// The maker's host refused it.
    pub const NOT_DELIVERED: Name = Name::new("feedback.not_delivered");
    /// A private world's rows were left out: counts only.
    pub const WITHHELD_PRIVATE: Name = Name::new("feedback.withheld_private");
    /// A text passed the pack's own check against copied spans.
    pub const CHECKED_BY_PACK: Name = Name::new("feedback.checked_by_pack");
    pub const RECEIPT_WORDS: &[Name] = &[SENT, HELD, UNCERTAIN, NOT_DELIVERED, WITHHELD_PRIVATE, CHECKED_BY_PACK];

    /// The arguments do not read as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("feedback.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("feedback.no_such_entry");
    /// No issue of that id is shown at the call's place.
    pub const NO_SUCH_ISSUE: Name = Name::new("feedback.no_such_issue");
    /// The issue's subject came from no maker: the report stays in the vault.
    pub const LOCAL_REPORT: Name = Name::new("feedback.local_report");
    /// No bundle (or batch, or digest) of that id is shown at the call's place.
    pub const NO_SUCH_BUNDLE: Name = Name::new("feedback.no_such_bundle");
    /// The digest a send names is not the digest of the kept bytes: the yes was given to other bytes.
    pub const DIGEST_MISMATCH: Name = Name::new("feedback.digest_mismatch");
    /// The bundle is not in a state the verb acts on (a sent one is not sent again; a dropped one is not sent).
    pub const WRONG_STATE: Name = Name::new("feedback.wrong_state");
    /// The maker has no bound address: `feedback.maker.bind` by an Owner lets the send through.
    pub const MAKER_NOT_BOUND: Name = Name::new("feedback.maker_not_bound");
    /// A maker's address that does not read as a bare host and a plain path.
    pub const BAD_ADDRESS: Name = Name::new("feedback.bad_address");
    /// The maker's address is not encrypted: the Setting `feedback.send.plain_http` lets the send through.
    pub const NOT_ENCRYPTED: Name = Name::new("feedback.not_encrypted");
    /// A bundle's fields or bytes are refused by the bundle's rules; the message names the field.
    pub const BUNDLE_REFUSED: Name = Name::new("feedback.bundle_refused");
    /// The retry of an unknown outcome is an Owner's alone, and he says so in the call.
    pub const RETRY_NOT_PROVED: Name = Name::new("feedback.retry_not_proved");
    /// The inbox is shut: the Setting `feedback.inbox.open` lets a note in.
    pub const INBOX_SHUT: Name = Name::new("feedback.inbox_shut");
    /// The inbox took its hour's notes: the Settings `feedback.inbox.flood.per_sender` and `.all` hold the numbers.
    pub const INBOX_FLOOD: Name = Name::new("feedback.inbox_flood");
    /// A note that is empty, or names a category outside the closed list.
    pub const NOTE_REFUSED: Name = Name::new("feedback.note_refused");
    /// The switch of the rung is off: the Setting `feedback.improve` (or `feedback.signatures`) lets it through.
    pub const RUNG_OFF: Name = Name::new("feedback.rung_off");
    /// No interview of that id is shown at the call's place, or it is not the caller's.
    pub const NO_SUCH_INTERVIEW: Name = Name::new("feedback.no_such_interview");
    /// A list asked for more rows than one answer carries.
    pub const OVER_BOUND: Name = Name::new("feedback.over_bound");
    pub const ERROR_WORDS: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_ISSUE, LOCAL_REPORT, NO_SUCH_BUNDLE, DIGEST_MISMATCH, WRONG_STATE,
        MAKER_NOT_BOUND, BAD_ADDRESS, NOT_ENCRYPTED, BUNDLE_REFUSED, RETRY_NOT_PROVED, INBOX_SHUT, INBOX_FLOOD,
        NOTE_REFUSED, RUNG_OFF, NO_SUCH_INTERVIEW, OVER_BOUND,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> FeedbackBody {
    FeedbackBody::new()
}

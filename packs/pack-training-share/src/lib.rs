//! The **share** pack (crate `pack-training-share`): a monthly share of the vault's talk for the engine's maker,
//! with what identifies a person removed and no link back, on one switch that is off until it is turned on.
//!
//! The one decision it hides: which talk may leave, and in what form. A month is one `share.batch` row in preview;
//! its pieces are `share.piece` records of Memory's that name their sources (an erase of a source takes the piece); the opaque
//! codes by which a withdrawal names a piece are `share.code` rows; the intake's signed answers are `share.receipt`
//! rows. The send is the Gate's held act, named by the batch: it sends the batch as it then stands.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`ports`], [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration; `forms.rs` the forms; `select.rs` the rules of the selection; `body.rs` the
//! verbs.

mod batch;
pub(crate) mod body;
pub mod declaration;
pub mod forms;
pub mod cut;
pub mod receipts;
pub mod select;
pub mod wire;

#[cfg(test)]
mod tests;

pub use body::ShareBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("share");

/// Its kinds of row. Each is a table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One month: the sources selected, each removal with its reason, what an Admin took out, the state. Stays on
    /// the home machine.
    pub const BATCH: Name = Name::new("share.batch");
    /// One conversation or run with what identifies a person removed: a record of Memory's (`memory.record`) whose
    /// lineage names its sources, so the view narrows it and an erase of a source takes it. It holds no source's or
    /// message's key. Sealed bytes once the core can seal to an outside key (need SHARE-SEAL).
    pub const PIECE: Name = Name::new("share.piece");
    /// The opaque code by which a later withdrawal names a piece without naming a person. Stays on the home machine.
    pub const CODE: Name = Name::new("share.code");
    /// The intake's signed answer for one piece.
    pub const RECEIPT: Name = Name::new("share.receipt");
}

/// The kinds of the pack `talk` this pack reads and hears. `// NAMES[talk]`: built against the form its brief
/// gives (section 2: "conversation, session, turn, message"); the pack `talk` is not built yet.
pub mod talk_kinds {
    use core_pack_api::base::register::Name;
    // NAMES[talk]
    pub const CONVERSATION: Name = Name::new("talk.conversation");
    // NAMES[talk]
    pub const TURN: Name = Name::new("talk.turn");
    // NAMES[talk]
    pub const MESSAGE: Name = Name::new("talk.message");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The job's act: select, mark what identifies a person, build the pieces and the removals; then call `share.send`.
    pub const ASSEMBLE: Name = Name::new("share.assemble");
    /// The batch in preview with every removal and its reason. An Admin or the Owner.
    pub const PREVIEW: Name = Name::new("share.preview");
    /// Takes a message or a conversation out of the batch in preview.
    pub const DROP: Name = Name::new("share.drop");
    /// Removes more of a piece's text (a span). No verb adds or rewrites text.
    pub const REDACT: Name = Name::new("share.redact");
    /// Skips the month: withdraws the pack's own held send and purges the pieces.
    pub const SKIP: Name = Name::new("share.skip");
    /// The send: the batch as it then stands leaves to the intake. Held for the window of `share.preview.days`.
    pub const SEND: Name = Name::new("share.send");
    /// The entry the core tells the outcome of a send or a withdrawal. Only the core calls it.
    pub const SEND_SETTLE: Name = Name::new("share.send.settle");
    /// Before the send it only purges; after it, it names pieces by their codes for removal at the intake.
    pub const WITHDRAW: Name = Name::new("share.withdraw");
    /// Any person in the vault: training is on or off, who set it and what it means.
    pub const STATUS: Name = Name::new("share.status");
}

/// The job that assembles a month. It is also the verb [`verbs::ASSEMBLE`].
pub const JOB_ASSEMBLE: Name = verbs::ASSEMBLE;

/// Its effects. None is guarded: the guard before the send is Check-in's class of the send verb.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const BATCH_ROWS: Name = Name::new("share.batch_rows");
    pub const INTAKE: Name = Name::new("share.intake");
}

/// The port through which a request to the intake leaves. The base host fills it with the broker.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const INTAKE: Name = Name::new("share.intake");
    /// The intake's published set of keys. A read outside.
    pub const KEYS: Name = Name::new("share.intake.keys");
    /// One batch's pieces, or one withdrawal by codes. An effect outside; the far side can be asked about it.
    pub const SEND: Name = Name::new("share.intake.send");
    /// The intake's signed receipts for a batch's codes. A read outside.
    pub const RECEIPTS: Name = Name::new("share.intake.receipts");
}

/// The intake's host and paths: the table of outside requests (brief section 2, D10).
pub mod intake {
    pub const HOST: &str = "oneiron.dev";
    pub const KEYS_PATH: &str = "/feedback/training/v1/keys";
    pub const BATCHES_PATH: &str = "/feedback/training/v1/batches";
    pub const RECEIPTS_PATH: &str = "/feedback/training/v1/receipts";
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The switch. RISKY: it stands before a secret leaving. `// CHOICE[share-admin]`.
    pub const ON: Name = Name::new("share.on");
    /// Whether each person gets a switch of their own. An Admin sets it.
    pub const MEMBER_MAY_LEAVE: Name = Name::new("share.member.may_leave");
    /// One person's own choice: out, their messages give nothing.
    pub const MEMBER_OUT: Name = Name::new("share.member.out");
    /// The cadence of the job.
    pub const EVERY: Name = Name::new("share.every");
    /// The days of the window in which an Admin may take things out before the batch sends itself.
    pub const PREVIEW_DAYS: Name = Name::new("share.preview.days");
}

/// The purposes of the ids the pack makes, and of its sealed format.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A batch's id: the month it is for.
    pub const BATCH: Purpose = Purpose::new("share.batch");
    /// A piece's fresh id: the act that assembled it and the piece's place in the batch; never a person or a source.
    pub const PIECE: Purpose = Purpose::new("share.piece");
    /// The sealed format of a piece: a capsule to a key the intake published (class "to someone else").
    pub const SEALED_PIECE: Purpose = Purpose::new("share.sealed_piece");
    pub const ALL: &[Purpose] = &[BATCH, PIECE, SEALED_PIECE];
}

/// The words a receipt or a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ASSEMBLED: Name = Name::new("share.assembled");
    pub const SKIPPED: Name = Name::new("share.skipped");
    pub const WITHHELD_NO_FILTER: Name = Name::new("share.withheld_no_filter");
    pub const UNCERTAIN: Name = Name::new("share.uncertain");
    /// Only words a code says. `share.sent` is declared when a send can be proved (SHARE-SEAL).
    pub const RECEIPT_WORDS: &[Name] = &[ASSEMBLED, SKIPPED, WITHHELD_NO_FILTER, UNCERTAIN];

    pub const INPUT_UNREADABLE: Name = Name::new("share.input_unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("share.no_such_entry");
    pub const NO_SUCH_BATCH: Name = Name::new("share.no_such_batch");
    /// The batch is not in a state the verb acts on (a sent batch is not sent again, a skipped one not dropped from).
    pub const WRONG_STATE: Name = Name::new("share.wrong_state");
    /// `share.on` is off: the Setting `share.on` lets the act through.
    pub const OFF: Name = Name::new("share.off");
    /// A batch is already in preview: the job is not taken again while it stands.
    pub const IN_PREVIEW: Name = Name::new("share.in_preview");
    /// The intake's answer does not read as its form.
    pub const ANSWER_UNREADABLE: Name = Name::new("share.answer_unreadable");
    /// A receipt names a scope this vault did not use, or is not signed by the intake's receipt key.
    pub const RECEIPT_REFUSED: Name = Name::new("share.receipt_refused");
    /// The core offers no seal to a key another party published yet (need SHARE-SEAL): nothing is sent unsealed.
    pub const SEAL_NOT_OFFERED: Name = Name::new("share.seal_not_offered");
    /// No source, message or span with that id is in the batch.
    pub const NOT_IN_BATCH: Name = Name::new("share.not_in_batch");
    /// A redaction past the end of the text, or empty.
    pub const BAD_SPAN: Name = Name::new("share.bad_span");
    /// The conversations of the pack `talk` are not read yet (`// NAMES[talk]`): nothing is assembled.
    pub const TALK_NOT_READ: Name = Name::new("share.talk_not_read");
    /// A code of the batch is not one the intake takes (64 lower-case hex, none twice): nothing is sent.
    pub const CODE_INVALID: Name = Name::new("share.code_invalid");
    pub const ERROR_WORDS: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_BATCH, WRONG_STATE, OFF, IN_PREVIEW, ANSWER_UNREADABLE, RECEIPT_REFUSED,
        SEAL_NOT_OFFERED, NOT_IN_BATCH, BAD_SPAN, TALK_NOT_READ, CODE_INVALID,
    ];
}

/// The line members see.
pub const STATUS_LINE: &str = "Training is on. Set by the admin. Questions? Ask the admin.";

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ShareBody {
    ShareBody::new()
}

/// The verbs of the pack `model` this pack calls, as its names file publishes them (`shared/names/model-routing.md`).
pub mod model {
    use core_pack_api::base::register::Name;
    /// The tag slot: marks what identifies a person, on a model that runs on the owner's own machines.
    pub const TAG: Name = Name::new("model.tag");
    /// Which offers can serve a kind of call: whether a filter is there at all.
    pub const OFFERS: Name = Name::new("model.offers");
}

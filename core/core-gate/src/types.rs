//! The types that cross the seams between the Gate's modules. The lead's file: a builder adds
//! types in its own module; if a type here is wrong for the lower crates as built, say so in
//! your notes and wrap it, do not edit it.

use core_fingerprint::Id;
use core_grant::Holder;
use core_pack::{Tables, VerbDecl};
use core_register::{Name, Refusal};
use core_scope::{Moment, Place};
use core_store::{Batch, Marker, Op, View};
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

core_fingerprint::typed_id!(
    /// The id of one act: one call of a verb. The host makes it; a repeat of the same act uses
    /// the same id (GA-3). An outside effect is sent under it (GA-5).
    pub CallId, "gate.call"
);
core_fingerprint::typed_id!(
    /// The id of a held act.
    pub HeldId, "gate.held"
);
core_fingerprint::typed_id!(
    /// The id of a receipt.
    pub ReceiptId, "gate.receipt"
);

/// The two clocks, read by the host and handed in (DESIGN.md 3.10, "two clocks").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times {
    /// A row's stamp.
    pub recording: Moment,
    /// A lifetime, a wait, a lease.
    pub authority: Moment,
}

/// One call as a host hands it in.
#[derive(Clone, Debug)]
pub struct CallReq {
    pub call: CallId,
    pub verb: Name,
    /// The input bytes: the frame `core_pack::ActInput` around the verb's own form.
    pub input: Vec<u8>,
    /// What the caller presents to be proved (People's own type).
    pub presented: core_people::Presented,
    /// Who the act is for, when it is not the caller itself.
    pub for_whom: Option<Holder>,
    /// The place the call is made at.
    pub place: Place,
}

/// Where a piece of work at the Gate came from. A host can make only `Host`.
#[derive(Clone, Debug)]
pub enum Origin {
    Host,
    /// A held act whose ask has settled with a go (picked up at `tick` from the marker).
    HeldResume(HeldId),
    /// A due job, claimed by a Run at `tick`, under the pack's own Grant.
    Job { pack: Name, job: Name, work: Id },
    /// A body calling another pack's verb from inside `call`; the outer act is named.
    Nested { outer: CallId, chain: Vec<Holder> },
    FirstCommit,
    Rooting,
}

/// A signed act that a core verb wants appended. The Gate signs it with the acting key, appends
/// it in the frame, folds it and rewrites the views, all in the act's one commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActDraft {
    pub kind: Name,
    pub payload: Vec<u8>,
}

/// What one of the core's own verbs answers with: like a pack's `core_pack::Answer`, plus the
/// signed acts it wants appended. A pack's body can never ask for a signed act.
#[derive(Clone, Debug, Default)]
pub struct CoreAnswer {
    pub output: Vec<u8>,
    pub batch: Batch,
    pub acts: Vec<ActDraft>,
}

/// The values a core verb is handed besides its context and its view (step 2, 4.1 rule 2).
pub struct CoreFacts<'a> {
    pub folded: &'a crate::folded::Folded,
    pub tables: &'a Tables,
    /// This machine's id (the storage id of this copy while the vault has no root).
    pub machine: Id,
    pub copy: core_replica::CopyState,
    pub times: Times,
    /// The public key the Gate will sign this act's drafts with, if it holds one for the actor.
    pub signer: Option<core_secret::PublicKey>,
}

/// The body of one of the core's own verbs.
pub type CoreVerbFn =
    fn(cx: &core_pack::ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal>;

/// One of the core's own verbs: its declaration (the same form a pack's verb has) and its body.
#[derive(Clone)]
pub struct CoreVerb {
    pub decl: VerbDecl,
    pub run: CoreVerbFn,
}

/// One row the narrowed view gave out to a body (step 2, 5.2 R4: "the core records what the
/// view served"). The floor of a send and the readers of a derived row are taken from these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedRow {
    pub key: core_store::RowKey,
    pub version: Id,
    pub place: Place,
    pub written: Moment,
}

/// How an act ended, as a receipt says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReceiptEnd {
    Applied,
    Refused,
    Held,
    Dropped,
    IntentWritten,
    OutcomeRecorded,
    FirstCommit,
    Received,
}

/// The receipt of one act: who, when, on what basis, what changed (DESIGN.md 3.10). Written in
/// the same commit as the change, or not at all (GA-1). A row of the table `gate.receipt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: ReceiptId,
    pub call: CallId,
    pub verb: Name,
    /// The proved actor, and who the act was for.
    pub actor: Holder,
    pub for_whom: Holder,
    pub place: Place,
    pub at: Moment,
    pub machine: Id,
    /// On what basis: the ids of the Grants the act ran under; empty for the first commit and for
    /// a refusal before any Grant was found.
    pub under: Vec<Id>,
    pub end: ReceiptEnd,
    /// The declared word a refusal ended in.
    pub word: Option<Name>,
    /// What changed: the keys the commit put or deleted (never a row's content).
    pub changed: Vec<core_store::RowKey>,
    /// The signed acts appended in this commit.
    pub acts: Vec<core_vault::ActId>,
    /// The outer act, when a body called this one.
    pub outer: Option<CallId>,
}

/// The header of the act a commit belongs to. `commit.rs` makes the receipt and the stamp from it.
#[derive(Clone, Debug)]
pub struct ActHeader {
    pub call: CallId,
    pub verb: Name,
    pub actor: Holder,
    pub for_whom: Holder,
    pub place: Place,
    pub under: Vec<Id>,
    pub origin: Origin,
}

/// Everything one commit holds. `commit.rs` is the only place that applies it.
#[derive(Clone, Debug)]
pub struct CommitPlan {
    pub header: ActHeader,
    pub end: ReceiptEnd,
    /// The word of a refusal or a drop.
    pub word: Option<Name>,
    /// Rows to stamp with this act: the body's batch joined with the Gate's own rows (a held act,
    /// a spent answer, the key of the call, what a changed key's hook owes, markers).
    pub batch: Batch,
    /// Rows that arrive already stamped (from another machine, through Replica's `receive`).
    pub arrived: Vec<Op>,
    /// Signed acts to append and fold in this commit, already signed.
    pub acts: Vec<SignedAct>,
    /// Markers this commit clears (each still the one that was taken, ST-3).
    pub clear: Vec<Marker>,
    /// The answer to keep for a repeat of the same call (GA-3); `None` for a verb that says its
    /// answer is not kept, and for a refusal (a refusal is not kept as the act's answer).
    pub keep_answer: Option<Vec<u8>>,
}

/// The answer to a commit that landed.
#[derive(Clone, Debug)]
pub struct CommitDone {
    pub committed: core_store::Committed,
    pub receipt: Receipt,
}

/// What a host gets back from `call`.
#[derive(Clone, Debug)]
pub enum CallAnswer {
    /// The act was applied; its output and its receipt.
    Done { output: Vec<u8>, receipt: Receipt },
    /// The act waits for an ask (the held act and its ask are rows).
    Held { held: HeldId, receipt: Receipt },
    /// The act was refused; the refusal's receipt, when one could be written.
    Refused { refusal: Refusal, receipt: Option<Receipt> },
}

/// The clock port: read again inside a commit to stamp its rows.
pub trait Clock {
    fn now(&self) -> Times;
}

/// The ports the core works without (DESIGN.md 4.3 item 14; step 2, 5.2 R14), each with a
/// working empty state.
#[derive(Default)]
pub struct Ports {
    pub clock: Option<Arc<dyn Clock + Send + Sync>>,
    /// The model that says sure or unsure (empty: unsure, so it asks).
    pub sure_model: Option<Arc<dyn core_checkin::port::DecisionModel + Send + Sync>>,
    /// The notifier (empty: a host lists the asks).
    pub notifier: Option<Arc<dyn core_checkin::port::Notifier + Send + Sync>>,
    /// The embedder (empty: no vectors).
    pub embedder: Option<Arc<dyn core_memory::index::Embedder + Send + Sync>>,
    /// The ports through which an effect leaves the vault's machines, by declared name (empty:
    /// a verb that needs one is reported as not available here).
    pub outside: std::collections::BTreeMap<Name, Arc<dyn crate::effect::OutsidePort + Send + Sync>>,
    /// The path between machines (empty: nothing travels; one driver in memory ships with the
    /// bare host).
    pub path: Option<Box<dyn core_replica::path::Port + Send>>,
}

/// One read state: a snapshot and the folded state that belongs to it. A judgement never mixes
/// an old fold with a new snapshot (`folded.store_seq == snapshot.seq()`).
pub struct ReadState {
    pub snapshot: core_store::Snapshot,
    pub folded: crate::folded::Folded,
    pub tables: Arc<Tables>,
    pub verbs: Arc<crate::verbs::VerbTable>,
    pub copy: core_replica::CopyState,
    pub machine: Id,
    pub times: Times,
}

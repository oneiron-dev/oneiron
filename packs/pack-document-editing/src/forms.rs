//! The pack's input and output forms, encoded with postcard, and the stored forms of its three rows. The core never
//! reads them; their names in the declaration are [`names`]. Another pack's builder calls the verbs with these forms.
//!
//! No form here is a copy of a core type: a document line is `core_pack_api::document::DocumentId` (the head, or
//! a fork by the operation that opened it), a version is `core_pack_api::document::Version`, a place in a text is
//! `core_pack_api::document::TextCursor`, an entity is `core_pack_api::rows::memory::EntityId`.
//!
//! The forms of a document's layout stand in [`layout`], and those that name a text by the pack that ships it in [`file`]: a
//! form that takes neither reads and writes as it always did.

mod tree;
mod bundle;
pub use bundle::*;
mod file;
mod layout;

pub(crate) use file::by_file;
pub use file::{
    BranchSeen, EditFile, EditOf, FileSeen, ForkFile, ForkOf, Replace, ShippedFile, UpdateSeen,
};
pub use layout::{
    Block, BlockSeen, EditAnswer, EditCall, EditLayout, EditedLayout, ForkAnswer, ForkCall, ForkLayout, ForkedLayout, LayoutEdit, LayoutMoved, LayoutSeen, MarkSeen, SettleAnswer, SettledLayout,
};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::document::{DocumentId, DocumentSelector, TextCursor, Version};
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::{EntityId, WriterClass};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const EDIT_ARGS: Name = Name::new("documents.form.edit_args");
    pub const EDITED: Name = Name::new("documents.form.edited");
    pub const WRITE_WHOLE_ARGS: Name = Name::new("documents.form.write_whole_args");
    pub const WHOLE_WRITTEN: Name = Name::new("documents.form.whole_written");
    pub const FORK_ARGS: Name = Name::new("documents.form.fork_args");
    pub const REWRITE_ARGS: Name = Name::new("documents.form.rewrite_args");
    pub const FORKED: Name = Name::new("documents.form.forked");
    pub const STAGE_BUNDLE_ARGS: Name = Name::new("documents.form.stage_bundle_args");
    pub const BUNDLE_SETTLED: Name = Name::new("documents.form.bundle_settled");
    pub const ACCEPT_ARGS: Name = Name::new("documents.form.accept_args");
    pub const UNDO_ACCEPT_ARGS: Name = Name::new("documents.form.undo_accept_args");
    pub const FORK_REF: Name = Name::new("documents.form.fork_ref");
    pub const SETTLED: Name = Name::new("documents.form.settled");
    pub const READ_ARGS: Name = Name::new("documents.form.read_args");
    pub const DOCUMENT_SEEN: Name = Name::new("documents.form.document_seen");
    pub const ANCHOR_ARGS: Name = Name::new("documents.form.anchor_args");
    pub const ANCHOR_SEEN: Name = Name::new("documents.form.anchor_seen");
}

// Ceilings in code, for the safety of the process only (the old count of edits in one call was removed by its
// FIX 9848 and FIX 9844, and the brief carries no bound): each is far above any use.
/// The most bytes of one edit's new text, of a whole new text and of one quote.
pub const TEXT_BYTES: usize = 16 << 20;
/// The most edits in one `documents.edit`.
pub const EDITS_IN_ONE_CALL: usize = 4096;
/// The most bytes of a proposal's reason.
pub const REASON_BYTES: usize = 4096;
/// The most rows one call names as the sources of its text.
pub const SOURCES_IN_ONE_CALL: usize = 4096;
// No count bounds the forks of a proposal or the rows of a version tree (old `forks.rs`, FIX 8822 and FIX 9844).

/// An anchor: a quoted span of a document that survives later edits. A VALUE, not a row: a pack that cites a span
/// stores this in a row of its own. `from` and `to` are the core's cursors around the span at `version`; `quote`
/// is the text between them at `version` and `quote_hash` its hash (`anchored_edit::quote_hash`: BLAKE3 of the
/// quote's bytes).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Anchor {
    /// The line the anchor was made on; an anchor is of the line's ENTITY (it resolves on the head and on every
    /// fork of that entity whose version holds its characters).
    pub document: DocumentId,
    /// The version it was made at.
    pub version: Version,
    pub from: TextCursor,
    pub to: TextCursor,
    pub quote: String,
    pub quote_hash: [u8; 32],
}

/// The three anchored edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Placement {
    /// Replace the anchor's span, only while it still reads its quote.
    ReplaceQuotedSpan,
    /// Insert right after the anchor's span.
    InsertAfterAnchor,
    /// Append right after the section's span (the anchor spans the section).
    AppendToSection,
}

/// One anchored edit: where, by which anchor, and the new text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchoredEdit {
    pub placement: Placement,
    pub anchor: Anchor,
    pub text: String,
}

/// `documents.edit`: the edits land as ONE operation on `document` (the head, or an open fork), or none does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub document: DocumentId,
    pub edits: Vec<AnchoredEdit>,
    /// The rows the writer read for this text: the operation names them as its sources. A source this act is
    /// not shown refuses the call (the core's word).
    pub sources: Vec<RowKey>,
}

/// The characters `start..end` (Unicode scalars) of a document's text at ONE version, named beside it. A
/// version is a pin, so the span reads the same text for as long as the document lives; `documents.anchor`
/// (`AnchorArgs::Make` with `at` that version) gives the anchor over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// What `documents.edit` answers. NOT kept by the Gate (`answer_not_kept`): `taken_out` is content.
///
/// THE INVERSE EDIT, from this answer alone: for each edit with a `landed` span, an anchor over that span at
/// `after` (`documents.anchor`, `Make { document, at: Some(after), start, end }`) and a `ReplaceQuotedSpan` by
/// its `taken_out`; all in ONE `documents.edit`, the spans from the last in the text to the first. On the
/// version `after` it gives the text of `before` back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
    pub document: DocumentId,
    /// The version the edits were placed on.
    pub before: Version,
    /// The document's version after the operation.
    pub after: Version,
    /// For each edit, in order: the text it took out (empty for an insert and an append). The inverse edit
    /// replaces the new text by this.
    pub taken_out: Vec<String>,
    /// For each edit, in order: whether it said anything new (a replace by the very text it replaced did not).
    pub said_new: Vec<bool>,
    /// For each edit, in order: where the text it put in stands at `after` (an empty span where it put in
    /// nothing and only took out); `None` for an edit that said nothing new.
    pub landed: Vec<Option<Span>>,
}

/// `documents.write_whole`: a whole new text for the head of `entity`, written against the version `base` the
/// writer read (`None`: the head as it stands).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteWholeArgs {
    pub entity: EntityId,
    pub base: Option<Version>,
    pub text: String,
    /// The caller's proposal, if the text is kept as a rewrite fork: the fork joins it (one its opener opened,
    /// still open), or starts one (`None`), as `ForkArgs::proposal` (old `verbs.rs` lines 271 to 276).
    pub proposal: Option<Id>,
    /// The reason of the proposal, if the text is kept as a rewrite fork and starts one.
    pub reason: Option<String>,
    /// The rows the writer read for this text (as `EditArgs::sources`).
    pub sources: Vec<RowKey>,
}

/// One run a whole text changed: it took the characters `took` of the text at `before` and put its text at `landed`
/// of the text at `after`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunWritten {
    pub took: Span,
    pub landed: Span,
}

/// Where a whole new text went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WholeWritten {
    /// The text equals its base: nothing was written.
    SaysNothingNew,
    /// The changes were made on the head, on the version `before`, as ONE operation: one for each run the text
    /// changed (`runs`, in order), and every unchanged run between them kept. No word is answered. `took` and
    /// `landed` are the one span of the text at `before`, and of the text at `after`, that holds every run: that
    /// span is NO UNDO (a replace of it would take out and put in again the unchanged text between the runs, and
    /// so drop a later edit of it). The inverse (the declared undo, ONE `documents.edit` call): for each run, an
    /// anchor over its `landed` at `after`, replaced by the text of its `took` read at `before`. A whole text is
    /// merged only on the head as it stood, so `landed` is always given since 0.2.0 (a text read from a moved head
    /// is a rewrite fork); `None` stays in the form.
    MergedIntoHead { before: Version, after: Version, took: Span, landed: Option<Span>, runs: Vec<RunWritten> },
    /// The whole text is kept as a rewrite fork; the HEAD IS AS IT WAS, so no edit takes this back:
    /// `taken_back_by` names the verb that does (`documents.withdraw`, by the fork's opener, with `fork.fork`).
    RewriteFork { fork: Forked, taken_back_by: Name },
}

/// `documents.fork`: a fork of `entity`'s document that starts at the version `at` of its head (`None`: the head
/// as it stands). It joins the proposal `proposal` (one its opener opened, still open), or starts one (`None`)
/// with `reason`. A fork is always of the head: an accept brings it back into the head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkArgs {
    pub entity: EntityId,
    pub at: Option<Version>,
    pub proposal: Option<Id>,
    pub reason: Option<String>,
}

/// `documents.rewrite`: a declared rewrite of `entity`'s document: a fork at `at` (`None`: the head as it
/// stands) whose whole text is `text`. The head is not written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewriteArgs {
    pub entity: EntityId,
    pub at: Option<Version>,
    pub text: String,
    pub proposal: Option<Id>,
    pub reason: Option<String>,
    /// The rows the writer read for this text (as `EditArgs::sources`).
    pub sources: Vec<RowKey>,
}

/// What a fork's opening answers: the fork's line (the reference every other verb takes), the version it started
/// at and its proposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forked {
    pub fork: DocumentId,
    pub base: Version,
    pub proposal: Id,
}

/// How an accept moves the head.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AcceptHow {
    /// The fork's operations are brought into the head; no edit made on the head after the fork is lost.
    Merge,
    /// The head becomes the fork, only while the head is still the fork's base (else `documents.base_moved`).
    Switch,
}

/// A verdict on one fork of a proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Verdict {
    Accept(AcceptHow),
    Reject,
}

/// `documents.accept`: one fork, or a proposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcceptArgs {
    /// One fork, by its line.
    Fork { fork: DocumentId, how: AcceptHow },
    /// Every open fork of a proposal of `entity`'s, in one batch or none: `how` for all of them; `each` names a
    /// verdict for single forks (with `documents.review.each_fork` on, for EVERY open fork).
    Proposal { entity: EntityId, proposal: Id, how: AcceptHow, each: Vec<(DocumentId, Verdict)> },
    /// One fork, at exactly the version of its text and of its layout that `at` names (a `layout: None`: as it stands),
    /// so a call that waits for a person settles what was read, whatever is written on the fork meanwhile.
    ForkAt { fork: DocumentId, how: AcceptHow, at: DocumentCut },
}

/// `documents.undo_accept`: the head move to take back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoAcceptArgs {
    pub entity: EntityId,
    pub head_move: Id,
}

/// `documents.reject`, `documents.withdraw`, `documents.reopen`: the fork, by its line. A `documents.withdraw` by
/// the fork's opener archives it as withdrawn; by the one who reopened it, it takes the reopen back: the fork is
/// archived again in the state it had (rejected or withdrawn).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkRef {
    pub fork: DocumentId,
}

/// The states of a fork. `Open` takes edits and a verdict; `Merged` and `Switched` are ends; `Rejected` and
/// `Withdrawn` are archived and can be opened again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForkState {
    Open,
    Merged,
    Switched,
    Rejected,
    Withdrawn,
}

impl ForkState {
    /// Rejected or withdrawn: out of the open forks, its text kept, `documents.reopen` opens it again.
    pub fn is_archived(self) -> bool {
        matches!(self, ForkState::Rejected | ForkState::Withdrawn)
    }
}

/// One fork after a settling verb.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkSettled {
    pub fork: DocumentId,
    pub state: ForkState,
    /// The head move an accept (or an undo) wrote; `None` for a reject, a withdraw and a reopen.
    pub head_move: Option<Id>,
}

/// What `accept`, `undo_accept`, `reject`, `withdraw` and `reopen` answer: ids and states, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub forks: Vec<ForkSettled>,
    /// The head's version after the act; `None` when the act moved no head.
    pub head: Option<Version>,
}

/// `documents.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    /// The text of a line (the head or a fork) at `at` (`None`: as it stands).
    Text { document: DocumentId, at: Option<Version> },
    /// A fork against the head: the fork's text, the head's text and the head's text at the fork's base.
    ForkAgainstHead { fork: DocumentId },
    /// The version tree of an entity: the head's version, its forks (`archived`: also the rejected and the
    /// withdrawn), its proposals and its head moves.
    Tree { entity: EntityId, archived: bool },
    /// The layout of a line (the head, a fork, or a page the caller's pack keeps under an origin of its own) at the
    /// layout version `at` with the text at `text_at` (each `None`: as it stands): every block with its text, and the
    /// marks of a marked text.
    Layout { document: DocumentSelector, at: Option<Version>, text_at: Option<Version> },
    /// A text a pack ships, as it is in force in this vault.
    File(ShippedFile),
}

/// A text at a version, as the core's read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSeen {
    pub document: DocumentId,
    /// The version read: a pin to read the same text at again.
    pub version: Version,
    pub text: String,
    /// How many operations of the version the read left out (a change that hung on erased words).
    pub skipped: u32,
    /// How many operations of the line wait for a cause that is not here yet.
    pub waiting: u32,
}

/// One fork in the version tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkSeen {
    pub fork: DocumentId,
    /// The version of the head it started at.
    pub base: Version,
    pub proposal: Id,
    pub opener: Holder,
    pub rewrite: bool,
    pub state: ForkState,
    pub opened_at: Moment,
}

/// One proposal in the version tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalSeen {
    pub proposal: Id,
    pub opener: Holder,
    pub reason: Option<String>,
}

/// How a head moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeadMoveHow {
    Merge,
    Switch,
    /// An accept taken back: the head reads as before it.
    Undo,
}

/// One head move in the version tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadMoveSeen {
    pub head_move: Id,
    pub before: Version,
    pub after: Version,
    pub how: HeadMoveHow,
    /// The fork whose settlement it rests on.
    pub fork: DocumentId,
    pub at: Moment,
    /// True once a `documents.undo_accept` took it back.
    pub undone: bool,
}

/// What `documents.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentSeen {
    Text(TextSeen),
    ForkAgainstHead { fork: TextSeen, head: TextSeen, base: TextSeen, state: ForkState },
    Tree { head: Version, forks: Vec<ForkSeen>, proposals: Vec<ProposalSeen>, head_moves: Vec<HeadMoveSeen> },
    Layout(LayoutSeen),
    File(FileSeen),
}

/// `documents.anchor`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnchorArgs {
    /// Make an anchor for the span `start..end` (in characters, Unicode scalars) of `document` at `at` (`None`:
    /// as it stands).
    Make { document: DocumentId, at: Option<Version>, start: u32, end: u32 },
    /// Resolve `anchor` on `document` (a line of the anchor's entity) at `at` (`None`: as it stands).
    Resolve { anchor: Anchor, document: DocumentId, at: Option<Version> },
}

/// What `documents.anchor` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnchorSeen {
    Made(Anchor),
    /// The anchor's span at the version read, and the text there now.
    Live { version: Version, start: u32, end: u32, quote: String },
    /// The span is gone at the version read; the original quote is kept.
    Detached { version: Version, quote: String },
}

// ---------------------------------------------------------------------------------------------------------------
// The stored rows. Each is written by name (`Draft::in_form`), so a field with a default can be added later.
// ---------------------------------------------------------------------------------------------------------------

/// The row of `documents.fork`, at the key `<entity id>/<the fork's opening operation>`, written with the entity
/// as its source. It holds ids, states and moments: no word of the document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkRow {
    pub fork: DocumentId,
    /// The version of the head it started at.
    pub base: Version,
    pub proposal: Id,
    pub opener: Holder,
    pub rewrite: bool,
    pub state: ForkState,
    pub opened_at: Moment,
    /// Set by `documents.reopen` and gone with the next settlement: who opened the archived fork again and the
    /// state it had (rejected or withdrawn), so that taking the reopen back restores exactly that state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopened: Option<Reopened>,
    /// The version of the head's layout it started at. `None`: the entity's kind has no layout, or the fork was opened
    /// before layouts were forked and has its text alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_base: Option<Version>,
}

/// A reopen that can still be taken back: by whom, and the archived state the fork had before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reopened {
    pub by: Holder,
    pub from: ForkState,
}

impl ForkRow {
    pub fn seen(&self) -> ForkSeen {
        ForkSeen { fork: self.fork, base: self.base.clone(), proposal: self.proposal, opener: self.opener, rewrite: self.rewrite, state: self.state, opened_at: self.opened_at }
    }

    /// What the opening of this fork answers.
    pub fn forked(&self) -> Forked {
        Forked { fork: self.fork, base: self.base.clone(), proposal: self.proposal }
    }
}

/// The row of `documents.proposal`, at the key `<entity id>/<proposal id>`, written with the entity as its source:
/// the reason is words of a person's and goes with the entity's erase.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalRow {
    pub proposal: Id,
    pub opener: Holder,
    pub reason: Option<String>,
    /// The opener's proved writer class at the opening (a person, an agent, a machine): a verdict on a proposal
    /// whose opener is no human is not that same actor's. `None` in a row of the landed form (0.1.0): an opener of
    /// unknown class; a verdict from that same actor is judged by the class Memory proves for the actor now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opener_class: Option<WriterClass>,
}

/// The row of `documents.head_move`, at the key `<entity id>/<head move id>`, written with the entity as its
/// source, in the batch of the accept that moved the head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadMoveRow {
    pub head_move: Id,
    pub before: Version,
    pub after: Version,
    pub how: HeadMoveHow,
    pub fork: DocumentId,
    pub at: Moment,
    pub undone: bool,
    /// A move of one atomic generation cannot be undone independently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<Id>,
    /// The versions of the head's layout before and after it; `None` where the head has no layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutMoved>,
}

impl HeadMoveRow {
    pub fn seen(&self) -> HeadMoveSeen {
        HeadMoveSeen { head_move: self.head_move, before: self.before.clone(), after: self.after.clone(), how: self.how, fork: self.fork, at: self.at, undone: self.undone }
    }
}

/// Walks every form the declaration names, once each, with the
/// Rust type its bytes are (the FormWalker seam).
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<EditOf>(names::EDIT_ARGS);
    w.form::<EditAnswer>(names::EDITED);
    w.form::<WriteWholeArgs>(names::WRITE_WHOLE_ARGS);
    w.form::<WholeWritten>(names::WHOLE_WRITTEN);
    w.form::<ForkOf>(names::FORK_ARGS);
    w.form::<RewriteArgs>(names::REWRITE_ARGS);
    w.form::<ForkAnswer>(names::FORKED);
    w.form::<StageBundleV1>(names::STAGE_BUNDLE_ARGS);
    w.form::<BundleSettledV1>(names::BUNDLE_SETTLED);
    w.form::<AcceptArgs>(names::ACCEPT_ARGS);
    w.form::<UndoAcceptArgs>(names::UNDO_ACCEPT_ARGS);
    w.form::<ForkRef>(names::FORK_REF);
    w.form::<SettleAnswer>(names::SETTLED);
    w.form::<ReadArgs>(names::READ_ARGS);
    w.form::<DocumentSeen>(names::DOCUMENT_SEEN);
    w.form::<AnchorArgs>(names::ANCHOR_ARGS);
    w.form::<AnchorSeen>(names::ANCHOR_SEEN);
}

#[cfg(test)]
mod walked {
    /// Every form the declaration names is walked once, and
    /// nothing the declaration does not name is walked.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        assert!(walked.against(&crate::declaration()).is_ok());
    }
}

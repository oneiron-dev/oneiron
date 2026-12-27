//! The pack `documents` (document editing): how a change gets into an entity's document without wiping someone
//! else's change: a live edit at an anchor, a change that waits as a fork, an accept by merge or by switch.
//!
//! The document, its versions, its cursors and its merge are the core's (`core_pack_api::document`, the calls
//! `read_at`, `edit`, `fork_at` and `import` of `MemoryCalls`). This pack keeps no text and no editor: an anchor's
//! cursors are the core's `TextCursor`, a version is the core's `Version`, a fork is a line of the core's
//! (`DocumentId` with `fork: Some(..)`), and every change is one operation of the core's. The ask of an accept
//! with no power is Check-in's; the pack keeps no list of asks.
//!
//! A document may have a layout beside its text (`core_pack_api::layout`), of the same line: the same verbs read, edit,
//! fork, settle and take back both, through the core's one move for each (`edit_cut`, `fork_at_cut`, `import_layout`,
//! `take_back`). Which kinds have one, and whether this pack writes them, is the owning pack's to declare.
//!
//! A text another pack ships is named by its pack and path: a vault's fork of it wins over the shipped file, and an
//! upgrade's changed file waits as a fork beside it (`core_pack_api::shipped`; the pack declares its texts with
//! `core_pack_api::shipped_texts`, which admits this one as their writer).
//!
//! Design: the pack design "document-editing"; its brief, sections 2, 3 and 6.
//!
//! What it declares:
//! - the kinds [`kinds::FORK`], [`kinds::PROPOSAL`] and [`kinds::HEAD_MOVE`]: rows of tables of its own, each
//!   written with its entity as its source, so only a reader of the entity reads them and an erase of the entity
//!   takes them;
//! - the kind [`kinds::TEXT`]: the vault's forks of its own guide;
//! - the verbs ([`verbs`]) and the Setting keys ([`keys`]);
//! - its words ([`words`], [`receipts`]), role presets and one file for models (`PACK.md`).
// CHOICE[DOCED-2]: one pack for the anchors and the forks.

pub mod anchor_resolution;
pub mod anchored_edit;
mod body;
mod declaration;
pub mod fork_settlement;
pub mod forms;
pub mod receipt_admission;

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;

pub use body::DocumentsBody;
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its
/// Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("documents");

/// Its kinds; each but the last is a table of its own of the same name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One fork of an entity's document: its line, the version it started at, its proposal, its opener, its state.
    pub const FORK: Name = Name::new("documents.fork");
    /// One proposal: the forks that settle together; who opened it and the reason, if one was given.
    pub const PROPOSAL: Name = Name::new("documents.proposal");
    /// One move of an entity's head: the version before, the version after, merge or switch or undo, its fork.
    pub const HEAD_MOVE: Name = Name::new("documents.head_move");
    /// The forks a vault keeps of the pack's own text `PACK.md`: a text document with a tree beside it.
    pub const TEXT: Name = Name::new("documents.text");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Replace a quoted span, insert after an anchor, append to a section: on the head or on a fork; or replace quoted
    /// words of a text a pack ships.
    pub const EDIT: Name = Name::new("documents.edit");
    /// A whole new text of the head: only the runs that differ are changed; from a base the head has left, or with
    /// `documents.diff.wait` 0, it is a rewrite fork.
    pub const WRITE_WHOLE: Name = Name::new("documents.write_whole");
    /// Open a fork at a version; it joins a proposal by id or starts one.
    pub const FORK: Name = Name::new("documents.fork");
    /// A declared rewrite: always a fork, the head is not written.
    pub const REWRITE: Name = Name::new("documents.rewrite");
    /// Merge or switch one fork, or every open fork of a proposal.
    pub const ACCEPT: Name = Name::new("documents.accept");
    /// Stage a complete native tree and settle its document changes together.
    pub const STAGE_BUNDLE: Name = Name::new("documents.stage_bundle");
    /// The head goes back once, while the accepted version is still the head.
    pub const UNDO_ACCEPT: Name = Name::new("documents.undo_accept");
    /// A holder of `documents.accept` says no: the fork is archived, the head stays.
    pub const REJECT: Name = Name::new("documents.reject");
    /// The opener takes its own fork back: the fork is archived. The one who reopened a fork takes that reopen
    /// back: the fork is archived again as it was (rejected or withdrawn).
    pub const WITHDRAW: Name = Name::new("documents.withdraw");
    /// An archived fork (rejected or withdrawn) is open again.
    pub const REOPEN: Name = Name::new("documents.reopen");
    /// Live; at a version; a fork against the head; the version tree.
    pub const READ: Name = Name::new("documents.read");
    /// Make an anchor for a quoted span; resolve one at a version.
    pub const ANCHOR: Name = Name::new("documents.anchor");
}

/// Its Setting keys; both NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// 0 keeps the whole text as a rewrite fork immediately. A nonzero value (default 2000) enables the small
    /// diff, limited to 2048 characters removed and inserted in total. The body measures no elapsed time.
    pub const DIFF_WAIT: Name = Name::new("documents.diff.wait");
    /// Off: one verdict for a whole proposal. On: an accept of a proposal names a verdict for each fork.
    pub const REVIEW_EACH_FORK: Name = Name::new("documents.review.each_fork");
    pub const ALLOW_REPLACE: Name = Name::new("documents.bundle.allow_replace");
}

/// The one effect its writes reach: rows of its own tables and operations of a document change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("documents.rows");

/// The words a write of this pack ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const EDITED: Name = Name::new("documents.edited");
    pub const FORKED: Name = Name::new("documents.forked");
    pub const REWRITE_FORKED: Name = Name::new("documents.rewrite_forked");
    pub const MERGED: Name = Name::new("documents.merged");
    pub const SWITCHED: Name = Name::new("documents.switched");
    pub const REJECTED: Name = Name::new("documents.rejected");
    pub const WITHDRAWN: Name = Name::new("documents.withdrawn");
    pub const REOPENED: Name = Name::new("documents.reopened");
    pub const UNDONE: Name = Name::new("documents.undone");
    pub const BUNDLED: Name = Name::new("documents.bundled");
    pub const ALL: &[Name] = &[
        EDITED, FORKED, REWRITE_FORKED, MERGED, SWITCHED,
        REJECTED, WITHDRAWN, REOPENED, UNDONE, BUNDLED,
    ];
}

/// The words a refusal of this pack can end in. A refusal of the core's text layer passes through with the core's
/// own word (`memory.not_shown`, `memory.side_rows_not_handed`, `memory.move_not_made`).
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form, or carry more bytes than it.
    pub const INPUT_UNREADABLE: Name = Name::new("documents.input_unreadable");
    /// A text, a reason or a list in the input is over the ceiling of the form.
    pub const OVER_BOUND: Name = Name::new("documents.over_bound");
    /// The document, the version or the fork's row is not there or not shown to this act: one answer for all.
    pub const NOT_SHOWN: Name = Name::new("documents.not_shown");
    /// A replace whose span no longer reads its quote, or cursors that are no characters of the version read: the
    /// anchor is detached. The caller holds the original quote in the anchor it sent.
    pub const ANCHOR_DETACHED: Name = Name::new("documents.anchor_detached");
    /// The anchor names another entity's document than the one the edit is for.
    pub const ANOTHER_DOCUMENT: Name = Name::new("documents.another_document");
    /// A span whose start is after its end, or that ends past the text.
    pub const SPAN_OUT_OF_BOUNDS: Name = Name::new("documents.span_out_of_bounds");
    /// A switch, or an undo of an accept, on a head that is no longer where the act needs it: a merge still works.
    pub const BASE_MOVED: Name = Name::new("documents.base_moved");
    /// The document named is the head where a fork is asked for (accept, reject, withdraw, reopen).
    pub const NOT_A_FORK: Name = Name::new("documents.not_a_fork");
    /// The fork is not open: it was merged, switched, rejected or withdrawn (one settlement for each fork).
    pub const FORK_NOT_OPEN: Name = Name::new("documents.fork_not_open");
    /// A reopen of a fork that is not archived (not rejected and not withdrawn).
    pub const FORK_NOT_ARCHIVED: Name = Name::new("documents.fork_not_archived");
    /// A withdraw by another than the fork's opener or the one who reopened it: a holder of `documents.reject`
    /// rejects instead.
    pub const NOT_THE_OPENER: Name = Name::new("documents.not_the_opener");
    /// The proposal named has no open fork shown to this act.
    pub const NO_SUCH_PROPOSAL: Name = Name::new("documents.no_such_proposal");
    /// With `documents.review.each_fork` on, an accept of a proposal that does not name a verdict for each open fork.
    pub const VERDICT_FOR_EACH_FORK: Name = Name::new("documents.verdict_for_each_fork");
    /// An accept that would bring more than one fork into the head in one batch: the core cannot yet make a
    /// second import of a batch see the first (need DOCED-IMPORT-BATCH). The forks are accepted one by one.
    pub const ONE_FORK_IN_AN_ACCEPT: Name = Name::new("documents.one_fork_in_an_accept");
    /// The head move named is not there, or it was undone already (the head goes back once).
    pub const NO_SUCH_HEAD_MOVE: Name = Name::new("documents.no_such_head_move");
    /// A verdict (accept or reject) on a proposal opened by an agent or a machine, from that same actor: the opener
    /// withdraws it, another settles it (old `entity_doc/forks.rs` line 457).
    pub const OWN_PROPOSAL: Name = Name::new("documents.own_proposal");
    /// An undo of an accept, or a rewrite past the diff's bound, whose words to write again were written from rows
    /// this act is not shown: a copy that could not name them would outlive their erase.
    pub const RESTORED_TEXT_SOURCES_NOT_SHOWN: Name = Name::new("documents.restored_text_sources_not_shown");
    /// An undo of an accept that changed more characters than one diff of the pack's finds
    /// (`DIFF_CHANGED_CHARACTERS`): it is not made by one replacement of the whole text.
    pub const UNDO_TOO_LARGE: Name = Name::new("documents.undo_too_large");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("documents.no_such_entry");
    pub const REPLACE_DISABLED: Name = Name::new("documents.replace_disabled");
    pub const ALL: &[Name] = &[
        REPLACE_DISABLED,
        INPUT_UNREADABLE,
        OVER_BOUND,
        NOT_SHOWN,
        ANCHOR_DETACHED,
        ANOTHER_DOCUMENT,
        SPAN_OUT_OF_BOUNDS,
        BASE_MOVED,
        NOT_A_FORK,
        FORK_NOT_OPEN,
        FORK_NOT_ARCHIVED,
        NOT_THE_OPENER,
        NO_SUCH_PROPOSAL,
        VERDICT_FOR_EACH_FORK,
        ONE_FORK_IN_AN_ACCEPT,
        NO_SUCH_HEAD_MOVE,
        OWN_PROPOSAL,
        RESTORED_TEXT_SOURCES_NOT_SHOWN,
        UNDO_TOO_LARGE,
        NO_SUCH_ENTRY,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> DocumentsBody {
    DocumentsBody::new()
}

//! The **notes** pack: which kinds of note the vault keeps, and what each kind owes through its life: how it is
//! written, what is taken from it, who reads it, how long it stays. A note is the working text of a person or an
//! agent: an Entity of Memory's with a text document, kept apart from claims, summaries and deliverables.
//!
//! A host adds the pack with two calls: [`declaration`] (the data the core carries it by) and [`body`] (the
//! compiled body). Every name the pack declares is a constant of this file. The rules ported from the old code
//! are pure modules (values in, values out; `PORTED.md` names each old file); the body under `body/` reads rows
//! through the view it is handed, calls those rules and answers a batch.
// CHOICE[NOTE-1] the scratchpad is a note of this pack and a section of the board, no second store.
// CHOICE[NOTE-2] a share to a named reader is the core's Grant; no table of shares. (Not built: a Grant reaches a place, not one note.)
// CHOICE[NOTE-3] the classing of notes is the Dreamer's job: this pack calls no model.
// CHOICE[NOTE-4] a note's whole text is written anew with `notes.edit`, which keeps the rule of the
// hook before `documents.edit`: a sealed head does not move. A part of it is edited with that verb.

mod body;
mod declaration;
pub mod forms;

pub mod brief_citation;
pub mod collab_anchor;
pub mod diary_read_reason;
pub mod dreamer_note_text;
pub mod find_excerpt;
pub mod found_value_restore;
pub mod note_aging;
pub mod note_edit;
pub mod note_kinds;
pub mod note_lifecycle;
pub mod note_write_floor;
pub mod pad_lines;

#[cfg(test)]
mod tests;

pub use body::NotesBody;

/// The forms of the port `board.section`, from the crate of the forms the pack `context-board` publishes.
pub mod board_section_forms {
    pub use forms_board::{
        Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest, TypedRow,
    };
}
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("notes");

/// The compiled body.
pub fn body() -> NotesBody {
    NotesBody::new()
}

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const RELAY_EVIDENCE: Name = Name::new("notes.relay.evidence");
    /// A note: an Entity of Memory's with a text document (in `memory.entity`), found by its words.
    pub const NOTE: Name = Name::new("notes.note");
    /// A LOCKED note, put for its writer alone (its level in force at its birth is `writer_only`; no kind ships so):
    /// the same Entity, of a kind whose rows only their holders read (`ReaderRule::Holders`). Memory names the writer
    /// its holder at the birth, so the core's view keeps it from every other reader but the Owner, in every pack.
    pub const PRIVATE_NOTE: Name = Name::new("notes.private_note");
    /// A kind of note somebody registered: a row of the pack's own table, keyed by the kind's name and, for one that
    /// a project registered, that project (`body/project_kind.rs`). Its three defaults are Settings at this row.
    pub const KIND: Name = Name::new("notes.kind");
    /// The seal of a note: `<the note's id>/seal`. It goes with its note.
    pub const SEAL: Name = Name::new("notes.seal");
    /// A citation: `<the note's id>/cite/<the citation's id>`: an anchor in the note's document and the claims
    /// cited there. Read by the readers of its note; it goes with its note.
    pub const CITATION: Name = Name::new("notes.citation");
    /// One recorded read: the Gate's own row of `notes.locked_access.record` (a locked note opened by another than
    /// its writer, where `notes.locked_access_log` is on) and of `notes.archived.view` (an archived note's words, so
    /// that the review of the archive proposes no note still read). Keyed by the act; it holds the note's id, no word.
    pub const READ_RECORD: Name = Name::new("notes.read_record");
    /// Keys of `notes.read_record` cleared by a note's writer when the row itself could not be
    /// deleted outright: `<the note's id>/reads_cleared`. Read by the note's readers; goes with it.
    pub const READS_CLEARED: Name = Name::new("notes.reads_cleared");
    /// The Dreamer's verdict on one note at one text: `<the note's id>/review`. It goes with its note.
    pub const REVIEW: Name = Name::new("notes.review");
    /// A note archived by its kind's time: `<the note's id>/aged`: when, and when its deletion was proposed to the
    /// Owner. Ids and moments only. It goes with its note.
    pub const AGED: Name = Name::new("notes.aged");
    /// A request to an agent about a passage of a note: `<the note's id>/request/<the request's id>`. The one row
    /// that holds its words. It goes with its note.
    pub const EDIT_REQUEST: Name = Name::new("notes.edit_request");
    /// The note of a request, by the request's id. It names the note and nothing else, and goes with it.
    pub const EDIT_REQUEST_INDEX: Name = Name::new("notes.edit_request_index");
    /// A suggested change of a note: `<the note's id>/suggestion/<the suggestion's id>`. The one row that holds its
    /// words. It goes with its note.
    pub const SUGGESTION: Name = Name::new("notes.suggestion");
    /// The note of a suggestion, by the suggestion's id. It names the note and nothing else, and goes with it.
    pub const SUGGESTION_INDEX: Name = Name::new("notes.suggestion_index");
    /// A request on its way to its agent: `<the agent's id><the delivery's id>`, ids alone. Written in the request's
    /// own commit, it is the wake another pack hears. It goes with the note.
    pub const EDIT_DELIVERY: Name = Name::new("notes.edit_delivery");
    /// What moved last among a note's requests and suggestions: `<the note's id>/collab_token`. Every change of one
    /// writes it, so two changes that did not see each other never both land. It goes with its note.
    pub const COLLAB_TOKEN: Name = Name::new("notes.collab_token");
    /// A row that stands while its note does: `<the note's id>/witness`. A pack that hears this kind can ask whether
    /// it was erased, which no pack can ask of a row of Memory's own. It goes with its note.
    pub const WITNESS: Name = Name::new("notes.witness");
    /// The plain rows written from a note that go with it and are no link to it.
    pub const COLLAB: [Name; 7] = [
        EDIT_REQUEST,
        EDIT_REQUEST_INDEX,
        SUGGESTION,
        SUGGESTION_INDEX,
        EDIT_DELIVERY,
        COLLAB_TOKEN,
        WITNESS,
    ];
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const RELAY_STOP: Name = Name::new("notes.relay_stop");
    pub const CREATE: Name = Name::new("notes.create");
    pub const EDIT: Name = Name::new("notes.edit");
    pub const SEAL: Name = Name::new("notes.seal");
    /// Sets a note's seal where its kind needs a granted seal (`notes.kind.seal = granted`);
    /// held by the Owner and by whoever a Grant names for it at the note's place.
    pub const APPROVE: Name = Name::new("notes.approve");
    pub const ARCHIVE: Name = Name::new("notes.archive");
    pub const RESTORE: Name = Name::new("notes.restore");
    pub const CITE: Name = Name::new("notes.cite");
    pub const UNCITE: Name = Name::new("notes.uncite");
    pub const BRIEF_VIEW: Name = Name::new("notes.brief.view");
    /// The citation-bearing brief, under the same power as `notes.brief.view`.
    pub const CITATIONS: Name = Name::new("notes.citations");
    /// The one read that serves an ARCHIVED note's words. It is recorded (`kinds::READ_RECORD`): a note read from
    /// the archive is not proposed for deletion.
    pub const ARCHIVED_VIEW: Name = Name::new("notes.archived.view");
    pub const DIARY_READ: Name = Name::new("notes.diary.read");
    /// The record of one open of a locked note by another than its writer (`kinds::READ_RECORD`). This pack's own
    /// body calls it where `notes.locked_access_log` is on; it answers no other caller.
    pub const LOCKED_ACCESS_RECORD: Name = Name::new("notes.locked_access.record");
    pub const DIARY_READS: Name = Name::new("notes.diary.reads");
    /// Clears the recorded opens of one locked note, for its writer alone.
    pub const DIARY_CLEAR_READS: Name = Name::new("notes.diary.clear_reads");
    pub const REVIEW_NEXT: Name = Name::new("notes.review.next");
    pub const REVIEW_RECORD: Name = Name::new("notes.review.record");
    pub const PAD_OPEN: Name = Name::new("notes.pad.open");
    pub const PAD_LINE: Name = Name::new("notes.pad.line");
    pub const PAD_MARK: Name = Name::new("notes.pad.mark");
    pub const PAD_RECALL: Name = Name::new("notes.pad.recall");
    pub const KIND_REGISTER: Name = Name::new("notes.kind.register");
    pub const KIND_ARCHIVE: Name = Name::new("notes.kind.archive");
    pub const KIND_LIST: Name = Name::new("notes.kind.list");
    /// The same kinds and power as `notes.kind.list`, for batched reads.
    pub const KINDS: Name = Name::new("notes.kinds");
    /// The notes the monthly review proposed to delete, for the Owner to read and decide.
    pub const TOMBSTONE_PROPOSED: Name = Name::new("notes.tombstone.proposed");
    pub const LIST: Name = Name::new("notes.list");
    pub const FIND: Name = Name::new("notes.find");
    /// The entry that fills `board.section.fill` of the port `board.section`; only the core calls it.
    pub const BOARD_SECTION: Name = Name::new("notes.board.section");
    /// The entries that fill the five operations of the port `artifacts.kind`; only the core calls them.
    pub const ARTIFACT_VERSIONS: Name = Name::new("notes.artifact.versions");
    pub const ARTIFACT_UNITS: Name = Name::new("notes.artifact.units");
    pub const ARTIFACT_CARRY: Name = Name::new("notes.artifact.carry");
    pub const ARTIFACT_FILE: Name = Name::new("notes.artifact.file");
    pub const ARTIFACT_PIN: Name = Name::new("notes.artifact.pin");
    /// Asks a live agent to change, or to suggest a change of, a passage of a note.
    pub const EDIT_REQUEST: Name = Name::new("notes.edit_request");
    pub const EDIT_REQUEST_READ: Name = Name::new("notes.edit_request.read");
    pub const EDIT_REQUEST_LIST: Name = Name::new("notes.edit_request.list");
    /// The asked agent's words where it changes nothing.
    pub const EDIT_REQUEST_ANSWER: Name = Name::new("notes.edit_request.answer");
    /// The asked agent makes the change a `Direct` request asks for, under the power `notes.edit`.
    pub const EDIT_REQUEST_APPLY: Name = Name::new("notes.edit_request.apply");
    pub const SUGGEST: Name = Name::new("notes.suggest");
    pub const SUGGESTION_LIST: Name = Name::new("notes.suggestion.list");
    /// Makes the suggested change, under the power `notes.edit`.
    pub const SUGGESTION_ACCEPT: Name = Name::new("notes.suggestion.accept");
    /// Lets a suggestion go, under the power `notes.edit`.
    pub const SUGGESTION_REJECT: Name = Name::new("notes.suggestion.reject");
    /// The suggester takes it back, under the power `notes.suggest`.
    pub const SUGGESTION_WITHDRAW: Name = Name::new("notes.suggestion.withdraw");
    /// Where a note stands now, with no word of it: for a page that watches it.
    pub const HEAD_READ: Name = Name::new("notes.head.read");
    /// The facts a message shows of a note it carries, with no word of its text.
    pub const ATTACHMENT_VIEW: Name = Name::new("notes.attachment.view");
}

/// Its jobs; each is also a write verb of its name.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Archives each note that is past its kind's time. It deletes nothing.
    pub const AGE: Name = Name::new("notes.age");
    /// Proposes to the Owner the notes long archived. It deletes nothing.
    pub const TOMBSTONE_REVIEW: Name = Name::new("notes.tombstone.review");
}

/// Its Setting keys. Every one is NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// When the Dreamer may extract from a note of a kind: `allowed`, `after_seal`, `private_only`, `disabled`.
    pub const KIND_EXTRACTION: Name = Name::new("notes.kind.extraction");
    /// Where a note of a kind is put: `writer_only`, `relationship`, `vault`, `explicit_only`.
    pub const KIND_LEVEL: Name = Name::new("notes.kind.level");
    /// The days after which a note of a kind is archived; unset: not archived by time.
    pub const KIND_ARCHIVE_AFTER: Name = Name::new("notes.kind.archive_after");
    /// Who may seal a note of a kind: `writer` (the default; any caller of `notes.seal`) or `granted` (`notes.approve`).
    pub const KIND_SEAL: Name = Name::new("notes.kind.seal");
    /// The shortest text of an agent's own note at its birth, in characters.
    pub const AUTO_MIN_CHARS: Name = Name::new("notes.auto.min_chars");
    /// The cadence of `notes.age`.
    pub const AGE_EVERY: Name = Name::new("notes.age.every");
    /// The cadence of `notes.tombstone.review`.
    pub const TOMBSTONE_REVIEW_EVERY: Name = Name::new("notes.tombstone.review.every");
    /// How many times its kind's archive time a note stays archived before it is proposed.
    pub const TOMBSTONE_PROPOSE_AFTER: Name = Name::new("notes.tombstone.propose_after");
    /// Whether an open of a LOCKED note by another than its writer leaves a record, which the writer reads with
    /// `notes.diary.reads`. Off as it ships. On for the vault, or at one note's row for that note alone. An open of a
    /// note that is not locked, and a writer's of their own, leave none either way.
    pub const LOCKED_ACCESS_LOG: Name = Name::new("notes.locked_access_log");
    /// The most bytes a note's text may have; unset: no cap.
    pub const NOTE_MAX_BYTES: Name = Name::new("notes.note.max_bytes");
    /// Show the rules in force once per context and revision (`first`) or every start (`each`).
    pub const START_CONDUCT: Name = Name::new("notes.start.conduct");
    /// Show the charter once per context (`first`), every start (`each`) or by reference (`title`).
    pub const START_CHARTER: Name = Name::new("notes.start.charter");
    /// The newest lines of the pad shown whole on the board.
    pub const PAD_NEWEST_WHOLE: Name = Name::new("notes.pad.newest_whole");
    /// The older lines of the pad shown as titles.
    pub const PAD_FOLDED_SHOWN: Name = Name::new("notes.pad.folded_shown");
    /// The words of a folded line's title.
    pub const PAD_FOLD_WORDS: Name = Name::new("notes.pad.fold_words");
    /// The lines a recall over the pad answers.
    pub const PAD_RECALL_LINES: Name = Name::new("notes.pad.recall_lines");
    /// The notes one `notes.list` gives when it names no `count` and no `since` (good defaults B9, 28 Dec 2026): 64.
    pub const LIST_COUNT_DEFAULT: Name = Name::new("notes.list.count_default");
    /// The most notes one `notes.list` gives, whatever `count` it names, and the count of a list by `since` that names
    /// none (B9): 512. A list of more pages through `since` or `order`; no one call reads and answers a whole vault.
    pub const LIST_COUNT_MAX: Name = Name::new("notes.list.count_max");
}

/// The names of other packs and of the core that this pack leans on. A port and a kind are names, not Rust items.
pub mod leans_on {
    use core_pack_api::base::register::Name;
    /// The port of `context-board` this pack fills, and its one operation.
    pub const BOARD_SECTION: Name = Name::new("board.section");
    pub const BOARD_SECTION_FILL: Name = Name::new("board.section.fill");
    /// The port of `artifacts` this pack fills for the kind `notes.note`, and its five operations.
    pub const ARTIFACTS_KIND: Name = Name::new("artifacts.kind");
    pub const ARTIFACTS_VERSIONS: Name = Name::new("artifacts.kind.versions");
    pub const ARTIFACTS_UNITS: Name = Name::new("artifacts.kind.units");
    pub const ARTIFACTS_CARRY: Name = Name::new("artifacts.kind.carry");
    pub const ARTIFACTS_FILE: Name = Name::new("artifacts.kind.file");
    pub const ARTIFACTS_PIN: Name = Name::new("artifacts.kind.pin");
    /// The two verbs of `document-editing` that move a document's head: the hook `notes.sealed_head` runs before them.
    pub const DOCUMENTS_EDIT: Name = Name::new("documents.edit");
    pub const DOCUMENTS_WRITE_WHOLE: Name = Name::new("documents.write_whole");
    /// The two verbs of `document-editing` that move a document's head by settling a fork: blocked for approved notes.
    pub const DOCUMENTS_ACCEPT: Name = Name::new("documents.accept");
    pub const DOCUMENTS_UNDO_ACCEPT: Name = Name::new("documents.undo_accept");
    /// The core read that names a project's chain of parents, for `notes.list` with places above.
    pub const PROJECT_READ_PARENT_CHAIN: Name = Name::new("project.read_parent_chain");
    /// The tags of the two notes the Engine's start hook keeps of its own starts: the map of a long
    /// start, and a start mark that ended with no turn (`START_MAP_TAG` and `ENDED_NO_TURN_TAG` of
    /// `hosts/node/src/hook.rs`).
    pub const START_BOOKKEEPING_TAGS: [&str; 2] = ["start-map", "start-mark-ended"];
}

/// The hook before `documents.edit` and `documents.write_whole`: the head of a sealed note does not move.
pub const HOOK_SEALED_HEAD: Name = Name::new("notes.sealed_head");

/// The one effect its writes reach: rows of notes change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("notes.rows");

/// The words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The kind of note is neither shipped nor registered, or its name is no kind's name.
    pub const KIND_UNKNOWN: Name = Name::new("notes.kind_unknown");
    /// An agent's own note is under the floor of `notes.auto.min_chars` at its birth.
    pub const TOO_SHORT: Name = Name::new("notes.too_short");
    /// The note is sealed: its head does not move.
    pub const SEALED: Name = Name::new("notes.sealed");
    /// The note requires `notes.approve` (a granted kind's seal, or archiving/restoring an approved note).
    pub const APPROVAL_REQUIRED: Name = Name::new("notes.approval_required");
    /// The text is longer than `notes.note.max_bytes` in force.
    pub const TOO_LONG: Name = Name::new("notes.too_long");
    /// No note with that id is shown at this place.
    pub const NO_SUCH_NOTE: Name = Name::new("notes.no_such_note");
    /// A kind's registration, a note's overrides or a pad's line is refused by its rule.
    pub const REFUSED_BY_RULE: Name = Name::new("notes.refused_by_rule");
    /// The arguments do not read as the verb's input form.
    pub const UNREADABLE: Name = Name::new("notes.unreadable");
    /// The pack has no verb, job or hook of that name.
    pub const NO_SUCH_ENTRY: Name = Name::new("notes.no_such_entry");
    /// The note is archived: `notes.brief.view` does not serve it. Its words are read with `notes.archived.view`,
    /// the read that is recorded.
    pub const ARCHIVED: Name = Name::new("notes.archived");
    /// The hook `notes.sealed_head` cannot read a call of `documents.edit` or `documents.write_whole`: the call is
    /// not run.
    pub const EDIT_UNREADABLE: Name = Name::new("notes.edit_unreadable");
    pub const RELAY_DENIED: Name = Name::new("relay.denied");
    pub const RELAY_BAD_SOURCE: Name = Name::new("relay.bad_source");
    pub const RELAY_SOURCE_CONFLICT: Name = Name::new("relay.source_conflict");
    /// The words the suggestion or the request is about changed since: nothing was written.
    pub const SUGGESTION_STALE: Name = Name::new("notes.suggestion_stale");
    /// The suggestion was accepted, rejected or replaced before.
    pub const SUGGESTION_SETTLED: Name = Name::new("notes.suggestion_settled");
    /// The request was answered, applied or closed before.
    pub const REQUEST_SETTLED: Name = Name::new("notes.request_settled");
    /// The same `once_for` named another request before.
    pub const CONFLICT: Name = Name::new("notes.conflict");
    /// The caller, or the agent asked, may not do this on this note.
    pub const NOT_ALLOWED: Name = Name::new("notes.not_allowed");
    /// The version or the passage named is none of the note's text as it stands.
    pub const ANCHOR_INVALID: Name = Name::new("notes.anchor_invalid");
    pub const ALL: [Name; 20] = [
        KIND_UNKNOWN,
        TOO_SHORT,
        SEALED,
        APPROVAL_REQUIRED,
        TOO_LONG,
        NO_SUCH_NOTE,
        REFUSED_BY_RULE,
        UNREADABLE,
        NO_SUCH_ENTRY,
        ARCHIVED,
        EDIT_UNREADABLE,
        RELAY_DENIED,
        RELAY_BAD_SOURCE,
        RELAY_SOURCE_CONFLICT,
        SUGGESTION_STALE,
        SUGGESTION_SETTLED,
        REQUEST_SETTLED,
        CONFLICT,
        NOT_ALLOWED,
        ANCHOR_INVALID,
    ];
}

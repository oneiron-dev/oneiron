//! The pack's input and output forms, encoded with postcard, fields in the order written. The names of the forms
//! are [`names`]. The forms of `board.section` are spelt again from the board's published names (commit fee4aaee).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NEEDS_YOU_ARGS: Name = Name::new("views.form.needs_you_args");
    pub const NEEDS_YOU: Name = Name::new("views.form.needs_you");
    pub const ACTIVITY_ARGS: Name = Name::new("views.form.activity_args");
    pub const ACTIVITY: Name = Name::new("views.form.activity");
    pub const AGENT_INBOX_ARGS: Name = Name::new("views.form.agent_inbox_args");
    pub const AGENT_INBOX: Name = Name::new("views.form.agent_inbox");
    pub const ACTIVITY_ADD_ARGS: Name = Name::new("views.form.activity_add_args");
    pub const ACTIVITY_ADDED: Name = Name::new("views.form.activity_added");
    pub const MARK_ARGS: Name = Name::new("views.form.mark_args");
    pub const MARKED: Name = Name::new("views.form.marked");
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
}

/// A reader's mark on an item. `Unmarked` takes a mark back (the undo of `views.mark` is `views.mark` again).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Mark {
    Seen,
    /// Hidden until `until`, or until a newer event on the item's thread; shown again when the read's moment passes
    /// it, no job runs for it.
    Later,
    /// Hidden until a newer event on the item's thread (the row it is about): the thread's newest event is compared
    /// with the moment the mark was set (old rule: the item's own latest event against the mark).
    Done,
    Unmarked,
}

/// `views.mark`: the caller's own mark on one item, at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkArgs {
    /// Whose mark. It grants nothing: the body cuts it to the one the act is for (`cx.for_whom`) and refuses any
    /// other id with `views.not_your_mark`; one person never marks for another.
    pub reader: Id,
    /// The item: an activity item's key, or the key of an ask or a proposal a view gave.
    pub item: RowKey,
    pub mark: Mark,
    /// For `Later`: until when (a `Later` that names no moment is refused). Ignored for the other marks.
    pub until: Option<Moment>,
}

/// What `views.mark` answers: the item and the mark it had before (to undo with).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub item: RowKey,
    pub mark: Mark,
    pub before: Mark,
    pub before_until: Option<Moment>,
}

/// `views.activity.add`: one event of the calling pack. The item is written at the call's place (call it at the
/// place of the row it is about) and shown to those who may read that row there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityAddArgs {
    /// The row the item is about; the caller's act must be shown it. An erase of it takes the item.
    pub about: RowKey,
    /// What happened, as a word of the calling pack (`browser.takeover_asked`, `federation.outbox_copy_kept`).
    pub what: Name,
    /// The producer's id of the event: the same event added again at the same place about the same row finds its
    /// item and changes no mark; at another place, or about another row, it is another item.
    pub event: Id,
    /// One line for a reader; content of the row it is about only.
    pub line: String,
    /// The people it concerns (an owner who should see it); empty: everyone who may read the row.
    pub concerns: Vec<Id>,
}

/// What `views.activity.add` answers: the item's key, and whether this call wrote it (false: it was there).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityAdded {
    pub item: RowKey,
    pub written: bool,
}

/// What a needs-you or an activity line is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ItemSort {
    /// An open ask of Check-in's.
    Ask,
    /// A proposal a run left for review.
    Proposal,
    /// An activity item.
    Activity,
}

/// Why an item stands first in its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Exception {
    None,
    /// The row changed since it was asked about (old: a stale hash).
    Changed,
    Conflict,
    Overdue,
}

/// One line of a view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewItem {
    pub key: RowKey,
    pub sort: ItemSort,
    pub exception: Exception,
    /// When the row was last written, by its stamp.
    pub at: Moment,
    /// The reader's mark on it, if any is in force.
    pub mark: Option<Mark>,
    /// The verbs a reader may call on it (buttons a lens file draws); none for a settled or stale target.
    pub verbs: Vec<Name>,
}

/// One group: an ask's place, a proposal's run, an activity item's thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroup {
    /// The group's id (a place, a run or a row, by fingerprint).
    pub group: Id,
    pub items: Vec<ViewItem>,
}

/// `views.needs_you`: a page of the reader's groups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NeedsYouArgs {
    /// `None`: the key `views.page_default`.
    pub page: Option<u32>,
    /// The cursor `next` of the page before; `None`: the first page.
    pub after: Option<RowKey>,
    /// `None`: the key `views.needs_you.show`.
    pub show: Option<Name>,
}

/// What `views.needs_you`, `views.activity` and `views.agent_inbox` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewPage {
    /// The page's threads, newest first. A page holds the rows asked for (the key `views.page_default`) and then
    /// the rest of the thread its last row belongs to: a thread is never cut.
    pub groups: Vec<ViewGroup>,
    /// Where to read on from: the key of the last item served, a position in the order of the keys that names no
    /// authority and need not stand any more (old FIX 9873); `None`: no item lies past this page.
    pub next: Option<RowKey>,
}

/// `views.activity`: a page of activity items at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ActivityArgs {
    pub page: Option<u32>,
    pub after: Option<RowKey>,
}

/// `views.agent_inbox`: one agent's slice, at the call's place: the caller's rows cut to the agent, with the
/// AGENT's marks as the read state (old `agent_inbox_lens.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInboxArgs {
    pub agent: Id,
    pub page: Option<u32>,
    pub after: Option<RowKey>,
}

// ---- The forms of `board.section`, spelt again from the board's names (fields and variants in its order). ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoFilter {
    Mine,
    Actor(Id),
    Class(ActorClass),
    Group(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SectionLayoutState {
    pub folded: bool,
    pub keep: Vec<RowKey>,
    pub who: Option<WhoFilter>,
    pub status: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRequest {
    pub part: Part,
    pub message: Option<String>,
    pub budget_tokens: u32,
    pub rows_max: u32,
    pub after: Option<RowKey>,
    pub layout: SectionLayoutState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Text(String),
    Int(i64),
    Flag(bool),
    At(Moment),
    Row(RowKey),
    Person(Id),
    Word(Name),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub label: String,
    pub value: CellValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRow {
    pub key: RowKey,
    pub cells: Vec<Cell>,
    pub verbs: Vec<Name>,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub label: String,
    pub count: u64,
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SectionAnswer {
    pub rows: Vec<TypedRow>,
    pub total: u64,
    pub counts: Vec<Count>,
}

/// Walks every form the declaration names, once each, with the
/// Rust type its bytes are (the FormWalker seam).
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<NeedsYouArgs>(names::NEEDS_YOU_ARGS);
    w.form::<ViewPage>(names::NEEDS_YOU);
    w.form::<ActivityArgs>(names::ACTIVITY_ARGS);
    w.form::<ViewPage>(names::ACTIVITY);
    w.form::<AgentInboxArgs>(names::AGENT_INBOX_ARGS);
    w.form::<ViewPage>(names::AGENT_INBOX);
    w.form::<ActivityAddArgs>(names::ACTIVITY_ADD_ARGS);
    w.form::<ActivityAdded>(names::ACTIVITY_ADDED);
    w.form::<MarkArgs>(names::MARK_ARGS);
    w.form::<Marked>(names::MARKED);
    w.form::<SectionRequest>(names::SECTION_REQUEST);
    w.form::<SectionAnswer>(names::SECTION_ANSWER);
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

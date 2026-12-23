//! The pack's forms: the bodies of its rows, and the arguments and outputs of its verbs (inside the core's frame,
//! `core_pack_api::ActInput::args`), encoded with postcard, fields in the order written. [`names`] are their names
//! in the declaration. The forms of the `tasks` pack this pack uses are named in `tasks_forms.rs`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("linear.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("linear.form.connect_args");
    pub const CONNECTED: Name = Name::new("linear.form.connected");
    pub const TASK_REF: Name = Name::new("linear.form.task_ref");
    pub const BIND_ARGS: Name = Name::new("linear.form.bind_args");
    pub const LINK_STATE: Name = Name::new("linear.form.link_state");
    pub const PUSHED: Name = Name::new("linear.form.pushed");
    pub const PUSH_ARGS: Name = Name::new("linear.form.push_args");
    /// The contract's own frame of a try of work: `core_pack_api::WorkTry`.
    pub const WORK_TRY: Name = Name::new("linear.form.work_try");
    /// The contract's own form: `core_pack_api::OutcomeTold`.
    pub const OUTCOME_TOLD: Name = Name::new("linear.form.outcome_told");
    /// The contract's own frame of heard changes: `core_pack_api::HeardChanges`.
    pub const HEARD_CHANGES: Name = Name::new("linear.form.heard_changes");
    pub const ISSUE_CHANGE: Name = Name::new("linear.form.issue_change");
    pub const APPLIED: Name = Name::new("linear.form.applied");
    pub const MAPPING_SEEN: Name = Name::new("linear.form.mapping_seen");
    pub const MAPPING_EDIT: Name = Name::new("linear.form.mapping_edit");
    pub const PROVENANCE_ARGS: Name = Name::new("linear.form.provenance_args");
    pub const PROVENANCE_PAGE: Name = Name::new("linear.form.provenance_page");
    pub const PULLED: Name = Name::new("linear.form.pulled");
    /// The contract's own forms of a request and its answer: `core_pack_api::RequestFrame`, `FarAnswer`.
    pub const REQUEST_FRAME: Name = Name::new("linear.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("linear.form.far_answer");
    // NAMES[tasks]: the port's forms are the tasks pack's names (shared/names/tasks.md, section 5).
    pub const TRACKER_CHANGED: Name = Name::new("tasks.form.tracker_changed");
    pub const TRACKER_TOLD: Name = Name::new("tasks.form.tracker_told");
}

// ---------------------------------------------------------------------------------------------
// The values both sides share
// ---------------------------------------------------------------------------------------------

/// One issue of Linear: its opaque id, its team's id and the identifier people read (`ENG-123`). Old
/// `LinearIssueRef`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct IssueRef {
    pub issue_id: String,
    pub team_id: String,
    pub identifier: String,
}

/// The five fields that travel both ways, in the old stable (sorted) order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Field {
    AssigneeRef,
    Description,
    Priority,
    Status,
    Title,
}

impl Field {
    pub const ALL: [Field; 5] = [Field::AssigneeRef, Field::Description, Field::Priority, Field::Status, Field::Title];
}

/// The values of the five fields on one side. Old `MirroredTaskFields`: the assignee is Linear's user id and the
/// status Linear's state id, each through its map key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fields {
    pub title: String,
    pub description: Option<String>,
    pub priority: Option<u8>,
    pub assignee_ref: Option<String>,
    pub status: String,
}

/// Which way one operation moved. Old `LinearSyncDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    TaskToIssue,
    IssueToTask,
}

/// A field both sides moved: neither was overwritten. Hashes only, never a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldClash {
    pub field: Field,
    /// The hash of the task's value that was not overwritten.
    pub task_hash: Id,
    /// The hash of Linear's value that was not applied.
    pub issue_hash: Id,
}

// ---------------------------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------------------------

/// `linear.link`: one task and its issue. Old `TaskIssueLink`, with the seen digests moved to `linear.event` rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRow {
    pub task: Option<Id>,
    /// `None`: the next push creates the issue.
    pub issue: Option<IssueRef>,
    /// The task left the mirror (an unlink): no push, no apply.
    pub opted_out: bool,
    /// The task's revision last synchronized (the tasks pack's row version as `tasks.get` stood).
    pub task_revision: u64,
    /// Linear's `updatedAt` last synchronized, in milliseconds.
    pub issue_updated_at_ms: u64,
    /// For each field, the hash of the value both sides last agreed on.
    pub base: BTreeMap<Field, Id>,
    /// For each field, the hash of the value Linear is known to hold (ONE-1959: never a value only written here).
    pub remote: BTreeMap<Field, Id>,
    pub clashes: Vec<FieldClash>,
    pub last_operation: Option<Id>,
    pub last_direction: Option<Direction>,
    pub mapping_revision: u64,
    pub link_revision: u64,
    /// A push is owed: the tasks pack told a change that has not left yet.
    pub owed: bool,
    /// The act of the push whose outcome has not come yet: the outcome settles this link and no other.
    pub pushed_in: Option<Id>,
    /// The team and the mapping's digest the pending push was sent under: its answer is read with that mapping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushed_under: Option<PushedUnder>,
    /// The fields Linear holds a value of that the mapping in force when it was read does not name (a provider's
    /// default state or assignee): kept apart, never hashed as a vault value, never a reason to stay pending.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmapped: Vec<Field>,
    /// How many changes `tasks` told of this task: the key of each owed change's own work (an assign or a cancel
    /// changes no version of the task's row).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub changes_told: u64,
    /// The task's edit number `tasks` told last (`TrackerChanged::edits`): an inbound title revises the task's line
    /// at this number and no other (0: a task never revised, or none told yet).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub told_edits: u32,
    /// For each mirror field Linear alone changed last: the hash of the vault's value then. While the vault's value
    /// hashes the same, the vault has not moved that field since the base (old `task_verb/linear_store.rs` read the
    /// task's side of a mirror field from the mirror it kept).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mirror: BTreeMap<Field, Id>,
}

fn is_zero<N: Default + PartialEq>(n: &N) -> bool {
    *n == N::default()
}

/// What a pending push was sent under: the team and the digest of the mapping in force (`Mapping::digest`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushedUnder {
    pub team: String,
    pub mapping: Id,
}

/// What made one event row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Delivery,
    Pull,
    Push,
    MappingEdit,
}

/// `linear.event`: the replay identity of one consumed change, sent push or mapping edit. No field value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRow {
    pub task: Id,
    pub kind: EventKind,
    pub direction: Direction,
    pub digest: Id,
    pub how: ApplyHow,
    pub at: Moment,
    /// For an inbound change, the digest of what it said (`merge::content_digest`): the same delivery id with other
    /// content is refused (old OF-427 C4). Always written: the row travels inside a positional page
    /// (`ProvenancePage`), where a field left out would take the next one's bytes.
    #[serde(default)]
    pub content: Option<Id>,
}

/// `linear.cursor`: where the pull stands, for one team: a pull under another team starts again. A sweep reads the
/// issues updated at or after the checkpoint of the last finished sweep, page by page (the page's cursor is kept
/// inside ONE sweep only: a provider's opaque cursor need not hold the sort value, and an issue it names moves when
/// it is updated). Old `linear_sync/engine.rs` judged what is behind by the update moment (`inbound_already_seen`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorRow {
    pub team: String,
    /// The next page's cursor inside the running sweep; `None` between sweeps.
    pub cursor: Option<String>,
    /// The newest update the last finished sweep read: the next sweep reads from its moment on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Checkpoint>,
    /// The newest update the running sweep has read so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest: Option<Checkpoint>,
}

/// One update of one issue: its moment (Linear's `updatedAt`, in milliseconds) and the issue's id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Checkpoint {
    pub updated_at_ms: u64,
    pub issue_id: String,
}

impl Checkpoint {
    pub fn of(change: &IssueChange) -> Checkpoint {
        Checkpoint { updated_at_ms: change.updated_at_ms, issue_id: change.issue.issue_id.clone() }
    }
}

impl CursorRow {
    /// The state after one page: inside the sweep, the next page's cursor and the newest update read so far; at the
    /// sweep's last page, no cursor, and the newest update read is the next sweep's checkpoint.
    pub fn after_page(&self, changes: &[IssueChange], next: Option<String>) -> CursorRow {
        let newest = changes.iter().map(Checkpoint::of).chain(self.newest.clone()).max();
        match next {
            Some(cursor) => CursorRow { team: self.team.clone(), cursor: Some(cursor), since: self.since.clone(), newest },
            None => CursorRow { team: self.team.clone(), cursor: None, since: newest.or_else(|| self.since.clone()), newest: None },
        }
    }

    /// The update the checkpoint names exactly was read by the last sweep. Another issue at the same moment is not
    /// (two updates may share a moment: old `inbound_already_seen` compares strictly).
    pub fn read_already(&self, change: &IssueChange) -> bool {
        self.since.as_ref() == Some(&Checkpoint::of(change))
    }
}

/// `linear.issue`: the task that links one issue; `None` once that link was unbound (the row stays: a plain delete
/// of a travelling row comes back from another machine).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueLinkRow {
    pub task: Option<Id>,
}

/// `linear.pushed`: the task a push act settles (keyed by the act).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushedRow {
    pub task: Id,
}

/// `linear.account`: the handle of the kept login (an id), never its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub login: Id,
}

// ---------------------------------------------------------------------------------------------
// The verbs' forms
// ---------------------------------------------------------------------------------------------

/// `linear.connect`: the handle of a login the Owner kept with Secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectArgs {
    pub login: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connected {
    pub login: Id,
}

/// `linear.push`: the task and everything the push is asked under, as `linear.mapping` answered them. What was
/// approved is what is sent: the body compares each with the live value after the yes and refuses a difference with
/// a word of its own (`linear.task_edited`, `linear.link_rebound`, `linear.account_changed`); the fill is bound to
/// the task's row at `task_version` and to the account [`crate::account_id`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushArgs {
    pub task: Id,
    /// The version of the task's row (`Row::version`) the asker saw.
    pub task_version: Id,
    /// The link's generation (`mapping_revision`).
    pub link_generation: u64,
    /// The digest of the team and the two maps in force (`Mapping::digest`).
    pub mapping: Id,
    /// The handle of the kept login connected (`linear.connect`).
    pub login: Id,
    /// The hash of each field as the asker read it through `tasks.get` (`Fields::hashes`): an assign, a reassign or
    /// a cancel writes only a fact row of `tasks` and leaves the task row's version as it was.
    pub fields: BTreeMap<Field, Id>,
}

/// `linear.unbind`, `linear.mapping`.
// OWN FORM: the input of two verbs of this pack (`linear.form.task_ref`); the `TaskRef` of `tasks` only looks like it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// `linear.bind`: the task, and the issue it is bound to (`None`: the next push creates one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub task: Id,
    pub issue: Option<IssueRef>,
}

/// What `linear.bind`, `linear.unbind` and `linear.mapping.edit` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkState {
    pub task: Id,
    pub bound: bool,
    pub opted_out: bool,
    pub mapping_revision: u64,
}

/// How a push ended in its own act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PushHow {
    /// The request is journalled; it leaves after the commit and its outcome settles the link.
    Journalled,
    /// Nothing changed since the last push.
    Unchanged,
    /// No team set, no link, or the task left the mirror.
    NotMirrored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pushed {
    pub task: Id,
    pub how: PushHow,
}

/// `linear.apply`: one change of one issue. Old `LinearIssueChange`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueChange {
    pub event_id: String,
    pub issue: IssueRef,
    pub updated_at_ms: u64,
    pub fields: Fields,
}

/// How an inbound change ended. Old `LinearMirrorStatus`, with `ignored`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApplyHow {
    Applied,
    Ignored,
    ClashKept,
    NoopEcho,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub task: Option<Id>,
    pub how: ApplyHow,
}

/// One link as `linear.mapping` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkSeen {
    pub issue: Option<IssueRef>,
    pub task_revision: u64,
    pub issue_updated_at_ms: u64,
    pub clashes: Vec<FieldClash>,
    pub link_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MappingSeen {
    pub task: Id,
    pub link: Option<LinkSeen>,
    pub opted_out: bool,
    pub mapping_revision: u64,
    /// The input of a push of this task as it stands now: `None` with no team, no login or no bound link.
    pub push: Option<PushArgs>,
}

/// One mapping edit. Old `LinearMappingOp`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MappingOp {
    /// Links an unlinked task to an issue of the team that no other task links.
    Link { issue: IssueRef },
    /// Removes the link and takes the task out of the mirror; the task and the issue stay.
    Unlink,
    /// Takes an unlinked task back in; the next push creates a fresh issue.
    Mirror,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MappingEdit {
    pub task: Id,
    pub expected_mapping_revision: u64,
    pub op: MappingOp,
}

/// `linear.provenance`: a task's events newest first, `count` of them (`None`: `linear.provenance_page`), older
/// than `before` when given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceArgs {
    pub task: Id,
    pub before: Option<Moment>,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenancePage {
    pub task: Id,
    pub events: Vec<EventRow>,
    pub more: bool,
}

/// What one run of the pull did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pulled {
    pub applied: u32,
    pub ignored: u32,
    pub clashes: u32,
    pub echoes: u32,
}

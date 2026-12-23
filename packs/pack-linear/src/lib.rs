//! The **linear** pack: one task of the vault mirrored to one Linear issue, both ways.
//!
//! The one decision it hides: how a change on either side meets the other. The link of a task keeps two watermarks
//! and, for each of the five mirrored fields, the hash of the value Linear is known to hold; a field changed on both
//! sides is kept as a clash and overwrites neither (old `crates/oneiron/src/linear_sync/engine.rs`, the merge).
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. The pack shapes the GraphQL text of each
//! request ([`wire`]); the base host sends it through the broker, which places the login. The pack holds no client,
//! no socket and no credential.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`ports`] and [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration item by item; `forms.rs` its forms; `tasks_forms.rs` the forms of the
//! `tasks` pack it calls (types of `forms-tasks`); `merge.rs` the pure merge; `wire.rs` the pure request and answer shapes;
//! `body.rs` the entries.

mod body;
mod declaration;
pub mod forms;
pub mod merge;
pub mod tasks_forms;
pub mod wire;

#[cfg(test)]
mod tests;

pub use body::LinearBody;
pub use declaration::{declaration, defaults};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("linear");

/// Its kinds of row, each in a table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One task and one issue: the watermarks, the field hashes Linear is known to hold, the clashes, the mapping
    /// revision. No field value. Travels; goes with the task.
    pub const LINK: Name = Name::new("linear.link");
    /// One row per consumed delivery, sent push, mapping edit: direction, digest, task, time. No field value.
    /// Travels; goes with the task.
    pub const EVENT: Name = Name::new("linear.event");
    /// The team and the last page cursor of the pull. Stays on the machine that pulls.
    pub const CURSOR: Name = Name::new("linear.cursor");
    /// The handle of the kept login the requests use (never its value). One row, at the vault.
    pub const ACCOUNT: Name = Name::new("linear.account");
    /// One row per Linear issue id: the task that links it (old `task_verb/linear_store.rs`, the issue-keyed reverse
    /// entry). The one-issue rule is kept by this key, never by a scan. Travels; goes with the task.
    pub const ISSUE: Name = Name::new("linear.issue");
    /// One row per push act: the task whose link its outcome settles, so the outcome reads the link by key, never by
    /// a scan. Only a create leaves, at most one per link generation. Travels; goes with the task.
    pub const PUSHED: Name = Name::new("linear.pushed");
    /// The kind of a task's entity (NAMES[tasks], section 4).
    pub const TASK: Name = Name::new("tasks.task");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const CONNECT: Name = Name::new("linear.connect");
    pub const BIND: Name = Name::new("linear.bind");
    pub const UNBIND: Name = Name::new("linear.unbind");
    /// The send: one task to Linear now.
    pub const PUSH: Name = Name::new("linear.push");
    /// The entry that hears the outcome of a push. Only the core calls it.
    pub const PUSH_OUTCOME: Name = Name::new("linear.push.outcome");
    /// The filler's entry of `tasks.tracker.changed`: notes that a push is owed; sends nothing.
    pub const TASK_CHANGED: Name = Name::new("linear.task_changed");
    /// The entry of the work that pushes one owed revision of a task: only the core calls it, once per try.
    pub const PUSH_OWED: Name = Name::new("linear.push_owed");
    /// The entry that hears the kinds of `tasks` (the fallback of a missed fill): marks a push owed; sends nothing.
    /// Only the core calls it.
    pub const TASKS_HEARD: Name = Name::new("linear.tasks_heard");
    /// One issue change, from the pull or from a verified delivery, through the merge.
    pub const APPLY: Name = Name::new("linear.apply");
    pub const MAPPING: Name = Name::new("linear.mapping");
    pub const MAPPING_EDIT: Name = Name::new("linear.mapping.edit");
    pub const PROVENANCE: Name = Name::new("linear.provenance");
}

/// The pull job (also a write verb of the same name).
pub const JOB_PULL: Name = Name::new("linear.pull");

/// Its effects. None is guarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const LINK_ROWS: Name = Name::new("linear.link_rows");
    pub const SEND: Name = Name::new("linear.send");
}

/// The port a request to Linear leaves through, and the port of `tasks` it fills.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const API: Name = Name::new("linear.api");
    /// A GraphQL query: a read outside.
    pub const QUERY: Name = Name::new("linear.api.query");
    /// A GraphQL mutation: an effect outside that can be looked up.
    pub const MUTATE: Name = Name::new("linear.api.mutate");
    // NAMES[tasks]: shared/names/tasks.md, section 5.
    pub const TASKS_TRACKER: Name = Name::new("tasks.tracker");
    pub const TASKS_TRACKER_CHANGED: Name = Name::new("tasks.tracker.changed");
}

/// Its Setting keys. Every one NORMAL (the brief's ruling a).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How far one connected account is trusted as a SOURCE, `standard` until it is set: a name at the account's own
    /// row. No permission: no pull or push reads it.
    pub const SOURCE_LEVEL: Name = Name::new("linear.source.level");
    pub const TEAM: Name = Name::new("linear.team");
    pub const PULL_EVERY: Name = Name::new("linear.pull_every");
    pub const PAGE_SIZE: Name = Name::new("linear.page_size");
    pub const STATUS_MAP: Name = Name::new("linear.status_map");
    pub const ASSIGNEE_MAP: Name = Name::new("linear.assignee_map");
    pub const PROVENANCE_PAGE: Name = Name::new("linear.provenance_page");
}

/// The purposes of its fingerprints.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The hash of one field's value (old `LINEAR_SYNC_FIELD_DOMAIN`).
    pub const FIELD: Purpose = Purpose::new("linear.field");
    /// The digest of one inbound change: issue and event id (old `LINEAR_SYNC_EVENT_DOMAIN`).
    pub const EVENT: Purpose = Purpose::new("linear.event");
    /// The id of one operation: direction, task, revision, issue, `updatedAt`, event (old
    /// `LINEAR_SYNC_OPERATION_DOMAIN`).
    pub const OPERATION: Purpose = Purpose::new("linear.operation");
    /// The vault's one Linear account ([`crate::account_id`]): the id its kept login is bound to.
    pub const ACCOUNT: Purpose = Purpose::new("linear.account");
    /// The digest of the mapping in force (the team and the two maps) that a push was asked under.
    pub const MAPPING: Purpose = Purpose::new("linear.mapping");
    pub const ALL: &[Purpose] = &[FIELD, EVENT, OPERATION, ACCOUNT, MAPPING];
}

/// The words a receipt or a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const PUSHED: Name = Name::new("linear.pushed");
    pub const APPLIED: Name = Name::new("linear.applied");
    pub const IGNORED: Name = Name::new("linear.ignored");
    pub const CLASH_KEPT: Name = Name::new("linear.clash_kept");
    pub const NOOP_ECHO: Name = Name::new("linear.noop_echo");
    pub const RECEIPT_WORDS: &[Name] = &[PUSHED, APPLIED, IGNORED, CLASH_KEPT, NOOP_ECHO];

    pub const NOT_BOUND: Name = Name::new("linear.not_bound");
    pub const MAPPING_STALE: Name = Name::new("linear.mapping_stale");
    pub const INPUT_UNREADABLE: Name = Name::new("linear.input_unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("linear.no_such_entry");
    pub const NO_SUCH_TASK: Name = Name::new("linear.no_such_task");
    pub const NOT_OWNER: Name = Name::new("linear.not_owner");
    pub const ISSUE_TAKEN: Name = Name::new("linear.issue_taken");
    pub const ALREADY_BOUND: Name = Name::new("linear.already_bound");
    pub const NOT_CONNECTED: Name = Name::new("linear.not_connected");
    pub const ANSWER_UNREADABLE: Name = Name::new("linear.answer_unreadable");
    pub const SERVICE_ERROR: Name = Name::new("linear.service_error");
    pub const RATE_LIMITED: Name = Name::new("linear.rate_limited");
    pub const LOGIN_REFUSED: Name = Name::new("linear.login_refused");
    pub const SENT_NOT_PROVED: Name = Name::new("linear.sent_not_proved");
    pub const ROW_UNREADABLE: Name = Name::new("linear.row_unreadable");
    /// A delivery id that was recorded with another content (old OF-427 C4).
    pub const DELIVERY_REUSED: Name = Name::new("linear.delivery_reused");
    /// A push of the link has not settled: its mapping does not change meanwhile.
    pub const PUSH_PENDING: Name = Name::new("linear.push_pending");
    /// Linear compares nothing before an update: a linked issue is not written over (old `RemoteChanged`).
    pub const NO_ATOMIC_COMPARE: Name = Name::new("linear.no_atomic_compare");
    /// A field still clashes with Linear: no push before it is settled.
    pub const CLASH_OPEN: Name = Name::new("linear.clash_open");
    /// `linear.apply` is the entry of the pack's own pull: no other act reaches it.
    pub const NOT_OWN_PULL: Name = Name::new("linear.not_own_pull");
    /// The task was edited between the ask of a push and its yes: what was approved is not what would leave.
    pub const TASK_EDITED: Name = Name::new("linear.task_edited");
    /// The link was bound, unbound or rebound between the ask of a push and its yes.
    pub const LINK_REBOUND: Name = Name::new("linear.link_rebound");
    /// The team, a map or the kept login changed between the ask of a push and its yes: another destination or account.
    pub const ACCOUNT_CHANGED: Name = Name::new("linear.account_changed");
    /// The issue was released by another task: binding it again waits for the core's key release (ISSUE-KEY-RELEASE).
    pub const ISSUE_RELEASED: Name = Name::new("linear.issue_released");
    pub const ERROR_WORDS: &[Name] = &[
        NOT_BOUND, MAPPING_STALE, INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_TASK, NOT_OWNER, ISSUE_TAKEN, ALREADY_BOUND,
        NOT_CONNECTED, ANSWER_UNREADABLE, SERVICE_ERROR, RATE_LIMITED, LOGIN_REFUSED, SENT_NOT_PROVED, ROW_UNREADABLE,
        DELIVERY_REUSED, PUSH_PENDING, NO_ATOMIC_COMPARE, CLASH_OPEN, NOT_OWN_PULL, TASK_EDITED, LINK_REBOUND,
        ACCOUNT_CHANGED, ISSUE_RELEASED,
    ];
}

/// The id of the vault's one Linear account: the fingerprint of Linear's API host under the purpose
/// `linear.account`. It does not depend on the kept login's handle: the Owner binds a login to it once for each
/// verb that uses it (`linear.push`, `linear.pull`), the request's frame names it (`LoginUse.account`) and so does
/// the envelope of a push. A new login under `linear.connect` keeps the same account.
pub fn account_id() -> core_pack_api::base::fingerprint::Id {
    core_pack_api::base::fingerprint::Id::of(purposes::ACCOUNT, &[wire::HOST.as_bytes()])
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> LinearBody {
    LinearBody::new()
}

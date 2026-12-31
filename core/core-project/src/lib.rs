//! Notion 12: **Project** (DESIGN.md 3.3; step 2, 5.1 row 12; step 3, 1.10).
//!
//! The one decision it hides: how responsibility for a part of the vault is given: the lead, the
//! board, the roster, the links between projects, the goal as data.
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`ProjectId`],
//! [`Seats`].
//!
//! Built beside it:
//! - the project: an entity of Memory of kind `project.project`, written with Memory's
//!   `put_entity`, and its signed revisions ([`revision`]): each the whole state of the seats,
//!   signed in Secret's one format under Project's own purpose, naming the revision it follows. "A
//!   project's seats are signed revisions of the project's own row, not acts of the vault's log"
//!   (step 2, 4.2);
//! - the revision in force, a pure function of the revisions held and the values handed in
//!   ([`fold::in_force`]): rank, then a meet for a tie (PJ-4);
//! - who may revise what, one declaration ([`WHO_MAY_REVISE`]) read by [`fold::counts_after`], the
//!   seal and the Gate; and the moves of step 3's table 1.10 as a
//!   [`life::PROJECT_LIFE`] with moves that answer with a `Batch` ([`moves`]); Grant judges the
//!   power to start a project ([`powers::START`]);
//! - the graph of projects ([`graph`]): links as data, the cycle check, the chain of parents as
//!   Scope's `ParentChain`, and a slice compared with its parents' along that chain (PJ-3);
//! - the reads ([`read`]): [`read::read_seats`], the roster of the home room as Scope's `Roster`;
//! - the root project and Project's share of the first commit ([`moves::first_commit`]).
//!
//! Project reads no clock and starts nothing. It reads People's and Grant's answers only as values
//! handed in ([`fold::Handed`], [`moves::StartValues`]).
//! Out of the core, each a pack that hangs its rows on a project: tasks, coordination patterns,
//! the planner, budget lines.

use core_base::fingerprint::Purpose;
use core_people::PersonId;
use core_base::register::Name;
use core_rows::store::{KindDecl, OverLive, Shape};
use serde::{Deserialize, Serialize};

pub mod fold;
pub mod goal_spec;
pub mod graph;
pub mod life;
pub mod moves;
pub mod read;
pub mod revision;

#[cfg(test)]
mod tests;

pub use fold::{Fork, Handed, InForce, MayRevise, Owners, Rank, WHO_MAY_REVISE, Who, in_force};
pub use goal_spec::{GoalAxisKind, GoalAxisSpec, GoalPreference, GoalSpecDraft, GoalSpecSeen};
pub use life::{INVARIANTS, PROJECT_LIFE, ProjectMove, ProjectState};
pub use read::{
    ProjectSeen, parent_chain, read_goal_spec, read_in_force, read_project, read_project_role,
    read_seats, roster,
};
pub use revision::{CardId, GoalRecord, Proof, Revision, RevisionId, RevisionKind, SignedRevision, Slice};

core_base::typed_id!(
    /// The id of a project. The vault itself is the outermost project.
    pub ProjectId, "project.project"
);

/// Who answers for a project, as a value: the Gate reads it from the project's signed revisions
/// and hands it to Check-in's ladder ("who answers here") and to Scope (the roster of the
/// project's home room).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Seats {
    /// One lead, a person of either kind, or nobody yet.
    pub lead: Option<PersonId>,
    /// Whom the project answers to.
    pub board: Vec<PersonId>,
    /// Who is in it.
    pub members: Vec<PersonId>,
    /// Its parents; a sub-project may have two. Empty for the root project.
    pub parents: Vec<ProjectId>,
}

/// The seats with each list in id order and each entry once: the form a revision is signed in, so
/// that one state has one set of bytes.
pub fn normalized(seats: &Seats) -> Seats {
    fn sorted<T: Ord + Copy>(v: &[T]) -> Vec<T> {
        let mut v = v.to_vec();
        v.sort();
        v.dedup();
        v
    }
    Seats { lead: seats.lead, board: sorted(&seats.board), members: sorted(&seats.members), parents: sorted(&seats.parents) }
}

/// The field of a project's entity body (`memory.entity`) that holds its status when archived.
/// Absent means active.
pub const FIELD_STATUS: &str = "status";

/// A project's own status. It hides nothing and refuses nothing: an archived project stays
/// `Started` for every rule (seats, revisions, home room, rooms, links, children, Grants and
/// Scopes). No stored status means active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectStatus {
    #[default]
    Active,
    Archived,
}

impl ProjectStatus {
    pub(crate) const ARCHIVED_VALUE: &'static str = "archived";

    /// Reads the status from a project entity's `fields`. Absent (or any value other than
    /// `"archived"`) means active.
    pub fn from_fields(fields: &std::collections::BTreeMap<String, String>) -> Self {
        match fields.get(FIELD_STATUS).map(String::as_str) {
            Some(Self::ARCHIVED_VALUE) => Self::Archived,
            _ => Self::Active,
        }
    }
}

/// The role is an entity field, not part of the positional `ProjectSeen` or signed seats.
pub const FIELD_ROLE: &str = "role";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectRole {
    #[default]
    Workspace,
    Corpus,
}

impl ProjectRole {
    /// Only an explicit corpus mark changes a workspace's role.
    pub fn from_fields(fields: &std::collections::BTreeMap<String, String>) -> Self {
        match fields.get(FIELD_ROLE).map(String::as_str) {
            Some("corpus") => Self::Corpus,
            _ => Self::Workspace,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Corpus => "corpus",
        }
    }
}

pub use core_decls::people::{Face, FaceSeen};
pub use core_rows::memory::{FIELD_SYMBOL, KIND_PROJECT};
/// A face kept in the same field form as a person's.
pub const FIELD_FACE: &str = "face";
/// The board's structured goal, kept outside the project's signed seat revisions.
pub const FIELD_GOAL_SPEC: &str = "goal_spec";

pub const KEY_SYMBOL_MAX_BYTES: Name = Name::new("project.symbol_max_bytes");
pub const SYMBOL_MAX_BYTES_DEFAULT: i64 = 64;

/// A symbol is measured as typed, in UTF-8 bytes. An unreadable bound allows no bytes.
pub fn setting_keys() -> Vec<core_decls::setting::KeyDecl> {
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    vec![KeyDecl::new(
        KEY_SYMBOL_MAX_BYTES,
        Value::Int(SYMBOL_MAX_BYTES_DEFAULT),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Project])]
}

/// One signed revision of a project, keyed by the project and the revision.
pub const TABLE_REVISION: Name = Name::new("project.revision");
pub const KIND_REVISION: Name = Name::new("project.revision");
/// This machine's state in force of a project, folded from the revisions it holds.
pub const TABLE_IN_FORCE: Name = Name::new("project.in_force");
pub const KIND_IN_FORCE: Name = Name::new("project.in_force");
/// A card: a proposed project.
pub const TABLE_CARD: Name = Name::new("project.card");
pub const KIND_CARD: Name = Name::new("project.card");
/// The one row that names the root project.
pub const TABLE_ROOT: Name = Name::new("project.root");
pub const KIND_ROOT: Name = Name::new("project.root");

/// The declaration of the project's entity kind, for Memory's `put_entity`.
pub fn project_kind() -> KindDecl {
    let mut k = KindDecl::new(KIND_PROJECT, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: None });
    k.indexed.words = true;
    k.indexed.graph = true;
    k.over_live = OverLive::Live;
    k
}

/// The kinds of row Project keeps. A restore never rolls back live authority, so the project, its
/// revisions and its root marker keep the live vault's rows over an image's.
pub fn kinds() -> Vec<KindDecl> {
    let mut revision = KindDecl::new(KIND_REVISION, TABLE_REVISION, Shape::Table);
    revision.over_live = OverLive::Live;
    let mut in_force = KindDecl::new(KIND_IN_FORCE, TABLE_IN_FORCE, Shape::Table)
        .stays_on_one_machine("the revision in force is folded on each machine from the revisions it holds; a peer's fold is never taken");
    in_force.over_live = OverLive::NotImaged;
    let card = KindDecl::new(KIND_CARD, TABLE_CARD, Shape::Table);
    let mut root = KindDecl::new(KIND_ROOT, TABLE_ROOT, Shape::Table);
    root.over_live = OverLive::Live;
    vec![project_kind(), revision, in_force, card, root]
}

/// The powers Project's verbs need, judged by Grant. "A power is a verb a Grant names."
pub mod powers {
    use core_base::register::Name;
    /// Start a project inside a parent: confirm a card (step 3 1.10: "a proved holder of the Grant
    /// to start a project there"). The default role table names it for no role, so by default an
    /// Owner starts projects.
    pub const START: Name = Name::new("project.start");
    pub const ALL: &[Name] = &[START];
}

/// The roles of a home room's roster that a project's seats give.
pub mod roles {
    use core_base::register::Name;
    pub const LEAD: Name = Name::new("project.seat.lead");
    pub const BOARD: Name = Name::new("project.seat.board");
    pub const MEMBER: Name = Name::new("project.seat.member");
}

/// The words a refusal of Project ends in.
pub mod words {
    use core_base::register::Name;
    pub const MALFORMED: Name = Name::new("project.malformed");
    pub const SEATS_NOT_IN_ORDER: Name = Name::new("project.seats_not_in_order");
    pub const BAD_SIGNATURE: Name = Name::new("project.bad_signature");
    /// The key does not speak for the person the revision names.
    pub const KEY_NOT_SIGNERS: Name = Name::new("project.key_not_signers");
    pub const UNSIGNED_IN_ROOTED_VAULT: Name = Name::new("project.unsigned_in_rooted_vault");
    pub const SIGNER_NOT_IN: Name = Name::new("project.signer_not_in");
    pub const WRONG_PROJECT: Name = Name::new("project.wrong_project");
    pub const HOME_ROOM_FIXED: Name = Name::new("project.home_room_fixed");
    pub const PLACE_FIXED: Name = Name::new("project.place_fixed");
    /// The signer held no seat at the revision it follows.
    pub const HOLDS_NO_SEAT: Name = Name::new("project.holds_no_seat");
    /// PJ-2.
    pub const ONLY_BOARD_ADDS: Name = Name::new("project.only_board_adds");
    pub const LEAD_MAY_ONLY_REMOVE: Name = Name::new("project.lead_may_only_remove");
    pub const RESOLUTION_BOARD_ONLY: Name = Name::new("project.resolution_board_only");
    pub const SEAL_OWNER_ONLY: Name = Name::new("project.seal_owner_only");
    pub const SYMBOL_TOO_LONG: Name = Name::new("project.symbol_too_long");
    pub const GOAL_SPEC_BOARD_ONLY: Name = Name::new("project.goal_spec_board_only");
    pub const GOAL_SPEC_INVALID: Name = Name::new("project.goal_spec_invalid");
    pub const GOAL_SPEC_REVISION_MISMATCH: Name = Name::new("project.goal_spec_revision_mismatch");
    pub const RENAME_LEAD_OR_BOARD_ONLY: Name =
        Name::new("project.rename_lead_or_board_only");
    pub const CYCLE: Name = Name::new("project.cycle");
    pub const UNKNOWN_PROJECT: Name = Name::new("project.unknown_project");
    pub const NO_PARENT: Name = Name::new("project.no_parent");
    pub const ROOT_HAS_NO_PARENT: Name = Name::new("project.root_has_no_parent");
    /// PJ-3.
    pub const SLICE_WIDER: Name = Name::new("project.slice_wider");
    pub const NOT_IN_VAULT: Name = Name::new("project.not_in_vault");
    pub const CARD_MISSING: Name = Name::new("project.card_missing");
    pub const CARD_CLOSED: Name = Name::new("project.card_closed");
    pub const NOT_SHOWN_TO: Name = Name::new("project.not_shown_to");
    /// "no agent confirms or dismisses that card".
    pub const AGENT_NEVER_CONFIRMS: Name = Name::new("project.agent_never_confirms");
    pub const PROPOSER_NOT_ASKED: Name = Name::new("project.proposer_not_asked");
    pub const BIRTH_NOT_CARD: Name = Name::new("project.birth_not_card");
    pub const FORKED: Name = Name::new("project.forked");
    pub const NOT_FORKED: Name = Name::new("project.not_forked");
    pub const NOT_ON_HEAD: Name = Name::new("project.not_on_head");
    pub const NO_CHANGE: Name = Name::new("project.no_change");
    pub const RESOLUTION_MUST_SEE_EVERY_BRANCH: Name = Name::new("project.resolution_must_see_every_branch");
    pub const SEAL_NEEDED: Name = Name::new("project.seal_needed");
    pub const SEAL_MUST_SEE_EVERY_SEAL: Name = Name::new("project.seal_must_see_every_seal");
    pub const DID_NOT_INSTALL: Name = Name::new("project.did_not_install");
    pub const ROW_UNREADABLE: Name = Name::new("project.row_unreadable");

    pub const ALL: &[Name] = &[
        MALFORMED, SEATS_NOT_IN_ORDER, BAD_SIGNATURE, KEY_NOT_SIGNERS, UNSIGNED_IN_ROOTED_VAULT, SIGNER_NOT_IN, WRONG_PROJECT,
        HOME_ROOM_FIXED, PLACE_FIXED, HOLDS_NO_SEAT, ONLY_BOARD_ADDS, LEAD_MAY_ONLY_REMOVE, RESOLUTION_BOARD_ONLY,
        SEAL_OWNER_ONLY, CYCLE, UNKNOWN_PROJECT, NO_PARENT, ROOT_HAS_NO_PARENT, SLICE_WIDER, NOT_IN_VAULT, CARD_MISSING,
        CARD_CLOSED, NOT_SHOWN_TO, AGENT_NEVER_CONFIRMS, PROPOSER_NOT_ASKED, BIRTH_NOT_CARD, FORKED, NOT_FORKED,
        NOT_ON_HEAD, NO_CHANGE, RESOLUTION_MUST_SEE_EVERY_BRANCH, SEAL_NEEDED, SEAL_MUST_SEE_EVERY_SEAL, DID_NOT_INSTALL,
        ROW_UNREADABLE,
        RENAME_LEAD_OR_BOARD_ONLY, SYMBOL_TOO_LONG,
        GOAL_SPEC_BOARD_ONLY, GOAL_SPEC_INVALID, GOAL_SPEC_REVISION_MISMATCH,
    ];
}

/// Every word a refusal of Project ends in.
pub fn words() -> Vec<Name> {
    words::ALL.to_vec()
}

/// Every purpose Project declares, for the Gate's check that no purpose is declared twice.
pub fn purposes() -> Vec<Purpose> {
    vec![
        ProjectId::PURPOSE,
        RevisionId::PURPOSE,
        CardId::PURPOSE,
        revision::PURPOSE_REVISION_SIGNATURE,
        revision::PURPOSE_FOLDED,
        revision::PURPOSE_HOME_ROOM,
    ]
}

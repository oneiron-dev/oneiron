//! Step 3, table 1.10: the life of a project, from its card to its row torn down.

use core_base::register::{Invariant, Life, Row};
use serde::{Deserialize, Serialize};

/// The states of table 1.10. `Forked` is the table's "started, two revisions that did not see each
/// other": a tie of the top rank that the fold met and nobody has settled yet.
// CHOICE[C13]: a project has no pause state in ProjectState; archiving and restoring it set only
// a status on its entity (`memory.entity` fields, not Memory's local archive mark), so an archived
// project stays `Started` for every rule and travels to every machine of the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectState {
    /// No card and no project.
    None,
    Proposed,
    Started,
    Forked,
    Deleted,
    Erased,
}

/// The moves of table 1.10, and the moves this build adds (each marked below).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectMove {
    Propose,
    Confirm,
    Dismiss,
    AddMember,
    RemoveMember,
    ChangeLead,
    Resolve,
    Seal,
    TearDown,
    /// The root project's birth in the first commit.
    FirstCommit,
    /// A change of the board, the goal record, the links to parents or the slice.
    Revise,
    /// The fold meets two revisions of the top rank that did not see each other.
    Meet,
    /// A change of the project entity's shown name (label only; no signed revision).
    Rename,
    /// Changes to the project's other shown facts, under the rename rule.
    SetSymbol,
    SetFace,
    /// Sets or revises the board's structured goal on the project entity.
    SetGoalSpec,
    /// Sets the project entity's role, under the default board-only rule.
    SetProjectRole,
    /// Archives a started project (status only on its entity; no signed revision).
    Archive,
    /// Restores an archived project to active (status only on its entity; no signed revision).
    Restore,
}

use ProjectMove as M;
use ProjectState as S;

/// Table 1.10, row by row in the table's order, then the rows this build adds.
// PORTED FROM crates/oneiron/src/workspace_roster/project/mod.rs, read/, proposal.rs and roster.rs @ fc850abbb26: the row, its lead and its life, rewritten on the new table. PJ1 (FIX 700, the root's setup never replaces a lead the board chose): tests `pj1_the_rootings_seal_keeps_the_lead_the_board_named`, `pj_1_a_project_has_one_lead_or_nobody_yet`. PJ2 (FIX 1163, a roster read files nothing): `read::roster` returns a value, never a batch, test `the_home_rooms_roster_is_the_projects_seats`. PJ5 (FIX 5174, each entry once): `normalized` and `check_form`, same test. PJ4 on a card (FIX 4229, 4977, 3520, a proposal naming someone out never becomes live): test `pj4_a_card_that_names_a_person_put_out_cannot_become_a_project`. FIX 1794 (an invitation reaches the live window of its room) falls away: Project files no invitation, and Replica carries every row.
pub static PROJECT_LIFE: Life<ProjectState, ProjectMove> = Life {
    of: "Project, step 3 1.10",
    rows: &[
        Row { from: S::None, by: M::Propose, to: S::Proposed, keeps: &["PJ-5"] },
        Row { from: S::Proposed, by: M::Confirm, to: S::Started, keeps: &["PJ-1", "PJ-3", "PJ-5"] },
        Row { from: S::Proposed, by: M::Dismiss, to: S::None, keeps: &["PJ-5"] },
        Row { from: S::Started, by: M::AddMember, to: S::Started, keeps: &["PJ-2"] },
        Row { from: S::Started, by: M::RemoveMember, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::ChangeLead, to: S::Started, keeps: &["PJ-1"] },
        Row { from: S::Forked, by: M::Resolve, to: S::Started, keeps: &["PJ-4"] },
        Row { from: S::Forked, by: M::Seal, to: S::Started, keeps: &["PJ-4"] },
        Row { from: S::Started, by: M::TearDown, to: S::Deleted, keeps: &["PJ-7"] },
        Row { from: S::Started, by: M::TearDown, to: S::Erased, keeps: &["PJ-7"] },
        // TRIAL[project-3]: the table has no row for the root's birth (step 2, 4.5 writes it in the first commit) and none into its fork state; both added.
        Row { from: S::None, by: M::FirstCommit, to: S::Started, keeps: &["PJ-6", "PJ-1"] },
        Row { from: S::Started, by: M::Meet, to: S::Forked, keeps: &["PJ-4"] },
        Row { from: S::Forked, by: M::Meet, to: S::Forked, keeps: &["PJ-4"] },
        // TRIAL[project-4]: the table is silent on who changes the board, the goal, the links and the slice; built as the board's, one move "revise".
        Row { from: S::Started, by: M::Revise, to: S::Started, keeps: &["PJ-3"] },
        // TRIAL[project-2]: the rooting seals every project whose history was unsigned, so a seal is also a move of a started project.
        Row { from: S::Started, by: M::Seal, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::Rename, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::SetSymbol, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::SetFace, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::SetGoalSpec, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::SetProjectRole, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::Archive, to: S::Started, keeps: &[] },
        Row { from: S::Started, by: M::Restore, to: S::Started, keeps: &[] },
    ],
};

/// Step 3's invariants of Project (part 1.10).
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "PJ-1", says: "A project has one lead; on a bare node the root project's lead is empty until one is named" },
    Invariant { id: "PJ-2", says: "Only the board adds a member" },
    Invariant { id: "PJ-3", says: "A sub-project's slice of authority is no wider than each parent's" },
    Invariant { id: "PJ-4", says: "Of two revisions that did not see each other, the board's outranks the lead's, and a tie widens nothing" },
    Invariant { id: "PJ-5", says: "No tap, no project; and a confirm sent twice makes one project" },
    Invariant { id: "PJ-6", says: "The vault is the root project, from its first commit" },
    Invariant { id: "PJ-7", says: "A project's signed history outlives its row: it is captured before the row is torn down, and a delete mark from another machine for a project's revisions is refused" },
];

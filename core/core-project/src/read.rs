//! Reads of Project's rows. A body is handed a view already narrowed by the Gate.
//!
//! The state in force is kept as a row of this machine (`project.in_force`), written by the moves
//! of [`crate::moves`] in the commit of every revision they put. A read checks that row against
//! the revisions the view holds: when one arrived that was not folded, the row is stale and the
//! project serves no authority until the Gate runs [`crate::moves::refresh`] ("A machine that is
//! behind shows an older roster and decides nothing from it", step 3 1.10).

use crate::fold::InForce;
use crate::graph::{Link, Links, ancestors, chain_from_links};
use crate::revision::{GoalRecord, RevisionId, SignedRevision, Slice, folded_digest};
use crate::{
    FIELD_FACE, FIELD_SYMBOL, Face, FaceSeen, KIND_PROJECT, ProjectId, ProjectStatus, Seats,
    TABLE_IN_FORCE, TABLE_REVISION, TABLE_ROOT, roles, words,
};
use core_base::fingerprint::Id;
use core_people::PersonId;
use core_base::register::Refusal;
use core_rows::memory::{EntityId, read_entity};
use core_rows::scope::Window;
use core_scope::{Member, ParentChain, Roster};
use core_rows::store::{RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The key of one revision: the project's id, then the revision's, so one project's history is one
/// prefix of the table.
pub fn revision_key(project: ProjectId, revision: RevisionId) -> RowKey {
    let mut key = project.0.to_stored().to_vec();
    key.extend_from_slice(&revision.0.to_stored());
    RowKey::new(TABLE_REVISION, key)
}

pub fn in_force_key(project: ProjectId) -> RowKey {
    RowKey::by_id(TABLE_IN_FORCE, project.0)
}

pub(crate) fn root_key() -> RowKey {
    RowKey::new(TABLE_ROOT, b"root".to_vec())
}

/// Every revision of `project` this view holds and can read.
pub fn history(view: &dyn View, project: ProjectId) -> Vec<SignedRevision> {
    view.scan(&TABLE_REVISION, &project.0.to_stored()).into_iter().filter_map(|(_, row)| row.read::<SignedRevision>()).collect()
}

/// The ids of every revision row of `project` in the view, readable or not.
pub fn held_ids(view: &dyn View, project: ProjectId) -> BTreeSet<RevisionId> {
    view.scan(&TABLE_REVISION, &project.0.to_stored())
        .into_iter()
        .filter_map(|(key, _)| key.get(33..).and_then(Id::from_stored).map(RevisionId))
        .collect()
}

pub fn read_revision(view: &dyn View, project: ProjectId, revision: RevisionId) -> Option<SignedRevision> {
    view.get(&revision_key(project, revision))?.read()
}

/// The state in force, if this machine's row of it folded every revision the view holds.
// TRIAL[project-13]: the fold needs People's key bindings, which no row holds (they are People's folded part), so `read_seats(view, id)` reads a row the Gate keeps folded; a stale row serves nothing.
pub fn read_in_force(view: &dyn View, project: ProjectId) -> Option<InForce> {
    let row: InForce = view.get(&in_force_key(project))?.read()?;
    (row.project == project && row.folded == folded_digest(&held_ids(view, project))).then_some(row)
}

/// The seats in force: the revision in force, or the meet of an unsettled tie.
// OPEN[S3-Q2]: under A the tasks pack reads "the project's lead" for any task of the project from here; under B or C nothing here changes.
pub fn read_seats(view: &dyn View, project: &ProjectId) -> Option<Seats> {
    read_in_force(view, *project).map(|f| f.seats)
}

/// The roster of the project's home room, as Scope's value: "A project has one home room whose
/// people are the project's" (DESIGN.md 3.3; step 2, 3.12). Each person once, with the highest of
/// their seats as the role.
// TRIAL[project-8]: who of the seats sits in the home room, and from when, is not said; built as lead, board and members, each with the full history.
pub fn roster(view: &dyn View, project: ProjectId) -> Option<Roster> {
    let f = read_in_force(view, project)?;
    let mut seated: BTreeMap<PersonId, core_base::register::Name> = BTreeMap::new();
    for m in &f.seats.members {
        seated.insert(*m, roles::MEMBER);
    }
    for b in &f.seats.board {
        seated.insert(*b, roles::BOARD);
    }
    if let Some(l) = f.seats.lead {
        seated.insert(l, roles::LEAD);
    }
    let members = seated.into_iter().map(|(who, role)| Member { who: who.0, window: Window::ALWAYS, role: Some(role) }).collect();
    Some(Roster { of: f.home_room, members })
}

/// The links of every project whose state in force this view can read.
pub fn links(view: &dyn View) -> Links {
    links_as(view, &BTreeMap::new())
}

/// [`links`], with the states in force `fresh` gives (what a batch being made leaves of a project;
/// `None`: it deletes the row) over the rows.
pub(crate) fn links_as(view: &dyn View, fresh: &Fresh) -> Links {
    let mut links: Links = view
        .scan(&TABLE_IN_FORCE, b"")
        .into_iter()
        .filter_map(|(key, _)| Id::from_stored(&key).map(ProjectId))
        .filter_map(|p| read_in_force(view, p).map(|f| (p, Link { place: f.place, parents: f.seats.parents })))
        .collect();
    for (p, f) in fresh {
        match f {
            Some(f) => links.insert(*p, Link { place: f.place, parents: f.seats.parents.clone() }),
            None => links.remove(p),
        };
    }
    links
}

/// The states in force a batch being made leaves of some projects, over their rows (`None`: the
/// batch deletes the row).
pub(crate) type Fresh = BTreeMap<ProjectId, Option<InForce>>;

/// Every project this view holds a revision of, and the root: the projects whose state in force a
/// machine folds for itself. The row of it never travels, so a project whose revisions arrived from a
/// peer is here before its row is folded (need LANE-N4).
pub fn held_projects(view: &dyn View) -> BTreeSet<ProjectId> {
    let mut held: BTreeSet<ProjectId> =
        view.scan(&TABLE_REVISION, b"").into_iter().filter_map(|(key, _)| key.get(..33).and_then(Id::from_stored).map(ProjectId)).collect();
    held.extend(root_project(view));
    held
}

/// The chain of parents of `project` (Scope's value, handed to Setting and Grant): every ancestor
/// once with its distance. Refused for a cycle and for a parent this machine cannot read.
pub fn parent_chain(view: &dyn View, project: ProjectId) -> Result<ParentChain, Refusal> {
    chain_from_links(project, &links(view))
}

/// A project read by itself or as a direct child, with what the core can show of it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProjectSeen {
    pub project: ProjectId,
    /// The shown name: the label of its entity, `None` where the view shows none.
    pub name: Option<String>,
    pub goal: Option<GoalRecord>,
    pub lead: Option<PersonId>,
    pub home_room: Id,
    pub status: ProjectStatus,
    pub symbol: Option<String>,
    pub face: Option<FaceSeen>,
}

/// The parent's read hands the same facts as the read by id.
pub use ProjectSeen as Child;

impl Serialize for ProjectSeen {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        // Preserve the original text form for a project with neither fact. Positional
        // answers always carry both Option tags, including in a list of children.
        let shown = !s.is_human_readable() || self.symbol.is_some() || self.face.is_some();
        let mut row = s.serialize_struct("ProjectSeen", if shown { 8 } else { 6 })?;
        row.serialize_field("project", &self.project)?;
        row.serialize_field("name", &self.name)?;
        row.serialize_field("goal", &self.goal)?;
        row.serialize_field("lead", &self.lead)?;
        row.serialize_field("home_room", &self.home_room)?;
        row.serialize_field("status", &self.status)?;
        if shown {
            row.serialize_field("symbol", &self.symbol)?;
            row.serialize_field("face", &self.face)?;
        }
        row.end()
    }
}

/// Without a file judgement a picture cannot be shown.
fn number_only(face: Face) -> Option<FaceSeen> {
    match face {
        Face::Number(n) => Some(FaceSeen::Number(n)),
        Face::File { .. } => None,
    }
}

/// One project by its id, if this view can read its state in force.
pub fn read_project(view: &dyn View, project: ProjectId) -> Option<ProjectSeen> {
    read_project_with_face(view, project, &number_only)
}

/// The Gate hands in the same judgement of a face as for a person.
pub fn read_project_with_face(
    view: &dyn View,
    project: ProjectId,
    see: &dyn Fn(Face) -> Option<FaceSeen>,
) -> Option<ProjectSeen> {
    let held = read_in_force(view, project)?;
    let mut seen = ProjectSeen {
        project,
        name: None,
        goal: held.goal,
        lead: held.seats.lead,
        home_room: held.home_room,
        status: ProjectStatus::Active,
        symbol: None,
        face: None,
    };
    if let Some((_, mut body)) =
        read_entity(view, &EntityId(project.0)).filter(|(_, body)| body.kind == KIND_PROJECT)
    {
        seen.name = Some(body.label);
        seen.status = ProjectStatus::from_fields(&body.fields);
        seen.symbol = body.fields.remove(FIELD_SYMBOL);
        seen.face = body.fields.get(FIELD_FACE).and_then(|v| Face::from_field(v)).and_then(see);
    }
    Some(seen)
}

/// The direct children of `parent`, in the order of their ids: each project this view can read
/// whose parents in force hold `parent`. The projects below a child are the child's own children.
pub fn children(view: &dyn View, parent: ProjectId) -> Vec<Child> {
    children_with_face(view, parent, &number_only)
}

pub fn children_with_face(
    view: &dyn View,
    parent: ProjectId,
    see: &dyn Fn(Face) -> Option<FaceSeen>,
) -> Vec<Child> {
    links(view)
        .into_iter()
        .filter(|(_, link)| link.parents.contains(&parent))
        .filter_map(|(project, _)| read_project_with_face(view, project, see))
        .collect()
}

/// For each of `parents`: who is seated on a child's board through it: its lead and board, and
/// those of every project above it. The Owners sit on every board through the root, whose board
/// they are (ARCH-0067 `#agents`).
// TRIAL[project-9]: "each parent leader sits on its board" and "the Owners sit on every board through the root" are read together as: the lead and the board of every ancestor rank Board below it.
pub fn through_parent(view: &dyn View, parents: impl IntoIterator<Item = ProjectId>) -> BTreeMap<ProjectId, BTreeSet<PersonId>> {
    through_parent_as(view, parents, &BTreeMap::new())
}

/// [`through_parent`], with the states in force `fresh` gives over the rows.
pub(crate) fn through_parent_as(view: &dyn View, parents: impl IntoIterator<Item = ProjectId>, fresh: &Fresh) -> BTreeMap<ProjectId, BTreeSet<PersonId>> {
    let links = links_as(view, fresh);
    let mut out = BTreeMap::new();
    for p in parents {
        let mut set = BTreeSet::new();
        for a in std::iter::once(p).chain(ancestors(&links, p)) {
            if let Some(f) = fresh.get(&a).cloned().unwrap_or_else(|| read_in_force(view, a)) {
                set.extend(f.seats.board.iter().copied());
                set.extend(f.seats.lead);
            }
        }
        out.insert(p, set);
    }
    out
}

/// The slice of authority a project's seats hold now: its own, met with each parent's as each
/// stands in force. "A parent's narrowing can remove the child's authority. It never widens the
/// child" (ARCH-0067 `#project-history-built`, "Parents"). `None` when the project, a parent or the
/// chain cannot be read: then it serves no authority.
pub fn effective_slice(view: &dyn View, project: ProjectId) -> Option<Slice> {
    let links = links(view);
    let chain = chain_from_links(project, &links).ok()?;
    let own = read_in_force(view, project)?.slice;
    let theirs: Vec<Slice> = ancestors(&links, project).into_iter().map(|a| read_in_force(view, a).map(|f| f.slice)).collect::<Option<_>>()?;
    Some(own.meet_in_force(&theirs, &chain))
}

/// The root project: the vault itself (PJ-6).
pub fn root_project(view: &dyn View) -> Option<ProjectId> {
    view.get(&root_key())?.read()
}

/// Every project below `project`, for the Gate to fold again after a change of `project`'s seats
/// (the board seated through a parent comes from the parent's state in force).
pub fn descendants(view: &dyn View, project: ProjectId) -> Vec<ProjectId> {
    descendants_as(view, project, &BTreeMap::new())
}

/// [`descendants`], with the states in force `fresh` gives over the rows.
pub(crate) fn descendants_as(view: &dyn View, project: ProjectId, fresh: &Fresh) -> Vec<ProjectId> {
    let links = links_as(view, fresh);
    links.keys().filter(|p| **p != project && ancestors(&links, **p).contains(&project)).copied().collect()
}

pub(crate) fn unknown_project() -> Refusal {
    Refusal::new(words::UNKNOWN_PROJECT, "no state in force of this project on this machine")
}

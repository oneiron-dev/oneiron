//! The revision in force: a pure, deterministic function of the revisions held and the values handed
//! in. Any set of revisions, in any order, gives the same answer on every machine that holds them
//! and is handed the same values.
//!
//! The rule (ARCH-0067 `#project-history-built`, step 3 PJ-4), on the tree that `follows` makes:
//! - A revision counts only when its form and signature hold, its key speaks for its signer, and the
//!   signer held a seat at the revision it follows that allows what it changes ("The rank is the
//!   signer's role at the parent state, never a role the revision grants itself").
//! - Rank: the board ranks Board, and so do the Owners and everyone seated through a parent; the
//!   lead ranks Lead. "A Board revision outranks a Leader sibling."
//! - "A fork folds branch by branch: each child branch folds before the fork ranks it. A single
//!   top-rank branch wins. A top-rank tie meets every unexcluded branch, of any rank, with the
//!   anchor state. The meet keeps only shared seats, meets the slices ... So a tie installs no
//!   widening."
//! - A board resolution excludes the branches it names; two resolutions that do not see each other
//!   tie, and their meet settles nothing.
//! - An Owner's seal restarts the fold at it; a seal supersedes the seals it names or follows.
//! - The moment a revision carries is never read: "The row written last does not settle a fork."
//!
//! Left out of the docs' fold: depositions, the history budget, the cycle bound of a component of
//! projects solved together, and parent heads as signed witnesses (see `NOTES.md`).

use crate::life::{ProjectMove, ProjectState};
use crate::revision::{GoalRecord, Proof, RevisionId, RevisionKind, Revision, SignedRevision, Slice, folded_digest};
use crate::{ProjectId, Seats, words};
use core_base::fingerprint::Id;
use core_grant::GrantPart;
use core_people::{FirstAdmission, PeoplePart, PersonId, Rooting, SignerSeen, whom_signer_proves};
use core_secret::PublicKey;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_scope::ParentChain;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The values the fold is handed (step 2, 4.1 rule 2). The Gate fills the first three; the
/// fourth is read from the projects above by [`crate::moves::refresh`].
#[derive(Clone, Debug)]
pub struct Handed<'a> {
    /// People's part: which key speaks for whom, and who is in.
    pub people: &'a PeoplePart,
    /// The Owners, by Grant's answer ([`core_grant::owners`]), and the vault's root key. "The
    /// Owners sit on every board through the root" (ARCH-0067 `#agents`): an Owner ranks Board
    /// everywhere.
    pub owners: Owners,
    /// Whether the vault has an authority root. Without one, an unsigned revision counts.
    pub rooted: bool,
    /// For each parent project: the people seated on a child's board through it (its lead, its
    /// board, and the same of every project above it). "Each parent leader sits on its board."
    pub through_parent: BTreeMap<ProjectId, BTreeSet<PersonId>>,
}

impl<'a> Handed<'a> {
    pub fn new(people: &'a PeoplePart, owners: impl IntoIterator<Item = PersonId>, rooted: bool) -> Handed<'a> {
        Handed { people, owners: owners.into_iter().collect(), rooted, through_parent: BTreeMap::new() }
    }

    /// The values with the Owners read from Grant's part.
    pub fn from_grant(people: &'a PeoplePart, grant: &GrantPart, rooted: bool) -> Handed<'a> {
        Handed::new(people, core_grant::owners(grant, people), rooted)
    }

    /// The values with the vault's rooting and People's first admission handed in: the rooting
    /// as it stands now, for People's answer of whom a key proves ([`signer_of`]), and the first
    /// admission ([`core_people::PeoplePart::first_admission`]), the act by which the rooting
    /// admitted the first person and the key that signed it, for the root seal. Whether the vault
    /// is rooted stays as handed. The Gate's one call: `.with_rooting(rooting, people.first_admission())`.
    pub fn with_rooting(mut self, rooting: Rooting, first: Option<FirstAdmission>) -> Handed<'a> {
        self.owners.rooting = rooting;
        self.owners.first = first;
        self
    }
}

/// Who speaks as an Owner. Draft ch 1, Vault: the vault "begins with one fixed first act that
/// needs no Grant: the id, the first Owner, the root project, the first way back in"; its signer,
/// the vault's root AT the rooting, seals the root project for that first Owner. In start B that
/// key is our host's, which vouches for a first Owner who holds no key yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owners {
    /// The Owners, by Grant's answer.
    pub persons: BTreeSet<PersonId>,
    /// People's first admission: the person the rooting admitted and the key that signed it. It
    /// never changes, also not at a hand-over of the home. `None` before the rooting.
    pub first: Option<FirstAdmission>,
    /// The vault's rooting as it stands now, handed to People's [`whom_signer_proves`].
    pub rooting: Rooting,
}

impl Default for Owners {
    fn default() -> Owners {
        Owners { persons: BTreeSet::new(), first: None, rooting: Rooting::None }
    }
}

impl Owners {
    pub fn contains(&self, person: &PersonId) -> bool {
        self.persons.contains(person)
    }
}

impl FromIterator<PersonId> for Owners {
    fn from_iter<I: IntoIterator<Item = PersonId>>(persons: I) -> Owners {
        Owners { persons: persons.into_iter().collect(), first: None, rooting: Rooting::None }
    }
}

/// A signer's rank at the revision it follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rank {
    Lead,
    Board,
}

/// The person a revision speaks for, when its proof holds for them.
// TRIAL[project-1]: a revision is not an act of the vault's log, so it cannot say where in the log it was signed; the key's binding and the signer's standing are read as they stand now, so a later change of standing can unseat an older revision.
pub fn signer_of(revision: &SignedRevision, handed: &Handed) -> Result<PersonId, Refusal> {
    match &revision.proof {
        Proof::Signed { key, .. } => {
            // Card T23: whom the key proves is People's one answer; Project keeps no rule of its own.
            let seen = SignerSeen::key_now(*key);
            let proves = whom_signer_proves(handed.people, &handed.owners.rooting, &seen).map(|p| p.person);
            if proves == Some(revision.signer) || root_seals_for_owner(revision, key, &handed.owners) {
                Ok(revision.signer)
            } else {
                Err(Refusal::new(words::KEY_NOT_SIGNERS, "the key does not speak for the person the revision names"))
            }
        }
        Proof::Unsigned if handed.rooted => {
            Err(Refusal::new(words::UNSIGNED_IN_ROOTED_VAULT, "an unsigned revision counts only in a vault with no root"))
        }
        Proof::Unsigned if handed.people.is_in(&revision.signer) => Ok(revision.signer),
        Proof::Unsigned => Err(Refusal::new(words::SIGNER_NOT_IN, "the signer is not in the vault")),
    }
}

/// Whether a revision signed by `key` is the seal made at the rooting: a seal that supersedes no
/// earlier seal, signed by the key that signed People's first admission, naming as its signer the
/// person that admission admitted, who is still an Owner. It is meant for start B, where our host's
/// key speaks for no person and the first Owner holds no key yet. The custody key the vault holds
/// now plays no part.
// CHOICE[rooting-proof]: the root seal is proved by People's first admission (`PeoplePart::first_admission`), a value written once from the log. The two faults of the earlier open mark are closed: (1) our host cannot seal again for the first Owner, since only a seal that names no earlier seal counts this way, and `moves::seal` refuses a seal that does not name every seal held, so after the rooting's seal no second one qualifies; (2) a hand-over of the home changes nothing here, since the key is the one that signed the first admission, not the custody key of today: the first seal keeps counting and a seal by the new custody key does not.
pub fn root_seals_for_owner(revision: &SignedRevision, key: &PublicKey, owners: &Owners) -> bool {
    matches!(&revision.body.kind, RevisionKind::Seal { seen } if seen.is_empty())
        && owners.first.is_some_and(|f| f.root == *key && f.person == revision.signer)
        && owners.contains(&revision.signer)
}

/// The signer's rank at `followed`: Board for its board, the Owners and everyone seated through
/// one of its parents; Lead for its lead; none otherwise.
pub fn rank_at(followed: &Revision, signer: PersonId, handed: &Handed) -> Option<Rank> {
    let through = followed.seats.parents.iter().any(|p| handed.through_parent.get(p).is_some_and(|s| s.contains(&signer)));
    if followed.seats.board.contains(&signer) || handed.owners.contains(&signer) || through {
        Some(Rank::Board)
    } else if followed.seats.lead == Some(signer) {
        Some(Rank::Lead)
    } else {
        None
    }
}

/// The moves of table 1.10 that turn `followed` into `next`, one per kind of difference.
pub fn moves_between(followed: &Revision, next: &Revision) -> Vec<ProjectMove> {
    let (a, b) = (&followed.seats, &next.seats);
    let mut moves = Vec::new();
    if b.members.iter().any(|m| !a.members.contains(m)) {
        moves.push(ProjectMove::AddMember);
    }
    if a.members.iter().any(|m| !b.members.contains(m)) {
        moves.push(ProjectMove::RemoveMember);
    }
    if a.lead != b.lead {
        moves.push(ProjectMove::ChangeLead);
    }
    if a.board != b.board || a.parents != b.parents || followed.goal != next.goal || followed.slice != next.slice {
        moves.push(ProjectMove::Revise);
    }
    moves
}

/// Who may make a move: a lead or the board (by rank at the revision followed), the board only,
/// or an Owner only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Lead,
    Board,
    Owner,
}

/// One row of [`WHO_MAY_REVISE`]: a move, who may make it, and the refusal anyone else gets.
#[derive(Clone, Debug)]
pub struct MayRevise {
    pub by: ProjectMove,
    pub who: Who,
    pub refused: Name,
    pub why: &'static str,
}

/// Who may revise what: the seat rules of a project, ONE declaration that the fold, the moves and
/// the Gate read. "Only the board adds a member"; the lead may remove one, "as a narrowing";
/// everything else is the board's; only the board resolves a fork; only an Owner seals (ARCH-0067
/// `#roster-built`; PJ-2). A move no row names is the board's. The rows are read in this order, so
/// a lead's revision that adds a member is refused with the first row's word.
// PORTED FROM crates/oneiron/src/workspace_roster/project/validity.rs, validity/settle.rs and roster.rs @ fc850abbb26: the seat rules (board adds, lead removes, board changes), as data.
pub const WHO_MAY_REVISE: &[MayRevise] = &[
    MayRevise { by: ProjectMove::AddMember, who: Who::Board, refused: words::ONLY_BOARD_ADDS, why: "only the board adds a member" },
    MayRevise { by: ProjectMove::RemoveMember, who: Who::Lead, refused: words::LEAD_MAY_ONLY_REMOVE, why: "the lead may remove a member; every other change is the board's" },
    MayRevise { by: ProjectMove::ChangeLead, who: Who::Board, refused: words::LEAD_MAY_ONLY_REMOVE, why: "the lead may remove a member; every other change is the board's" },
    MayRevise { by: ProjectMove::Revise, who: Who::Board, refused: words::LEAD_MAY_ONLY_REMOVE, why: "the lead may remove a member; every other change is the board's" },
    MayRevise { by: ProjectMove::Resolve, who: Who::Board, refused: words::RESOLUTION_BOARD_ONLY, why: "only the board resolves a fork" },
    MayRevise { by: ProjectMove::Seal, who: Who::Owner, refused: words::SEAL_OWNER_ONLY, why: "only an Owner seals a project's history" },
    MayRevise {
        by: ProjectMove::Rename,
        who: Who::Lead,
        refused: words::RENAME_LEAD_OR_BOARD_ONLY,
        why: "only the project's lead or board may rename it",
    },
    MayRevise {
        by: ProjectMove::SetGoalSpec,
        who: Who::Board,
        refused: words::GOAL_SPEC_BOARD_ONLY,
        why: "only the project's board may set or revise its structured goal spec",
    },
    MayRevise {
        by: ProjectMove::Archive,
        who: Who::Lead,
        refused: words::RENAME_LEAD_OR_BOARD_ONLY,
        why: "only the project's lead or board may rename it",
    },
    MayRevise {
        by: ProjectMove::Restore,
        who: Who::Lead,
        refused: words::RENAME_LEAD_OR_BOARD_ONLY,
        why: "only the project's lead or board may rename it",
    },
];

/// The row of [`WHO_MAY_REVISE`] for `by`; a move no row names is the board's.
pub fn who_may_revise(by: ProjectMove) -> MayRevise {
    if matches!(by, ProjectMove::SetSymbol | ProjectMove::SetFace) {
        return MayRevise { by, ..who_may_revise(ProjectMove::Rename) };
    }
    let board = MayRevise { by, who: Who::Board, refused: words::LEAD_MAY_ONLY_REMOVE, why: "every change no row names is the board's" };
    WHO_MAY_REVISE.iter().find(|r| r.by == by).cloned().unwrap_or(board)
}

/// Whether someone of `rank` at the revision followed (`None`: no seat), who is or is not an
/// Owner, may make `by`; refused with the declared word.
pub fn may(by: ProjectMove, rank: Option<Rank>, owner: bool) -> Result<(), Refusal> {
    let rule = who_may_revise(by);
    let admitted = match rule.who {
        Who::Lead => rank.is_some(),
        Who::Board => rank == Some(Rank::Board),
        Who::Owner => owner,
    };
    if admitted { Ok(()) } else { Err(Refusal::new(rule.refused, rule.why)) }
}

/// Whether someone of `rank` may make every one of `moves`, read from [`WHO_MAY_REVISE`] in its
/// order.
pub fn may_make(rank: Rank, moves: &[ProjectMove]) -> Result<(), Refusal> {
    let declared = WHO_MAY_REVISE.iter().map(|r| r.by).filter(|m| moves.contains(m));
    let undeclared = moves.iter().copied().filter(|m| WHO_MAY_REVISE.iter().all(|r| r.by != *m));
    declared.chain(undeclared).try_for_each(|m| may(m, Some(rank), false))
}

/// Whether `next` counts as a child of `followed`, and at which rank.
pub fn counts_after(followed: &Revision, next: &SignedRevision, signer: PersonId, handed: &Handed) -> Result<Rank, Refusal> {
    let b = &next.body;
    if b.project != followed.project {
        return Err(Refusal::new(words::WRONG_PROJECT, "the revision follows a revision of another project"));
    }
    if b.home_room != followed.home_room {
        return Err(Refusal::new(words::HOME_ROOM_FIXED, "a project's home room is set at its birth"));
    }
    if b.place != followed.place {
        return Err(Refusal::new(words::PLACE_FIXED, "a project's place is set at its birth"));
    }
    let rank = rank_at(followed, signer, handed)
        .ok_or_else(|| Refusal::new(words::HOLDS_NO_SEAT, "the signer held no seat at the revision it follows"))?;
    match &b.kind {
        RevisionKind::Change => may_make(rank, &moves_between(followed, b))?,
        RevisionKind::Resolution { .. } => may(ProjectMove::Resolve, Some(rank), false)?,
        RevisionKind::Birth | RevisionKind::Seal { .. } => {
            return Err(Refusal::new(words::MALFORMED, "a birth and a seal start a fold; they follow no branch"));
        }
    }
    Ok(rank)
}

/// An unsettled tie: the revision where it starts (`None` when two births or two seals tie) and
/// the branches that met.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fork {
    pub anchor: Option<RevisionId>,
    pub branches: Vec<RevisionId>,
}

/// The state in force of one project: the row body of `project.in_force`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InForce {
    pub project: ProjectId,
    /// `Started`, or `Forked` while a top-rank tie is unsettled.
    pub state: ProjectState,
    /// The revision in force; `None` when the state is the meet of a tie.
    pub head: Option<RevisionId>,
    pub seats: Seats,
    pub goal: Option<GoalRecord>,
    pub home_room: Id,
    pub place: Place,
    pub slice: Slice,
    pub fork: Option<Fork>,
    /// The digest of the ids of every revision held when this was folded.
    pub folded: Id,
    /// Revisions that do not count, each with the word of why ("Quarantine is per revision").
    pub quarantined: Vec<(RevisionId, Name)>,
    /// Revisions the fold did not reach: they follow one this machine does not hold or one that
    /// does not count, or a seal superseded them.
    pub held_aside: Vec<RevisionId>,
}

/// The fields of one state, as a revision holds them or a meet makes them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fields {
    seats: Seats,
    goal: Option<GoalRecord>,
    home_room: Id,
    place: Place,
    slice: Slice,
}

impl Fields {
    fn of(r: &Revision) -> Fields {
        Fields { seats: r.seats.clone(), goal: r.goal.clone(), home_room: r.home_room, place: r.place, slice: r.slice.clone() }
    }
}

#[derive(Clone, Debug)]
struct Folded {
    fields: Fields,
    head: Option<RevisionId>,
    fork: Option<Fork>,
}

/// The meet of a tie: a seat stays only where every state holds it; the lead only when all name the
/// same one; the slices meet. Parents and the goal are not seats: they change only when every
/// branch agrees, else they stay as at the anchor (with no anchor, as in the first branch by id).
// TRIAL[project-7]: the docs' meet speaks of seats, slices and depths only; for the links and the goal, "a tie changes nothing" is this build's reading.
fn meet(anchor: Option<&Fields>, branches: &[&Fields]) -> Option<Fields> {
    let first = branches.first()?;
    let base = anchor.unwrap_or(first);
    let all: Vec<&Fields> = anchor.into_iter().chain(branches.iter().copied()).collect();
    let lead = base.seats.lead.filter(|l| all.iter().all(|f| f.seats.lead == Some(*l)));
    let shared = |of: fn(&Seats) -> &Vec<PersonId>| -> Vec<PersonId> {
        of(&base.seats).iter().filter(|p| all.iter().all(|f| of(&f.seats).contains(p))).copied().collect()
    };
    let board = shared(|s| &s.board);
    let members = shared(|s| &s.members);
    let parents = if branches.iter().all(|f| f.seats.parents == first.seats.parents) { &first.seats.parents } else { &base.seats.parents };
    let goal = if branches.iter().all(|f| f.goal == first.goal) { &first.goal } else { &base.goal };
    let within = ParentChain::default();
    let slice = all.iter().fold(base.slice.clone(), |s, f| s.meet(&f.slice, &within));
    Some(Fields {
        seats: Seats { lead, board, members, parents: parents.clone() },
        goal: goal.clone(),
        home_room: base.home_room,
        place: base.place,
        slice,
    })
}

type Nodes<'h> = BTreeMap<RevisionId, (&'h SignedRevision, PersonId)>;

/// True when seal `t` supersedes seal `s`: it names it, or follows it at any distance.
fn supersedes(nodes: &Nodes, t: RevisionId, s: RevisionId) -> bool {
    let Some((tr, _)) = nodes.get(&t) else { return false };
    if let RevisionKind::Seal { seen } = &tr.body.kind
        && seen.contains(&s)
    {
        return true;
    }
    let mut at = tr.body.follows;
    for _ in 0..nodes.len() {
        match at {
            Some(a) if a == s => return true,
            Some(a) => at = nodes.get(&a).and_then(|(r, _)| r.body.follows),
            None => return false,
        }
    }
    false
}

/// What a node folds to, once its counted children are folded.
fn decide(id: RevisionId, body: &Revision, kids: &[(RevisionId, Rank)], nodes: &Nodes, done: &BTreeMap<RevisionId, Folded>) -> Folded {
    let excluded: BTreeSet<RevisionId> = kids
        .iter()
        .filter_map(|(k, _)| match &nodes.get(k)?.0.body.kind {
            RevisionKind::Resolution { seen } => Some(seen.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let live: Vec<(RevisionId, Rank)> = kids.iter().filter(|(k, _)| !excluded.contains(k)).copied().collect();
    let here = Folded { fields: Fields::of(body), head: Some(id), fork: None };
    let Some(top) = live.iter().map(|(_, r)| *r).max() else { return here };
    let tops: Vec<RevisionId> = live.iter().filter(|(_, r)| *r == top).map(|(k, _)| *k).collect();
    if let [single] = tops.as_slice() {
        return done.get(single).cloned().unwrap_or(here);
    }
    let anchor = Fields::of(body);
    let branches: Vec<&Fields> = live.iter().filter_map(|(k, _)| done.get(k).map(|f| &f.fields)).collect();
    match meet(Some(&anchor), &branches) {
        Some(fields) => Folded { fields, head: None, fork: Some(Fork { anchor: Some(id), branches: live.iter().map(|(k, _)| *k).collect() }) },
        None => here,
    }
}

/// Folds the tree under `root`, children before their parent, with no recursion (a history may be
/// long). Every node is reached once: it has one `follows`.
fn fold_from(
    root: RevisionId,
    nodes: &Nodes,
    children: &BTreeMap<RevisionId, Vec<RevisionId>>,
    handed: &Handed,
    done: &mut BTreeMap<RevisionId, Folded>,
    quarantined: &mut BTreeMap<RevisionId, Name>,
) {
    let mut counted: BTreeMap<RevisionId, Vec<(RevisionId, Rank)>> = BTreeMap::new();
    let mut stack = vec![(root, false)];
    while let Some((id, expanded)) = stack.pop() {
        let Some((sr, _)) = nodes.get(&id) else { continue };
        if expanded {
            let kids = counted.remove(&id).unwrap_or_default();
            let folded = decide(id, &sr.body, &kids, nodes, done);
            done.insert(id, folded);
            continue;
        }
        if done.contains_key(&id) || counted.contains_key(&id) {
            continue;
        }
        let mut kids = Vec::new();
        for k in children.get(&id).into_iter().flatten() {
            let Some((ksr, signer)) = nodes.get(k) else { continue };
            match counts_after(&sr.body, ksr, *signer, handed) {
                Ok(rank) => kids.push((*k, rank)),
                Err(r) => {
                    quarantined.insert(*k, r.word);
                }
            }
        }
        stack.push((id, true));
        stack.extend(kids.iter().map(|(k, _)| (*k, false)));
        counted.insert(id, kids);
    }
}

/// The state in force of `project` from the revisions held (any order, repeats allowed). `None`
/// when no birth and no seal counts: then the project serves no authority.
// PORTED FROM crates/oneiron/src/workspace_roster/project/fold.rs, fold/ancestry.rs and crates/oneiron/src/authority/fold_project.rs @ fc850abbb26: the pure fold (any order, repeats), rank then meet. PJ4 (FIX 4229, 4977): test `pj4_a_revision_stops_counting_once_its_signer_is_put_out_and_stays_as_history`. PJ6 (FIX 9436, 11121, a link not held is reported): `held_aside`, test `pj6_a_revision_whose_link_is_missing_is_set_aside_until_the_link_arrives`. PJ9 (FIX 11122, parents settled first, no fold nested per ancestor): this fold is not recursive and reads the parents' settled rows through `Handed::through_parent`, test `pj9_a_childs_fold_reads_its_parents_settled_state_in_force`.
pub fn in_force(project: ProjectId, history: &[SignedRevision], handed: &Handed) -> Option<InForce> {
    let mut quarantined: BTreeMap<RevisionId, Name> = BTreeMap::new();
    let mut nodes: Nodes = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for sr in history {
        let id = sr.id();
        if !ids.insert(id) {
            continue;
        }
        let checked = if sr.body.project == project {
            sr.check_form().and_then(|()| signer_of(sr, handed))
        } else {
            Err(Refusal::new(words::WRONG_PROJECT, "a revision of another project"))
        };
        match checked {
            Ok(signer) => {
                nodes.insert(id, (sr, signer));
            }
            Err(r) => {
                quarantined.insert(id, r.word);
            }
        }
    }

    let mut seals = BTreeSet::new();
    for (id, (sr, signer)) in &nodes {
        if matches!(sr.body.kind, RevisionKind::Seal { .. }) {
            match may(ProjectMove::Seal, None, handed.owners.contains(signer)) {
                Ok(()) => {
                    seals.insert(*id);
                }
                Err(r) => {
                    quarantined.insert(*id, r.word);
                }
            }
        }
    }
    let roots: Vec<RevisionId> = if seals.is_empty() {
        nodes.iter().filter(|(_, (sr, _))| sr.body.kind == RevisionKind::Birth).map(|(id, _)| *id).collect()
    } else {
        seals.iter().filter(|s| !seals.iter().any(|t| t != *s && supersedes(&nodes, *t, **s))).copied().collect()
    };

    let mut children: BTreeMap<RevisionId, Vec<RevisionId>> = BTreeMap::new();
    for (id, (sr, _)) in &nodes {
        if matches!(sr.body.kind, RevisionKind::Change | RevisionKind::Resolution { .. })
            && let Some(f) = sr.body.follows
        {
            children.entry(f).or_default().push(*id);
        }
    }

    let mut done: BTreeMap<RevisionId, Folded> = BTreeMap::new();
    for root in &roots {
        fold_from(*root, &nodes, &children, handed, &mut done, &mut quarantined);
    }
    let folded_roots: Vec<&Folded> = roots.iter().filter_map(|r| done.get(r)).collect();
    let top = match folded_roots.as_slice() {
        [] => return None,
        [one] => (*one).clone(),
        many => {
            let parts: Vec<&Fields> = many.iter().map(|f| &f.fields).collect();
            let fields = meet(None, &parts)?;
            Folded { fields, head: None, fork: Some(Fork { anchor: None, branches: roots.clone() }) }
        }
    };
    let held_aside = nodes.keys().filter(|id| !done.contains_key(id) && !quarantined.contains_key(id)).copied().collect();
    Some(InForce {
        project,
        state: if top.fork.is_some() { ProjectState::Forked } else { ProjectState::Started },
        head: top.head,
        seats: top.fields.seats,
        goal: top.fields.goal,
        home_room: top.fields.home_room,
        place: top.fields.place,
        slice: top.fields.slice,
        fork: top.fork,
        folded: folded_digest(&ids),
        quarantined: quarantined.into_iter().collect(),
        held_aside,
    })
}

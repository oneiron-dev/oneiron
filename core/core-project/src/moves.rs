//! The moves of table 1.10, each answering with a `Batch` the Gate applies (step 2, 4.1 rule 1).
//!
//! A move that puts a revision also rewrites this machine's state in force in the same batch
//! ([`refresh`]), so a commit never leaves the two apart. Signing happens before a move: a draft
//! gives the body ([`draft_change`], [`draft_seal`], [`birth_of`]), the
//! signer's device signs it ([`SignedRevision::sign`]), and the move checks and records it.

use crate::fold::{
    Handed, InForce, counts_after, in_force, may, moves_between, rank_at, signer_of,
};
use crate::graph::{Link, check_no_cycle, chain_from_links};
use crate::life::{PROJECT_LIFE, ProjectMove, ProjectState};
use crate::read::{
    Fresh, effective_slice, held_ids, history, in_force_key, links, read_in_force, read_revision, revision_key, root_key, root_project,
    through_parent, through_parent_as, unknown_project,
};
use crate::revision::{
    CardId, GoalRecord, Revision, RevisionId, RevisionKind, SignedRevision, Slice, folded_digest, home_room_of, place_of,
};
use crate::{
    FIELD_FACE, FIELD_GOAL_SPEC, FIELD_ROLE, FIELD_STATUS, FIELD_SYMBOL, Face, GoalSpecDraft,
    GoalSpecSeen, KIND_CARD, KIND_IN_FORCE, KIND_PROJECT, KIND_REVISION, KIND_ROOT, ProjectId,
    ProjectRole, ProjectStatus, Seats, TABLE_CARD, normalized, powers, project_kind, words,
};
use core_base::fingerprint::Id;
use core_decls::grant::Holder;
use core_grant::{Reach, RoleTable};
use core_rows::memory::{
    EntityBody, EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// ---------------------------------------------------------------------------------------------
// The card: proposed, confirmed or dismissed
// ---------------------------------------------------------------------------------------------

/// Where a card stands. Open is the table's "proposed"; a dismissed card is closed and kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardState {
    Open,
    Confirmed(ProjectId),
    Dismissed,
}

/// What a card proposes (step 3 1.10: "a card: goal, lead, board, people, what it starts with").
/// What a project starts with beyond its seats (skills, a budget share) is a pack's and is not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCard {
    /// The name shown to people: the project entity's label.
    pub name: String,
    pub goal: Option<GoalRecord>,
    pub lead: Option<PersonId>,
    pub board: Vec<PersonId>,
    pub members: Vec<PersonId>,
    pub parents: Vec<ProjectId>,
    /// The world the project's rows sit in.
    pub world: Id,
    pub slice: Slice,
}

/// The row body of `project.card`. "A card gives nothing" (step 3 1.10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub card: CardId,
    pub shown_to: PersonId,
    pub proposer: PersonId,
    pub proposed: NewCard,
    pub at: Moment,
    pub state: CardState,
}

fn card_key(card: CardId) -> RowKey {
    RowKey::by_id(TABLE_CARD, card.0)
}

/// The project a card makes when confirmed: one per card, so "a confirm sent twice makes one
/// project" (PJ-5).
pub fn project_of_card(card: CardId) -> ProjectId {
    ProjectId::of(&[b"card", &card.0.to_stored()])
}

fn check_seated(people: &PeoplePart, seats: &Seats) -> Result<(), Refusal> {
    let all = seats.lead.iter().chain(seats.board.iter()).chain(seats.members.iter());
    for p in all {
        if !people.is_in(p) {
            return Err(Refusal::new(words::NOT_IN_VAULT, "a seat names someone who is not in the vault"));
        }
    }
    Ok(())
}

/// Propose: a card for `shown_to`. "A person drafts a card for themselves; on a person's card 'Only
/// the agent that was asked may propose'" (step 3 1.10; ARCH-0067 `#promise-gate-05`). Whether an
/// agent was asked is the Gate's knowledge, handed in.
pub fn propose(
    view: &dyn View,
    proposed: NewCard,
    shown_to: PersonId,
    proposer: PersonId,
    proposer_was_asked: bool,
    people: &PeoplePart,
    at: Moment,
) -> Result<(CardId, Batch), Refusal> {
    PROJECT_LIFE.go(ProjectState::None, ProjectMove::Propose, ProjectState::Proposed)?;
    let asked_agent = people.kind(&proposer) == Some(PersonKind::Agent) && proposer_was_asked;
    if proposer != shown_to && !asked_agent {
        return Err(Refusal::new(words::PROPOSER_NOT_ASKED, "only the person, or the agent they asked, proposes their card"));
    }
    if !people.is_in(&shown_to) || !people.is_in(&proposer) {
        return Err(Refusal::new(words::NOT_IN_VAULT, "the card's person and its proposer are in the vault"));
    }
    let seats = Seats { lead: proposed.lead, board: proposed.board.clone(), members: proposed.members.clone(), parents: proposed.parents.clone() };
    check_seated(people, &seats)?;
    if proposed.parents.is_empty() {
        return Err(Refusal::new(words::NO_PARENT, "a project other than the vault sits inside at least one parent"));
    }
    if proposed.parents.iter().any(|p| read_in_force(view, *p).is_none()) {
        return Err(unknown_project());
    }
    let card = CardId::of(&[&shown_to.0.to_stored(), &proposer.0.to_stored(), &at.0.to_le_bytes(), proposed.name.as_bytes()]);
    let key = card_key(card);
    let place = place_of(project_of_card(card), proposed.world);
    let row = Card { card, shown_to, proposer, proposed, at, state: CardState::Open };
    Ok((card, Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, KIND_CARD, place, &row))))
}

/// A card as stored.
pub fn card(view: &dyn View, card: CardId) -> Option<Card> {
    view.get(&card_key(card))?.read()
}

fn read_card(view: &dyn View, card: CardId) -> Result<(core_rows::store::Row, Card), Refusal> {
    let row = view.get(&card_key(card)).ok_or_else(|| Refusal::new(words::CARD_MISSING, "no such card"))?;
    let body = row.read::<Card>().ok_or_else(|| Refusal::new(words::ROW_UNREADABLE, "the card does not read"))?;
    Ok((row, body))
}

/// Dismiss: the card closed, by the human it was shown to ("no agent confirms or dismisses that card").
pub fn dismiss(view: &dyn View, card: CardId, by: PersonId, people: &PeoplePart) -> Result<Batch, Refusal> {
    let (row, mut body) = read_card(view, card)?;
    if body.state != CardState::Open {
        return Err(Refusal::new(words::CARD_CLOSED, "the card is no longer open"));
    }
    PROJECT_LIFE.go(ProjectState::Proposed, ProjectMove::Dismiss, ProjectState::None)?;
    shown_to_a_human(&body, by, people)?;
    body.state = CardState::Dismissed;
    let key = card_key(card);
    Ok(Batch::new().expect(key.clone(), Expected::Version(row.version())).put(Draft::of(key, KIND_CARD, row.place, &body)))
}

fn shown_to_a_human(card: &Card, by: PersonId, people: &PeoplePart) -> Result<(), Refusal> {
    if by != card.shown_to {
        return Err(Refusal::new(words::NOT_SHOWN_TO, "only the person the card was shown to answers it"));
    }
    if people.kind(&by) != Some(PersonKind::Human) {
        return Err(Refusal::new(words::AGENT_NEVER_CONFIRMS, "no agent confirms or dismisses that card"));
    }
    Ok(())
}

/// The birth revision a card's confirm signs. It is made from the card alone, so the same confirm
/// on two machines signs the same bytes (Secret's signature is deterministic) and is one revision.
pub fn birth_of(card: &Card) -> Revision {
    let project = project_of_card(card.card);
    let p = &card.proposed;
    Revision {
        project,
        kind: RevisionKind::Birth,
        follows: None,
        seats: normalized(&Seats { lead: p.lead, board: p.board.clone(), members: p.members.clone(), parents: p.parents.clone() }),
        goal: p.goal.clone(),
        home_room: home_room_of(project),
        place: place_of(project, p.world),
        slice: p.slice.clone(),
        at: card.at,
    }
}

/// Scope's real room id for a card's projected child place, made with shipped roles by `maker`
/// at the card's moment (`card.at`).
pub fn scope_home_room_of(card: &Card, maker: PersonId) -> Id {
    let project = project_of_card(card.card);
    let place = place_of(project, card.proposed.world);
    core_scope::room::RoomRoster::id_of(
        &place,
        &core_scope::roles::RoomRoles::shipped(),
        &maker.0,
        card.at,
    )
}

/// The birth revision a card's confirm signs with a chosen home room: either the legacy
/// [`home_room_of`] or Scope's real room id from [`scope_home_room_of`].
pub fn birth_of_with_home_room(card: &Card, home_room: Id) -> Revision {
    Revision { home_room, ..birth_of(card) }
}

fn confirmed_home_room(view: &dyn View, project: ProjectId) -> Id {
    read_in_force(view, project)
        .map(|f| f.home_room)
        .or_else(|| {
            history(view, project)
                .into_iter()
                .find(|r| r.body.kind == RevisionKind::Birth)
                .map(|r| r.body.home_room)
        })
        .unwrap_or_else(|| home_room_of(project))
}

/// The values the confirm's judgement of Grant is handed: the Gate's role table (already read;
/// Project cannot name Setting's `Value`) and Grant's part.
pub struct StartValues<'a> {
    pub grant: &'a core_grant::GrantPart,
    pub role_table: Result<&'a RoleTable, &'a Refusal>,
    pub now: Moment,
}

/// What a confirm made. The Gate makes the home room with Scope's `RoomRoster::make` under
/// `home_room` (its roster is [`crate::read::roster`]) and the project's Grants, in the same commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmed {
    pub project: ProjectId,
    pub home_room: Id,
    pub batch: Batch,
}

/// Confirm: the project with its first signed revision, its row and its state in force, together.
/// "The person the card was shown to, as a proved holder of the Grant to start a project there"
/// (step 3 1.10): Grant judges `project.start` at every parent. A confirm of a card already
/// confirmed gives the same project and writes nothing (PJ-5).
// TRIAL[project-10]: "start a project there" with two parents is judged at each parent; the design names one place.
pub fn confirm(view: &dyn View, card: CardId, birth: &SignedRevision, start: &StartValues, handed: &Handed) -> Result<Confirmed, Refusal> {
    let (card_row, mut body) = read_card(view, card)?;
    match body.state {
        CardState::Confirmed(project) => {
            birth.check_form()?;
            let confirmer = signer_of(birth, handed)?;
            shown_to_a_human(&body, confirmer, handed.people)?;
            let home_room = confirmed_home_room(view, project);
            let expected = birth_of_with_home_room(&body, home_room);
            if birth.body != expected {
                if birth.body.home_room != home_room {
                    return Err(Refusal::new(
                        words::HOME_ROOM_FIXED,
                        "a project's home room is set at its birth",
                    ));
                }
                return Err(Refusal::new(
                    words::BIRTH_NOT_CARD,
                    "the signed birth is not the card's",
                ));
            }
            return Ok(Confirmed { project, home_room, batch: Batch::new() });
        }
        CardState::Dismissed => return Err(Refusal::new(words::CARD_CLOSED, "the card was dismissed")),
        CardState::Open => {}
    }
    PROJECT_LIFE.go(ProjectState::Proposed, ProjectMove::Confirm, ProjectState::Started)?;
    birth.check_form()?;
    let confirmer = signer_of(birth, handed)?;
    shown_to_a_human(&body, confirmer, handed.people)?;
    let legacy = birth_of(&body);
    let scoped = birth_of_with_home_room(&body, scope_home_room_of(&body, confirmer));
    let draft = if birth.body == legacy {
        legacy
    } else if birth.body == scoped {
        scoped
    } else {
        return Err(Refusal::new(words::BIRTH_NOT_CARD, "the signed birth is not the card's"));
    };
    let project = draft.project;
    check_seated(handed.people, &draft.seats)?;
    check_links_and_slice(view, project, &draft)?;
    let root = root_project(view);
    let all = links(view);
    for parent in &draft.seats.parents {
        let at = if Some(*parent) == root {
            Reach::Vault
        } else {
            Reach::At(all.get(parent).map(|l| l.place).ok_or_else(unknown_project)?)
        };
        let parent_chain = chain_from_links(*parent, &all)?;
        // TRIAL[project-14]: Project does not lean on Setting, so it cannot name the role table's `Value` that `judge` takes; it calls `judge_with` with the table the Gate read.
        core_grant::judge_with(&Holder::person(confirmer), &powers::START, &at, start.grant, start.role_table, handed.people, &parent_chain, start.now)
            .into_result()?;
    }

    let cx = WriteContext { writer: Writer { id: confirmer.0, class: WriterClass::Human }, at: start.now };
    let entity = core_memory::put_entity(view, &project_kind(), &cx, EntityId(project.0), draft.place, &EntityBody::new(KIND_PROJECT, body.proposed.name.clone()), &[])?;
    body.state = CardState::Confirmed(project);
    let key = card_key(card);
    let batch = entity
        .and(put_revision(birth))
        .expect(key.clone(), Expected::Version(card_row.version()))
        .put(Draft::of(key, KIND_CARD, card_row.place, &body))
        .and(refresh_with(view, project, std::slice::from_ref(birth), handed)?.1);
    Ok(Confirmed { project, home_room: draft.home_room, batch })
}

// ---------------------------------------------------------------------------------------------
// Revisions of a started project
// ---------------------------------------------------------------------------------------------

fn put_revision(signed: &SignedRevision) -> Batch {
    let key = revision_key(signed.body.project, signed.id());
    Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, KIND_REVISION, signed.body.place, signed))
}

/// The links and the slice of a revision checked against the graph as it stands: the vault names
/// no parent, every other project at least one it knows; no cycle; and PJ-3, the slice no wider
/// than each parent's slice in force. Gives the chain of the project with the new links.
fn check_links_and_slice(view: &dyn View, project: ProjectId, next: &Revision) -> Result<core_scope::ParentChain, Refusal> {
    let parents = &next.seats.parents;
    let is_root = root_project(view) == Some(project);
    if is_root && !parents.is_empty() {
        return Err(Refusal::new(words::ROOT_HAS_NO_PARENT, "the vault is the outermost project"));
    }
    // TRIAL[project-11]: "the vault itself is the outermost project" is read as: every other project names at least one parent.
    if !is_root && parents.is_empty() {
        return Err(Refusal::new(words::NO_PARENT, "a project other than the vault sits inside at least one parent"));
    }
    let mut all = links(view);
    for p in parents {
        if !all.contains_key(p) {
            return Err(unknown_project());
        }
    }
    check_no_cycle(&all, project, parents)?;
    all.insert(project, Link { place: next.place, parents: parents.clone() });
    let chain = chain_from_links(project, &all)?;
    for p in parents {
        let theirs = effective_slice(view, *p).ok_or_else(unknown_project)?;
        if !next.slice.fits_under(&theirs, &chain) {
            return Err(Refusal::new(words::SLICE_WIDER, "a sub-project's slice of authority is no wider than each parent's"));
        }
    }
    Ok(chain)
}

fn started_head(f: &InForce) -> Result<RevisionId, Refusal> {
    match (f.state, f.head) {
        (ProjectState::Started, Some(head)) => Ok(head),
        _ => Err(Refusal::new(words::FORKED, "the project is forked: only the board's resolution or an Owner's seal moves it")),
    }
}

/// The body of the next change, from the revision in force; the caller edits it, then signs.
pub fn draft_change(view: &dyn View, project: ProjectId, at: Moment) -> Result<Revision, Refusal> {
    let f = read_in_force(view, project).ok_or_else(unknown_project)?;
    let head = started_head(&f)?;
    let mut body = read_revision(view, project, head).ok_or_else(unknown_project)?.body;
    body.kind = RevisionKind::Change;
    body.follows = Some(head);
    body.at = at;
    Ok(body)
}

/// Revise (table 1.10: add a member, remove a member, change the lead; and the board's other
/// changes): a signed change that follows the revision in force. Refused when the signer's seat
/// does not allow what it changes (PJ-2), when the project is forked, or when it would not count.
pub fn revise(view: &dyn View, signed: &SignedRevision, handed: &Handed) -> Result<Batch, Refusal> {
    let project = signed.body.project;
    let f = read_in_force(view, project).ok_or_else(unknown_project)?;
    if signed.body.kind != RevisionKind::Change {
        return Err(Refusal::new(words::MALFORMED, "a change is revised; a resolution is resolved and a seal sealed"));
    }
    let head = started_head(&f)?;
    if signed.body.follows != Some(head) {
        return Err(Refusal::new(words::NOT_ON_HEAD, "a change follows the revision in force"));
    }
    signed.check_form()?;
    let signer = signer_of(signed, handed)?;
    let followed = read_revision(view, project, head).ok_or_else(unknown_project)?;
    let mut at_followed = handed.clone();
    at_followed.through_parent = through_parent(view, followed.body.seats.parents.iter().copied());
    counts_after(&followed.body, signed, signer, &at_followed)?;
    let moves = moves_between(&followed.body, &signed.body);
    if moves.is_empty() {
        return Err(Refusal::new(words::NO_CHANGE, "the revision changes nothing"));
    }
    for m in &moves {
        PROJECT_LIFE.go(f.state, *m, ProjectState::Started)?;
    }
    check_seated(handed.people, &signed.body.seats)?;
    if signed.body.seats.parents != followed.body.seats.parents || signed.body.slice != followed.body.slice {
        check_links_and_slice(view, project, &signed.body)?;
    }
    Ok(put_revision(signed).and(refreshed_with_children(view, signed, handed)?.1))
}

/// Checks that `project` is started (not forked) and `by` is in the vault with the rank
/// required for this change. Returns the project's entity row, body and writer context.
fn project_entity_for_edit(
    view: &dyn View,
    project: ProjectId,
    change: ProjectMove,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<(core_rows::store::Row, EntityBody, WriteContext), Refusal> {
    let f = read_in_force(view, project).ok_or_else(unknown_project)?;
    let head = started_head(&f)?;
    PROJECT_LIFE.go(f.state, change, ProjectState::Started)?;
    let in_force = read_revision(view, project, head).ok_or_else(unknown_project)?;
    let kind = handed
        .people
        .kind(&by)
        .filter(|_| handed.people.is_in(&by))
        .ok_or_else(|| {
            Refusal::new(
                words::NOT_IN_VAULT,
                "only a person in the vault may rename a project",
            )
        })?;
    let mut at_head = handed.clone();
    at_head.through_parent = through_parent(view, in_force.body.seats.parents.iter().copied());
    let rank = rank_at(&in_force.body, by, &at_head);
    may(change, rank, handed.owners.contains(&by))?;
    let row = view
        .get(&RowKey::by_id(TABLE_ENTITY, project.0))
        .filter(|row| row.kind == KIND_PROJECT)
        .ok_or_else(unknown_project)?;
    let entity = row.read::<EntityBody>().ok_or_else(|| {
        Refusal::new(words::ROW_UNREADABLE, "the project's entity cannot be read")
    })?;
    if entity.kind != KIND_PROJECT {
        return Err(unknown_project());
    }
    let class = match kind {
        PersonKind::Human => WriterClass::Human,
        PersonKind::Agent => WriterClass::Agent,
    };
    let cx = WriteContext {
        writer: Writer { id: by.0, class },
        at,
    };
    Ok((row, entity, cx))
}

/// Rename: changes the label of `project`'s entity (`memory.entity`, under `EntityId(project.0)`)
/// and nothing else: its id, place, fields, level, home room, seats, goal, slice and signed
/// revisions stay as they were. Who may: the actor who stands in the revision in force as the
/// lead or at board rank (the board, the Owners, or anyone seated through a parent).
pub fn rename(
    view: &dyn View,
    project: ProjectId,
    name: impl Into<String>,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<Batch, Refusal> {
    edit_shown(view, project, ProjectMove::Rename, by, handed, at, |entity| {
        entity.label = name.into();
        Ok(Batch::new())
    })
}

/// Check standing and the existing row before consulting the bound or probing a file. A
/// picture check adds only version expectations, never a link that could prevent an erase.
fn edit_shown(
    view: &dyn View,
    project: ProjectId,
    change: ProjectMove,
    by: PersonId,
    handed: &Handed,
    at: Moment,
    edit: impl FnOnce(&mut EntityBody) -> Result<Batch, Refusal>,
) -> Result<Batch, Refusal> {
    let (row, mut entity, cx) = project_entity_for_edit(view, project, change, by, handed, at)?;
    let pins = edit(&mut entity)?;
    let updated = core_memory::put_entity(
        view,
        &project_kind(),
        &cx,
        EntityId(project.0),
        row.place,
        &entity,
        &[],
    )?;
    Ok(updated.and(pins))
}

/// Set the symbol verbatim, or remove the field. No symbol is needed to clear one.
pub fn set_symbol(
    view: &dyn View,
    project: ProjectId,
    symbol: Option<String>,
    by: PersonId,
    handed: &Handed,
    at: Moment,
    max_bytes: impl FnOnce() -> Result<usize, Refusal>,
) -> Result<Batch, Refusal> {
    edit_shown(view, project, ProjectMove::SetSymbol, by, handed, at, |entity| {
        if let Some(text) = symbol {
            let limit = max_bytes()?;
            if text.len() > limit {
                return Err(Refusal::new(
                    words::SYMBOL_TOO_LONG,
                    format!("a project symbol may contain at most {limit} bytes"),
                ));
            }
            entity.fields.insert(FIELD_SYMBOL.into(), text);
        } else {
            entity.fields.remove(FIELD_SYMBOL);
        }
        Ok(Batch::new())
    })
}

/// Set or clear the face. The Gate supplies the same file check as for a person's face.
pub fn set_face(
    view: &dyn View,
    project: ProjectId,
    face: Option<Face>,
    by: PersonId,
    handed: &Handed,
    at: Moment,
    check_file: impl FnOnce(Id, u64) -> Result<Batch, Refusal>,
) -> Result<Batch, Refusal> {
    edit_shown(view, project, ProjectMove::SetFace, by, handed, at, |entity| {
        let pins = match face {
            Some(Face::File { file, version }) => check_file(file, version)?,
            _ => Batch::new(),
        };
        if let Some(face) = face {
            entity.fields.insert(FIELD_FACE.into(), face.to_field());
        } else {
            entity.fields.remove(FIELD_FACE);
        }
        Ok(pins)
    })
}

/// Every board edit advances the goal revision and the entity's version, even if the
/// text is unchanged. Revision zero denotes a goal that has not been set yet.
pub fn set_goal_spec(
    view: &dyn View,
    project: ProjectId,
    spec: GoalSpecDraft,
    expected_revision: Option<u64>,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<(GoalSpecSeen, Batch), Refusal> {
    let (row, mut entity, cx) =
        project_entity_for_edit(view, project, ProjectMove::SetGoalSpec, by, handed, at)?;
    let spec = spec.normalize_and_validate()?;
    let previous = if let Some(raw) = entity.fields.get(FIELD_GOAL_SPEC) {
        let prev = GoalSpecSeen::from_field(raw)?;
        if prev.project != project {
            return Err(Refusal::new(
                words::ROW_UNREADABLE,
                "the stored goal spec belongs to another project",
            ));
        }
        prev.revision
    } else {
        0
    };
    if expected_revision.is_some_and(|expected| expected != previous) {
        return Err(Refusal::new(
            words::GOAL_SPEC_REVISION_MISMATCH,
            "the project's goal spec is not at the expected revision",
        ));
    }
    let revision = previous.checked_add(1).ok_or_else(|| {
        Refusal::new(words::GOAL_SPEC_INVALID, "the goal revision cannot advance")
    })?;
    let seen = GoalSpecSeen {
        project,
        revision,
        summary: spec.summary,
        why: spec.why,
        axes: spec.axes,
        preferences: spec.preferences,
        updated_by: by,
        updated_at: at,
    };
    entity.fields.insert(FIELD_GOAL_SPEC.into(), seen.to_field()?);
    let batch = core_memory::put_entity(
        view,
        &project_kind(),
        &cx,
        EntityId(project.0),
        row.place,
        &entity,
        &[],
    )?;
    Ok((seen, batch))
}

/// The board sets the role on the existing entity, without revising the seats or goal.
/// As with status, even a no-op requires standing at the current head.
pub fn set_project_role(
    view: &dyn View,
    project: ProjectId,
    role: ProjectRole,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<Batch, Refusal> {
    let (row, mut entity, cx) =
        project_entity_for_edit(view, project, ProjectMove::SetProjectRole, by, handed, at)?;
    if ProjectRole::from_fields(&entity.fields) == role {
        return Ok(Batch::new());
    }
    entity.fields.insert(FIELD_ROLE.into(), role.as_str().into());
    core_memory::put_entity(
        view,
        &project_kind(),
        &cx,
        EntityId(project.0),
        row.place,
        &entity,
        &[],
    )
}

/// Sets the status of `project` on its entity (`memory.entity`, under `EntityId(project.0)`),
/// changing nothing else: its id, label, other fields, level, place, home room, seats, goal,
/// slice and signed revisions stay as they were. Who may: exactly who may rename `project`. When
/// `project` already has `status`, writes nothing and refuses nothing.
pub fn set_status(
    view: &dyn View,
    project: ProjectId,
    status: ProjectStatus,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<Batch, Refusal> {
    let move_kind = match status {
        ProjectStatus::Archived => ProjectMove::Archive,
        ProjectStatus::Active => ProjectMove::Restore,
    };
    let (row, mut entity, cx) =
        project_entity_for_edit(view, project, move_kind, by, handed, at)?;
    if ProjectStatus::from_fields(&entity.fields) == status {
        return Ok(Batch::new());
    }
    match status {
        ProjectStatus::Archived => {
            entity.fields.insert(
                FIELD_STATUS.to_string(),
                ProjectStatus::ARCHIVED_VALUE.to_string(),
            );
        }
        ProjectStatus::Active => {
            entity.fields.remove(FIELD_STATUS);
        }
    }
    core_memory::put_entity(
        view,
        &project_kind(),
        &cx,
        EntityId(project.0),
        row.place,
        &entity,
        &[],
    )
}

/// Archives a started project (status only; no signed revision, not Memory's local archive mark).
pub fn archive(
    view: &dyn View,
    project: ProjectId,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<Batch, Refusal> {
    set_status(view, project, ProjectStatus::Archived, by, handed, at)
}

/// Restores an archived project to active (status only; no signed revision).
pub fn restore(
    view: &dyn View,
    project: ProjectId,
    by: PersonId,
    handed: &Handed,
    at: Moment,
) -> Result<Batch, Refusal> {
    set_status(view, project, ProjectStatus::Active, by, handed, at)
}

/// Resolve: the board's signed resolution and the chosen state, in one batch; refused unless it
/// names the fork's anchor and every branch, and unless it becomes the revision in force
/// (ARCH-0067 `#project-history-built`, "Board resolution").
// PORTED FROM crates/oneiron-records/src/workspace_roster/project/resolution.rs, crates/oneiron/src/workspace_roster/project/fork_evidence.rs and owner_signer.rs @ fc850abbb26: the board's resolution names the anchor and every branch it saw, and the Owner's seal names every seal it supersedes; both new moves. Tests `pj_4_the_boards_revision_outranks_the_leads_and_a_tie_widens_nothing`, `pj_4_two_revisions_made_at_once_on_two_machines_give_the_same_revision_in_force_on_both`.
pub fn resolve(view: &dyn View, signed: &SignedRevision, handed: &Handed) -> Result<Batch, Refusal> {
    let project = signed.body.project;
    let f = read_in_force(view, project).ok_or_else(unknown_project)?;
    let fork = f.fork.clone().filter(|_| f.state == ProjectState::Forked).ok_or_else(|| Refusal::new(words::NOT_FORKED, "the project is not forked"))?;
    PROJECT_LIFE.go(f.state, ProjectMove::Resolve, ProjectState::Started)?;
    let RevisionKind::Resolution { seen } = &signed.body.kind else {
        return Err(Refusal::new(words::MALFORMED, "a resolution is resolved"));
    };
    let anchor = fork.anchor.ok_or_else(|| Refusal::new(words::SEAL_NEEDED, "two births or two seals tie: an Owner's seal settles them"))?;
    if signed.body.follows != Some(anchor) {
        return Err(Refusal::new(words::NOT_ON_HEAD, "a resolution follows the fork's anchor"));
    }
    if !fork.branches.iter().all(|b| seen.contains(b)) {
        return Err(Refusal::new(words::RESOLUTION_MUST_SEE_EVERY_BRANCH, "a resolution names every branch of the fork"));
    }
    signed.check_form()?;
    let signer = signer_of(signed, handed)?;
    let followed = read_revision(view, project, anchor).ok_or_else(unknown_project)?;
    let mut at_anchor = handed.clone();
    at_anchor.through_parent = through_parent(view, followed.body.seats.parents.iter().copied());
    counts_after(&followed.body, signed, signer, &at_anchor)?;
    check_seated(handed.people, &signed.body.seats)?;
    check_links_and_slice(view, project, &signed.body)?;
    installed(signed, refreshed_with_children(view, signed, handed)?)
}

/// The body of an Owner's seal over the state in force, naming every seal held. At the rooting, a
/// project whose unsigned history no longer counts is drafted from that history as it folded with
/// no root.
pub fn draft_seal(view: &dyn View, project: ProjectId, at: Moment, handed: &Handed) -> Result<Revision, Refusal> {
    let held = history(view, project);
    let f = match read_in_force(view, project) {
        Some(f) => f,
        None => {
            let mut unrooted = handed.clone();
            unrooted.rooted = false;
            unrooted.through_parent = through_parent(view, held.iter().flat_map(|r| r.body.seats.parents.iter().copied()).collect::<BTreeSet<_>>());
            in_force(project, &held, &unrooted).ok_or_else(unknown_project)?
        }
    };
    let seen = held.iter().filter(|r| matches!(r.body.kind, RevisionKind::Seal { .. })).map(|r| r.id()).collect();
    Ok(Revision {
        project,
        kind: RevisionKind::Seal { seen },
        follows: f.head,
        seats: f.seats,
        goal: f.goal,
        home_room: f.home_room,
        place: f.place,
        slice: f.slice,
        at,
    })
}

/// Seal: an Owner re-roots the project's history; the fold restarts at the seal. Used to settle a
/// fork (table 1.10) and by the rooting, for every project whose history was unsigned.
pub fn seal(view: &dyn View, signed: &SignedRevision, handed: &Handed) -> Result<Batch, Refusal> {
    let project = signed.body.project;
    let f = read_in_force(view, project);
    let held = history(view, project);
    if f.is_none() && held.is_empty() {
        return Err(unknown_project());
    }
    // A project whose unsigned history stopped counting at the rooting has no state in force; its
    // seal starts from what it held, as a started project.
    PROJECT_LIFE.go(f.as_ref().map_or(ProjectState::Started, |f| f.state), ProjectMove::Seal, ProjectState::Started)?;
    let RevisionKind::Seal { seen } = &signed.body.kind else {
        return Err(Refusal::new(words::MALFORMED, "a seal is sealed"));
    };
    signed.check_form()?;
    let signer = signer_of(signed, handed)?;
    may(ProjectMove::Seal, None, handed.owners.contains(&signer))?;
    let seals: BTreeSet<RevisionId> = held.iter().filter(|r| matches!(r.body.kind, RevisionKind::Seal { .. })).map(|r| r.id()).collect();
    if !seals.is_subset(seen) {
        return Err(Refusal::new(words::SEAL_MUST_SEE_EVERY_SEAL, "a seal names every seal it supersedes"));
    }
    let fixed = match &f {
        Some(f) => signed.body.home_room == f.home_room && signed.body.place == f.place,
        None => held
            .iter()
            .any(|r| r.body.home_room == signed.body.home_room && r.body.place == signed.body.place),
    };
    if !fixed {
        return Err(Refusal::new(words::HOME_ROOM_FIXED, "a seal keeps the project's home room and place"));
    }
    check_seated(handed.people, &signed.body.seats)?;
    check_links_and_slice(view, project, &signed.body)?;
    installed(signed, refreshed_with_children(view, signed, handed)?)
}

/// The revision's batch, once its fold makes it the revision in force ("The live write then refuses
/// unless the chosen state becomes the head").
fn installed(signed: &SignedRevision, (after, refresh): (Option<InForce>, Batch)) -> Result<Batch, Refusal> {
    if after.and_then(|f| f.head) != Some(signed.id()) {
        return Err(Refusal::new(words::DID_NOT_INSTALL, "the revision would not be the one in force"));
    }
    Ok(put_revision(signed).and(refresh))
}

/// The project's state in force with `signed` folded in, and in the same batch every project below
/// it folded again on the state it leaves: a parent's change reaches its children on the machine
/// where it is made as on the one that takes it in (need LANE-N4).
fn refreshed_with_children(view: &dyn View, signed: &SignedRevision, handed: &Handed) -> Result<(Option<InForce>, Batch), Refusal> {
    let project = signed.body.project;
    let (after, refresh) = refresh_with(view, project, std::slice::from_ref(signed), handed)?;
    let fresh = Fresh::from([(project, after.clone())]);
    let below = crate::read::descendants_as(view, project, &fresh).into_iter().collect();
    Ok((after, refresh.and(fold_again(view, below, fresh, handed))))
}

/// Receive: a revision from another machine. Its form and signature are checked; whether it counts
/// is the fold's, run again in the same batch. Nothing else is judged again on arrival.
pub fn receive(view: &dyn View, signed: &SignedRevision, handed: &Handed) -> Result<Batch, Refusal> {
    signed.check_form()?;
    let project = signed.body.project;
    if view.get(&revision_key(project, signed.id())).is_some() {
        return Ok(Batch::new());
    }
    Ok(put_revision(signed).and(refresh_with(view, project, std::slice::from_ref(signed), handed)?.1))
}

/// Folds `project` again from the revisions the view holds, and rewrites this machine's state in
/// force. The Gate runs it when a value the fold is handed changed (an Owner, the rooting, a parent's
/// state in force: [`crate::read::descendants`]).
pub fn refresh(view: &dyn View, project: ProjectId, handed: &Handed) -> Result<Batch, Refusal> {
    Ok(refresh_with(view, project, &[], handed)?.1)
}

/// The state in force of every project this machine holds whose row is not what a fold here gives
/// now (the row missing; stale since revisions arrived from a peer; or folded before a parent's
/// state in force changed), folded again in ONE batch: the row stays on one machine and each
/// machine folds its own (need LANE-N4). It writes `project.in_force` alone; it reaches no
/// revision, no card and no row of another part.
pub fn fold_unfolded(view: &dyn View, handed: &Handed) -> Batch {
    fold_again(view, crate::read::held_projects(view), Fresh::new(), handed)
}

/// `pending` folded again, parents first, each on its parents as this batch leaves them (`fresh`),
/// and written where its fold differs from its row. A project waits while a parent of its state in
/// force (its fold as this batch leaves its parents: the revisions that count, as the cycle check
/// reads them) is still pending, never on a parent only a superseded revision names; a project that
/// folds to nothing (no revision of it counts, or it is torn down) names none and never holds a
/// child back. A child whose parent this batch writes is folded again (read::descendants); each
/// project is written at most once, so the batch ends. When every project left waits (a ring), the
/// ring is folded at its rest ([`ring_at_rest`]) or left as it stands. A fold whose parents would
/// close a cycle over what this batch leaves is not written: the project stays as it was.
fn fold_again(view: &dyn View, mut pending: BTreeSet<ProjectId>, mut fresh: Fresh, handed: &Handed) -> Batch {
    let mut batch = Batch::new();
    loop {
        let waits = |p: &ProjectId| refresh_as(view, *p, &[], handed, &fresh).0.is_some_and(|f| f.seats.parents.iter().any(|q| q != p && pending.contains(q)));
        let ready: Vec<ProjectId> = pending.iter().filter(|p| !waits(p)).copied().collect();
        if pending.is_empty() {
            return batch;
        }
        let (ready, rest) = match ready.is_empty() {
            false => (ready, Fresh::new()),
            true => match ring_at_rest(view, &pending, &fresh, handed) {
                Some(rest) => (pending.iter().copied().collect(), rest),
                None => return batch,
            },
        };
        for p in ready {
            pending.remove(&p);
            let row: Option<InForce> = view.get(&in_force_key(p)).and_then(|r| r.read());
            let seen: Fresh = rest.clone().into_iter().chain(fresh.clone()).collect();
            let (after, write) = refresh_as(view, p, &[], handed, &seen);
            if after != row && !fresh.contains_key(&p) && closes_no_cycle(view, &seen, p, &after) {
                batch = batch.and(write);
                pending.extend(crate::read::descendants_as(view, p, &fresh).into_iter().filter(|d| !fresh.contains_key(d)));
                fresh.insert(p, after);
            }
        }
    }
}

/// The rest of a ring: every project of `ring` waits on another, so each is folded on the others'
/// folds of the pass before (the first pass on the rows as they stand, over `fresh`), until a pass
/// gives each what it was handed; at most one pass per project of the ring after the first, the
/// same in every order. `None` when no pass rests within that, or when the rest closes a cycle of
/// parents: the ring then stays as it stands (fail closed).
fn ring_at_rest(view: &dyn View, ring: &BTreeSet<ProjectId>, fresh: &Fresh, handed: &Handed) -> Option<Fresh> {
    let mut seen = fresh.clone();
    for _ in 0..=ring.len() {
        let next: Fresh = ring.iter().map(|p| (*p, refresh_as(view, *p, &[], handed, &seen).0)).collect();
        if ring.iter().all(|p| seen.get(p) == next.get(p)) {
            return ring.iter().all(|p| closes_no_cycle(view, &seen, *p, &next[p])).then_some(next);
        }
        seen.extend(next);
    }
    None
}

/// True when `after`, `project`'s fold, names no parent that reaches `project` over the rows as
/// `fresh` leaves them (`graph::check_no_cycle`): a cycle serves no authority, so it is never written.
fn closes_no_cycle(view: &dyn View, fresh: &Fresh, project: ProjectId, after: &Option<InForce>) -> bool {
    after.as_ref().is_none_or(|f| check_no_cycle(&crate::read::links_as(view, fresh), project, &f.seats.parents).is_ok())
}

fn refresh_with(view: &dyn View, project: ProjectId, extra: &[SignedRevision], handed: &Handed) -> Result<(Option<InForce>, Batch), Refusal> {
    Ok(refresh_as(view, project, extra, handed, &Fresh::new()))
}

fn refresh_as(view: &dyn View, project: ProjectId, extra: &[SignedRevision], handed: &Handed, fresh: &Fresh) -> (Option<InForce>, Batch) {
    let mut held = history(view, project);
    held.extend(extra.iter().cloned());
    let mut ids = held_ids(view, project);
    ids.extend(extra.iter().map(SignedRevision::id));
    let mut values = handed.clone();
    values.through_parent = through_parent_as(view, held.iter().flat_map(|r| r.body.seats.parents.iter().copied()).collect::<BTreeSet<_>>(), fresh);
    let key = in_force_key(project);
    let current = view.get(&key);
    let expect = current.as_ref().map_or(Expected::Absent, |r| Expected::Version(r.version()));
    let torn_down = core_memory::mark_of(view, &RowKey::by_id(TABLE_ENTITY, project.0)).is_some_and(|m| m.keeps_out());
    match in_force(project, &held, &values).filter(|_| !torn_down) {
        Some(mut f) => {
            f.folded = folded_digest(&ids);
            let batch = Batch::new().expect(key.clone(), expect).put(Draft::of(key, KIND_IN_FORCE, f.place, &f));
            (Some(f), batch)
        }
        None if current.is_some() => (None, Batch::new().expect(key.clone(), expect).delete(key)),
        None => (None, Batch::new()),
    }
}

// ---------------------------------------------------------------------------------------------
// The root project: Project's share of the first commit
// ---------------------------------------------------------------------------------------------

/// The id of the root project of a vault whose first person is `first`.
pub fn root_id(first: PersonId) -> ProjectId {
    ProjectId::of(&[b"root", &first.0.to_stored()])
}

/// Project's share of the first commit (step 2, 4.5; PJ-6): the root project, the vault itself, at
/// the vault's place; its board the first person; its lead empty until one is named, because the
/// vault's companion comes with a pack; its birth unsigned, like the rest of the first commit.
// CHOICE[C42]: the vault, its root project and its first Owner are made together, with no Grant; the maker is on the root's board.
// OPEN[C-07]: the root's rows sit at the one place the Gate hands in for the whole vault (Place names one world).
pub fn first_commit(view: &dyn View, first: PersonId, first_kind: PersonKind, vault_place: Place, at: Moment) -> Result<(ProjectId, Batch), Refusal> {
    PROJECT_LIFE.go(ProjectState::None, ProjectMove::FirstCommit, ProjectState::Started)?;
    let root = root_id(first);
    let body = Revision {
        project: root,
        kind: RevisionKind::Birth,
        follows: None,
        seats: Seats { lead: None, board: vec![first], members: vec![first], parents: Vec::new() },
        goal: None,
        home_room: home_room_of(root),
        place: vault_place,
        slice: Slice::whole(),
        at,
    };
    let birth = SignedRevision::unsigned(body, first);
    let mut people = PeoplePart::default();
    people.admit(first, first_kind);
    let handed = Handed::new(&people, [first], false);
    let class = match first_kind {
        PersonKind::Human => WriterClass::Human,
        PersonKind::Agent => WriterClass::Agent,
    };
    let cx = WriteContext { writer: Writer { id: first.0, class }, at };
    let entity = core_memory::put_entity(view, &project_kind(), &cx, EntityId(root.0), vault_place, &EntityBody::new(KIND_PROJECT, "vault"), &[])?;
    let (_, state) = refresh_with(view, root, std::slice::from_ref(&birth), &handed)?;
    let marker = root_key();
    let batch = entity
        .and(put_revision(&birth))
        .and(state)
        .expect(marker.clone(), Expected::Absent)
        .put(Draft::of(marker, KIND_ROOT, vault_place, &root));
    Ok((root, batch))
}


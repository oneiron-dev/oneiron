//! Project signs seat revisions under its own purpose on the project row.
//! In a rooted vault the caller supplies the revision signed on their device.
//! Project checks the signature and seat, and the signer must match the proved
//! actor. Only a vault without a root accepts an unsigned revision.

use super::{answer, args, inside_act_place, person_of, read_answer, words};
use crate::core_body::part_b::people;
use crate::types::{ActDraft, CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_rows::memory::{EntityId, read_entity};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, RowKey};
use core_scope::roles::RoomRoles;
use core_scope::room::RoomRoster;
use core_scope::{Actor, ActorKind, KIND_ROOM_ROSTER, TABLE_ROOM};
use core_checkin::classes;
use core_decls::grant::powers;
use core_grant::RoleTable;
use core_pack_api::{ActContext, PlaceFrom, Undo, VerbDecl};
use core_people::PersonId;
use core_project::fold::Handed;
use core_project::moves::{NewCard, StartValues};
use core_project::{CardId, ProjectId, Revision, RevisionId, SignedRevision};
use core_base::register::{Name, Refusal};
use core_setting::ReadAt;
use core_rows::store::View;
use serde::{Deserialize, Serialize};

/// The effect of a change of who answers for a project.
pub const EFFECT_SEATS: Name = Name::new("project.seats");

pub const PROPOSE: Name = Name::new("project.propose");
pub const DISMISS: Name = Name::new("project.dismiss");
/// The verb is named like the power Project declares for it (a power is a verb's name).
pub const START: Name = core_project::powers::START;
pub const DRAFT_REVISION: Name = Name::new("project.draft_revision");
pub const REVISE: Name = Name::new("project.revise");
pub const RENAME: Name = Name::new("project.rename");
pub const SET_SYMBOL: Name = Name::new("project.set_symbol");
pub const SET_FACE: Name = Name::new("project.set_face");
pub const SET_GOAL_SPEC: Name = Name::new("project.set_goal_spec");
pub const READ_GOAL_SPEC: Name = Name::new("project.read_goal_spec");
pub const ARCHIVE: Name = Name::new("project.archive");
pub const RESTORE: Name = Name::new("project.restore");
pub const READ_SEATS: Name = Name::new("project.read_seats");
pub const READ_PARENT_CHAIN: Name = Name::new("project.read_parent_chain");
/// The projects directly below one: each whose parents in force hold it.
pub const READ_CHILDREN: Name = Name::new("project.read_children");
/// One project by its id: name, symbol, face, goal, lead, home room and status.
pub const READ: Name = Name::new("project.read");
/// The standing lead of the vault's root project, read with no `ProjectId` in hand.
pub const READ_ROOT_LEAD: Name = Name::new("project.read_root_lead");

const F_CARD_PROPOSAL: Name = Name::new("project.card_proposal");
const F_CARD_ID: Name = Name::new("project.card_id");
const F_START: Name = Name::new("project.start_input");
const F_STARTED: Name = Name::new("project.started");
const F_PROJECT_ID: Name = Name::new("project.project_id");
const F_REVISION: Name = Name::new("project.revision");
const F_REVISED: Name = Name::new("project.revised");
const F_REVISION_ID: Name = Name::new("project.revision_id");
const F_RENAME: Name = Name::new("project.rename_input");
const F_SET_SYMBOL: Name = Name::new("project.set_symbol_input");
const F_SET_FACE: Name = Name::new("project.set_face_input");
const F_SET_GOAL_SPEC: Name = Name::new("project.set_goal_spec_input");
const F_GOAL_SPEC_SEEN: Name = Name::new("project.goal_spec_seen");
const F_GOAL_SPEC_OPT: Name = Name::new("project.goal_spec_seen_opt");
const F_SEATS: Name = Name::new("project.seats");
const F_PARENT_CHAIN: Name = Name::new("project.parent_chain");
const F_CHILDREN: Name = Name::new("project.children");
const F_PROJECT_SEEN: Name = Name::new("project.seen");
const F_NOTHING: Name = Name::new("project.nothing");
const F_ROOT_LEAD: Name = Name::new("project.root_lead");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb { decl: propose_decl(), run: propose },
        CoreVerb { decl: dismiss_decl(), run: dismiss },
        CoreVerb { decl: start_decl(), run: start },
        CoreVerb { decl: draft_revision_decl(), run: draft_revision },
        CoreVerb { decl: revise_decl(), run: revise },
        CoreVerb { decl: shown_decl(RENAME, F_RENAME), run: rename },
        CoreVerb { decl: shown_decl(SET_SYMBOL, F_SET_SYMBOL), run: set_symbol },
        CoreVerb { decl: shown_decl(SET_FACE, F_SET_FACE), run: set_face },
        CoreVerb {
            decl: edit_decl(SET_GOAL_SPEC, F_SET_GOAL_SPEC, F_GOAL_SPEC_SEEN),
            run: set_goal_spec,
        },
        CoreVerb {
            decl: read(READ_GOAL_SPEC, F_PROJECT_ID, F_GOAL_SPEC_OPT),
            run: read_goal_spec,
        },
        CoreVerb { decl: archive_decl(), run: archive },
        CoreVerb { decl: restore_decl(), run: restore },
        CoreVerb { decl: read_seats_decl(), run: read_seats },
        CoreVerb { decl: read_parent_chain_decl(), run: read_parent_chain },
        CoreVerb { decl: read_children_decl(), run: read_children },
        CoreVerb { decl: read_project_decl(), run: read_project },
        CoreVerb {
            decl: read_root_lead_decl(),
            run: read_root_lead,
        },
    ]
}

fn read(name: Name, input: Name, output: Name) -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(name, input, output) }
}

fn propose_decl() -> VerbDecl {
    // "A card gives nothing" (step 3, 1.10): reversible work, undone by its dismissal.
    VerbDecl {
        power: powers::WORK,
        ..VerbDecl::write(PROPOSE, F_CARD_PROPOSAL, F_CARD_ID, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: DISMISS }, &[EFFECT_SEATS])
    }
}
fn dismiss_decl() -> VerbDecl {
    VerbDecl { power: powers::WORK, ..VerbDecl::write(DISMISS, F_CARD_ID, F_CARD_ID, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_SEATS]) }
}
fn start_decl() -> VerbDecl {
    // TRIAL[verbs-a-19]: Project's confirm judges the power `project.start` at every parent itself (project-10), so this body judges a power; a `VerbDecl` names one power at one place, and the Gate judges it at the act's place only.
    // No tear-down verb is built, so a start cannot say how it is undone.
    VerbDecl {
        power: core_project::powers::START,
        ..VerbDecl::write(
            START,
            F_START,
            F_STARTED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_SEATS, super::scope::EFFECT_ROSTER],
        )
    }
}
fn draft_revision_decl() -> VerbDecl {
    read(DRAFT_REVISION, F_PROJECT_ID, F_REVISION)
}
fn revise_decl() -> VerbDecl {
    // TRIAL[verbs-a-20]: one revision may add, remove and change the lead at once; Check-in's table gives each its own class, and a verb names one; built as "member add". The seat check is Project's: the Grant floor is reversible work.
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::WORK,
        ..VerbDecl::write(REVISE, F_REVISED, F_REVISION_ID, classes::MEMBER_ADD, Undo::ByVerb { verb: REVISE }, &[EFFECT_SEATS])
    }
}
fn shown_decl(verb: Name, input: Name) -> VerbDecl {
    edit_decl(verb, input, F_PROJECT_ID)
}
fn edit_decl(verb: Name, input: Name, output: Name) -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::WORK,
        ..VerbDecl::write(
            verb.clone(),
            input,
            output,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb },
            &[super::memory::EFFECT_CONTENT],
        )
    }
}
fn archive_decl() -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::WORK,
        ..VerbDecl::write(
            ARCHIVE,
            F_PROJECT_ID,
            F_PROJECT_ID,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: RESTORE },
            &[super::memory::EFFECT_CONTENT],
        )
    }
}
fn restore_decl() -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::WORK,
        ..VerbDecl::write(
            RESTORE,
            F_PROJECT_ID,
            F_PROJECT_ID,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: ARCHIVE },
            &[super::memory::EFFECT_CONTENT],
        )
    }
}
fn read_seats_decl() -> VerbDecl {
    read(READ_SEATS, F_PROJECT_ID, F_SEATS)
}
fn read_parent_chain_decl() -> VerbDecl {
    read(READ_PARENT_CHAIN, F_PROJECT_ID, F_PARENT_CHAIN)
}
fn read_children_decl() -> VerbDecl {
    read(READ_CHILDREN, F_PROJECT_ID, F_CHILDREN)
}
fn read_project_decl() -> VerbDecl {
    read(READ, F_PROJECT_ID, F_PROJECT_SEEN)
}
fn read_root_lead_decl() -> VerbDecl {
    read(READ_ROOT_LEAD, F_NOTHING, F_ROOT_LEAD)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardProposal {
    pub card: NewCard,
    /// The person the card is for: the proposer, or the person who asked an agent.
    pub shown_to: PersonId,
}

/// The card to start from, and the birth revision signed on the confirmer's device (needed in a
/// rooted vault; with no root the body makes it unsigned from the card).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartInput {
    pub card: CardId,
    pub signed: Option<SignedRevision>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub project: ProjectId,
    pub home_room: core_base::fingerprint::Id,
}

/// A revision of the seats: unsigned (a vault with no root), or signed by the signer's device.
// TRIAL[verbs-a-24]: a revision is signed under Project's own purpose and is no act of the log, so an `ActDraft` cannot carry it and the Gate's key (`CoreFacts::signer`) cannot sign it; in a rooted vault the signer's device signs and the input carries it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Revised {
    Unsigned(Revision),
    Signed(SignedRevision),
}

/// The input of `project.rename`: the project and the name to show for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameInput {
    pub project: ProjectId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSymbolInput {
    pub project: ProjectId,
    pub symbol: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetFaceInput {
    pub project: ProjectId,
    pub face: Option<core_project::Face>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetGoalSpecInput {
    pub project: ProjectId,
    pub spec: core_project::GoalSpecDraft,
    pub expected_revision: Option<u64>,
}

/// The input of a verb that takes nothing but its frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// The values Project's fold is handed: People's part, the Owners by Grant's answer, the root.
fn handed<'f>(facts: &CoreFacts<'f>) -> Handed<'f> {
    // The rooting and People's first admission, as the fold hands them: People's answer of whom a key proves needs both.
    Handed::from_grant(&facts.folded.people, &facts.folded.grant, facts.folded.rooted).with_rooting(facts.folded.rooting(), facts.folded.people.first_admission())
}

/// The revision as the move takes it: an unsigned one is the actor's; a signed one must name the actor.
fn signed_by_actor(revised: Revised, actor: PersonId) -> Result<SignedRevision, Refusal> {
    let signed = match revised {
        Revised::Unsigned(body) => SignedRevision::unsigned(body, actor),
        Revised::Signed(s) => s,
    };
    if signed.signer != actor {
        return Err(Refusal::new(words::SIGNER_NOT_ACTOR, "the revision names another signer than the one who acts"));
    }
    Ok(signed)
}

/// Whether the agent `proposer` was asked for this card, as far as the core holds it: the card is
/// shown to an Owner, and every parent it names has the proposer as its lead in force. An Owner's
/// signature gave it those seats. The card gives nothing: the Owner it is shown to confirms it.
// TRIAL[verbs-a-21]: "only the agent that was asked may propose" a person's card. No row and no
// act holds an ask, so it is read from the seats: an agent that does not lead every parent of the
// card is refused, and so is one whose card is for a person who is no Owner.
fn was_asked(view: &dyn View, a: &CardProposal, proposer: PersonId, facts: &CoreFacts<'_>) -> bool {
    let leads = |parent: &ProjectId| {
        core_project::read_seats(view, parent).is_some_and(|seats| seats.lead == Some(proposer))
    };
    let parents = &a.card.parents;
    handed(facts).owners.contains(&a.shown_to) && !parents.is_empty() && parents.iter().all(leads)
}

fn propose(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: CardProposal = args(&propose_decl(), cx, input)?;
    let (proposer, _) = person_of(cx, facts)?;
    let asked = was_asked(view, &a, proposer, facts);
    let people = &facts.folded.people;
    let (card, batch) =
        core_project::moves::propose(view, a.card, a.shown_to, proposer, asked, people, cx.at)?;
    Ok(answer(&card, batch))
}

fn dismiss(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let card: CardId = args(&dismiss_decl(), cx, input)?;
    let (by, _) = person_of(cx, facts)?;
    let batch = core_project::moves::dismiss(view, card, by, &facts.folded.people)?;
    Ok(answer(&card, batch))
}

fn room_at(view: &dyn View, place: &Place) -> Option<Id> {
    view.scan(&TABLE_ROOM, b"")
        .into_iter()
        .find_map(|(_, row)| {
            RoomRoster::from_bytes(&row.body)
                .ok()
                .filter(|r| r.place() == place)
                .map(|r| r.room())
        })
}

fn home_room_creation(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    person: PersonId,
    place: Place,
    at: core_rows::scope::Moment,
    expected_room: Id,
) -> Result<(Batch, Vec<ActDraft>), Refusal> {
    inside_act_place(cx, &place)?;
    let maker = Actor { who: person.0, kind: ActorKind::Human };
    let made = RoomRoster::make_at(place, RoomRoles::shipped(), &maker, at)?;
    if made.roster.room() != expected_room {
        return Err(Refusal::new(
            core_project::words::BIRTH_NOT_CARD,
            "the signed birth home room does not match Scope's room for this place",
        ));
    }
    let standing = room_at(view, &place);
    if let Some(other) = standing.filter(|room| *room != made.roster.room()) {
        return Err(Refusal::new(
            core_scope::words::PLACE_HAS_A_ROOM,
            format!("the place already holds room {}; a place holds one room", other.to_hex()),
        ));
    }
    if standing.is_some() {
        return Ok((Batch::new(), Vec::new()));
    }
    if facts.folded.rooted {
        let (kind, payload) = core_scope::acts::room_made(&made.roster, None);
        Ok((Batch::new(), vec![ActDraft { kind, payload }]))
    } else {
        let key = RowKey::by_id(TABLE_ROOM, made.roster.room());
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::new(key, KIND_ROOM_ROSTER, *made.roster.place(), made.roster.to_bytes()));
        Ok((batch, Vec::new()))
    }
}

/// Start: the card confirmed by the human it was shown to, as a holder of the power to start a
/// project at every parent (Project's own judgement, with the role table the Gate's Setting holds).
/// When the signed birth binds Scope's deterministic room id for the child place, the matching
/// Scope room-made act is emitted in the same commit.
fn start(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: StartInput = args(&start_decl(), cx, input)?;
    let (person, _) = person_of(cx, facts)?;
    let birth = match a.signed {
        Some(signed) => signed_by_actor(Revised::Signed(signed), person)?,
        None => {
            let card = core_project::moves::card(view, a.card)
                .ok_or_else(|| Refusal::new(core_project::words::CARD_MISSING, "no such card"))?;
            SignedRevision::unsigned(core_project::moves::birth_of(&card), person)
        }
    };
    let role_table = core_setting::value_in_force(view, &facts.tables.keys, &core_grant::KEY_ROLE_TABLE, &ReadAt::vault())
        .ok()
        .map(|f| f.value);
    let table = RoleTable::read_in_force(role_table.as_ref());
    let values = StartValues { grant: &facts.folded.grant, role_table: table.as_ref(), now: facts.times.authority };
    let confirmed = core_project::moves::confirm(view, a.card, &birth, &values, &handed(facts))?;
    let mut batch = confirmed.batch;
    let mut acts = Vec::new();
    if !batch.is_empty() {
        let card = core_project::moves::card(view, a.card)
            .ok_or_else(|| Refusal::new(core_project::words::CARD_MISSING, "no such card"))?;
        if confirmed.home_room == core_project::moves::scope_home_room_of(&card, person) {
            let (room_batch, room_acts) = home_room_creation(
                cx,
                view,
                facts,
                person,
                birth.body.place,
                card.at,
                confirmed.home_room,
            )?;
            batch = batch.and(room_batch);
            acts.extend(room_acts);
        }
    }
    Ok(CoreAnswer {
        acts,
        ..answer(&Started { project: confirmed.project, home_room: confirmed.home_room }, batch)
    })
}

/// The body of the next change, from the revision in force: the caller edits it, signs it on its
/// own device in a rooted vault, and sends it to `project.revise`. As the two reads below, it reads
/// within the caller's reach: a project beyond it is answered exactly as one that is not there.
fn draft_revision(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let project: ProjectId = args(&draft_revision_decl(), cx, input)?;
    Ok(read_answer(&core_project::moves::draft_change(&crate::core_body::within_reach(cx, view, facts, draft_revision_decl().power), project, cx.at)?))
}

fn revise(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let revised: Revised = args(&revise_decl(), cx, input)?;
    let (person, _) = person_of(cx, facts)?;
    let signed = signed_by_actor(revised, person)?;
    inside_act_place(cx, &signed.body.place)?;
    let batch = core_project::moves::revise(view, &signed, &handed(facts))?;
    let id: RevisionId = signed.id();
    Ok(answer(&id, batch))
}

fn editor(
    cx: &ActContext,
    view: &dyn View,
    project: ProjectId,
    facts: &CoreFacts<'_>,
) -> Result<PersonId, Refusal> {
    let (person, _) = person_of(cx, facts)?;
    if let Some(in_force) = core_project::read_in_force(view, project) {
        inside_act_place(cx, &in_force.place)?;
        if let Some((row, _)) = read_entity(view, &EntityId(project.0)) {
            inside_act_place(cx, &row.place)?;
        }
    }
    Ok(person)
}

fn rename(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: RenameInput = args(&shown_decl(RENAME, F_RENAME), cx, input)?;
    let person = editor(cx, view, a.project, facts)?;
    let batch = core_project::moves::rename(
        view,
        a.project,
        a.name,
        person,
        &handed(facts),
        cx.at,
    )?;
    Ok(answer(&a.project, batch))
}

fn symbol_max_bytes(
    view: &dyn View,
    project: ProjectId,
    facts: &CoreFacts<'_>,
) -> Result<usize, Refusal> {
    let at = ReadAt {
        chain: core_project::parent_chain(view, project)?,
        ..ReadAt::vault()
    };
    let key = &core_project::KEY_SYMBOL_MAX_BYTES;
    let bound = core_setting::value_in_force(view, &facts.tables.keys, key, &at)?;
    Ok(bound.value.as_int().unwrap_or(0).max(0) as usize)
}

fn set_symbol(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: SetSymbolInput = args(&shown_decl(SET_SYMBOL, F_SET_SYMBOL), cx, input)?;
    let person = editor(cx, view, a.project, facts)?;
    let batch = core_project::moves::set_symbol(
        view,
        a.project,
        a.symbol,
        person,
        &handed(facts),
        cx.at,
        || symbol_max_bytes(view, a.project, facts),
    )?;
    Ok(answer(&a.project, batch))
}

fn set_face(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    people::with_default_files(set_face_with_files, cx, view, input, facts)
}

pub fn set_face_with_files(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&people::FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: SetFaceInput = args(&shown_decl(SET_FACE, F_SET_FACE), cx, input)?;
    let person = editor(cx, view, a.project, facts)?;
    let batch = core_project::moves::set_face(
        view,
        a.project,
        a.face,
        person,
        &handed(facts),
        cx.at,
        |file, version| {
            people::face_file_pins(
                file_packs,
                probe_view,
                may_read_file,
                cx,
                facts,
                file,
                version,
            )
        },
    )?;
    Ok(answer(&a.project, batch))
}

fn set_goal_spec(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let decl = edit_decl(SET_GOAL_SPEC, F_SET_GOAL_SPEC, F_GOAL_SPEC_SEEN);
    let a: SetGoalSpecInput = args(&decl, cx, input)?;
    let person = editor(cx, view, a.project, facts)?;
    let (seen, batch) = core_project::moves::set_goal_spec(
        view,
        a.project,
        a.spec,
        a.expected_revision,
        person,
        &handed(facts),
        cx.at,
    )?;
    Ok(answer(&seen, batch))
}

fn read_goal_spec(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let decl = read(READ_GOAL_SPEC, F_PROJECT_ID, F_GOAL_SPEC_OPT);
    let project = args(&decl, cx, input)?;
    let reached = crate::core_body::within_reach(cx, view, facts, decl.power);
    Ok(read_answer(&core_project::read_goal_spec(&reached, project)))
}

fn set_status(
    decl: &VerbDecl,
    status: core_project::ProjectStatus,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let project: ProjectId = args(decl, cx, input)?;
    let (person, _) = person_of(cx, facts)?;
    if let Some(in_force) = core_project::read_in_force(view, project) {
        inside_act_place(cx, &in_force.place)?;
        if let Some((row, _)) = read_entity(view, &EntityId(project.0)) {
            inside_act_place(cx, &row.place)?;
        }
    }
    let batch = core_project::moves::set_status(
        view,
        project,
        status,
        person,
        &handed(facts),
        cx.at,
    )?;
    Ok(answer(&project, batch))
}

fn archive(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    set_status(
        &archive_decl(),
        core_project::ProjectStatus::Archived,
        cx,
        view,
        input,
        facts,
    )
}

fn restore(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    set_status(
        &restore_decl(),
        core_project::ProjectStatus::Active,
        cx,
        view,
        input,
        facts,
    )
}

fn read_seats(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let project: ProjectId = args(&read_seats_decl(), cx, input)?;
    Ok(read_answer(&core_project::read_seats(&crate::core_body::within_reach(cx, view, facts, read_seats_decl().power), &project)))
}

fn read_parent_chain(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let project: ProjectId = args(&read_parent_chain_decl(), cx, input)?;
    let reached = crate::core_body::within_reach(cx, view, facts, read_parent_chain_decl().power);
    let links = core_project::read::links(&reached);
    if !links.contains_key(&project) {
        return Err(Refusal::new(
            core_project::words::UNKNOWN_PROJECT,
            "a project on the chain has no link record",
        ));
    }
    // Walk only projects within the caller's reach: an ancestor above the caller's Grant
    // (such as the vault's root for a project member) is omitted rather than failing the
    // whole chain, and nothing outside `reached` is read (NI-1).
    let mut ancestors = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut pending = std::collections::VecDeque::from([(project, 0u32)]);
    while let Some((p, d)) = pending.pop_front() {
        if !seen.insert(p) {
            continue;
        }
        let Some(link) = links.get(&p) else {
            continue;
        };
        if link.parents.contains(&project) {
            return Err(Refusal::new(
                core_project::words::CYCLE,
                "the project is its own ancestor: a cycle serves no authority",
            ));
        }
        ancestors.push((d, link.place));
        for parent in &link.parents {
            if !seen.contains(parent) {
                pending.push_back((*parent, d + 1));
            }
        }
    }
    ancestors.sort();
    Ok(read_answer(&core_scope::ParentChain { ancestors }))
}

/// The direct children of a project: each project whose parents in force hold it, with its name,
/// goal, lead and home room. As the reads above, it reads within the caller's reach: a child beyond
/// it is left out, and a project beyond it, one that is not there and one with no child the caller
/// may read are answered with the same empty list. A deeper level is asked of the child.
fn read_children(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    people::with_default_files(read_children_with_files, cx, view, input, facts)
}

pub fn read_children_with_files(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&people::FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let project: ProjectId = args(&read_children_decl(), cx, input)?;
    let reached = crate::core_body::within_reach(cx, view, facts, read_children_decl().power);
    let see = |face| {
        people::face_seen(cx, view, probe_view, file_packs, may_read_file, facts, face)
    };
    Ok(read_answer(&core_project::read::children_with_face(
        &reached, project, &see,
    )))
}

/// One project by its id: its name, goal, lead, home room and status. Reads within the caller's
/// reach: a project beyond it answers `None`, the same word and the same bytes as one that is not
/// there, whether active or archived.
fn read_project(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    people::with_default_files(read_project_with_files, cx, view, input, facts)
}

pub fn read_project_with_files(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&people::FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let project: ProjectId = args(&read_project_decl(), cx, input)?;
    let reached = crate::core_body::within_reach(cx, view, facts, read_project_decl().power);
    let see = |face| {
        people::face_seen(cx, view, probe_view, file_packs, may_read_file, facts, face)
    };
    Ok(read_answer(&core_project::read::read_project_with_face(
        &reached, project, &see,
    )))
}

/// The standing lead of the vault's root project, for a caller who holds no `ProjectId`. As the
/// reads above, it reads within the caller's reach: a root beyond it answers `None`, the same word
/// and the same bytes as a root whose seats name no lead. Only the root's own seats answer: no
/// Owner, board member or member stands in for a lead not named, and no sub-project's lead does.
fn read_root_lead(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&read_root_lead_decl(), cx, input)?;
    let reached = crate::core_body::within_reach(cx, view, facts, read_root_lead_decl().power);
    let lead: Option<PersonId> = core_project::read::root_project(&reached)
        .and_then(|root| core_project::read_seats(&reached, &root))
        .and_then(|seats| seats.lead);
    Ok(read_answer(&lead))
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, id, output, registered, world};
    use super::*;
    use core_decls::grant::Holder;
    use core_grant::{HolderPerson, Reach};
    use core_people::PersonKind;
    use core_project::{GoalRecord, ProjectSeen, ProjectStatus, Seats, Slice};
    use core_rows::scope::Axis;
    use core_scope::ParentChain;

    impl Bench {
        pub(crate) fn with_project_root() -> (Self, Holder, ProjectId) {
            let (mut b, owner) = Self::new().with_owner();
            let lead = PersonId(owner.id);
            let (root, rows) = core_project::moves::first_commit(
                &b.view(),
                lead,
                PersonKind::Human,
                world(),
                b.now(),
            )
            .unwrap();
            b.apply(owner.id, rows).unwrap();
            (b, owner, root)
        }

        pub(crate) fn start_project(
            &mut self,
            owner: Holder,
            parent: ProjectId,
            name: &str,
            others: &[PersonId],
        ) -> ProjectId {
            let mut proposal = card(parent, PersonId(owner.id));
            proposal.card.name = name.into();
            proposal.card.members.extend_from_slice(others);
            let card = self.ask(&PROPOSE, owner, world(), &proposal);
            let input = StartInput { card, signed: None };
            self.ask::<Started>(&START, owner, world(), &input).project
        }
    }

    fn card(parent: ProjectId, lead: PersonId) -> CardProposal {
        CardProposal {
            shown_to: lead,
            card: NewCard {
                name: "garden".into(),
                goal: Some(GoalRecord {
                    goal: "grow beans".into(),
                    why: None,
                }),
                lead: Some(lead),
                board: vec![lead],
                members: vec![lead],
                parents: vec![parent],
                world: world().world,
                slice: Slice::whole(),
            },
        }
    }

    #[test]
    fn a_project_out_of_reach_is_answered_exactly_as_one_that_is_not_there() {
        let (mut b, owner, root) = Bench::with_project_root();
        let project = b.start_project(owner, root, "garden", &[]);
        let elsewhere = Place::whole_world(id("another world"));
        let missing = ProjectId(id("no such project"));
        let reader = b.person("reader", PersonKind::Human);
        for verb in [DRAFT_REVISION, READ_SEATS, READ_PARENT_CHAIN] {
            let mut ask =
                |who, place, project| b.call(&verb, who, place, &project).map(|a| a.output);
            let within = ask(owner, world(), project);
            let outside = ask(owner, elsewhere, project);
            assert!(outside.is_ok());
            assert_ne!(outside, ask(owner, elsewhere, missing), "{verb}");
            let hidden = ask(reader, elsewhere, project);
            assert_eq!(hidden, ask(reader, elsewhere, missing), "{verb}");
            assert!(within.is_ok());
            assert_ne!(within, hidden, "{verb}");
        }
        for status in [ProjectStatus::Active, ProjectStatus::Archived] {
            if status == ProjectStatus::Archived {
                b.call(&ARCHIVE, owner, world(), &project).unwrap();
            }
            let seen: Option<ProjectSeen> = b.ask(&READ, owner, world(), &project);
            assert_eq!(seen.unwrap().status, status);
            for (verb, asked) in [(READ, project), (READ_CHILDREN, root)] {
                let mut read = |p| b.call(&verb, reader, elsewhere, &p).map(|a| a.output);
                assert_eq!(read(asked), read(missing), "{verb} {status:?}");
            }
        }
    }

    #[test]
    fn a_grant_at_a_parent_project_reaches_a_read_by_id_of_a_sub_project() {
        for verb in [READ_SEATS, READ_PARENT_CHAIN] {
            let (mut b, owner, root) = Bench::with_project_root();
            let garden = b.start_project(owner, root, "garden", &[]);
            let beds = b.start_project(owner, garden, "beds", &[]);
            let at = |project: ProjectId| Place {
                project: Axis::One(project.0),
                ..world()
            };
            let elsewhere = Place::whole_world(id("another world"));
            let missing = ProjectId(id("no such project"));
            let reader = b.person("reader", PersonKind::Human);
            let mut read = |p| b.call(&verb, reader, elsewhere, &p).map(|a| a.output);
            assert_eq!(read(beds), read(missing));

            b.give(
                owner,
                reader,
                [registered(&verb).decl.power],
                Reach::At(at(garden)),
            );
            if verb == READ_SEATS {
                let seats: Option<Seats> = b.ask(&verb, reader, elsewhere, &beds);
                assert_eq!(seats.unwrap().lead, Some(PersonId(owner.id)));
            } else {
                let chain: ParentChain = b.ask(&verb, reader, at(beds), &beds);
                assert_eq!(chain.ancestors, vec![(0, at(beds)), (1, at(garden))]);
            }
        }
    }

    #[test]
    fn a_project_is_proposed_started_revised_and_read_with_no_root() {
        let (mut b, owner, root) = Bench::with_project_root();
        let bob = b.person("bob", PersonKind::Human).as_person().unwrap();
        let project = b.start_project(owner, root, "garden", &[]);
        let seats: Option<Seats> = b.ask(&READ_SEATS, owner, world(), &project);
        assert_eq!(seats.unwrap().lead, Some(PersonId(owner.id)));
        let mut next: Revision = b.ask(&DRAFT_REVISION, owner, world(), &project);
        next.seats.members.push(bob);
        next.seats = core_project::normalized(&next.seats);
        b.call(&REVISE, owner, next.place, &Revised::Unsigned(next))
            .unwrap();
        let seats: Option<Seats> = b.ask(&READ_SEATS, owner, world(), &project);
        assert!(seats.unwrap().members.contains(&bob));
        let chain: ParentChain = b.ask(&READ_PARENT_CHAIN, owner, world(), &project);
        assert_eq!(chain.ancestors.len(), 2);
    }

    #[test]
    fn a_revision_cannot_be_made_unsigned_in_a_rooted_vault_nor_for_another_signer() {
        let (mut b, owner, root) = Bench::with_project_root();
        let bob = b.person("bob", PersonKind::Human);
        let project = b.start_project(owner, root, "garden", &[]);
        let mut next: Revision = b.ask(&DRAFT_REVISION, owner, world(), &project);
        let place = next.place;
        let signed = SignedRevision::unsigned(next.clone(), PersonId(bob.id));
        let other = b
            .call(&REVISE, owner, place, &Revised::Signed(signed))
            .unwrap_err();
        assert_eq!(other.word, words::SIGNER_NOT_ACTOR);
        b.folded.rooted = true;
        next.goal = None;
        let refused = b
            .call(&REVISE, owner, place, &Revised::Unsigned(next))
            .unwrap_err();
        assert_eq!(refused.word, core_project::words::UNSIGNED_IN_ROOTED_VAULT);
    }

    #[test]
    fn an_agent_cannot_propose_a_card_for_someone_else_nor_confirm_one() {
        let (mut b, owner, root) = Bench::with_project_root();
        let agent = b.person("dreamer", PersonKind::Agent);
        let proposal = card(root, PersonId(owner.id));
        let denied = b.call(&PROPOSE, agent, world(), &proposal).unwrap_err();
        assert_eq!(denied.word, core_project::words::PROPOSER_NOT_ASKED);
        let card = b.ask(&PROPOSE, owner, world(), &proposal);
        let start = StartInput { card, signed: None };
        let refused = b.call(&START, agent, world(), &start).unwrap_err();
        assert_eq!(refused.word, core_project::words::NOT_SHOWN_TO);
        b.call(&DISMISS, owner, world(), &card).unwrap();
        let closed = b.call(&START, owner, world(), &start).unwrap_err();
        assert_eq!(closed.word, core_project::words::CARD_CLOSED);
    }

    // Keep the core_body::project test path even though the verbs live under part_a.
    mod core_body {
        mod project {
            use super::super::*;

            #[test]
            fn b10_goal_spec_verbs_enforce_reach_and_do_not_leak_across_places() {
                use core_project::{GoalAxisKind, GoalAxisSpec, GoalSpecDraft, GoalSpecSeen};
                let (mut b, ana, root) = Bench::with_project_root();
                let reader = b.person("reader", PersonKind::Human);
                let elsewhere = Place::whole_world(id("another world"));
                let input = SetGoalSpecInput {
                    project: root,
                    spec: GoalSpecDraft {
                        summary: "grow beans".into(),
                        why: None,
                        axes: vec![GoalAxisSpec {
                            name: "yield".into(),
                            kind: GoalAxisKind::Primary,
                            unit: None,
                            target: None,
                        }],
                        preferences: vec![],
                    },
                    expected_revision: Some(0),
                };
                let denied = b.call(&SET_GOAL_SPEC, ana, elsewhere, &input).unwrap_err();
                assert_eq!(denied.word, words::OUTSIDE_THE_PLACE);
                let set: GoalSpecSeen =
                    output(&b.call(&SET_GOAL_SPEC, ana, world(), &input).unwrap());
                let within: Option<GoalSpecSeen> =
                    output(&b.call(&READ_GOAL_SPEC, ana, world(), &root).unwrap());
                assert_eq!(within, Some(set));

                let missing = ProjectId(id("no such project"));
                let hidden = b.call(&READ_GOAL_SPEC, reader, elsewhere, &root).unwrap();
                let absent = b
                    .call(&READ_GOAL_SPEC, reader, elsewhere, &missing)
                    .unwrap();
                assert_eq!(hidden.output, absent.output);
                assert_eq!(output::<Option<GoalSpecSeen>>(&hidden), None);
            }
        }
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<CardProposal>(F_CARD_PROPOSAL);
    w.form::<CardId>(F_CARD_ID);
    w.form::<StartInput>(F_START);
    w.form::<Started>(F_STARTED);
    w.form::<ProjectId>(F_PROJECT_ID);
    w.form::<Revision>(F_REVISION);
    w.form::<Revised>(F_REVISED);
    w.form::<RevisionId>(F_REVISION_ID);
    w.form::<RenameInput>(F_RENAME);
    w.form::<SetSymbolInput>(F_SET_SYMBOL);
    w.form::<SetFaceInput>(F_SET_FACE);
    w.form::<SetGoalSpecInput>(F_SET_GOAL_SPEC);
    w.form::<core_project::GoalSpecSeen>(F_GOAL_SPEC_SEEN);
    w.form::<Option<core_project::GoalSpecSeen>>(F_GOAL_SPEC_OPT);
    // A project beyond the caller's reach reads as none (`core_project::read_seats`).
    w.form::<Option<core_project::Seats>>(F_SEATS);
    w.form::<core_scope::ParentChain>(F_PARENT_CHAIN);
    w.form::<Vec<core_project::read::Child>>(F_CHILDREN);
    // A project beyond the caller's reach reads as none (`core_project::read_project`).
    w.form::<Option<core_project::read::ProjectSeen>>(F_PROJECT_SEEN);
    w.form::<Nothing>(F_NOTHING);
    // The root's standing lead; none when it names no lead or is beyond the caller's reach.
    w.form::<Option<PersonId>>(F_ROOT_LEAD);
}

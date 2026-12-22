//! The person: an entity of Memory of the declared kind `people.person` (step 2, 5.1 row 8),
//! and the life of a person in or out (step 3, 1.6).
//!
//! The row holds only what People needs to know who someone is in the vault: the kind (human or
//! agent), the standing, the name shown and whether this is the first person. It also carries
//! the person's optional face number, which has no bearing on standing. In a rooted vault the
//! standing follows People's signed acts (VA-10); with no root the row is the record itself
//! (VA-12). Profiles and diaries are a pack's, in rows of their own (DESIGN.md 3.2).

use crate::acts::{ActDraft, KIND_PERSON_ADMITTED, KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, LetBackIn, PutOut, PutOutHow};
use crate::{PeoplePart, PersonId, PersonKind, Standing, words};
use core_base::fingerprint::Id;
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_base::register::{Life, Name, Refusal, Row as LifeRow};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, KindDecl, OverLive, RowKey, Shape, View};

pub mod names;
pub use names::{
    NameMatch, RENAME, RenameArgs, aliases_of, find_in_pairs, find_in_view, read_aliases, rename,
};

/// The declared kind of a person's entity row.
pub const KIND_PERSON: Name = Name::new("people.person");
/// A person sets or clears their own face number.
pub const SET_OWN_FACE: Name = Name::new("people.set_own_face");

const FIELD_KIND: &str = "kind";
const FIELD_STANDING: &str = "standing";
const FIELD_FIRST: &str = "first";
const FIELD_FACE: &str = "face";
/// With no root: the key an invitee's accept bound, in its stored form as hex.
const FIELD_KEY: &str = "key";
/// With no root: the account an invitee's accept bound, the machine's id and the account's opaque name.
const FIELD_ACCOUNT_MACHINE: &str = "account_machine";
const FIELD_ACCOUNT_SUBJECT: &str = "account_subject";

/// The declaration of the person's kind. It travels: the roster is the vault's. A restore never
/// rolls back who may do what, so the live rows stand over an image's (VA-8).
pub(crate) fn kind_decl() -> KindDecl {
    let mut k = KindDecl::new(KIND_PERSON, TABLE_ENTITY, Shape::Entity { document: None });
    k.over_live = OverLive::Live;
    k
}

/// The states of a person in step 3's table 1.6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonState {
    /// No record; or an invitation that closed without an accept.
    Outside,
    /// An invitation waits.
    Invited,
    In,
    /// Left or removed. The record stays (PE-2).
    Out,
}

/// The moves of step 3's table 1.6 that change a person's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonMove {
    Invite,
    Accept,
    Decline,
    Withdraw,
    RunOut,
    /// A change of Grants (1.8). People writes nothing for it.
    ChangeRole,
    Leave,
    Remove,
    /// The first person, written by the first commit (step 3 1.4, first row; step 2 4.5).
    FirstCommit,
    /// An Owner lets a person who left or was put out back in, as the same identity.
    LetBackIn,
}

/// Step 3, 1.6: an invitation and a person in or out, row by row in the table's order. The last
/// row is not in 1.6. TRIAL[people-4]: the first person comes in by the first commit (1.4).
/// The last row is the owner's ruling on removal: an Owner lets a person who is out back in, as
/// the same record (TRIAL[people-5] closed; ARCH-0043 keeps what they wrote as theirs).
pub static PERSON_LIFE: Life<PersonState, PersonMove> = Life {
    of: "People, step 3 1.6 (an invitation; a person in or out)",
    rows: &[
        LifeRow { from: PersonState::Outside, by: PersonMove::Invite, to: PersonState::Invited, keeps: &["PE-1", "PE-5"] },
        LifeRow { from: PersonState::Invited, by: PersonMove::Accept, to: PersonState::In, keeps: &["PE-1", "PE-4", "PE-5"] },
        LifeRow { from: PersonState::Invited, by: PersonMove::Decline, to: PersonState::Outside, keeps: &["PE-4"] },
        LifeRow { from: PersonState::Invited, by: PersonMove::Withdraw, to: PersonState::Outside, keeps: &["PE-4"] },
        LifeRow { from: PersonState::Invited, by: PersonMove::RunOut, to: PersonState::Outside, keeps: &["PE-4"] },
        LifeRow { from: PersonState::In, by: PersonMove::ChangeRole, to: PersonState::In, keeps: &[] },
        LifeRow { from: PersonState::In, by: PersonMove::Leave, to: PersonState::Out, keeps: &["PE-2"] },
        LifeRow { from: PersonState::In, by: PersonMove::Remove, to: PersonState::Out, keeps: &["PE-2"] },
        LifeRow { from: PersonState::Outside, by: PersonMove::FirstCommit, to: PersonState::In, keeps: &["PE-1"] },
        LifeRow { from: PersonState::Out, by: PersonMove::LetBackIn, to: PersonState::In, keeps: &["PE-1", "PE-2"] },
    ],
};

/// The state of a person as the folded part has it (`Invited` lives on the invitation's row).
pub fn state_in(part: &PeoplePart, person: &PersonId) -> PersonState {
    match part.standing(person) {
        None => PersonState::Outside,
        Some(Standing::In) => PersonState::In,
        Some(Standing::Out) => PersonState::Out,
    }
}

/// A person's row, as read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRow {
    pub person: PersonId,
    pub kind: PersonKind,
    pub standing: Standing,
    pub label: String,
    pub first: bool,
    pub face: Option<u32>,
}

impl PersonRow {
    fn body(&self) -> EntityBody {
        let kind = match self.kind {
            PersonKind::Human => "human",
            PersonKind::Agent => "agent",
        };
        let standing = match self.standing {
            Standing::In => "in",
            Standing::Out => "out",
        };
        let body = EntityBody::new(KIND_PERSON, self.label.clone()).with(FIELD_KIND, kind).with(FIELD_STANDING, standing);
        let body = if self.first { body.with(FIELD_FIRST, "yes") } else { body };
        match self.face {
            Some(n) => body.with(FIELD_FACE, n.to_string()),
            None => body,
        }
    }

    fn from_body(person: PersonId, body: &EntityBody) -> Option<PersonRow> {
        if body.kind != KIND_PERSON {
            return None;
        }
        let kind = match body.fields.get(FIELD_KIND)?.as_str() {
            "human" => PersonKind::Human,
            "agent" => PersonKind::Agent,
            _ => return None,
        };
        let standing = match body.fields.get(FIELD_STANDING)?.as_str() {
            "in" => Standing::In,
            "out" => Standing::Out,
            _ => return None,
        };
        let first = body.fields.get(FIELD_FIRST).is_some_and(|v| v == "yes");
        let face = body.fields.get(FIELD_FACE).and_then(|v| v.parse::<u32>().ok());
        Some(PersonRow { person, kind, standing, label: body.label.clone(), first, face })
    }
}

fn entity_of(person: &PersonId) -> EntityId {
    EntityId(person.0)
}

fn row_key(person: &PersonId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, person.0)
}

/// The draft of a person's row.
pub fn person_draft(row: &PersonRow, place: Place) -> core_rows::store::Draft {
    entity_draft(entity_of(&row.person), place, &row.body())
}

/// The draft of a person's row that also keeps the proof their accept bound: only in a vault with
/// no root, where the rows of the one machine are the roster ([`part_from_rows`]).
pub(crate) fn person_draft_bound(row: &PersonRow, bound: &crate::invitee::RowBinding, place: Place) -> core_rows::store::Draft {
    use crate::invitee::RowBinding;
    let body = match bound {
        RowBinding::Key(key) => row.body().with(FIELD_KEY, core_base::hex::encode(&key.to_stored())),
        RowBinding::Account { machine, subject } => row.body().with(FIELD_ACCOUNT_MACHINE, machine.to_hex()).with(FIELD_ACCOUNT_SUBJECT, subject.to_hex()),
    };
    entity_draft(entity_of(&row.person), place, &body)
}

/// Reads a person's row.
pub fn read_person(view: &dyn View, person: &PersonId) -> Option<PersonRow> {
    let (_, body) = read_entity(view, &entity_of(person))?;
    PersonRow::from_body(*person, &body)
}

/// Reads a person's row together with their distinct former spellings from the stored entity.
pub fn read_person_with_aliases(
    view: &dyn View,
    person: &PersonId,
) -> Option<(PersonRow, Vec<String>)> {
    let (_, body) = read_entity(view, &entity_of(person))?;
    let row = PersonRow::from_body(*person, &body)?;
    Some((row, names::aliases_of(&body)))
}

/// Update a person's stored entity row in place over its read version and stored place,
/// preserving every unrelated field (face, former-name aliases, and unrooted proof bindings).
pub(crate) fn update_person_body(
    view: &dyn View,
    person: PersonId,
    mutate: impl FnOnce(&mut EntityBody) -> Result<(), Refusal>,
) -> Result<Batch, Refusal> {
    let key = row_key(&person);
    let (found, mut body) = read_entity(view, &entity_of(&person))
        .filter(|(_, body)| PersonRow::from_body(person, body).is_some())
        .ok_or_else(|| {
            Refusal::new(
                words::ROW_MISSING,
                "the person's row is missing or does not read",
            )
        })?;
    mutate(&mut body)?;
    Ok(Batch::new()
        .expect(key, Expected::Version(found.version()))
        .put(entity_draft(entity_of(&person), found.place, &body)))
}

/// Change just the face at the row's stored place. Keep the original body, including any
/// proof binding in a vault with no root, rather than rebuilding it from `PersonRow`.
pub fn set_face(
    view: &dyn View,
    part: &PeoplePart,
    person: PersonId,
    face: Option<u32>,
    _place: Place,
) -> Result<Batch, Refusal> {
    if !part.is_in(&person) {
        return Err(Refusal::new(
            words::PERSON_NOT_IN,
            "only a person who is in may set their own face",
        ));
    }
    update_person_body(view, person, |body| {
        if let Some(n) = face {
            body.fields.insert(FIELD_FACE.to_string(), n.to_string());
        } else {
            body.fields.remove(FIELD_FACE);
        }
        Ok(())
    })
}

/// The first commit's share of People, the same in all three starts (step 2, 4.5): the first
/// person, written as a row and signed by nobody.
// OPEN[C-06]: a shared vault made with no Owner named: whether its maker is the Owner is Grant's row of this commit; the person is written either way.
pub fn first_person(person: PersonId, kind: PersonKind, label: &str, place: Place) -> Batch {
    PERSON_LIFE.go(PersonState::Outside, PersonMove::FirstCommit, PersonState::In).expect("the table has the first commit's row");
    let row = PersonRow { person, kind, standing: Standing::In, label: label.to_string(), first: true, face: None };
    Batch::new().expect(row_key(&person), Expected::Absent).put(person_draft(&row, place))
}

/// People's part made from the rows of this one machine, for a vault with no root (step 2, 4.5
/// start C; VA-12). One machine is not one person (card T23): the proof an invitee's accept bound
/// there, a key or an account, is read from the person's row, and proves that person on this
/// machine. No signed act stands behind it; the rooting signs what it finds.
pub fn part_from_rows(view: &dyn View) -> PeoplePart {
    let mut part = PeoplePart::default();
    for (key, row) in view.scan(&TABLE_ENTITY, b"") {
        if row.kind != KIND_PERSON {
            continue;
        }
        let (Some(id), Some(body)) = (Id::from_stored(&key), row.read::<EntityBody>()) else { continue };
        let Some(p) = PersonRow::from_body(PersonId(id), &body) else { continue };
        part.admit(p.person, p.kind);
        if p.standing == Standing::Out {
            part.put_out(&p.person);
        }
        if p.first {
            // The first person is proved as this host proves its one owner: no row binds a proof to them.
            part.first = Some(p.person);
            continue;
        }
        let read = |field: &str| body.fields.get(field).and_then(|text| core_base::hex::decode::<33>(text));
        // One key speaks for one person: of two rows that name a key, the first in id order keeps it.
        if let Some(key) = read(FIELD_KEY).and_then(|stored| core_secret::PublicKey::from_stored(&stored)) {
            part.keys.entry(key).or_insert(p.person);
        }
        if let (Some(machine), Some(subject)) = (read(FIELD_ACCOUNT_MACHINE).and_then(|b| Id::from_stored(&b)), read(FIELD_ACCOUNT_SUBJECT).and_then(|b| Id::from_stored(&b))) {
            part.accounts.insert(p.person, crate::AccountBound { machine, subject, by: None });
        }
    }
    part
}

/// What an erasure of a person must reach, as a value: the Gate writes all of it in the commit of
/// the erasure. People's own rows that hold what the person is called (`rows`, to delete); the
/// person, whose lines Scope's rosters erase in that commit (`RoomRoster::erase`,
/// `PrivateThread::erase`); and every key the roster ever held for them, by which Secret finds
/// the wraps made for them. The log keeps its acts: they name ids and keys, never free text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonErasure {
    pub person: PersonId,
    pub rows: Vec<RowKey>,
    pub keys: Vec<core_secret::PublicKey>,
}

/// The reach of an erasure of `person`, read from this machine's rows and People's part.
pub fn erasure_reach(view: &dyn View, part: &PeoplePart, person: &PersonId) -> PersonErasure {
    use crate::invitation::{Invitation, TABLE_INVITATION};
    let invitations = view.scan(&TABLE_INVITATION, b"").into_iter().filter_map(|(key, row)| {
        let named = row.read_in_form::<Invitation>().is_ok_and(|i| i.person == *person);
        Id::from_stored(&key).filter(|_| named).map(|id| RowKey::by_id(TABLE_INVITATION, id))
    });
    let rows = std::iter::once(row_key(person)).chain(invitations).collect();
    let keys = part.roster.iter().filter(|(_, r)| r.person == *person).map(|(k, _)| *k).collect();
    PersonErasure { person: *person, rows, keys }
}

/// What a move of a person's standing gives: the person's row rewritten with the new standing,
/// and in a rooted vault the act to sign. The Gate picks the signer: for a leave the person's own
/// key (or our host for their sign-in), for a removal the remover's, for a let-back-in an Owner's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingMove {
    pub batch: Batch,
    pub act: Option<ActDraft>,
}

/// Leave, or remove (step 3, 1.6). Their Grants end (Grant's, in the same commit); the person's
/// record and what they wrote stay (PE-2). Whether the person is the last Owner is Grant's
/// question: the Gate asks it before, and the fold refuses on Grant's answer (GR-5).
pub fn put_out(view: &dyn View, part: &PeoplePart, person: PersonId, how: PutOutHow, place: Place, rooted: bool) -> Result<StandingMove, Refusal> {
    let by = match how {
        PutOutHow::Leave => PersonMove::Leave,
        PutOutHow::Remove => PersonMove::Remove,
    };
    PERSON_LIFE.go(state_in(part, &person), by, PersonState::Out)?;
    let batch = standing_rewritten(view, &person, Standing::Out, place)?;
    let act = rooted.then(|| ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how }));
    Ok(StandingMove { batch, act })
}

/// An Owner lets a person who left or was put out back in: the same record, its standing "in"
/// again; what they wrote stayed theirs all along (PE-2). In a rooted vault the act is signed by
/// an Owner's owner key, and People's fold refuses any other signer. Only the person's standing
/// moves: their role is Grant's act in the same commit, and the Grants that ended when they went
/// out stay ended. A person who is in, or was never in the vault, is refused, so a second
/// let-back-in changes nothing.
pub fn let_back_in(view: &dyn View, part: &PeoplePart, person: PersonId, place: Place, rooted: bool) -> Result<StandingMove, Refusal> {
    match state_in(part, &person) {
        PersonState::In => return Err(Refusal::new(words::ALREADY_ON_ROSTER, "the person is already in")),
        PersonState::Outside | PersonState::Invited => return Err(Refusal::new(words::PERSON_UNKNOWN, "only a person who was in the vault is let back in")),
        PersonState::Out => PERSON_LIFE.go(PersonState::Out, PersonMove::LetBackIn, PersonState::In)?,
    };
    let batch = standing_rewritten(view, &person, Standing::In, place)?;
    let act = rooted.then(|| ActDraft::of(KIND_PERSON_LET_BACK_IN, &LetBackIn { person }));
    Ok(StandingMove { batch, act })
}

/// The person's row on this machine, rewritten with `standing`, over the version read.
/// Preserves unrelated fields (face, aliases, and unrooted proof bindings) in place.
fn standing_rewritten(
    view: &dyn View,
    person: &PersonId,
    standing: Standing,
    _place: Place,
) -> Result<Batch, Refusal> {
    let value = match standing {
        Standing::In => "in",
        Standing::Out => "out",
    };
    update_person_body(view, *person, |body| {
        body.fields
            .insert(FIELD_STANDING.to_string(), value.to_string());
        Ok(())
    })
}

/// The rows the rooting commit turns into acts (step 2, 4.5: "the rooting install signs one
/// batch act for the rows it holds"): one admission per person on the roster, the first one
/// marked. Signed by the root in the rooting commit.
pub fn rooting_admissions(part: &PeoplePart) -> Vec<ActDraft> {
    part.persons
        .iter()
        .filter(|(_, (_, s))| *s == Standing::In)
        .map(|(p, (k, _))| {
            let a = crate::acts::Admitted { person: *p, kind: *k, invitation: None, rooting: true, first: part.first == Some(*p) };
            ActDraft::of(KIND_PERSON_ADMITTED, &a)
        })
        .collect()
}

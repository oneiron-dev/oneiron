//! The person: an entity of Memory of the declared kind `people.person` (step 2, 5.1 row 8),
//! and the life of a person in or out (step 3, 1.6).
//!
//! The row holds only what People needs to know who someone is in the vault: the kind (human or
//! agent), the standing, the name shown and whether this is the first person. It also carries
//! the person's optional face (a number or a picture file), which has no bearing on standing.
//! In a rooted vault the
//! standing follows People's signed acts (VA-10); with no root the row is the record itself
//! (VA-12). Profiles and diaries are a pack's, in rows of their own (DESIGN.md 3.2).

use crate::acts::{ActDraft, KIND_PERSON_ADMITTED, KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, LetBackIn, PutOut, PutOutHow};
use crate::{PeoplePart, PersonId, PersonKind, Standing, words};
use core_base::fingerprint::Id;
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_base::register::{Life, Name, Refusal, Row as LifeRow};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, KindDecl, OverLive, RowKey, Shape, View};
use serde::{Deserialize, Serialize};

pub mod names;
pub use names::{
    EDIT_ALIASES, EditAliasesArgs, NameMatch, RENAME, RenameArgs, aliases_of, edit_aliases,
    find_in_pairs, find_in_view, read_aliases, rename,
};

/// The declared kind of a person's entity row.
pub const KIND_PERSON: Name = Name::new("people.person");
/// Sets or clears a person's face (self, the person behind an agent, or a proved Owner directly).
pub const SET_OWN_FACE: Name = Name::new("people.set_own_face");

/// A person's face, as kept on their row and handed to `people.set_own_face`: either a number of
/// the app's own set or one version of an uploaded picture file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Number(u32),
    File { file: Id, version: u64 },
}

const FACE_SAYS: &str = "any of two values: a face number (non-negative whole number) \
    or a picture file {\"file\": <file id>, \"version\": <version>}";

#[derive(Serialize, Deserialize)]
enum FaceBytes {
    Number(u32),
    File { file: Id, version: u64 },
}

#[derive(Serialize)]
struct FaceFileOut {
    file: Id,
    version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaceFileIn {
    version: u64,
    file: Id,
}

impl Serialize for Face {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match (*self, serializer.is_human_readable()) {
            (Face::Number(n), true) => serializer.serialize_u32(n),
            (Face::File { file, version }, true) => {
                FaceFileOut { file, version }.serialize(serializer)
            }
            (Face::Number(n), false) => FaceBytes::Number(n).serialize(serializer),
            (Face::File { file, version }, false) => {
                FaceBytes::File { file, version }.serialize(serializer)
            }
        }
    }
}

impl<'de> Deserialize<'de> for Face {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !deserializer.is_human_readable() {
            return Ok(match FaceBytes::deserialize(deserializer)? {
                FaceBytes::Number(n) => Face::Number(n),
                FaceBytes::File { file, version } => Face::File { file, version },
            });
        }
        struct Either;
        impl<'de> serde::de::Visitor<'de> for Either {
            type Value = Face;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(FACE_SAYS)
            }
            fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Face, E> {
                u32::try_from(n)
                    .map(Face::Number)
                    .map_err(|_| E::invalid_value(serde::de::Unexpected::Unsigned(n), &self))
            }
            fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<Face, E> {
                u32::try_from(n)
                    .map(Face::Number)
                    .map_err(|_| E::invalid_value(serde::de::Unexpected::Signed(n), &self))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Face, A::Error> {
                FaceFileIn::deserialize(serde::de::value::MapAccessDeserializer::new(map))
                    .map(|f| Face::File { file: f.file, version: f.version })
            }
        }
        deserializer.deserialize_any(Either)
    }
}

impl Face {
    pub(crate) fn to_field(self) -> String {
        match self {
            Face::Number(n) => n.to_string(),
            Face::File { file, version } => format!("file:{}:{version}", file.to_hex()),
        }
    }

    pub(crate) fn from_field(value: &str) -> Option<Face> {
        if let Some(rest) = value.strip_prefix("file:") {
            let (hex, ver) = rest.split_once(':')?;
            let stored = core_base::hex::decode::<33>(hex)?;
            let file = Id::from_stored(&stored)?;
            let version = ver
                .parse::<u64>()
                .ok()
                .filter(|&v| v >= 1 && v.to_string() == ver)?;
            return Some(Face::File { file, version });
        }
        value.parse::<u32>().ok().map(Face::Number)
    }
}

/// `people.set_own_face`: set or clear a person's face (`person` omitted or `None`: the caller).
///
/// In human-readable text: `{"face": N}`, `{"face": {"file": "<id>", "version": V}}`, or
/// `{"face": null}`, with optional `"person": "<person id>"`.
/// In postcard bytes: when `person` is `None` and `face` is `None` or `Some(Face::Number(_))`,
/// encodes identically to the landed `{ face: Option<u32> }` form (`0x00` or `0x01 <u32>`);
/// any call naming `person` or a picture file uses tag `0x02` followed by `(person, face)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetFaceArgs {
    pub person: Option<PersonId>,
    pub face: Option<Face>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename = "SetOwnFaceArgs")]
struct SetFaceText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    person: Option<PersonId>,
    #[serde(default)]
    face: Option<Face>,
}

#[derive(Serialize, Deserialize)]
enum SetFaceBytes {
    ClearOwn,
    SetOwnNumber(u32),
    Extended {
        person: Option<PersonId>,
        face: Option<Face>,
    },
}

impl Serialize for SetFaceArgs {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            return SetFaceText { person: self.person, face: self.face }.serialize(serializer);
        }
        match *self {
            SetFaceArgs { person: None, face: None } => {
                SetFaceBytes::ClearOwn.serialize(serializer)
            }
            SetFaceArgs { person: None, face: Some(Face::Number(n)) } => {
                SetFaceBytes::SetOwnNumber(n).serialize(serializer)
            }
            SetFaceArgs { person, face } => {
                SetFaceBytes::Extended { person, face }.serialize(serializer)
            }
        }
    }
}

impl<'de> Deserialize<'de> for SetFaceArgs {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if deserializer.is_human_readable() {
            let text = SetFaceText::deserialize(deserializer)?;
            return Ok(SetFaceArgs { person: text.person, face: text.face });
        }
        match SetFaceBytes::deserialize(deserializer)? {
            SetFaceBytes::ClearOwn => Ok(SetFaceArgs { person: None, face: None }),
            SetFaceBytes::SetOwnNumber(n) => {
                Ok(SetFaceArgs { person: None, face: Some(Face::Number(n)) })
            }
            SetFaceBytes::Extended { person, face } => {
                if person.is_none() && !matches!(face, Some(Face::File { .. })) {
                    return Err(serde::de::Error::custom("non-canonical face arguments"));
                }
                Ok(SetFaceArgs { person, face })
            }
        }
    }
}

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

/// A person's row, as read back. `face` keeps the numeric face when one is stored; use
/// [`read_face`] or [`read_person_with_face_and_aliases`] to read either a number or picture face.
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

/// Reads a person's stored face (number or picture file).
pub fn read_face(view: &dyn View, person: &PersonId) -> Option<Face> {
    let (_, body) = read_entity(view, &entity_of(person))?;
    PersonRow::from_body(*person, &body)?;
    body.fields.get(FIELD_FACE).and_then(|v| Face::from_field(v))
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

/// Reads a person's row, stored face (number or picture file), and distinct former spellings.
pub fn read_person_with_face_and_aliases(
    view: &dyn View,
    person: &PersonId,
) -> Option<(PersonRow, Option<Face>, Vec<String>)> {
    let (_, body) = read_entity(view, &entity_of(person))?;
    let row = PersonRow::from_body(*person, &body)?;
    let face = body.fields.get(FIELD_FACE).and_then(|v| Face::from_field(v));
    Some((row, face, names::aliases_of(&body)))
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

/// Rewrites only the standing field on a person's entity row when it differs from `standing`,
/// keeping every other stored field (picture face, aliases, proof bindings) intact.
pub fn set_standing_batch(view: &dyn View, person: PersonId, standing: Standing) -> Option<Batch> {
    let (found, mut body) = read_entity(view, &entity_of(&person))?;
    let row = PersonRow::from_body(person, &body)?;
    if row.standing == standing {
        return None;
    }
    let word = match standing {
        Standing::In => "in",
        Standing::Out => "out",
    };
    body.fields.insert(FIELD_STANDING.to_string(), word.to_string());
    Some(
        Batch::new()
            .expect(row_key(&person), Expected::Version(found.version()))
            .put(entity_draft(entity_of(&person), found.place, &body)),
    )
}

/// Change just the numeric face at the row's stored place. Keep the original body, including any
/// proof binding in a vault with no root, rather than rebuilding it from `PersonRow`.
pub fn set_face(
    view: &dyn View,
    part: &PeoplePart,
    person: PersonId,
    face: Option<u32>,
    place: Place,
) -> Result<Batch, Refusal> {
    set_person_face(view, part, person, face.map(Face::Number), place)
}

/// Change just the face (number or picture file) at the row's stored place, keeping every other
/// field on the stored entity body intact.
pub fn set_person_face(
    view: &dyn View,
    part: &PeoplePart,
    person: PersonId,
    face: Option<Face>,
    _place: Place,
) -> Result<Batch, Refusal> {
    if !part.is_in(&person) {
        return Err(Refusal::new(
            words::PERSON_NOT_IN,
            "only a person who is in may have their face set",
        ));
    }
    if matches!(face, Some(Face::File { version: 0, .. })) {
        return Err(Refusal::new(
            words::BAD_PAYLOAD,
            "a face file version must be at least 1",
        ));
    }
    update_person_body(view, person, |body| {
        if let Some(face) = face {
            body.fields.insert(FIELD_FACE.to_string(), face.to_field());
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Stamp};
    use core_store::Store;

    fn place() -> Place {
        Place::whole_world(Id::of(Purpose::new("test.people.face"), &[b"world"]))
    }

    fn apply(handle: &mut core_store::WriteHandle, batch: Batch, at: u64) {
        let stamp = Stamp {
            who: Id::of(Purpose::new("test.people.face"), &[b"writer"]),
            when: Moment(at),
            basis: Id::of(Purpose::new("test.people.face"), &[&at.to_le_bytes()]),
            machine: Id::of(Purpose::new("test.people.face"), &[b"machine"]),
        };
        handle
            .apply(Change::from_batch(batch, &stamp))
            .expect("batch applies");
    }

    #[test]
    fn face_field_reads_legacy_number_and_roundtrips_picture_file() {
        let (store, mut handle) = Store::open_in_memory();
        let person = PersonId::of(&[b"mika"]);
        let file = Id::of(Purpose::new("test.people.face"), &[b"avatar.png"]);

        // A row written before this change holds plain decimal digits in `fields["face"]`.
        let legacy_body = EntityBody::new(KIND_PERSON, "Mika")
            .with(FIELD_KIND, "human")
            .with(FIELD_STANDING, "in")
            .with(FIELD_FIRST, "yes")
            .with(FIELD_FACE, "42");
        apply(
            &mut handle,
            Batch::new().put(entity_draft(entity_of(&person), place(), &legacy_body)),
            1,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &person).unwrap().face, Some(42));
        assert_eq!(read_face(&snap, &person), Some(Face::Number(42)));

        // Switching to a picture file keeps the stored value non-numeric (so older builds still
        // decode the person row with no face) and reads back as `Face::File`.
        let part = part_from_rows(&snap);
        let picture = Face::File { file, version: 3 };
        assert!(picture.to_field().parse::<u32>().is_err());
        apply(
            &mut handle,
            set_person_face(&snap, &part, person, Some(picture), place()).unwrap(),
            2,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &person).unwrap().face, None);
        assert_eq!(read_face(&snap, &person), Some(picture));

        // Standing updates preserve the stored picture face in place.
        apply(
            &mut handle,
            set_standing_batch(&snap, person, Standing::Out).unwrap(),
            3,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &person).unwrap().standing, Standing::Out);
        assert_eq!(read_face(&snap, &person), Some(picture));
        apply(
            &mut handle,
            set_standing_batch(&snap, person, Standing::In).unwrap(),
            4,
        );
        let snap = store.snapshot();
        assert_eq!(read_face(&snap, &person), Some(picture));

        // Version 0 is refused and clearing removes the field.
        let bad = set_person_face(
            &snap,
            &part,
            person,
            Some(Face::File { file, version: 0 }),
            place(),
        );
        assert_eq!(bad.unwrap_err().word, words::BAD_PAYLOAD);

        apply(
            &mut handle,
            set_person_face(&snap, &part, person, None, place()).unwrap(),
            5,
        );
        let snap = store.snapshot();
        assert_eq!(read_face(&snap, &person), None);

        // Malformed face text leaves the person row readable with no face.
        let malformed = EntityBody::new(KIND_PERSON, "Mika")
            .with(FIELD_KIND, "human")
            .with(FIELD_STANDING, "in")
            .with(FIELD_FACE, "file:not-hex:1");
        assert_eq!(
            PersonRow::from_body(person, &malformed).unwrap().face,
            None
        );
        assert_eq!(Face::from_field("file:not-hex:1"), None);
    }

    #[test]
    fn set_face_args_postcard_matches_legacy_and_rejects_non_canonical() {
        #[derive(Serialize)]
        struct Legacy {
            face: Option<u32>,
        }
        let person = PersonId::of(&[b"pip"]);
        let file = Id::of(Purpose::new("test.people.face"), &[b"pip.png"]);

        for face in [None, Some(0), Some(7), Some(42), Some(u32::MAX)] {
            let legacy = postcard::to_allocvec(&Legacy { face }).unwrap();
            let args = SetFaceArgs {
                person: None,
                face: face.map(Face::Number),
            };
            let wire = postcard::to_allocvec(&args).unwrap();
            assert_eq!(wire, legacy);
            assert_eq!(postcard::from_bytes::<SetFaceArgs>(&legacy).unwrap(), args);
        }

        for extended in [
            SetFaceArgs {
                person: None,
                face: Some(Face::File { file, version: 1 }),
            },
            SetFaceArgs {
                person: Some(person),
                face: None,
            },
            SetFaceArgs {
                person: Some(person),
                face: Some(Face::Number(11)),
            },
            SetFaceArgs {
                person: Some(person),
                face: Some(Face::File { file, version: 2 }),
            },
        ] {
            let wire = postcard::to_allocvec(&extended).unwrap();
            assert_eq!(postcard::from_bytes::<SetFaceArgs>(&wire).unwrap(), extended);
        }

        for non_canonical in [
            SetFaceBytes::Extended {
                person: None,
                face: None,
            },
            SetFaceBytes::Extended {
                person: None,
                face: Some(Face::Number(5)),
            },
        ] {
            let wire = postcard::to_allocvec(&non_canonical).unwrap();
            assert!(postcard::from_bytes::<SetFaceArgs>(&wire).is_err());
        }
    }
}

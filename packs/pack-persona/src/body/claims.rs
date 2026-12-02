//! The claims of this pack that an act's view gives, read by the person or agent they are about. A claim is about
//! an entity of the pack's kind `persona.subject`; that entity's one field names whom it stands for.

use core_pack_api::ActContext;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, EntityId, Filter, MemoryCalls, TABLE_CLAIM, read_entity};
use core_pack_api::rows::store::{RowKey, View};

/// The field of the entity `persona.subject` that holds whom it stands for: the stored id, in hex. An id, no word.
pub const SUBJECT_FIELD: &str = "subject";

/// The value of [`SUBJECT_FIELD`] for `subject`.
pub fn subject_field(subject: &Id) -> String {
    crate::card::hex(&subject.to_stored())
}

/// What a read needs from the body.
pub struct Claims<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub memory: &'a dyn MemoryCalls,
}

/// One claim the view gave.
pub struct Read {
    pub key: RowKey,
    /// The version of the claim's row as read.
    pub version: Id,
    /// Whose act wrote the row as it stands (the Gate's stamp). A believed claim whose row another than its writer
    /// stamped was accepted by that one: no other move of Memory's writes a claim again and leaves it believed.
    pub stamped_by: Id,
    pub subject: Id,
    pub claim: ClaimBody,
}

impl Claims<'_> {
    /// Whom the entity a claim is about stands for; `None` when the view does not give the entity.
    pub fn subject_of(&self, entity: &EntityId) -> Option<Id> {
        let (_, body) = read_entity(self.view, entity)?;
        Id::from_stored(&crate::card::unhex(body.fields.get(SUBJECT_FIELD)?)?)
    }

    /// One claim of `kind` by its key, as the view gives it.
    pub fn one(&self, kind: &Name, key: &RowKey) -> Option<Read> {
        let row = self.memory.read_row(self.view, key).filter(|row| &row.kind == kind && key.table == TABLE_CLAIM)?;
        let claim = row.read::<ClaimBody>()?;
        Some(Read { key: key.clone(), version: row.version(), stamped_by: row.stamp.who, subject: self.subject_of(&claim.subject)?, claim })
    }

    /// Every claim of `kind` the view gives AT THE PLACE OF THE ACT that stands now: approved, believed and holding at
    /// the act's moment (old `standing.rs` lines 370 to 383: of that world, approved, active). A claim that waits for
    /// a person's accept is not one; a claim of another world is not one, whoever reads.
    pub fn live(&self, kind: &Name) -> Vec<Read> {
        let of_kind = Filter { kinds: vec![kind.clone()], inside: Some(self.cx.place), ..Filter::default() };
        let rows = self.memory.read_rows(self.view, &TABLE_CLAIM, &of_kind, 0).into_iter();
        let claims = rows.filter_map(|seen| Some((seen.key, seen.row.version(), seen.row.stamp.who, seen.row.read::<ClaimBody>()?)));
        let now = self.cx.at;
        let live = claims.filter(|(_, _, _, claim)| claim.belief == BeliefState::Believed && claim.believed_at(now) && claim.holds_at(now));
        live.filter_map(|(key, version, stamped_by, claim)| Some(Read { key, version, stamped_by, subject: self.subject_of(&claim.subject)?, claim })).collect()
    }

    /// The live claims of `kind` about `subject`.
    pub fn live_about(&self, kind: &Name, subject: &Id) -> Vec<Read> {
        self.live(kind).into_iter().filter(|read| &read.subject == subject).collect()
    }
}

//! The door to Memory a pack's body is handed for ONE act (`core_pack_api::CoreCalls::memory`).
//!
//! Every move that writes (a record, an archive, an Entity with a document, a Claim, a row of a plain table) is
//! Memory's own (`core_memory::put_record`, `archive`, `put_entity_with_claims`, `state_claim_from_shown`,
//! `put_table_row`), called over the view the Gate made for the act: whether a row is "shown" is asked of that view, with every reader it was narrowed for,
//! and NEVER of the view the body hands in. A plain row's mark and lineage are read through the act's whole shown
//! view (`core_memory::SideRows`), of which the body is answered one word and no byte. The kind of each move is the
//! register's declaration of that name, and it must be the calling pack's own.
//! It can NOT reach: a row the act's view does not give, a kind of another pack, a table of Memory's by a draft.

use crate::view::{BodyOf, NarrowedView};
use core_base::register::{Name, Refusal};
use core_memory::read::{Filter, Found, Seen};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::{SideRows, narrowed, words};
use core_rows::memory::{ClaimId, EntityId, MemoryCalls, NewClaim, NewEntity, NewRecord, Query, RecordId, WriteContext};
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};

/// Memory's moves for the body of one act, over the view the Gate made for it.
pub struct ActMemory<'a>(&'a NarrowedView);

impl NarrowedView {
    /// The door to Memory for the body this view was made for.
    pub fn memory(&self) -> ActMemory<'_> {
        ActMemory(self)
    }
}

impl ActMemory<'_> {
    /// The view the Gate made for the act: for the Gate's own reads on the body's behalf, never handed to the body
    /// under another type than the one it already holds.
    pub fn act_view(&self) -> &NarrowedView {
        self.0
    }

    /// The register's declaration of the kind a body names, when the calling pack declared it. The kind the body
    /// hands in is read for its name alone: a declaration of the body's own making changes no rule.
    fn own_kind(&self, handed: &KindDecl) -> Result<&KindDecl, Refusal> {
        let pack = match self.0.body() {
            BodyOf::Pack(pack) => pack,
            BodyOf::Core => return Err(Refusal::new(words::WRONG_SHAPE, "this door is a pack's body's")),
        };
        let kinds = &self.0.tables().kinds;
        kinds.get(&handed.name).filter(|_| kinds.owner_of(&handed.name) == Some(pack)).ok_or_else(|| Refusal::new(words::WRONG_SHAPE, format!("the kind {} is not a kind the pack {pack} declares", handed.name)))
    }

    /// True when the act's own view gives the row at `key`. Asking serves the row: it counts among what the act
    /// was shown.
    fn shown(&self, key: &RowKey) -> bool {
        self.0.get(key).is_some()
    }

    /// What a move of Memory's answered, kept by the act's view before the body is handed it
    /// (`view::MadeByMemory`): the commit check takes the move's own expectations and its claim and edge rows
    /// from there, never from the body's word. Every move of this door that answers with a batch passes through it.
    fn kept<T>(&self, answered: Result<T, Refusal>, batch: impl Fn(&T) -> &Batch) -> Result<T, Refusal> {
        if let Ok(answer) = &answered {
            self.0.keep_made(batch(answer));
        }
        answered
    }

    /// The act's view gives every edit of a document or none, so through it a document its readers are not shown
    /// reads as empty: a body replaces a document whole, and must not write over one it is not shown.
    fn document_shown(&self, kind: &KindDecl, new: &NewEntity) -> Result<(), Refusal> {
        let edits_of = core_memory::entity_id(&kind.name, &new.origin).0.to_stored();
        if new.document.is_none() || self.0.whole().scan(&TABLE_DOCUMENT, &edits_of).len() == self.0.scan(&TABLE_DOCUMENT, &edits_of).len() {
            return Ok(());
        }
        Err(Refusal::new(words::NOT_SHOWN, "the document has an edit this reader is not shown, and a body replaces a document whole"))
    }
}

impl MemoryCalls for ActMemory<'_> {
    fn put_record(&self, _handed: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        self.kept(core_memory::put_record(self.0, self.own_kind(kind)?, cx, new), |(_, batch)| batch)
    }
    fn archive(&self, _handed: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
        self.kept(core_memory::archive(self.0, cx, key), |batch| batch)
    }
    fn put_entity(&self, _handed: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewEntity) -> Result<(EntityId, Batch), Refusal> {
        self.put_entity_with_claims(_handed, kind, cx, new, Vec::new()).map(|(id, _, batch)| (id, batch))
    }
    fn put_entity_with_claims(&self, _handed: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewEntity, claims: Vec<(&KindDecl, NewClaim)>) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
        let kind = self.own_kind(kind)?;
        self.document_shown(kind, &new)?;
        let claims = claims.into_iter().map(|(kind, claim)| Ok((self.own_kind(kind)?, claim))).collect::<Result<Vec<_>, Refusal>>()?;
        self.kept(core_memory::put_entity_with_claims(self.0, &|key| self.shown(key), kind, cx, new, claims), |(_, _, batch)| batch)
    }
    fn state_claim(&self, _handed: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewClaim) -> Result<(ClaimId, Batch), Refusal> {
        self.kept(core_memory::state_claim_from_shown(self.0, &|key| self.shown(key), self.own_kind(kind)?, cx, new), |(_, batch)| batch)
    }
    fn put_table_row(&self, _handed: &dyn View, kind: &KindDecl, cx: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
        self.kept(core_memory::put_table_row(self.0, SideRows(self.0.whole()), &|key| self.shown(key), self.own_kind(kind)?, cx, row, written_from), |batch| batch)
    }
    /// Over the act's own view, never the view handed in. That view gives every edit of a document or none, so a
    /// document with an edit its readers are not shown is answered `None`, not as an empty text.
    fn read_document(&self, _handed: &dyn View, entity: EntityId) -> Option<String> {
        let edits_of = entity.0.to_stored();
        let every_edit_given = self.0.whole().scan(&TABLE_DOCUMENT, &edits_of).len() == self.0.scan(&TABLE_DOCUMENT, &edits_of).len();
        every_edit_given.then(|| narrowed::read_document(self.0, entity)).flatten()
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        narrowed::read_row(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        narrowed::read_rows(view, table, filter, limit)
    }
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        narrowed::plain_search(view, query)
    }
}

use super::fixture::{Vault, human, indexed_page_kind};
use super::text_ops::{read, replace};
use core_memory::{
    DocumentChange, EntityId, NewEntity, Source, edit_text, put_entity_with_document,
};
use core_rows::document::{DocumentId, OpId};
use core_rows::store::{KindDecl, RowKey};

impl Vault {
    pub(super) fn put_page(&mut self, kind: &KindDecl, at: u64, new: NewEntity) -> EntityId {
        let cx = human(at);
        let (entity, batch) =
            put_entity_with_document(&self.view(), &|_| true, kind, &cx, new).unwrap();
        self.apply(&cx, batch);
        entity
    }

    pub(super) fn splice_indexed(
        &mut self,
        at: u64,
        entity: EntityId,
        range: std::ops::Range<usize>,
        insert: &str,
    ) -> OpId {
        let doc = DocumentId::head(entity);
        let base = read(self, doc, None);
        let change = replace(&base, range.start, range.end, insert);
        let cx = human(at);
        let (version, batch) = edit_text(
            &self.view(),
            &indexed_page_kind(),
            &cx,
            doc,
            &base.version,
            vec![change],
            Source::UserStated,
            &[],
        )
        .unwrap();
        self.apply(&cx, batch);
        version.pin().expect("one head after a sequential change")
    }
}

pub(super) fn insertion(offset: usize, insert: &str, written_from: Vec<RowKey>) -> DocumentChange {
    DocumentChange {
        offset,
        remove: 0,
        insert: insert.into(),
        source: Source::UserStated,
        written_from,
    }
}

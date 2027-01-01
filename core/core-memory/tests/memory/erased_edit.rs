use super::fixture::{
    Vault, everyone, human, indexed_page_kind, page, record, record_kind, register,
};
use super::page_edits::insertion;
use super::text_ops::op_rows_of;
use core_memory::*;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, Want};

fn edited_page() -> (Vault, RowKey, EntityId, RowKey) {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let note = page("act-2/note", Some("the heron stands"), vec![]);
    let kind = indexed_page_kind();
    let entity = v.put_page(&kind, 20, note);
    let change = insertion(16, " zebra-quartz", vec![source.clone()]);
    let batch = edit_document(&v.view(), &kind, &human(30), entity, change).unwrap();
    let changes = op_rows_of(&batch);
    let [Want::Put(edit)] = changes.wants.as_slice() else {
        panic!("expected one edit");
    };
    v.apply(&human(30), batch);
    (v, source, entity, edit.key.clone())
}

fn found(v: &Vault, word: &str) -> Vec<RowKey> {
    v.word_rows(&everyone(), word, None, 5)
}

fn index_holds(v: &Vault, bytes: &[u8]) -> bool {
    let view = v.view();
    view.raw_rows()
        .filter(|(key, _)| key.table.is_under(&index::INDEX_PREFIX))
        .any(|(_, row)| row.body.windows(bytes.len()).any(|window| window == bytes))
}

fn assert_the_entry_was_built_again(v: &Vault, entity: EntityId) {
    assert_eq!(document_text(&v.view(), entity), "the heron stands");
    assert!(found(v, "zebra-quartz").is_empty());
    assert!(!index_holds(v, b"zebra-quartz"));
    assert_eq!(found(v, "heron"), [entity_key(entity)]);
}

#[test]
fn an_erase_of_one_edit_that_arrives_builds_the_entitys_index_entry_again() {
    let (mut v, source, entity, _) = edited_page();
    let (key, row) = super::asked_key::arriving_erase(&source, Moment(40));
    let arrived = erase_arrived(&v.view(), &key, &row, MarkLanding::InBatch).unwrap();
    v.apply(&human(40), arrived.batch);
    assert_the_entry_was_built_again(&v, entity);
}

// ME-13 requires a seal to withdraw the edit's words in the same commit.
#[test]
fn an_entity_whose_sealed_edit_goes_is_owed_its_index_entry_and_is_found_again() {
    let kinds = register(kinds().into_iter().chain([indexed_page_kind()]).collect());
    enum Removal {
        Retention,
        EraseSource,
        DeleteEdit,
    }
    for removal in [
        Removal::Retention,
        Removal::EraseSource,
        Removal::DeleteEdit,
    ] {
        let (mut v, source, entity, edit) = edited_page();
        let cx = human(40);
        let seal = if matches!(removal, Removal::Retention) {
            drop_by_retention(&v.view(), &cx, &source)
        } else {
            redact(&v.view(), &record_kind(), &cx, &source, "taken back".into())
        };
        v.apply(&cx, seal.unwrap());
        assert_eq!(presence(&v.view(), &edit), Some(PresenceState::Sealed));
        assert!(found(&v, "zebra-quartz").is_empty() && found(&v, "heron").is_empty());
        assert!(!index_holds(&v, b"zebra-quartz"));

        let cx = human(50);
        let view = v.view();
        let (_, gone) = match removal {
            Removal::Retention => continue,
            Removal::EraseSource => erase_taken_with(&view, &kinds, &cx, &source),
            Removal::DeleteEdit => delete_with(&view, &kinds, &cx, &edit, DeleteCause::Asked),
        }
        .unwrap();
        let owed = Want::Owe {
            work: index::WORK_INDEX_OWED,
            key: index::encode_row_key(&entity_key(entity)),
        };
        assert!(gone.wants.contains(&owed));
        v.apply(&cx, gone);
        let built = index_arrived(&v.view(), &entity_key(entity), &kinds);
        v.apply(&human(51), built);
        assert_the_entry_was_built_again(&v, entity);
    }
}

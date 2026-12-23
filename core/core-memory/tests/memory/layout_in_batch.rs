//! Row agent-saves-a-document-version: what one act writes from a row it puts itself. A laid-out document saved so lands
//! with that row, on a document the move puts itself or on one that stands, and so does an entity put beside it; and an
//! erase of that row takes the words written from it, and no others.

use super::body_moves::{Vault, human, page, page_kind, word};
use super::text_ops::replace;
use core_base::register::{Name, Refusal};
use core_memory::layout_ops::{InBatch, edit_layout_in_batch, read_layout};
use core_memory::words::{ROW_EXISTS, SOURCE_NOT_SHOWN, WRONG_SHAPE};
use core_memory::*;
use core_rows::document::{DocumentId, DocumentRead, Version};
use core_rows::layout::{
    ChildPlace, ContainerId, DocumentLayout, LayoutChange, change_of_this_call,
};
use core_rows::memory::{LayoutOn, entity_id};
use core_rows::store::{Batch, KindDecl, RowKey};

fn tree() -> KindDecl {
    page_kind().laid_out_as(DocumentLayout::Tree)
}

/// A row that stands for one save, as an act puts it: its key, and the batch it is in.
fn mark(v: &Vault, moment: u64, origin: &str) -> (RowKey, Batch) {
    let cx = human(moment);
    let new = page(origin, None, vec![]);
    let put = put_entity_with_document(&v.view(), &|_| true, &page_kind(), &cx, new);
    let (entity, batch) = put.expect("the row");
    (entity_key(entity), batch)
}

/// One block more, which reads `words`, written from the row `from`; the caller is shown what `shown` says.
fn save(
    v: &Vault,
    moment: u64,
    on: LayoutOn,
    words: &str,
    (from, batch): (&RowKey, &Batch),
    shown: bool,
) -> Result<(DocumentId, Version, Batch), Refusal> {
    let entity = match &on {
        LayoutOn::New(new) => entity_id(&tree().name, &new.origin),
        LayoutOn::Line(line, _) => line.entity,
    };
    let at = ChildPlace {
        parent: ContainerId::root(entity),
        after: None,
    };
    let block = ContainerId::made_by(change_of_this_call(0));
    let change = replace(&DocumentRead::default(), 0, 0, words);
    let changes = vec![
        LayoutChange::Insert { at },
        LayoutChange::Text { block, change },
    ];
    let view = v.view();
    let judged = InBatch {
        side: SideRows(&view),
        shown: &|_| shown,
        could_see: &|_, _| true,
        sees_reading: &|_, _, _| true,
        own_kind: &|kind| kind.is_under(&Name::new("test")),
    };
    let (cx, source, from) = (human(moment), Source::UserStated, [from.clone()]);
    edit_layout_in_batch(
        &view,
        &judged,
        &tree(),
        &cx,
        on,
        changes,
        source,
        &from,
        batch,
    )
}

/// The words of the blocks of `line`, in the order of the words.
fn words_at(v: &Vault, line: DocumentId, at: Option<&Version>) -> Vec<String> {
    let read = read_layout(&v.view(), &tree(), line, at, None).expect("it reads");
    let texts = read.texts.into_values().map(|text| text.text);
    let mut words: Vec<String> = texts.filter(|text| !text.is_empty()).collect();
    words.sort();
    words
}

fn erase(v: &mut Vault, moment: u64, key: &RowKey) {
    let (_, erased) = erase_begin(&v.view(), &human(moment), key).expect("the erase");
    v.apply(&human(moment), erased);
}

#[test]
fn a_document_saved_from_a_row_of_its_own_act_loses_those_words_with_that_row() {
    let mut v = Vault::new();
    let new = LayoutOn::New(page("act-1/line", None, vec![]));
    let (first, marked) = mark(&v, 10, "act-1/first");
    let saved = save(&v, 10, new.clone(), "one", (&first, &marked), true);
    let (line, at, saved) = saved.expect("the first save");
    v.apply(&human(10), marked.and(saved));
    assert_eq!(words_at(&v, line, None), ["one"]);

    let (second, marked) = mark(&v, 20, "act-2/second");
    let from = (&second, &marked);
    let on = LayoutOn::Line(line, at.clone());
    let again = save(&v, 20, new, "again", from, true);
    assert_eq!(word(again), ROW_EXISTS);
    let with_a_text = LayoutOn::New(page("act-2/line", Some("a text"), vec![]));
    let with_a_text = save(&v, 20, with_a_text, "two", from, true);
    assert_eq!(word(with_a_text), WRONG_SHAPE);
    let nowhere = save(&v, 20, on.clone(), "two", (&second, &Batch::new()), false);
    assert_eq!(word(nowhere), SOURCE_NOT_SHOWN);
    let (_, _, saved) = save(&v, 20, on, "two", from, false).expect("the next save");
    v.apply(&human(20), marked.and(saved));
    assert_eq!(words_at(&v, line, None), ["one", "two"]);
    assert_eq!(words_at(&v, line, Some(&at)), ["one"]);

    erase(&mut v, 30, &second);
    assert_eq!(words_at(&v, line, None), ["one"]);
    erase(&mut v, 40, &first);
    assert!(words_at(&v, line, None).is_empty());
}

/// An entity written from the row `from`, which the caller is not shown.
fn beside(
    v: &Vault,
    moment: u64,
    (from, batch): (&RowKey, &Batch),
) -> Result<(EntityId, Batch), Refusal> {
    let view = v.view();
    put_entity_in_batch(
        &view,
        SideRows(&view),
        &|_| false,
        &|_, _| true,
        &|_, _, _| true,
        &|kind| kind.is_under(&Name::new("test")),
        &page_kind(),
        &human(moment),
        page("act-1/beside", None, vec![from.clone()]),
        batch,
    )
}

#[test]
fn an_entity_put_from_a_row_of_its_own_act_goes_with_that_row() {
    let mut v = Vault::new();
    let (first, marked) = mark(&v, 10, "act-1/first");
    let nowhere = beside(&v, 10, (&first, &Batch::new()));
    assert_eq!(word(nowhere), SOURCE_NOT_SHOWN);
    let (entity, put) = beside(&v, 10, (&first, &marked)).expect("the entity");
    v.apply(&human(10), marked.and(put));
    assert!(read_entity(&v.view(), &entity).is_some());

    erase(&mut v, 20, &first);
    assert!(read_entity(&v.view(), &entity).is_none());
}

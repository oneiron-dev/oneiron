//! A key closed by an erase (the packs' SUM-ERASED-KEY, ENTRES-N6 and ENTRES-N7; the lead's ruling of 2 Dec 2026).
//! The row that was ITSELF erased stays closed at its key for good, and so does every key that hangs on it, with
//! one word a body can tell from every other refusal (`memory.row_erased`). A derived row that only WENT WITH an
//! erased source is made again at its own key from sources that stand; its mark still keeps out a copy of the row
//! written before the erase.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record, whole, word};
use core_base::register::{Name, Refusal};
use core_memory::shapes::TABLE_MARK;
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{Batch, Draft, Row, RowKey, View};

fn card(key: Vec<u8>) -> RowKey {
    RowKey::new(card_kind().table, key)
}
fn put_card(v: &Vault, at: u64, card: &RowKey, from: &[RowKey]) -> Result<Batch, Refusal> {
    let view = v.view();
    let stands = |key: &RowKey| view.get(key).is_some();
    put_table_row(&view, SideRows(&view), &stands, &card_kind(), &human(at), Draft::of(card.clone(), card_kind().name, whole(), &"a summary".to_string()), from)
}
fn erase(v: &mut Vault, at: u64, key: &RowKey) {
    let (_, batch) = erase_taken(&v.view(), &human(at), key).expect("the erase is taken");
    v.apply(&human(at), batch);
}
fn shown(v: &Vault, key: &RowKey) -> bool {
    presence(&v.view(), key) == Some(PresenceState::Shown)
}

/// The door of SUM-ERASED-KEY and ENTRES-N7: a summary and a row keyed under it, both written from two turns. One
/// turn is erased; both go with it. Both are made again at their keys from the turn that stands, and are shown.
/// One that names the erased turn is refused as before. The copy of the summary written before the erase stays
/// kept out by its mark (an old copy from a peer, an image); the summary made again is not. When the turn it was
/// made again from is erased, it goes with that erase too.
#[test]
fn a_derived_row_that_went_with_an_erased_source_is_made_again_at_its_key_from_sources_that_stand() {
    let mut v = Vault::new();
    let (gone, stays) = (record(&mut v, 10, "the first turn", "act-1/1"), record(&mut v, 11, "the second turn", "act-1/2"));
    let summary = card(id("summary").to_stored().to_vec());
    let covers = card([&id("summary").to_stored()[..], b"/covers"].concat());
    for key in [&summary, &covers] {
        let batch = put_card(&v, 20, key, &[gone.clone(), stays.clone()]).expect("the row is put");
        v.apply(&human(20), batch);
    }
    let written_before = v.view().get(&summary).expect("the summary stands");
    erase(&mut v, 30, &gone);
    assert!(!shown(&v, &summary) && !shown(&v, &covers), "both went with the erased turn");

    for key in [&summary, &covers] {
        assert_eq!(word(put_card(&v, 40, key, &[gone.clone()])), w::SOURCE_NOT_SHOWN, "nothing of the erased turn is named again");
        let batch = put_card(&v, 40, key, std::slice::from_ref(&stays)).expect("made again from the turn that stands");
        v.apply(&human(40), batch);
        assert!(shown(&v, key), "the row made again is shown");
    }
    let view = v.view();
    assert!(kept_out_by_its_mark(&view, &summary, &written_before), "the copy written before the erase stays out");
    assert!(!kept_out_by_its_mark(&view, &summary, &view.get(&summary).expect("made again")), "the row written after it is taken");

    erase(&mut v, 50, &stays);
    assert!(!shown(&v, &summary) && !shown(&v, &covers), "the row made again goes with the erase of its own source");
}

/// The twin: a row that was ITSELF erased stays closed at its key, and so does a key under it, with the one word.
/// A key that is closed by a delete, or where a row stands that the reader is not shown, keeps the word of before.
#[test]
fn a_row_itself_erased_stays_closed_at_its_key_and_under_it_with_one_word() {
    let mut v = Vault::new();
    let turn = record(&mut v, 10, "a turn", "act-1/1");
    let (closed, deleted) = (card(id("closed").to_stored().to_vec()), card(id("deleted").to_stored().to_vec()));
    for key in [&closed, &deleted] {
        let batch = put_card(&v, 20, key, std::slice::from_ref(&turn)).expect("the row is put");
        v.apply(&human(20), batch);
    }
    erase(&mut v, 30, &closed);
    let batch = delete(&v.view(), &human(31), &deleted, DeleteCause::Asked).expect("the delete");
    v.apply(&human(31), batch);

    let under = card([&id("closed").to_stored()[..], b"/part"].concat());
    for key in [&closed, &under] {
        assert_eq!(word(put_card(&v, 40, key, std::slice::from_ref(&turn))), w::ROW_ERASED, "a key closed by an erase answers its one word");
    }
    assert_eq!(word(put_card(&v, 40, &deleted, std::slice::from_ref(&turn))), w::NOT_SHOWN, "a delete keeps the word of before");
}

/// The act's view gives a mark only beside a row that stands: it hides the mark of an erased row, as the Gate's
/// view does (core-gate-read, `gives`).
struct ActView<'a>(&'a dyn View);
impl View for ActView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let hidden = key.table == TABLE_MARK && keys::row_of_side_key(key).is_none_or(|about| self.0.get(&about).is_none());
        if hidden { None } else { self.0.get(key) }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix).into_iter().filter(|(key, _)| self.get(&RowKey::new(table.clone(), key.clone())).is_some()).collect()
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// The door of ENTRES-N6: an entity put again at the origin of an entity an erase took. Through a view that hides
/// the mark (the act's), the move read the mark there, saw none, and answered the old id of a row that is not
/// shown afterwards. Read through the side rows: an entity ITSELF erased answers `memory.row_erased`; an entity
/// that only went with an erased source is made anew at its id and shown.
#[test]
fn an_entity_put_again_at_an_erased_origin_is_refused_with_the_word_or_made_anew() {
    let mut v = Vault::new();
    let (gone, stays) = (record(&mut v, 10, "the first turn", "act-1/1"), record(&mut v, 11, "the second turn", "act-1/2"));
    let put = |v: &Vault, at: u64, origin: &str, from: &RowKey| {
        let whole_view = v.view();
        let act = ActView(&whole_view);
        put_entity_with_claims_over(&act, SideRows(&whole_view), &|key: &RowKey| whole_view.get(key).is_some(), &page_kind(), &human(at), page(origin, None, vec![from.clone()]), Vec::new())
    };
    let (went_with, _, batch) = put(&v, 20, "act-1/person", &gone).expect("the first entity");
    v.apply(&human(20), batch);
    let (asked, _, batch) = put(&v, 20, "act-1/other", &stays).expect("the second entity");
    v.apply(&human(20), batch);
    erase(&mut v, 30, &gone);
    erase(&mut v, 31, &entity_key(asked));

    assert_eq!(word(put(&v, 40, "act-1/other", &stays)), w::ROW_ERASED, "the entity itself erased: refused with the word, no id");
    let (again, _, batch) = put(&v, 40, "act-1/person", &stays).expect("the entity that went with the erased turn is made anew");
    v.apply(&human(40), batch);
    assert_eq!(again, went_with, "at the id its origin gives");
    assert!(shown(&v, &entity_key(again)), "and it is shown: never an id of nothing");
}

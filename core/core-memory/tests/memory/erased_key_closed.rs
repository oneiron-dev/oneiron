//! A key closed by an erase (the packs' SUM-ERASED-KEY, ENTRES-N6 and ENTRES-N7; the lead's ruling of 2 Dec 2026, as
//! taken back the same evening): the key of the erased row AND of every row that went with it stays closed for good.
//! A put there stores nothing and is answered one word a body can tell from every other refusal
//! (`memory.row_erased`); no way in lands a row there again. A pack that wants a derived row again writes it at a NEW
//! key.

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

/// The first reader's sequence (the second reading of the run that made such a row again): a summary and a row keyed
/// under it, both written from two turns; one turn is erased and both go with it. A put at either key, from the turn
/// that stands, is answered the word and stores nothing; a delete there changes no mark; and the copy of the summary
/// a backup took before the erase is not restored.
#[test]
fn a_derived_row_that_went_with_an_erased_source_stays_closed_at_its_key_for_good() {
    let mut v = Vault::new();
    let (gone, stays) = (record(&mut v, 10, "the first turn", "act-1/1"), record(&mut v, 11, "the second turn", "act-1/2"));
    let summary = card(id("summary").to_stored().to_vec());
    let covers = card([&id("summary").to_stored()[..], b"/covers"].concat());
    for key in [&summary, &covers] {
        let batch = put_card(&v, 20, key, &[gone.clone(), stays.clone()]).expect("the row is put");
        v.apply(&human(20), batch);
    }
    erase(&mut v, 30, &gone);

    for key in [&summary, &covers] {
        let mark = mark_of(&v.view(), key);
        assert!(matches!(mark, Some(Mark::Erased { .. })), "it went with the erased turn");
        let answer = put_card(&v, 40, key, std::slice::from_ref(&stays)).err().expect("refused");
        assert_eq!((answer.word, answer.why.as_str()), (w::ROW_ERASED, "the key was closed by an erase: no row is made at it again"), "one word, no key and no moment of the erase");
        assert!(v.view().get(key).is_none(), "nothing is stored");
        if let Ok(batch) = delete(&v.view(), &human(41), key, DeleteCause::Asked) {
            v.apply(&human(41), batch);
        }
        assert_eq!(mark_of(&v.view(), key), mark, "a delete there changes no mark");
        assert_eq!(word(admit_way_in(&v.view(), key, WayIn::RestoreFromBackup).map(|()| Batch::new())), w::ROW_ERASED, "a backup taken before the erase brings nothing back");
    }
    // A derived row wanted again is written at a NEW key: here the id of the summary and of the sources it now has.
    let fresh = card(id(&format!("summary from {:?}", stays.key)).to_stored().to_vec());
    assert!(put_card(&v, 42, &fresh, std::slice::from_ref(&stays)).is_ok(), "a new key is open");
}

/// The twin: a row ITSELF erased answers the word at its key, and so does a key of the same table under it; a
/// deleted key answers the one word of before.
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
/// shown afterwards. Read through the side rows, an entity erased itself and one that went with an erased source
/// are both refused `memory.row_erased`, and nothing is stored: never an id of nothing.
#[test]
fn an_entity_put_again_at_an_erased_origin_is_refused_with_the_word_never_an_id() {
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

    for (origin, id) in [("act-1/other", asked), ("act-1/person", went_with)] {
        assert_eq!(word(put(&v, 40, origin, &stays)), w::ROW_ERASED, "refused with the word, no id");
        assert!(v.view().get(&entity_key(id)).is_none(), "nothing is stored");
    }
}

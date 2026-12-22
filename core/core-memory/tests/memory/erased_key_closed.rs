//! A key closed by an erase (the packs' SUM-ERASED-KEY, ENTRES-N6 and ENTRES-N7; the lead's ruling of 2 Dec 2026, as
//! taken back the same evening): the key of the erased row AND of every row that went with it stays closed for good.
//! A put there stores nothing and is answered one word a body can tell from every other refusal
//! (`memory.row_erased`); no way in lands a row there again. A pack that wants a derived row again writes it at a NEW
//! key.

use super::body_moves::{Vault, card_kind, human, id, record, whole, word};
use core_base::register::{Refusal};
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{Batch, Draft, RowKey, View};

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

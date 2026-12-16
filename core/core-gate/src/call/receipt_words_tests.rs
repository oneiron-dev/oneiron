use super::declares_receipt_word;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Stamp};

#[test]
fn receipt_words_belong_to_one_pack_at_one_catalogue_moment() {
    let (store, mut writer) = core_store::Store::open_in_memory();
    let id = Id::of(Purpose::new("test.world"), &[]);
    let stamp = Stamp {
        who: id,
        when: Moment(1),
        basis: id,
        machine: id,
    };
    let word = Name::new("pack.accepted");
    let mut decl = core_pack::declaration_part();
    decl.words.receipt_words.push(word.clone());
    let batch = core_pack::first_commit(&decl, Place::whole_world(id)).unwrap();
    writer.apply(Change::from_batch(batch, &stamp)).unwrap();

    let before = store.snapshot();
    assert!(declares_receipt_word(&before, &decl.name, &word).unwrap());
    assert!(!declares_receipt_word(&before, &decl.name, &Name::new("pack.other")).unwrap());
    assert!(!declares_receipt_word(&before, &Name::new("other"), &word).unwrap());
    let gone = Batch::new().delete(core_pack::row_key(&decl.name));
    writer.apply(Change::from_batch(gone, &stamp)).unwrap();
    assert!(!declares_receipt_word(&store.snapshot(), &decl.name, &word).unwrap());
    assert!(declares_receipt_word(&before, &decl.name, &word).unwrap());
}

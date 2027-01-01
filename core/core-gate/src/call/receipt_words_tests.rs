use super::declares_receipt_word;
use crate::tables::tests::{apply, place};
use core_base::register::Name;
use core_rows::store::Batch;

#[test]
fn receipt_words_belong_to_one_pack_at_one_catalogue_moment() {
    let (store, mut writer) = core_store::Store::open_in_memory();
    let word = Name::new("pack.accepted");
    let mut decl = core_pack::declaration_part();
    decl.words.receipt_words.push(word.clone());
    let batch = core_pack::first_commit(&decl, place()).unwrap();
    apply(&mut writer, batch);

    let before = store.snapshot();
    assert!(declares_receipt_word(&before, &decl.name, &word).unwrap());
    assert!(!declares_receipt_word(&before, &decl.name, &Name::new("pack.other")).unwrap());
    assert!(!declares_receipt_word(&before, &Name::new("other"), &word).unwrap());
    let gone = Batch::new().delete(core_pack::row_key(&decl.name));
    apply(&mut writer, gone);
    assert!(!declares_receipt_word(&store.snapshot(), &decl.name, &word).unwrap());
    assert!(declares_receipt_word(&before, &decl.name, &word).unwrap());
}

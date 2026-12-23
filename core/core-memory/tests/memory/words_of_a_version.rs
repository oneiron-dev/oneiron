//! Row what-people-write-keeps-both-versions: the words one version of an entity's row was put with, as they are given
//! to everyone an answer reaches.

use super::body_moves::{Vault, human, page_kind, record_kind, whole};
use super::text_ops::{a_page, read, replace};
use super::unknown_reading::reader;
use core_memory::*;
use core_rows::scope::level;
use core_rows::store::Batch;
use core_scope::ScopeValue;
use std::collections::BTreeMap;

#[test]
fn the_words_a_row_was_put_with_are_given_where_every_reader_is_given_the_whole_document() {
    let mut v = Vault::new();
    let page = a_page(&mut v, "act-1/page", "the heron stands");
    let put_with = read(&v, page, None);
    let its_rows = document_rows(&v.view(), page.entity);
    // Typed on it later, out of a record that only a cleared reader is shown.
    let secret = NewRecord {
        place: whole(),
        text: "the nest is by the weir".into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::RESTRICTED,
        written_from: vec![],
        origin: b"act-2/nest".to_vec(),
        occurred: None,
    };
    let (secret, batch) = put_record(&v.view(), &record_kind(), &human(20), secret).unwrap();
    v.apply(&human(20), batch);
    let typed = replace(&put_with, 16, 16, " by the weir");
    let (_, batch) = edit_text(
        &v.view(),
        &page_kind(),
        &human(30),
        page,
        &put_with.version,
        vec![typed],
        Source::UserStated,
        &[record_key(secret)],
    )
    .unwrap();
    v.apply(&human(30), batch);

    let [cleared, other] = [level::RESTRICTED, level::PUBLIC].map(reader);
    let words = |v: &Vault, readers: &[&ScopeValue]| {
        let readers: Vec<ScopeValue> = readers.iter().copied().cloned().collect();
        read_named_text_by_each_reader(&v.view(), &readers, page.entity)
    };
    // The text the row names, and not what the document reads by now.
    let now = read_document_by_one_reader(&v.view(), &cleared, page.entity);
    assert_eq!(now.as_deref(), Some("the heron stands by the weir"));
    assert_eq!(words(&v, &[&cleared]).as_deref(), Some("the heron stands"));
    // The other reader is given the page's row, and no word of a document that is not whole for them; nor is anyone
    // whose answer they read too.
    let row = entity_key(page.entity);
    assert!(read_row_by_one_reader(&v.view(), &other, &row).is_some());
    assert_eq!(words(&v, &[&other]), None);
    assert_eq!(words(&v, &[&cleared, &other]), None);
    assert_eq!(words(&v, &[]), None);

    // A text of which a part is not on this machine gives no words, never some of them.
    let (part, _) = its_rows[0].clone();
    v.apply(&human(40), Batch::new().delete(part));
    assert_eq!(words(&v, &[&cleared]), None);
}

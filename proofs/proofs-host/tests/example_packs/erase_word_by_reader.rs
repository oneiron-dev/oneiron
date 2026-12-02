//! The erase's word only where the reader could have seen the erased row (the two HIGH lines of the reading of
//! Memory's run that judges the word by place, carried to the Gate), through the Gate's door in a rooted vault: a key
//! an erase closed stays closed for everyone, and only a reader of the act who could have been shown the erased row,
//! at every moment and band its mark does not rule out, is told `memory.row_erased`; every other reader is told the
//! one word `memory.not_shown`, which a row that stands unseen gives too.

use super::home;
use super::library::{BareArgs, PageArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::{page, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use proofs_host::refused;

/// The commit check's fence of a pack's plain table: a bare put at the key of an erased shelf.
#[test]
fn a_member_who_could_not_see_the_erased_row_is_told_the_one_word_and_the_owner_the_erases_word() {
    let mut vault = vault();
    let shelf = |note: &str| BareArgs { key: b"/oak".to_vec(), note: note.into() };
    let () = vault.owner(verbs::PUT_SHELF, &shelf("the shelf an erase takes"), home());
    vault.erase(&RowKey::new(kinds::SHELF, b"/oak".to_vec()), home());
    let bea = vault.let_in("Bea", Some(home()));
    let refusal = refused(vault.call_as(&bea.key, verbs::PUT_SHELF, &shelf("put again by a member"), home()));
    assert_eq!(refusal.word.as_str(), "memory.not_shown", "{refusal}: a member whose sight does not reach every band and moment of the erased row");
    let refusal = refused(vault.owner_answer(verbs::PUT_SHELF, &shelf("put again by the Owner"), home()));
    assert_eq!(refusal.word.as_str(), "memory.row_erased", "{refusal}: the Owner, who could have seen it, is told the erase's word");
}

/// The entity's door (`put_entity`, so `put_entity_with_claims`): a topic put at the origin of a topic an erase took.
/// The promise: the key stays closed for every reader, and a member who could not have seen the erased topic is told
/// the one word, as for a key that stands unseen; the Owner is told the erase's word.
#[test]
fn a_member_who_puts_a_topic_at_an_erased_topics_origin_is_told_the_one_word() {
    let mut vault = vault();
    let topic = |page: Id, text: &str| TopicArgs { name: "a topic".into(), text: text.into(), page, made_up_view: false };
    let owners_page = page(&mut vault, "the Owner's page");
    let erased: Id = vault.owner(verbs::PUT_TOPIC, &topic(owners_page, "the topic an erase takes"), home());
    vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), home());
    let bea = vault.let_in("Bea", Some(home()));
    let beas_page: Id = proofs_host::decode(&proofs_host::done(vault.call_as(&bea.key, verbs::ADD_PAGE, &PageArgs { text: "a member's page".into() }, home()), &verbs::ADD_PAGE).0);
    let refusal = refused(vault.call_as(&bea.key, verbs::PUT_TOPIC, &topic(beas_page, "put again by a member"), home()));
    assert_eq!(refusal.word.as_str(), "memory.not_shown", "{refusal}: a member whose sight does not reach every band and moment of the erased topic");
    let refusal = refused(vault.owner_answer(verbs::PUT_TOPIC, &topic(owners_page, "put again by the Owner"), home()));
    assert_eq!(refusal.word.as_str(), "memory.row_erased", "{refusal}: the Owner, who could have seen it, is told the erase's word");
}

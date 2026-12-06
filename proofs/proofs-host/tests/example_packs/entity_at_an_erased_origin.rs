//! An entity put again at an erased origin through the Gate's door (ENTRES-N6; the key an erase closed stays closed
//! for good), and the archived reads: the `library` pack's topic, written from a page.

use super::home;
use super::library::{TopicArgs, verbs};
use super::memory_from_a_body::{page, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{ClaimId, EntityId, RecordId, TABLE_ENTITY, claim_key, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::refused;

fn topic(page: Id, text: &str) -> TopicArgs {
    TopicArgs { name: "a topic".into(), text: text.into(), page, made_up_view: false }
}

/// The door: `put_entity` (and so `put_entity_with_claims`) at the origin of an entity an erase took. The promise: the
/// key stays closed for good, whether the entity went with the erase of its page or was itself erased; the put is
/// refused with the erase's word, nothing is stored, and no id of nothing is answered.
#[test]
fn an_entity_at_an_erased_origin_is_refused_with_the_word_whether_it_went_with_its_page_or_was_itself_erased() {
    let mut vault = vault();
    let (gone, stays) = (page(&mut vault, "the page an erase takes"), page(&mut vault, "the page that stays"));
    let first: Id = vault.owner(verbs::PUT_TOPIC, &topic(gone, "written from the first page"), home());
    vault.erase(&record_key(RecordId(gone)), home());
    let word = refused(vault.owner_answer(verbs::PUT_TOPIC, &topic(stays, "written from the page that stays"), home())).word;
    assert_eq!(word.as_str(), "memory.row_erased", "the entity went with its page: its key stays closed");
    let read: Option<String> = vault.owner(verbs::READ_TOPIC, &first, home());
    assert_eq!(read, None, "and nothing is stored");

    let other = TopicArgs { name: "topic 2".into(), ..topic(stays, "written from the page that stays") };
    let itself: Id = vault.owner(verbs::PUT_TOPIC, &other, home());
    vault.erase(&RowKey::by_id(TABLE_ENTITY, itself), home());
    let word = refused(vault.owner_answer(verbs::PUT_TOPIC, &TopicArgs { text: "put at an erased origin".into(), ..other }, home())).word;
    assert_eq!(word.as_str(), "memory.row_erased", "the entity itself erased: the erase's word, no id");
}

/// The door: `put_record` and `state_claim` at the id of a record and of a claim an erase took (the same origin is
/// the same id). The Gate's door hands Memory the act's view, which gives no mark of a row that does not stand, so
/// each was written again. The promise: the commit check fences every row of Memory's content at a key an erase
/// closed, and both are refused with the erase's word.
#[test]
fn a_record_and_a_claim_put_again_at_an_erased_id_are_refused_with_the_word() {
    let mut vault = vault();
    let at = |origin: &str, topic: Option<Id>| (origin.to_string(), topic);
    let first: Id = vault.owner(verbs::PUT_AT_ORIGIN, &at("origin/1", None), home());
    vault.erase(&record_key(RecordId(first)), home());
    let word = refused(vault.owner_answer(verbs::PUT_AT_ORIGIN, &at("origin/1", None), home())).word;
    assert_eq!(word.as_str(), "memory.row_erased", "a record at an erased id");

    let source = page(&mut vault, "the page of a topic");
    let about: Id = vault.owner(verbs::PUT_TOPIC, &topic(source, "the text of the topic"), home());
    let fact: Id = vault.owner(verbs::PUT_AT_ORIGIN, &at("origin/2", Some(about)), home());
    vault.erase(&claim_key(EntityId(about), ClaimId(fact)), home());
    let word = refused(vault.owner_answer(verbs::PUT_AT_ORIGIN, &at("origin/2", Some(about)), home())).word;
    assert_eq!(word.as_str(), "memory.row_erased", "a claim at an erased id");
}

/// The door: `restore`, `read_archived_row` and `read_archived_document` for an archived row of the pack's own kind
/// (needs ENTRES-N5, LENS-N5). The promise: the act's view gives no archived row, and these read it as every reader
/// of the act would be given it but for its archive; the restore shows it again; a row that is not archived is
/// neither read so nor restored.
#[test]
fn a_pack_reads_an_archived_topic_of_its_own_kind_and_restores_it() {
    let mut vault = vault();
    let page = page(&mut vault, "the page of a topic");
    let id: Id = vault.owner(verbs::PUT_TOPIC, &topic(page, "the text kept while archived"), home());
    let archived = |vault: &mut proofs_host::Vault| -> (bool, Option<String>) { vault.owner(verbs::READ_ARCHIVED_TOPIC, &id, home()) };
    assert_eq!(archived(&mut vault), (false, None), "a row that stands is not read as archived");
    assert_eq!(refused(vault.owner_answer(verbs::RESTORE_TOPIC, &id, home())).word.as_str(), "memory.not_shown", "nor restored");
    let () = vault.owner(verbs::ARCHIVE_TOPIC, &id, home());
    let shown: Option<String> = vault.owner(verbs::READ_TOPIC, &id, home());
    assert_eq!(shown, None, "the act's view gives no archived row");
    assert_eq!(archived(&mut vault), (true, Some("the text kept while archived".into())), "read as archived");
    let () = vault.owner(verbs::RESTORE_TOPIC, &id, home());
    let shown: Option<String> = vault.owner(verbs::READ_TOPIC, &id, home());
    assert_eq!(shown.as_deref(), Some("the text kept while archived"), "shown again after the restore");
    assert_eq!(archived(&mut vault), (false, None), "and no longer archived");
}

/// The door (the second reading of the doors run, MED 1): the commit check let a body delete its own row's archive
/// mark BY HAND, past the restore move's judgement of every reader and its index work. The promise: only Memory's
/// restore, kept whole in the act, takes an archive mark back; a hand delete is refused and the row stays archived.
#[test]
fn a_body_takes_no_archive_mark_back_by_hand() {
    let mut vault = vault();
    let page = page(&mut vault, "the page of a topic");
    let id: Id = vault.owner(verbs::PUT_TOPIC, &topic(page, "the text kept while archived"), home());
    let () = vault.owner(verbs::ARCHIVE_TOPIC, &id, home());
    let word = refused(vault.owner_answer(verbs::UNARCHIVE_BY_HAND, &id, home())).word;
    assert_eq!(word.as_str(), "gate.not_your_table", "a hand delete of the archive mark");
    let shown: Option<String> = vault.owner(verbs::READ_TOPIC, &id, home());
    assert_eq!(shown, None, "the row stays archived");
}

/// The door: `put_entity_with_claims` over an entity that stands, with its words indexed (need CAL-N2). The promise:
/// the move's whole batch is taken at the commit, also where the move itself writes two steps at one key (the old
/// index entry taken out and the new one put): a step is refused beside a move only where that move did not make it.
#[test]
fn a_topic_and_its_fact_put_again_over_a_standing_indexed_topic_land_as_the_move_made_them() {
    let mut vault = vault();
    let page = page(&mut vault, "the page of a topic with a fact");
    let first: Id = vault.owner(verbs::PUT_TOPIC_WITH_FACT, &topic(page, "gardens grow in spring"), home());
    vault.ticks(4);
    let again: Id = vault.owner(verbs::PUT_TOPIC_WITH_FACT, &topic(page, "orchards ripen in autumn"), home());
    assert_eq!(again, first, "the same origin is the same entity");
    let read: Option<String> = vault.owner(verbs::READ_TOPIC, &again, home());
    assert_eq!(read.as_deref(), Some("orchards ripen in autumn"));
}

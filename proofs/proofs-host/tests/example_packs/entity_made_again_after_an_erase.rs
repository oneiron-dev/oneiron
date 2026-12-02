//! An entity made again after an erase it went with, and one itself erased, put again through the Gate's door
//! (ENTRES-N6; the Gate's halves of the run c-memory-6b): the `library` pack's topic, written from a page.

use super::home;
use super::library::{TopicArgs, verbs};
use super::memory_from_a_body::{page, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, TABLE_ENTITY, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::refused;

fn topic(page: Id, text: &str) -> TopicArgs {
    TopicArgs { name: "a topic".into(), text: text.into(), page, made_up_view: false }
}

/// The door: `put_entity` (and so `put_entity_with_claims`) at the origin of an entity an erase took, and the act's
/// view over the entity made again. The promise: an entity that only went with the erase of its page is made again
/// at its id from a page that stands, and no body is given its mark, which names the erased page's key and the
/// erase's moment; an entity itself erased is refused at its origin with the erase's word, never answered with an
/// id of nothing.
#[test]
fn an_entity_made_again_after_an_erase_it_went_with_shows_no_mark_and_one_itself_erased_is_refused_with_the_word() {
    let mut vault = vault();
    let (gone, stays) = (page(&mut vault, "the page an erase takes"), page(&mut vault, "the page that stays"));
    let first: Id = vault.owner(verbs::PUT_TOPIC, &topic(gone, "written from the first page"), home());
    vault.erase(&record_key(RecordId(gone)), home());
    let again: Id = vault.owner(verbs::PUT_TOPIC, &topic(stays, "written from the page that stays"), home());
    assert_eq!(again, first, "made again at the id its origin gives");
    let read: Option<String> = vault.owner(verbs::READ_TOPIC, &again, home());
    assert_eq!(read.as_deref(), Some("written from the page that stays"), "and shown");
    let marks: u64 = vault.owner(verbs::MARKS_GIVEN, &(), home());
    assert_eq!(marks, 0, "no body is given the mark of the entity made again: it names the erased page");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, again), home());
    let word = refused(vault.owner_answer(verbs::PUT_TOPIC, &topic(stays, "put at an erased origin"), home())).word;
    assert_eq!(word.as_str(), "memory.row_erased", "the entity itself erased: the erase's word, no id");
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

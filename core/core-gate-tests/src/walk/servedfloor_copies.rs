//! The served floor, run 1's short mend, through the real Gate: the copies of a row the first sweep missed keep the
//! row's readers. Here: a bring-in through the verb `replica.import` of an archive (version 2) that holds a row with
//! readers lands, and the row it keeps aside keeps its readers.

use super::bench::*;
use super::readers_on_two_machines::{held_contact, put_held, three_terms};
use core_rows::store::View;

#[test]
fn servedfloor_a_held_row_in_an_archive_comes_in_through_the_import_verb_with_its_readers() {
    let fa = Folders::new();
    let mut a = start_a(&fa);
    let (key, draft) = held_contact();
    put_held(&mut a, draft, 4_000);
    let me = owner(&a);
    let files: std::collections::BTreeMap<String, Vec<u8>> = done_as(call(&mut a, me, "export", "replica.export", &(), vault_place(), at(8_000)));

    // Another vault takes it in through the verb: an archive from someone else, its rows kept aside with what they hold.
    let fb = Folders::new();
    let mut b = start_a(&fb);
    let them = owner(&b);
    let answer = call(&mut b, them, "import", "replica.import", &crate::core_body::part_b::replica::ImportArgs { files }, vault_place(), at(9_000));
    let (_, receipt) = done(answer);
    assert_eq!(receipt.end, crate::types::ReceiptEnd::Applied, "the bring-in's own rows pass the body's check by its kind");
    let snapshot = b.store.snapshot();
    // Replica's table of rows kept aside (`replica.retained`): the held row's record names the row's readers.
    let kept = snapshot.scan(&core_base::register::Name::new("replica.retained"), &[]);
    let held: Vec<_> = kept.iter().filter(|(_, row)| row.readers.is_some()).map(|(_, row)| row.readers.clone()).collect();
    assert_eq!(held, vec![Some(three_terms())], "the held row is kept aside with its readers");
    assert!(snapshot.get(&key).is_none(), "an archive from someone else lands nothing in place");
}

/// The erase of a person (an entity's id) writes every holders list that names them again without them, in the
/// erase's own commit: a held list keeps its readers, and the core's own rewrite is not refused as a body's draft
/// that names readers.
#[test]
fn servedfloor_the_erase_writes_a_held_holders_list_again_with_its_readers() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let (entity_key, entity) = held_contact();
    put_held(&mut a, entity.with_readers(None), 3_000);
    let erased = core_base::fingerprint::Id::from_stored(&entity_key.key).expect("an entity's key is its id");
    let about = core_rows::store::RowKey::by_id(core_base::register::Name::new("test.held"), core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.gate.readers"), &[b"a held row"]));
    let list = core_rows::memory::Holders { named: vec![core_rows::memory::Holder::Person(erased)] };
    let at = core_memory::holders_key(&about);
    put_held(&mut a, core_memory::stored::draft(at.clone(), core_rows::memory::KIND_HOLDERS, home(), &list).with_readers(Some(three_terms())), 3_100);
    super::item_05_memory::erase_confirmed(&mut a, &entity_key);
    let after = a.store.snapshot().get(&at).expect("the list stands, written again");
    assert!(core_memory::Body::body::<core_rows::memory::Holders>(&after).is_some_and(|l| l.named.is_empty()), "without the erased person");
    assert_eq!(after.readers, Some(three_terms()), "and with the readers it had");
}

/// A memory read's answer serves no row's readers (persons' ids, a roster's id) to its caller until the commit's judge
/// of run 2 says who may see them; the row in the store keeps them.
#[test]
fn servedfloor_a_memory_reads_answer_names_no_readers_of_a_held_row() {
    use crate::core_body::part_a::memory::{KindSelection, SeenRow};
    let f = Folders::new();
    let mut a = start_a(&f);
    let (key, draft) = held_contact();
    put_held(&mut a, draft, 4_000);
    let me = owner(&a);
    let one: Option<SeenRow> = done_as(call(&mut a, me, "read", "memory.read_row", &key, home(), at(5_000)));
    let one = one.expect("the Owner reads the row");
    assert_eq!((one.row.readers, one.row.kind), (None, core_memory::KIND_CONTACT));
    let by_kind: Vec<SeenRow> = done_as(call(&mut a, me, "by kind", "memory.read_by_kind", &KindSelection { kind: core_memory::KIND_CONTACT, limit: 0 }, home(), at(5_001)));
    assert!(!by_kind.is_empty() && by_kind.iter().all(|s| s.row.readers.is_none()), "no row of the answer names its readers");
    assert_eq!(a.store.snapshot().get(&key).and_then(|r| r.readers), Some(three_terms()), "the stored row keeps them");
}

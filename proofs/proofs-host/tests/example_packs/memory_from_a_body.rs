//! Memory written from a pack's body, through the Gate: the doors of the `library` example pack.

use super::library::{self, BareArgs, Card, CardArgs, FactArgs, PageArgs, TopicArgs, card_key, verbs};
use super::home;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::base::register::Name;
use core_gate::core_body::part_a::memory::{EraseReport, READ_ERASE};
use core_pack_api::rows::memory::{RecordId, TABLE_CLAIM, TABLE_ENTITY, record_key};
use core_pack_api::rows::store::{BlobHash, RowKey};
use proofs_host::{Build, Vault, refused};

/// A rooted vault with the library pack installed with the core's verb and one tick.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()));
    vault.install(&library::declaration());
    vault
}

pub fn page(vault: &mut Vault, text: &str) -> Id {
    vault.owner(verbs::ADD_PAGE, &PageArgs { text: text.to_string() }, home())
}

pub fn card(page: Id, note: &str) -> CardArgs {
    CardArgs { page, note: note.to_string(), made_up_view: false, scan: Vec::new(), filed_under: None }
}

#[test]
fn a_packs_body_writes_a_plain_row_an_entity_with_a_document_and_a_claim_from_a_shown_source_and_each_lands() {
    let mut vault = vault();
    let page = page(&mut vault, "the first page");
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "a card of the first page"), home());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "gardens".into(), text: "what the first page says of gardens".into(), page, made_up_view: false }, home());
    let fact: Id = vault.owner(verbs::STATE_FACT, &FactArgs { topic, value: "gardens need water".into(), page }, home());

    let read: Option<Card> = vault.owner(verbs::READ_CARD, &page, home());
    assert_eq!(read, Some(Card { note: "a card of the first page".into() }), "the plain row is read back through the pack's body");
    let rows = vault.stored_rows();
    let stored = |table: Name, starts: &[u8]| rows.iter().any(|(key, row)| key.table == table && key.key.starts_with(starts) && !row.body.is_empty());
    assert!(stored(TABLE_ENTITY, &topic.to_stored()), "the entity landed");
    assert!(stored(Name::new("memory.document"), &topic.to_stored()), "one edit of its document landed");
    assert!(stored(TABLE_CLAIM, &[topic.to_stored(), fact.to_stored()].concat()), "the claim landed under its subject");
    let lineage_of_the_card = rows.iter().any(|(key, _)| key.table == Name::new("memory.lineage") && key.key.ends_with(&card_key(page).key));
    assert!(lineage_of_the_card, "the plain row names its source in a lineage row Memory made");
}

/// A world the member of these tests does not reach.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.example_packs"), &[b"elsewhere"]))
}

fn topic(name: &str, text: &str, page: Id, made_up_view: bool) -> TopicArgs {
    TopicArgs { name: name.into(), text: text.into(), page, made_up_view }
}

#[test]
fn a_body_that_hands_a_view_of_its_own_making_that_shows_a_hidden_source_is_refused() {
    let mut vault = vault();
    let hidden: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page the member is not shown".into() }, elsewhere());
    let bob = vault.let_in("Bob", Some(home()));
    let own: Id = vault.done_by(Some(bob.key), verbs::ADD_PAGE, &PageArgs { text: "the member's own page".into() }, home());
    let _: Id = vault.done_by(Some(bob.key), verbs::PUT_TOPIC, &topic("own", "from a page the member is shown", own, false), home());

    for made_up_view in [false, true] {
        let refusal = refused(vault.call_as(&bob.key, verbs::PUT_TOPIC, &topic("stolen", "from a page the member is not shown", hidden, made_up_view), home()));
        assert_eq!(refusal.word.as_str(), "memory.source_not_shown", "an Entity from a hidden source (a view of the body's making: {made_up_view})");
        let refusal = refused(vault.call_as(&bob.key, verbs::MAKE_CARD, &CardArgs { page: hidden, note: "stolen".into(), made_up_view, scan: Vec::new(), filed_under: None }, home()));
        assert_eq!(refusal.word.as_str(), "memory.source_not_shown", "a plain row from a hidden source (a view of the body's making: {made_up_view})");
    }
    let refusal = refused(vault.call_as(&bob.key, verbs::STATE_FACT, &FactArgs { topic: own, value: "stolen".into(), page: hidden }, home()));
    assert_eq!(refusal.word.as_str(), "memory.source_not_shown", "a Claim from a hidden source");
}

#[test]
fn a_packs_entity_with_a_document_is_written_and_edited_through_the_gate() {
    let mut vault = vault();
    let page = page(&mut vault, "the first page");
    let first: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", "the first text", page, false), home());
    let again: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", "the second text, whole", page, false), home());
    assert_eq!(first, again, "the same origin is the same entity");
    let rows = vault.stored_rows();
    let edits = rows.iter().filter(|(key, _)| key.table == Name::new("memory.document") && key.key.starts_with(&first.to_stored())).count();
    assert_eq!(edits, 2, "the document holds the first edit and the one that replaced its text");
}

#[test]
fn a_bare_draft_at_an_erased_rows_key_and_one_under_it_are_refused() {
    let mut vault = vault();
    let page = page(&mut vault, "a page that is erased");
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "its card"), home());
    vault.erase(&card_key(page), home());
    let at_the_key = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: card_key(page).key, note: "again".into() }, home()));
    // The erase's word (the run c-memory-6b's ruling, at the Gate's commit check since `closed_by_a_mark`): before, `memory.not_shown`.
    assert_eq!(at_the_key.word.as_str(), "memory.row_erased", "a bare draft at the key of an erased row");
    let under_it = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: [card_key(page).key, b"/2".to_vec()].concat(), note: "under".into() }, home()));
    assert_eq!(under_it.word.as_str(), "memory.row_erased", "a bare draft under the key of an erased row");
    // The second reading's door: a bare draft of a NEW card names no source, and a card is read by the readers of
    // its sources. Before the mend it landed with no lineage row and was shown to every reader of its place.
    let other = self::page(&mut vault, "another page");
    let no_source = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: card_key(other).key, note: "a card by hand".into() }, home()));
    assert_eq!(no_source.word.as_str(), "memory.no_source_named", "a bare draft of a new row of a kind read by its sources: {}", no_source.why);
    let () = vault.owner(verbs::MAKE_CARD, &card(other, "the same card through Memory's move"), home());
}

#[test]
fn a_new_plain_row_whose_key_is_not_in_parts_is_refused() {
    let mut vault = vault();
    let page = page(&mut vault, "a page");
    let not_in_parts = [page.to_stored().as_slice(), b"print"].concat();
    let refusal = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: not_in_parts, note: "x".into() }, home()));
    assert_eq!(refusal.word.as_str(), "memory.wrong_shape", "a key that starts with a stored id and goes on with no part");
    // A key in parts, and a key that hangs on no row, pass: a shelf names no source and has no reader rule of sources.
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: [page.to_stored().as_slice(), b"/print"].concat(), note: "x".into() }, home());
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: b"free".to_vec(), note: "a key that hangs on no row".into() }, home());
}

/// Need G85 through the Gate: the page's kind declares the card table as erased with it. The Owner erases a page:
/// its card and the card's large bytes are gone on this machine after the commit and after a reopen, the erase's
/// report names the card, and what the page's kind does not declare stands (a shelf mark under the page's key,
/// another page's card).
#[test]
fn an_erase_of_a_page_takes_the_cards_its_kind_declares_and_their_large_bytes_and_a_row_of_another_kind_stands() {
    let mut vault = vault();
    let (erased, kept) = (page(&mut vault, "a page that is erased"), page(&mut vault, "a page that stays"));
    let scan: Vec<u8> = b"the scan of a card, kept with the card as large bytes ".iter().copied().cycle().take(3_000).collect();
    let () = vault.owner(verbs::MAKE_CARD, &CardArgs { scan: scan.clone(), ..card(erased, "the card of the erased page") }, home());
    let () = vault.owner(verbs::MAKE_CARD, &card(kept, "the card of the page that stays"), home());
    // A card filed under the erased page and written from the page that stays: no lineage leads from the erased
    // page to it. It goes with the page by the page's kind declaring its kind, and by the page's id at the start
    // of its key.
    let by_hand = RowKey::new(library::kinds::CARD, [erased.to_stored().as_slice(), b"/by-hand"].concat());
    let () = vault.owner(verbs::MAKE_CARD, &CardArgs { filed_under: Some(by_hand.key.clone()), ..card(kept, "a card with no lineage from the erased page") }, home());
    let shelf = [erased.to_stored().as_slice(), b"/shelf"].concat();
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: shelf.clone(), note: "third shelf".into() }, home());
    let bytes_kept = |vault: &mut Vault| {
        vault.close();
        let uses = vault.machine.closed_store().blob_uses(&BlobHash::of(&scan));
        vault.reopen();
        uses
    };
    assert_eq!(bytes_kept(&mut vault), 1, "the card uses its large bytes");

    vault.erase(&record_key(RecordId(erased)), home());
    let gone: Option<Card> = vault.owner(verbs::READ_CARD, &erased, home());
    let stays: Option<Card> = vault.owner(verbs::READ_CARD, &kept, home());
    assert_eq!((gone, stays.map(|card| card.note)), (None, Some("the card of the page that stays".to_string())));
    let report: Option<EraseReport> = vault.owner(READ_ERASE, &record_key(RecordId(erased)), home());
    let reach = report.expect("the erase has a report").case.reach;
    assert!(reach.contains(&card_key(erased)) && reach.contains(&by_hand) && !reach.contains(&card_key(kept)), "the statement names the cards that went and no other: {reach:?}");
    assert_eq!(bytes_kept(&mut vault), 0, "the card's large bytes are no longer used, after a close and a reopen");
    let rows = vault.stored_rows();
    let stands = |key: &RowKey| rows.iter().any(|(k, row)| k == key && !row.body.is_empty());
    assert!(!stands(&card_key(erased)) && !stands(&by_hand) && stands(&card_key(kept)), "the erased page's cards are gone from the Store; the other card stands");
    assert!(stands(&RowKey::new(library::kinds::SHELF, shelf)), "a row of a kind the page's kind does not declare stands");
    let holds = |words: &[u8]| rows.iter().any(|(_, row)| proofs_host::holds(&row.body, words));
    assert!(!holds(b"the card of the erased page") && !holds(b"a card with no lineage"), "no stored row holds the cards' words");
}

/// Need G95 through the Gate: the card table is read by the readers of its sources. A card that sits where a
/// member reaches, made from a page the member is not shown, is not given to the member through the pack's body;
/// the Owner is given it, and the member is given a card made from a page they are shown.
#[test]
fn a_reader_the_kinds_rule_shuts_out_does_not_get_the_plain_row_through_the_packs_body() {
    let mut vault = vault();
    let hidden: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page the member is not shown".into() }, elsewhere());
    let shown = page(&mut vault, "a page the member is shown");
    let () = vault.owner(verbs::MAKE_CARD, &card(hidden, "from the hidden page"), home());
    let () = vault.owner(verbs::MAKE_CARD, &card(shown, "from the shown page"), home());
    let bob = vault.let_in("Bob", Some(home()));

    let owners: Option<Card> = vault.owner(verbs::READ_CARD, &hidden, home());
    assert_eq!(owners.map(|card| card.note).as_deref(), Some("from the hidden page"), "the Owner reads the card");
    let bobs: Option<Card> = vault.done_by(Some(bob.key), verbs::READ_CARD, &shown, home());
    assert_eq!(bobs.map(|card| card.note).as_deref(), Some("from the shown page"), "the member reads a card of a page they are shown");
    let shut_out: Option<Card> = vault.done_by(Some(bob.key), verbs::READ_CARD, &hidden, home());
    assert_eq!(shut_out, None, "a card whose source the member is not shown is not given to the member's act");
    // Nor may the member write over it: the row stands and the member's act was not given it.
    let over = refused(vault.call_as(&bob.key, verbs::BARE_CARD, &BareArgs { key: card_key(hidden).key, note: "over it".into() }, home()));
    assert_eq!(over.word.as_str(), "memory.not_shown");
}

/// A bare delete in a body's batch passes no move of Memory's. A shelf that stands where the member does not reach
/// is not removed by the member's act (the one word of a put at that key), and stands; the Owner's act, whose view
/// gives the row, removes it.
#[test]
fn a_bare_delete_of_a_row_the_acts_view_did_not_give_is_refused_and_the_row_stands() {
    let mut vault = vault();
    let shelf = RowKey::new(library::kinds::SHELF, b"north".to_vec());
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: shelf.key.clone(), note: "a shelf the member is not shown".into() }, elsewhere());
    let bob = vault.let_in("Bob", Some(home()));
    let stands = |vault: &mut Vault| {
        let stands = vault.stored_rows().iter().any(|(key, row)| key == &shelf && !row.body.is_empty());
        vault.reopen();
        stands
    };

    let refusal = refused(vault.call_as(&bob.key, verbs::DROP_SHELF, &BareArgs { key: shelf.key.clone(), note: String::new() }, home()));
    assert_eq!(refusal.word.as_str(), "memory.not_shown", "a bare delete of a row the member's act was not given");
    assert!(stands(&mut vault), "the shelf stands after the refused delete");
    let () = vault.owner(verbs::DROP_SHELF, &BareArgs { key: shelf.key.clone(), note: String::new() }, elsewhere());
    assert!(!stands(&mut vault), "the Owner's act, whose view gives the shelf, removes it");
}

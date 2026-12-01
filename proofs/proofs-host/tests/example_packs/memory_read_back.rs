//! Memory read back by a pack's body, through the Gate: a Claim decoded by its stored form, an Entity's whole
//! document, and a card kept fresh over an Entity that is put again. The doors of the `library` example pack.

use super::home;
use super::library::{Card, FactArgs, PageArgs, TopicArgs, verbs};
use super::memory_from_a_body::{elsewhere, page, vault};
use core_pack_api::base::fingerprint::Id;

fn topic(name: &str, text: &str, page: Id) -> TopicArgs {
    TopicArgs { name: name.into(), text: text.into(), page, made_up_view: false }
}

/// The promise "a body that states a Claim can read it back": the stored form of a claim is a value of the
/// contract, so the body decodes the row its view gives. A reader the claim's place shuts out is given none.
#[test]
fn a_packs_body_reads_back_a_claim_it_stated_by_the_stored_form_of_the_contract() {
    let mut vault = vault();
    let page = page(&mut vault, "the first page");
    let gardens: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", "what the first page says of gardens", page), home());
    let fact: Id = vault.owner(verbs::STATE_FACT, &FactArgs { topic: gardens, value: "gardens need water".into(), page }, home());
    let read: Option<(String, String, bool)> = vault.owner(verbs::READ_FACT, &(gardens, fact), home());
    assert_eq!(read, Some(("library.says".into(), "gardens need water".into(), true)), "the predicate, the value and the belief of the claim as stated");

    let hidden_page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page the member is not shown".into() }, elsewhere());
    let hidden: Id = vault.owner(verbs::PUT_TOPIC, &topic("cellars", "what the hidden page says", hidden_page), elsewhere());
    let hidden_fact: Id = vault.owner(verbs::STATE_FACT, &FactArgs { topic: hidden, value: "the cellar is damp".into(), page: hidden_page }, elsewhere());
    let bob = vault.let_in("Bob", Some(home()));
    let shut_out: Option<(String, String, bool)> = vault.done_by(Some(bob.key), verbs::READ_FACT, &(hidden, hidden_fact), home());
    assert_eq!(shut_out, None, "a claim the member's view does not give decodes as nothing");
}

/// The promise of `MemoryCalls::read_document`: the whole text of an Entity the act's view shows, and nothing beyond
/// that view: `None` for an Entity that sits where the reader does not reach, for one whose words came from a
/// source the reader is not shown, and for an id no Entity has.
#[test]
fn a_packs_body_reads_back_the_document_of_an_entity_its_view_shows_and_of_no_other() {
    let mut vault = vault();
    let page = page(&mut vault, "the first page");
    let gardens: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", "the first text", page), home());
    let _: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", "the second text, whole", page), home());
    let read: Option<String> = vault.owner(verbs::READ_TOPIC, &gardens, home());
    assert_eq!(read.as_deref(), Some("the second text, whole"), "the edits folded in order: the document as it reads now");

    let hidden_page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page the member is not shown".into() }, elsewhere());
    let elsewhere_topic: Id = vault.owner(verbs::PUT_TOPIC, &topic("cellars", "a text kept elsewhere", hidden_page), elsewhere());
    let from_hidden: Id = vault.owner(verbs::PUT_TOPIC, &topic("attics", "a text here, from the hidden page", hidden_page), home());
    let bob = vault.let_in("Bob", Some(home()));
    let shown: Option<String> = vault.done_by(Some(bob.key), verbs::READ_TOPIC, &gardens, home());
    assert_eq!(shown.as_deref(), Some("the second text, whole"), "the member reads the document of an entity they are shown");
    for (not_shown, why) in [(elsewhere_topic, "an entity where the member does not reach"), (from_hidden, "an entity whose words came from a page the member is not shown"), (page, "an id no entity has")] {
        let read: Option<String> = vault.done_by(Some(bob.key), verbs::READ_TOPIC, &not_shown, home());
        assert_eq!(read, None, "{why}");
    }
    let owners: Option<String> = vault.owner(verbs::READ_TOPIC, &from_hidden, home());
    assert_eq!(owners.as_deref(), Some("a text here, from the hidden page"), "the Owner, who is shown the page, reads it");
}

/// Need SQ-N6 of the pack saved-query, through the Gate: a card of a kind read by its sources' readers, made from
/// a topic (an Entity). The topic is put again, at the same moment and at a later one, and the card is written again
/// twice each time: every write is taken, and the card reads as last written. Before the join of two readings of
/// one source kept the later moment, the second write closed the card to everyone whenever the two puts of the
/// topic had different stamps, and the third was refused `memory.not_shown`.
#[test]
fn a_card_over_an_entity_that_is_put_again_is_written_again_whatever_the_moments() {
    let mut vault = vault();
    let page = page(&mut vault, "the first page");
    let gardens: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", "the first text", page), home());
    let () = vault.owner(verbs::CARD_OF_TOPIC, &(gardens, "the first card".to_string()), home());
    for (round, later_by) in [(1, 0), (2, 7), (3, 1)] {
        vault.machine.later(later_by);
        let _: Id = vault.owner(verbs::PUT_TOPIC, &topic("gardens", &format!("the text of round {round}"), page), home());
        for write in 1..=2 {
            vault.machine.later(later_by);
            let () = vault.owner(verbs::CARD_OF_TOPIC, &(gardens, format!("the card of round {round}, write {write}")), home());
        }
        let read: Option<Card> = vault.owner(verbs::READ_CARD, &gardens, home());
        assert_eq!(read.map(|card| card.note), Some(format!("the card of round {round}, write 2")), "the card stands as last written and its writer is shown it");
    }
}

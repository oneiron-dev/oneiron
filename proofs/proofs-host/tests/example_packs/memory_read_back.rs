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

//! A pack's body READS the claims about one subject (the fan-out's needs persona C1 and commitments C-1), through
//! the Gate: one read by kind over the view of the act, decoded by the stored form of the contract and kept by
//! subject. Nothing of the core was built for it: this is the door proof that the calls that stand are enough.

use super::library::{FactArgs, TopicArgs, verbs};
use super::memory_from_a_body::{elsewhere, page, vault};
use super::home;
use core_pack_api::base::fingerprint::Id;

/// The promise "a body reads the claims about a subject that its act is shown, and no other": the Owner states two
/// facts about one topic and one about another, and brings in a third that waits for approval. The read about the
/// first topic gives its facts with whether each is believed, and none of the other topic's; a member who does
/// not reach the place of a topic kept elsewhere reads no fact about it.
#[test]
fn a_packs_body_reads_the_claims_about_one_subject_that_its_caller_is_shown_and_no_other() {
    let mut vault = vault();
    let first_page = page(&mut vault, "the first page");
    let topic = |vault: &mut proofs_host::Vault, name: &str, page: Id, at| -> Id { vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: name.into(), text: format!("a text about {name}"), page, made_up_view: false }, at) };
    let (gardens, ponds) = (topic(&mut vault, "gardens", first_page, home()), topic(&mut vault, "ponds", first_page, home()));
    for (about, value) in [(gardens, "gardens need water"), (gardens, "gardens need light"), (ponds, "ponds need shade")] {
        let _: Id = vault.owner(verbs::STATE_FACT, &FactArgs { topic: about, value: value.into(), page: first_page }, home());
    }
    let _: Id = vault.owner(verbs::IMPORT_FACT, &FactArgs { topic: gardens, value: "gardens need salt".into(), page: first_page }, home());

    let mut about_gardens: Vec<(String, bool)> = vault.owner(verbs::FACTS_ABOUT, &gardens, home());
    about_gardens.sort();
    let expected: Vec<(String, bool)> = [("gardens need light", true), ("gardens need salt", false), ("gardens need water", true)].map(|(value, believed)| (value.to_string(), believed)).into();
    assert_eq!(about_gardens, expected, "every fact about the topic, the one that waits for approval read as not believed, and none about the other topic");

    // A topic kept where the member does not reach, with one fact: the member's read gives nothing of it.
    let hidden_page: Id = vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page elsewhere".into() }, elsewhere());
    let cellars = topic(&mut vault, "cellars", hidden_page, elsewhere());
    let _: Id = vault.owner(verbs::STATE_FACT, &FactArgs { topic: cellars, value: "cellars are cool".into(), page: hidden_page }, elsewhere());
    let bob = vault.let_in("Bob", Some(home()));
    let members: Vec<(String, bool)> = vault.done_by(Some(bob.key), verbs::FACTS_ABOUT, &cellars, home());
    assert!(members.is_empty(), "a claim at a place the caller does not reach is not read: {members:?}");
    let owners: Vec<(String, bool)> = vault.owner(verbs::FACTS_ABOUT, &cellars, elsewhere());
    assert_eq!(owners, [("cellars are cool".to_string(), true)], "the Owner, at that place, reads it");
}

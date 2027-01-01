use super::home;
use super::library::{FactArgs, PageArgs, TopicArgs, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use core_pack_api::base::fingerprint::Id;

use core_pack_api::rows::scope::Place;
use proofs_host::Vault;

fn claim(vault: &mut Vault, place: Place, page: &str, name: &str, text: &str, value: &str) -> (Id, Id) {
    let page = vault.owner(verbs::ADD_PAGE, &PageArgs { text: page.into() }, place);
    let topic = TopicArgs { name: name.into(), text: text.into(), page, made_up_view: false };
    let topic = vault.owner(verbs::PUT_TOPIC, &topic, place);
    let fact = vault.owner(verbs::STATE_FACT, &FactArgs { topic, value: value.into(), page }, place);
    (topic, fact)
}

#[test]
fn a_packs_body_reads_back_a_claim_it_stated_by_the_stored_form_of_the_contract() {
    let mut vault = vault();
    let gardens = claim(
        &mut vault,
        home(),
        "the first page",
        "gardens",
        "what the first page says of gardens",
        "gardens need water",
    );
    let read: Option<(String, String, bool)> = vault.owner(verbs::READ_FACT, &gardens, home());
    assert_eq!(read, Some(("library.says".into(), "gardens need water".into(), true)));

    let hidden = claim(
        &mut vault,
        elsewhere(),
        "a page the member is not shown",
        "cellars",
        "what the hidden page says",
        "the cellar is damp",
    );
    let bob = vault.let_in("Bob", Some(home()));
    let shut_out: Option<(String, String, bool)> = vault.done_by(Some(bob.key), verbs::READ_FACT, &hidden, home());
    assert_eq!(shut_out, None, "the member cannot read a claim outside their place");
}

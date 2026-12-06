//! A person's act of a pack takes away a row of that pack's own kind that someone else put, in the act's own commit
//! (needs SHARE-PIECE-PURGE, CAL-N3, CE1-N2): the `library` pack's page, put by the Owner, dropped by a member.

use super::library::{PageArgs, verbs};
use super::home;
use super::memory_from_a_body::{elsewhere, page, vault};
use core_pack_api::base::fingerprint::Id;
use proofs_host::refused;

/// The promise: a member's `library.page.drop` deletes the page the Owner put, and the page is gone (dropping it
/// again answers `memory.not_shown`). The door: a page where the member does not reach is answered the same one word.
#[test]
fn a_members_act_drops_a_page_of_its_pack_that_the_owner_put_and_none_it_is_not_shown() {
    let mut vault = vault();
    let put = page(&mut vault, "a page the Owner put");
    let hidden: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page elsewhere".into() }, elsewhere());
    let bob = vault.let_in("Bob", Some(home()));

    let () = vault.done_by(Some(bob.key.clone()), verbs::DROP_PAGE, &put, home());
    assert_eq!(refused(vault.owner_answer(verbs::DROP_PAGE, &put, home())).word.as_str(), "memory.not_shown", "the page is gone");
    assert_eq!(refused(vault.call_as(&bob.key, verbs::DROP_PAGE, &hidden, home())).word.as_str(), "memory.not_shown", "a page the member is not shown");
}

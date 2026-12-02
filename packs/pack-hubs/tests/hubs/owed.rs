//! The four every pack owes (the guide, part 6). The second reader is the test of sentence 6.

use crate::harness::*;
use crate::market;
use core_pack_api::base::register::Name;
use pack_hubs::forms::*;
use pack_hubs::{hub_key, kinds, verbs};

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::installed();
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    let followed = vault.follow(hub, REF, &"c".repeat(64), Name::new("skills.skill"), Name::new("skills"));
    assert_eq!(followed, HubDone { hub, refs: 1 });
    let listed = vault.list();
    assert_eq!((listed.len(), listed[0].hub.name.as_str(), listed[0].hub.endpoint.clone(), listed[0].hub.filler.clone()), (1, HUB_NAME, endpoint(market::HOST_A), Some(market::PACK)));
    assert_eq!(listed[0].refs[0].pin, HubPin::ContentHash("c".repeat(64)));
}

#[test]
fn after_a_close_a_reopen_and_a_tick_the_same_hub_ref_and_package_stand_once() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let before = vault.list();
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(vault.list(), before);
    assert_eq!(vault.fetch(hub, REF), PackageDone { content_hash: hash.clone(), package_changed: false, origin_written: false }, "a second fetch of the same bytes keeps nothing more");
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN), vault.stored_in(&kinds::REF)), (1, 1, 1));
}

/// An erase reaches everything of a hub, with the body switched off: its name, its endpoint, its followed ref and
/// the ref's update row. What was taken from it stays in the taker's rows, with its origin row.
#[test]
fn an_erase_of_a_hub_reaches_its_name_its_endpoint_its_ref_and_its_update_row_with_the_body_switched_off() {
    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (hub, in_use) = vault.definition_in_use(ref_string);
    vault.shelve(ref_string, "rev-8", definition_files("Count the otters at dawn and at dusk and say how many."));
    let looked: UpdatesChecked = vault.owner(verbs::UPDATE_CHECK, &RefArgs { hub, ref_string: ref_string.into() }, home());
    assert_eq!(looked, UpdatesChecked { refs: 1, proposed: 1, refused: 0 });
    // The endpoint as the Owner wrote it, scheme and all: the bare host also stands in the marketplace fixture's
    // own declaration, which is no row of the hub.
    let address = endpoint(market::HOST_A);
    for words in [HUB_NAME, address.as_str()] {
        assert!(!vault.holding(words).is_empty(), "before the erase a stored row holds {words}");
    }
    assert_eq!((vault.stored_in(&kinds::REF), vault.stored_in(&kinds::UPDATE)), (1, 1));

    vault.switch_the_pack_off();
    vault.erase(&hub_key(&hub), home());
    for words in [HUB_NAME, address.as_str()] {
        let holding = vault.holding(words);
        assert!(holding.is_empty(), "after the erase no stored row holds {words}: {holding:?}");
    }
    assert_eq!((vault.stored_in(&kinds::REF), vault.stored_in(&kinds::UPDATE)), (0, 0), "the ref and its update row went with the hub");
    // What stays, by the gate's seventh sentence: the origin rows (ids, hashes, the ref's text and its pin), and
    // what the taker holds.
    assert_eq!(vault.holding(ref_string), vec!["hubs.origin (hubs.origin)".to_string(), "hubs.origin (hubs.origin)".to_string(), "hubs.package (hubs.package)".to_string()], "the ref's text stays only where a hash's origin is kept");
    vault.switch_the_pack_on();
    assert_eq!(vault.origins(&in_use).len(), 1);
    assert_eq!(vault.definitions().len(), 1, "what was taken stays in the taker's rows");
}

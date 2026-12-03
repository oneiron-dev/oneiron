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
    assert_eq!((vault.stored_in(&kinds::REF), vault.stored_in(&kinds::UPDATE), vault.stored_in(&kinds::PACKAGE)), (1, 1, 1));
    assert_eq!(vault.large_bytes_holding(b"at dawn and at dusk").len(), 1, "the proposed package's bytes are kept");
    vault.reopen();

    vault.switch_the_pack_off();
    vault.erase(&hub_key(&hub), home());
    for words in [HUB_NAME, address.as_str()] {
        let holding = vault.holding(words);
        assert!(holding.is_empty(), "after the erase no stored row holds {words}: {holding:?}");
    }
    assert_eq!((vault.stored_in(&kinds::REF), vault.stored_in(&kinds::UPDATE)), (0, 0), "the ref and its update row went with the hub");
    // What stays, by the gate's seventh sentence: the origin rows (ids, hashes, the ref's text and its pin), and
    // what the taker holds.
    assert_eq!(vault.holding(ref_string), vec!["hubs.origin (hubs.origin)".to_string(), "hubs.origin (hubs.origin)".to_string()], "the ref's text stays only where a hash's origin is kept");
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 0, "the package that was fetched and never taken went with its hub");
    assert!(vault.large_bytes_holding(b"at dawn and at dusk").is_empty(), "and its large bytes");
    vault.reopen();
    vault.switch_the_pack_on();
    assert_eq!(vault.origins(&in_use).len(), 1);
    assert_eq!(vault.definitions().len(), 1, "what was taken stays in the taker's rows");
}

/// A key an erase closed stays shut for good, and an origin, a signal and a proposal are wanted again: the Owner
/// erases the origin row and the signal rows of a hash; the same bytes fetched again and scanned again write them
/// at new keys, and nothing is refused. (A proposal: the next test.)
#[test]
fn an_origin_and_a_signal_the_owner_erased_are_written_again_at_new_keys() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let package = package_of(hub, REF, &hash);
    let scanned = vault.owner_answer(verbs::SCAN, &package, home());
    vault.done_or_confirmed(scanned, &verbs::SCAN);
    let (origins, signals) = (vault.keys_in(&kinds::ORIGIN), vault.keys_in(&kinds::SIGNAL));
    assert_eq!((origins.len(), signals.len()), (1, 2));
    for key in origins.iter().chain(&signals) {
        vault.erase(key, home());
    }
    assert_eq!((vault.keys_in(&kinds::ORIGIN).len(), vault.keys_in(&kinds::SIGNAL).len()), (0, 0), "the erase took them");

    assert_eq!(vault.fetch(hub, REF), PackageDone { content_hash: hash.clone(), package_changed: false, origin_written: true });
    let scanned = vault.owner_answer(verbs::SCAN, &package, home());
    vault.done_or_confirmed(scanned, &verbs::SCAN);
    let (origins_again, signals_again) = (vault.keys_in(&kinds::ORIGIN), vault.keys_in(&kinds::SIGNAL));
    assert_eq!((origins_again.len(), signals_again.len()), (1, 2));
    assert!(origins_again.iter().chain(&signals_again).all(|key| !origins.contains(key) && !signals.contains(key)), "each stands at a new key");
    assert_eq!(vault.origins(&hash).len(), 1);
}

/// The same for a proposed update: the Owner erases the proposal's row; the next look finds the newer hash still
/// at the hub and proposes it at a new key, so the job is never stopped by a shut key.
#[test]
fn a_proposal_the_owner_erased_is_proposed_again_at_a_new_key_by_the_next_look() {
    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (hub, _) = vault.definition_in_use(ref_string);
    vault.shelve(ref_string, "rev-8", definition_files("Count the otters at dawn and at dusk and say how many."));
    let look = RefArgs { hub, ref_string: ref_string.into() };
    assert_eq!(vault.owner::<_, UpdatesChecked>(verbs::UPDATE_CHECK, &look, home()).proposed, 1);
    let first = vault.keys_in(&kinds::UPDATE);
    vault.erase(&first[0], home());
    assert!(vault.keys_in(&kinds::UPDATE).is_empty());
    assert_eq!(vault.owner::<_, UpdatesChecked>(pack_hubs::verbs::JOB_UPDATE, &Nothing {}, home()), UpdatesChecked { refs: 1, proposed: 1, refused: 0 });
    let again = vault.keys_in(&kinds::UPDATE);
    assert!(again.len() == 1 && again != first, "the proposal stands again, at a new key");
}

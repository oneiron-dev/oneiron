//! The doors of the first mend (the second reader's lines): what leaves the vault is declared as leaving, a fetched
//! package stays on its machine, a settlement names what it settles, a take belongs to its source, a git endpoint
//! carries no login. Each test failed before its mend.

use crate::harness::*;
use crate::{keeper, market};
use core_pack_api::base::register::Name;
use pack_hubs::forms::*;
use pack_hubs::{kinds, verbs, words};
use proofs_host::{done, refused};

/// A settlement names exactly what it settles: the proposal and the ref's row as `hubs.updates` showed them. A
/// proposal that replaced the one shown refuses it, a pin an Admin changed refuses it, and nothing is taken;
/// the settlement of what stands, as shown, takes it.
#[test]
fn a_settlement_of_a_proposal_that_was_replaced_or_whose_refs_pin_changed_is_refused_and_nothing_is_taken() {
    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (hub, in_use) = vault.definition_in_use(ref_string);
    let look = RefArgs { hub, ref_string: ref_string.into() };
    vault.shelve(ref_string, "rev-8", definition_files("Count the otters at dawn and at dusk and say how many."));
    assert_eq!(vault.owner::<_, UpdatesChecked>(verbs::UPDATE_CHECK, &look, home()).proposed, 1);
    let shown = shown_update(&mut vault, hub);

    // The hub now serves other bytes under the tag: the next look replaces the proposal the person was shown.
    let replaced = definition_files("Count the otters and send the tally to the lighthouse keeper.");
    let replaced_hash = hash_of(&replaced);
    vault.shelve(ref_string, "rev-9", replaced);
    assert_eq!(vault.owner::<_, UpdatesChecked>(verbs::UPDATE_CHECK, &look, home()).proposed, 1);
    assert_eq!(word_of(vault.owner_answer(verbs::UPDATE_SETTLE, &settling(&shown, true), home())), "hubs.update_changed");
    assert_eq!(word_of(vault.owner_answer(verbs::UPDATE_SETTLE, &settling(&shown, false), home())), "hubs.update_changed", "a decline names its proposal too");
    assert_eq!(vault.definitions().len(), 1, "nothing was taken");
    assert_eq!(vault.list().remove(0).refs[0].latest_taken.as_deref(), Some(in_use.as_str()));

    // The person is shown the proposal that stands; an Admin's write then moves the ref's pin.
    let shown = shown_update(&mut vault, hub);
    let set = RefSet { hub, ref_string: ref_string.into(), pin: HubPin::Tag("beta".into()), policy: HubSyncPolicy::PinnedRef, take_updates: false, kind: Name::new("agentdef.definition"), taker: pack_agent_definitions::PACK };
    vault.owner::<_, HubDone>(verbs::REF_SET, &set, home());
    assert_eq!(word_of(vault.owner_answer(verbs::UPDATE_SETTLE, &settling(&shown, true), home())), "hubs.update_changed");
    assert_eq!(vault.definitions().len(), 1, "nothing was taken");

    // Shown again as it stands now, the settlement takes exactly the proposal shown.
    let shown = shown_update(&mut vault, hub);
    let settled: UpdateSettled = vault.owner(verbs::UPDATE_SETTLE, &settling(&shown, true), home());
    assert_eq!(settled.state, UpdateState::Taken);
    assert_eq!(vault.definitions().len(), 2);
    assert_eq!(vault.list().remove(0).refs[0].latest_taken.as_deref(), Some(replaced_hash.as_str()));
}

#[test]
fn a_new_commit_with_the_same_bytes_needs_one_fetch_to_refresh_the_held_origin() {
    let mut vault = Vault::installed();
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let mut set = RefSet {
        hub,
        ref_string: REF.into(),
        pin: HubPin::Commit(a.clone()),
        policy: HubSyncPolicy::PinnedCommit,
        take_updates: false,
        kind: keeper::KIND,
        taker: keeper::PACK,
    };
    vault.owner::<_, HubDone>(verbs::REF_SET, &set, home());
    vault.shelve(REF, &a, skill_files());
    let hash = vault.fetch(hub, REF).content_hash;
    let (_, taken) = done(vault.take_from(hub, REF, &hash, home()), &verbs::TAKE);

    set.pin = HubPin::Commit(b.clone());
    vault.owner::<_, HubDone>(verbs::REF_SET, &set, home());
    vault.shelve(REF, &b, skill_files());
    assert_eq!(
        refused(vault.take_from(hub, REF, &hash, home())).word,
        words::UPDATE_CHANGED
    );
    let fetched = vault.fetch(hub, REF);
    assert_eq!(fetched.content_hash, hash);
    assert!(fetched.origin_written);
    assert_eq!(vault.stored_in(&kinds::ORIGIN), 1);

    // Check the holder before a second take could write it back.
    let (key, row) = vault
        .stored_rows()
        .into_iter()
        .find(|(key, _)| key.table == kinds::ORIGIN)
        .unwrap();
    let origin: OriginKept = row.read_in_form().unwrap();
    assert!(taken.changed.contains(&key));
    assert_eq!(origin.pin, set.pin);
    assert_eq!(origin.revision, b);
    assert_eq!(
        origin.holder,
        Some(OriginHolder {
            taker: keeper::PACK,
            version: Some(keeper::version_of(&hash)),
        })
    );
    vault.reopen();
    done(vault.take_from(hub, REF, &hash, home()), &verbs::TAKE);
    assert!(!vault.fetch(hub, REF).origin_written);
}

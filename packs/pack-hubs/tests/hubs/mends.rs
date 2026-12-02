//! The doors of the first mend (the second reader's lines): what leaves the vault is declared as leaving, a fetched
//! package stays on its machine, a settlement names what it settles, a take belongs to its source, a git endpoint
//! carries no login. Each test failed before its mend.

use crate::harness::*;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use pack_hubs::forms::*;
use pack_hubs::{hub_key, kinds, verbs, words};

/// The requests the marketplace saw whose path or query holds `words`.
fn seen_holding(vault: &Vault, words: &str) -> usize {
    vault.market.seen().iter().filter(|seen| seen.path.contains(words)).count()
}

/// `hubs.discover` sifts here: the hub is asked what it lists, and the words a person typed stay in the vault.
#[test]
fn a_listing_sifted_by_words_asks_the_hub_what_it_lists_and_sends_none_of_the_words() {
    let mut vault = Vault::installed();
    let (hub, _) = vault.hub_following_the_skill();
    vault.shelve("skills/reed-warbler", "rev-3", skill_files());
    let found: Listing = vault.owner(verbs::DISCOVER, &Discover { hub, query: Some("Warbler".into()) }, home());
    assert_eq!(found.entries, vec![ListedEntry { ref_string: "skills/reed-warbler".into(), name: "reed-warbler".into(), version: "rev-3".into(), content_hash: None }]);
    let seen = vault.market.seen();
    assert_eq!(seen.iter().map(|seen| seen.path.as_str()).collect::<Vec<_>>(), vec!["/v1/packages"], "one request, for the whole listing");
    assert_eq!(seen_holding(&vault, "arbler"), 0, "no request holds the words");
}

/// `hubs.search` sends the words: its declaration says so (a guarded effect, a secret leaving, an answer that is
/// not kept), so no role gives its power, a call under a Grant that names it is held, and the words reach the
/// marketplace only under the Owner's yes, once. The call names the hub's row, whose content goes into the request.
#[test]
fn the_words_of_a_search_reach_the_hub_only_after_the_gates_judgement_of_the_declared_effect() {
    let mut vault = Vault::installed();
    let (hub, _) = vault.hub_following_the_skill();
    vault.shelve("skills/reed-warbler", "rev-3", skill_files());
    let search = Discover { hub, query: Some("warbler".into()) };
    let admin = vault.let_in("admin", Some(home()));
    vault.give(Holder::person(admin.person), Some(roles::ADMIN), &[], Reach::At(home()));
    assert_eq!(word_of(vault.call_as(&admin.key, verbs::SEARCH, &search, home())), "grant.missing_power", "the role gives no power under a guarded effect");
    assert_eq!(word_of(vault.call_as(&admin.key, verbs::SEARCH, &Discover { hub, query: None }, home())), "grant.missing_power");

    vault.give(Holder::person(admin.person), None, &[verbs::SEARCH], Reach::At(home()));
    let frame = ActInput { args: postcard::to_allocvec(&search).expect("plain data"), binds: vec![hub_key(&hub)], ..ActInput::default() };
    let held = vault.call(Some(admin.key.clone()), verbs::SEARCH, frame, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the search waits for the Owner: {held:?}");
    assert!(vault.market.seen().is_empty(), "nothing leaves while it waits");
    vault.confirm_the_one_open_ask();
    let seen: Vec<String> = vault.market.seen().iter().map(|seen| seen.path.clone()).collect();
    assert_eq!(seen, vec!["/v1/packages?q=warbler".to_string()], "under the yes the words leave once");
    assert!(vault.open_asks().is_empty(), "one ask for one search");
    assert!(vault.holding("reed-warbler").is_empty(), "the listing a search answers is kept in no row");

    // Words are what a search sends: with none it is refused by the pack's own word, and nothing more leaves.
    let no_words = vault.owner_answer(verbs::SEARCH, &Discover { hub, query: None }, home());
    let refused = match no_words {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.into_iter().map(|refusal| refusal.word.to_string()).collect(),
        other => vec![word_of(other)],
    };
    assert_eq!(refused, vec![words::ROW_INVALID.to_string()]);
    assert_eq!(vault.market.seen().len(), 1);
}

/// A fetched package waits on the machine that fetched it: a second machine with a full copy is sent the hub's
/// ref and neither the package's row nor its large bytes.
#[test]
fn a_fetched_package_stays_on_the_machine_that_fetched_it_and_neither_its_row_nor_its_bytes_reach_a_second_machine() {
    let mut vault = Vault::installed();
    let (hub, _) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 1, "the machine that fetched holds the row");
    assert_eq!(vault.large_bytes_holding(b"Count the herons").len(), 1, "and its large bytes");
    vault.reopen();

    let arrived: Vec<Name> = second.stored_rows().into_iter().map(|(key, _)| key.table).collect();
    second.reopen();
    assert!(arrived.contains(&kinds::REF), "the full copy carries the hub's followed ref");
    assert!(!arrived.contains(&kinds::PACKAGE), "no package row reached the second machine");
    assert!(second.large_bytes_holding(b"Count the herons").is_empty(), "and none of its large bytes");
}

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

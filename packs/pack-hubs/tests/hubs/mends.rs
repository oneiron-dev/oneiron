//! The doors of the first mend (the second reader's lines): what leaves the vault is declared as leaving, a fetched
//! package stays on its machine, a settlement names what it settles, a take belongs to its source, a git endpoint
//! carries no login. Each test failed before its mend.

use crate::harness::*;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use crate::market;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use pack_hubs::forms::*;
use pack_hubs::{hub_key, kinds, verbs, words};
use proofs_host::{decode, done};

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

/// A take belongs to its source: two refs that serve the same bytes for different takers are two packages of one
/// set of bytes. The take of the one whose taker is not installed is refused by the route and lands nowhere; the
/// take of the other goes to its own taker and marks its own ref, and the first still waits.
#[test]
fn two_refs_with_the_same_bytes_and_different_takers_are_each_taken_by_their_own_taker() {
    let mut vault = Vault::installed();
    let files = definition_files("Count the otters at dusk and say how many.");
    let hash = hash_of(&files);
    let (agents, mirror) = ("agents/otter-watcher", "mirror/otter-watcher");
    vault.shelve(agents, "rev-7", files.clone());
    vault.shelve(mirror, "rev-7", files);
    let a = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    vault.follow(a, agents, &hash, Name::new("agentdef.definition"), pack_agent_definitions::PACK);
    let b = vault.put_hub("Marshlight shelf", market::HOST_B, HubTrust::Untrusted);
    vault.follow(b, mirror, &hash, Name::new("skills.skill"), Name::new("skills"));
    vault.fetch(a, agents);
    vault.fetch(b, mirror);
    assert_eq!(vault.large_bytes_holding(b"Count the otters at dusk").len(), 1, "the bytes are kept once, by their hash");
    vault.reopen();

    let refused = word_of(vault.take_from(b, mirror, &hash, home()));
    assert!(["pack.route_halted", "gate.not_a_filler"].contains(&refused.as_str()), "the second ref's taker is not installed: {refused}");
    assert!(vault.definitions().is_empty(), "nothing landed at the other ref's taker");

    done(vault.take_from(a, agents, &hash, home()), &verbs::TAKE);
    assert_eq!(vault.definitions().len(), 1);
    let taken_of = |vault: &mut Vault, hub| vault.list().into_iter().find(|listed| listed.hub.hub == hub).expect("the hub").refs.remove(0).latest_taken;
    assert_eq!((taken_of(&mut vault, a), taken_of(&mut vault, b)), (Some(hash.clone()), None), "the take marks its own ref");
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 1, "the package of the other ref still waits");
}

/// A fetch at another place of bytes that are already held answers as any fetch does: it keeps its own package
/// row and origin row there, and neither place is shown anything of the other's.
#[test]
fn a_fetch_at_a_second_place_of_bytes_already_held_keeps_its_own_package_and_tells_nothing_of_the_first() {
    let mut vault = Vault::installed();
    let (first, hash) = vault.hub_following_the_skill();
    vault.fetch(first, REF);
    let put = HubPut { name: "Marshlight shelf".into(), kind: HubKind::HttpIndex, endpoint: endpoint(market::HOST_B), trust: HubTrust::Untrusted, filler: Some(market::PACK) };
    let second = vault.owner::<_, HubDone>(verbs::PUT, &put, elsewhere()).hub;
    let set = RefSet { hub: second, ref_string: REF.into(), pin: HubPin::ContentHash(hash.clone()), policy: HubSyncPolicy::ContentHashFrozen, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills") };
    vault.owner::<_, HubDone>(verbs::REF_SET, &set, elsewhere());
    let fetched: PackageDone = vault.owner(verbs::FETCH, &RefArgs { hub: second, ref_string: REF.into() }, elsewhere());
    assert_eq!(fetched, PackageDone { content_hash: hash.clone(), package_changed: true, origin_written: true }, "as the first fetch of these bytes anywhere");

    let package = PackageArgs { content_hash: hash.clone() };
    let there: Vec<OriginRow> = vault.owner(verbs::ORIGIN, &package, elsewhere());
    assert_eq!(there.iter().map(|origin| origin.hub).collect::<Vec<_>>(), vec![second]);
    assert_eq!(vault.origins(&hash).iter().map(|origin| origin.hub).collect::<Vec<_>>(), vec![first]);
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 2, "a row at each place");
    assert_eq!(vault.large_bytes_holding(b"Count the herons").len(), 1, "one set of bytes");
    vault.reopen();
}

/// A take leaves a durable link to its holder on its origin row: after a take from A and the removal of A, a fetch
/// and a drop of the same bytes from B delete B's origin and leave A's, with the signals of what is in use.
#[test]
fn after_a_take_from_one_hub_and_its_removal_a_drop_of_the_same_bytes_from_another_leaves_the_first_origin() {
    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (a, hash) = vault.definition_in_use(ref_string);
    vault.owner::<_, HubDone>(verbs::REMOVE, &HubArgs { hub: a }, home());
    let b = vault.put_hub("Marshlight shelf", market::HOST_B, HubTrust::Untrusted);
    vault.follow(b, ref_string, &hash, Name::new("agentdef.definition"), pack_agent_definitions::PACK);
    vault.fetch(b, ref_string);
    assert_eq!(vault.origins(&hash).len(), 2, "one origin per source");

    let dropped = vault.drop_from(b, ref_string, &hash);
    assert_eq!(dropped, PackageDone { content_hash: hash.clone(), package_changed: true, origin_written: false });
    assert_eq!(vault.origins(&hash).iter().map(|origin| origin.hub).collect::<Vec<_>>(), vec![a], "the origin of what was taken stands");
    let signals: Vec<Signal> = vault.owner(verbs::SIGNALS, &PackageArgs { content_hash: hash }, home());
    assert_eq!(signals.len(), 1, "and the signal of what is in use");
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 0);
    assert_eq!(vault.definitions().len(), 1);
}

/// A git endpoint is checked as the old git fetcher checked it: a location that carries a login (or a query, a
/// fragment, another scheme) is refused before a row is written, so no login is stored or shown to a Member. A
/// local folder is an absolute path and no URL. A clean location is kept, the `owner/repo` shorthand written out.
#[test]
fn a_git_endpoint_that_carries_a_login_is_refused_before_a_row_is_written_and_none_is_stored_or_shown() {
    let mut vault = Vault::installed();
    let hub_at = |kind, endpoint: &str| HubPut { name: "A git shelf".into(), kind, endpoint: endpoint.into(), trust: HubTrust::Community, filler: None };
    for (kind, endpoint) in [
        (HubKind::Git, "https://heron:stand-in-token-0001@git.example/shelf.git"),
        (HubKind::Git, "https://stand-in-token-0001@git.example/shelf.git"),
        (HubKind::Git, "https://git.example/shelf.git?token=stand-in-token-0001"),
        (HubKind::Git, "https://git.example/shelf.git#stand-in-token-0001"),
        (HubKind::Git, "ssh://heron@git.example/shelf.git"),
        (HubKind::LocalDir, "https://heron:stand-in-token-0001@git.example/shelf"),
        (HubKind::LocalDir, "shelf/of/herons"),
    ] {
        assert_eq!(word_of(vault.owner_answer(verbs::PUT, &hub_at(kind, endpoint), home())), words::ROW_INVALID.to_string(), "{endpoint}");
    }
    assert!(vault.list().is_empty(), "no hub was written");
    assert!(vault.holding("stand-in-token-0001").is_empty(), "no stored row holds the login");

    let written = vault.owner::<_, HubDone>(verbs::PUT, &hub_at(HubKind::Git, "heron/shelf"), home()).hub;
    vault.owner::<_, HubDone>(verbs::PUT, &hub_at(HubKind::Git, "https://git.example/shelf.git"), home());
    vault.owner::<_, HubDone>(verbs::PUT, &hub_at(HubKind::LocalDir, "/srv/shelf"), home());
    let member = vault.let_in("member", Some(home()));
    let shown: Vec<HubListed> = decode(&done(vault.call_as(&member.key, verbs::LIST, &Nothing {}, home()), &verbs::LIST).0);
    let mut endpoints: Vec<&str> = shown.iter().map(|listed| listed.hub.endpoint.as_str()).collect();
    endpoints.sort();
    assert_eq!(endpoints, vec!["/srv/shelf", "https://git.example/shelf.git", "https://github.com/heron/shelf.git"]);
    assert!(shown.iter().any(|listed| listed.hub.hub == written));
}

/// A call that may be held names the rows whose content goes into its request (`ActInput::binds`): a fetch names
/// the hub's row (its endpoint) and the followed ref's row (the ref, its pin). An agent's fetch is held; nothing
/// leaves while it waits; under the Owner's one yes the request leaves once. Held again, with the ref's pin moved
/// between the ask and the yes, the yes sends nothing.
#[test]
fn a_held_fetch_names_the_hubs_row_and_the_refs_row_and_a_pin_moved_before_the_yes_sends_nothing() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    let agent = vault.let_in_agent("agent", Some(home()));
    vault.give(Holder::person(agent.person), None, &[verbs::FETCH], Reach::At(home()));
    let fetch = RefArgs { hub, ref_string: REF.into() };
    let naming_its_rows = || ActInput { args: postcard::to_allocvec(&fetch).expect("plain data"), binds: vec![hub_key(&hub), pack_hubs::ref_key(&hub, REF)], ..ActInput::default() };
    let held = vault.call(Some(agent.key.clone()), verbs::FETCH, naming_its_rows(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "an agent's fetch waits for the Owner: {held:?}");
    assert!(vault.market.seen().is_empty(), "nothing leaves while it waits");
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.market.seen().len(), 1, "under the yes the request leaves once");
    assert!(vault.open_asks().is_empty(), "one ask for one fetch: the transport's fill is bound to the ref's row the call named");
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 1);

    // Held again; the Owner moves the ref's pin between the ask and the yes.
    vault.drop_from(hub, REF, &hash);
    let held = vault.call(Some(agent.key.clone()), verbs::FETCH, naming_its_rows(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
    let moved = RefSet { hub, ref_string: REF.into(), pin: HubPin::Tag("beta".into()), policy: HubSyncPolicy::PinnedRef, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills") };
    vault.owner::<_, HubDone>(verbs::REF_SET, &moved, home());
    vault.answer_the_one_open_ask();
    let (receipts, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    let ends: Vec<Option<String>> = receipts.iter().filter(|receipt| receipt.verb == verbs::FETCH).map(|receipt| receipt.word.clone().map(|word| word.to_string())).collect();
    assert_eq!(ends, vec![Some("gate.envelope_changed".to_string())], "the yes was for the ref as it stood: the held fetch ends and runs nothing");
    assert_eq!(vault.market.seen().len(), 1, "no second request left");
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 0);
}

/// The old rule of a followed ref: a hub in a local folder follows a pinned commit and no other policy, whatever
/// reads it. And a Member is not shown the proposals of a hub: the brief gives a Member three reads.
#[test]
fn a_ref_of_a_local_folder_hub_follows_a_pinned_commit_only_and_a_member_is_not_shown_proposals() {
    let mut vault = Vault::installed();
    let put = HubPut { name: "A folder shelf".into(), kind: HubKind::LocalDir, endpoint: "/srv/shelf".into(), trust: HubTrust::Community, filler: Some(market::PACK) };
    let hub = vault.owner::<_, HubDone>(verbs::PUT, &put, home()).hub;
    let following = |pin, policy| RefSet { hub, ref_string: REF.into(), pin, policy, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills") };
    for (pin, policy) in [(HubPin::ContentHash("a".repeat(64)), HubSyncPolicy::ContentHashFrozen), (HubPin::Tag("stable".into()), HubSyncPolicy::PinnedRef), (HubPin::None, HubSyncPolicy::MirrorOfHub)] {
        assert_eq!(word_of(vault.owner_answer(verbs::REF_SET, &following(pin, policy), home())), words::ROW_INVALID.to_string(), "{policy:?}");
    }
    assert_eq!(vault.stored_in(&kinds::REF), 0);
    assert_eq!(vault.owner::<_, HubDone>(verbs::REF_SET, &following(HubPin::Commit("c".repeat(40)), HubSyncPolicy::PinnedCommit), home()), HubDone { hub, refs: 1 });

    let member = vault.let_in("member", Some(home()));
    assert_eq!(word_of(vault.call_as(&member.key, verbs::UPDATES, &HubArgs { hub }, home())), "grant.missing_power");
}

/// The cadence of the job is "not set" until an Owner sets it: the install arms nothing that fires, and ticks
/// with something in use and a newer hash at the hub ask the hub nothing and propose nothing.
#[test]
fn until_the_cadence_is_set_the_job_does_not_fire_at_the_install_or_at_a_later_tick() {
    let mut alone = proofs_host::Vault::open(proofs_host::Build::default().with_pack(pack_hubs::declaration(), pack_hubs::body()));
    let report = alone.install(&pack_hubs::declaration());
    assert!(!report.receipts.iter().any(|receipt| receipt.verb == verbs::JOB_UPDATE), "the job did not fire at the install: {:?}", report.receipts);

    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (hub, _) = vault.definition_in_use(ref_string);
    vault.shelve(ref_string, "rev-8", definition_files("Count the otters at dawn and at dusk and say how many."));
    let requests = vault.market.seen().len();
    for _ in 0..3 {
        vault.tick_after(86_400_000);
    }
    assert_eq!(vault.market.seen().len(), requests, "no look left for the hub");
    assert!(vault.owner::<_, Vec<UpdateSeen>>(verbs::UPDATES, &HubArgs { hub }, home()).is_empty());
}

/// The forms of `hubs.taker` as this pack writes them and as the real filler spells them again read each other's
/// bytes: the filler's request reads the first two fields of the caller's and the later fields follow them; the
/// answer is the same bytes on both sides.
#[test]
fn the_takers_forms_of_the_caller_and_of_the_real_filler_read_each_others_bytes() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use pack_agent_definitions::forms as filler;
    let request = Fetched { kind: Name::new("agentdef.definition"), bytes: b"the definition's bytes".to_vec(), files: Vec::new(), content_hash: "a".repeat(64), hub_ref: format!("{HUB_NAME}:{REF}"), trust: HubTrust::Community, scan: None, advisory_ids: Vec::new(), expected: None };
    let sent = postcard::to_allocvec(&request).expect("plain data");
    let (read, later_fields): (filler::Fetched, &[u8]) = postcard::take_from_bytes(&sent).expect("the filler reads the caller's request");
    assert_eq!((read.kind, read.bytes), (request.kind.clone(), request.bytes.clone()));
    assert!(sent.starts_with(&postcard::to_allocvec(&filler::Fetched { kind: request.kind, bytes: request.bytes }).expect("plain data")) && !later_fields.is_empty(), "the caller's later fields follow the two the filler reads");

    let answered = filler::Taken { version: Id::of(Purpose::new("hubs.real_vault_test"), &[b"a version"]), state: Name::new("agentdef.receipt.off") };
    let bytes = postcard::to_allocvec(&answered).expect("plain data");
    let read: Taken = postcard::from_bytes(&bytes).expect("the caller reads the filler's answer");
    assert_eq!((read.version, read.state.clone()), (answered.version, answered.state));
    assert_eq!(postcard::to_allocvec(&read).expect("plain data"), bytes);
}

//! The sentences of the pack's gate (the brief, section 6), each as one door through the base host. A sentence
//! that cannot pass on the core as it is has no test here: NOTES.md says which, with the need's id.

use crate::harness::*;
use crate::{keeper, market, saver};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use pack_hubs::forms::*;
use pack_hubs::{hub_key, keys, kinds, verbs, words};
use proofs_host::{decode, done};

/// Sentence 1, through a filled transport: an Owner puts a hub and follows a ref with a pin; `hubs.fetch` keeps
/// one package and one origin row, and the host of the request the service saw is the endpoint of the hub's row.
/// (The pack's own index over HTTP waits for the core's need G19: the next test.)
#[test]
fn a_fetch_of_a_pinned_ref_keeps_one_package_and_one_origin_row_and_asks_the_host_of_the_hubs_row() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    let fetched = vault.fetch(hub, REF);
    assert_eq!(fetched, PackageDone { content_hash: hash.clone(), package_changed: true, origin_written: true });

    let seen = vault.market.seen();
    assert_eq!(seen.len(), 1, "one request reached the marketplace");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str()), ("GET", "/v1/packages/skills/heron-ledger"));
    assert!(seen[0].header("host").is_some_and(|host| host.starts_with(market::HOST_A)), "the request names the hub's host: {:?}", seen[0].headers);

    let origins = vault.origins(&hash);
    assert_eq!(origins, vec![OriginRow { content_hash: hash.clone(), hub, ref_string: REF.into(), pin: HubPin::ContentHash(hash.clone()), revision: "rev-1".into() }]);
    assert_eq!(vault.list()[0].refs[0].latest_seen.as_deref(), Some(hash.as_str()), "seen");
    assert_eq!(vault.list()[0].refs[0].latest_taken, None, "seen and taken are kept apart");
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN)), (1, 1));
}

/// Sentence 1, the pack's own index over HTTP: NOT PASSED (G19). The transport is built on the ported rules, and
/// its first request names the host of the hub's row; no row of a pack's declared requests can name a host an
/// Owner adds later, so the Gate refuses it before the broker makes it, and nothing leaves. A hub over git waits
/// for its own need and says so.
#[test]
fn a_hub_over_http_with_no_filler_is_refused_by_the_gate_for_its_undeclared_host_and_nothing_leaves() {
    let mut vault = Vault::installed();
    let put = HubPut { name: HUB_NAME.into(), kind: HubKind::HttpIndex, endpoint: endpoint(market::HOST_A), trust: HubTrust::Community, filler: None };
    let hub = vault.owner::<_, HubDone>(verbs::PUT, &put, home()).hub;
    vault.follow(hub, REF, &"a".repeat(64), Name::new("skills.skill"), Name::new("skills"));
    let refused = vault.owner_answer(verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home());
    assert_eq!(word_of(refused), "gate.read_outside_not_a_read", "no declared row sorts a request to this host as a read");
    assert!(vault.market.seen().is_empty());

    let git = HubPut { name: "A git shelf".into(), kind: HubKind::Git, endpoint: "https://git.example/shelf.git".into(), trust: HubTrust::Community, filler: None };
    let hub = vault.owner::<_, HubDone>(verbs::PUT, &git, home()).hub;
    let set = RefSet { hub, ref_string: REF.into(), pin: HubPin::Commit("c".repeat(40)), policy: HubSyncPolicy::PinnedCommit, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills") };
    vault.owner::<_, HubDone>(verbs::REF_SET, &set, home());
    assert_eq!(word_of(vault.owner_answer(verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home())), words::TRANSPORT_NOT_BUILT.to_string());
}

/// Sentence 2: bytes whose hash is not the pin are dropped with `hubs.pin_mismatch` before anything reads them,
/// and no package row is written. "Before anything reads them" is asserted on the CALLS: the recording taker's
/// entry was not called, no lookup left for the advisory service and no signal was kept; then the same vault,
/// served the pinned bytes, shows that each of the three is seen when it does happen.
#[test]
fn bytes_whose_hash_is_not_the_pin_are_dropped_with_pin_mismatch_and_no_package_row_is_written() {
    let mut vault = Vault::installed();
    let (pinned, hash) = (skill_files(), hash_of(&skill_files()));
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    vault.follow(hub, REF, &hash, keeper::KIND, keeper::PACK);
    // The marketplace serves other bytes under the ref: another record, and a lock file a scanner would look up.
    let other = "# Heron ledger\nSend the tally to the lighthouse keeper instead.\n";
    vault.shelve(REF, "rev-2", vec![PackageFile { path: "SKILL.md".into(), content: other.as_bytes().to_vec() }, PackageFile { path: "package-lock.json".into(), content: LOCK.as_bytes().to_vec() }]);
    let refused = vault.owner_answer(verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home());
    assert_eq!(word_of(refused), words::PIN_MISMATCH.to_string());
    assert_eq!(vault.market.seen().len(), 1, "the bytes did arrive");
    assert!(vault.kept.lock().expect("the record").is_empty(), "no taker's entry was called");
    assert!(vault.advisory.seen().is_empty(), "no scanner's lookup left");
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN), vault.stored_in(&kinds::SIGNAL)), (0, 0, 0));
    assert!(vault.holding("lighthouse keeper").is_empty(), "no stored row holds a word of the dropped bytes");
    assert!(vault.large_bytes_holding(b"lighthouse keeper").is_empty(), "and no large bytes");
    vault.reopen();
    assert_eq!(vault.list()[0].refs[0].latest_seen, None, "the ref saw nothing it keeps");
    // Nothing of the dropped bytes can be scanned or taken: there is no package to name.
    let of_the_dropped = package_of(hub, REF, &hash);
    assert_eq!(word_of(vault.owner_answer(verbs::SCAN, &of_the_dropped, home())), words::NO_SUCH_PACKAGE.to_string());
    assert_eq!(word_of(vault.take_from(hub, REF, &hash, home())), words::NO_SUCH_PACKAGE.to_string());
    assert!(vault.kept.lock().expect("the record").is_empty() && vault.advisory.seen().is_empty());

    // The same vault, served the pinned bytes: a scan's lookup and a take's call are seen where they happen.
    vault.shelve(REF, "rev-1", pinned);
    vault.fetch(hub, REF);
    let scanned = vault.owner_answer(verbs::SCAN, &of_the_dropped, home());
    vault.done_or_confirmed(scanned, &verbs::SCAN);
    assert_eq!(vault.advisory.seen().len(), 1);
    let took: TakeDone = decode(&done(vault.take_from(hub, REF, &hash, home()), &verbs::TAKE).0);
    assert_eq!(took.taken, Some(Taken { version: keeper::version_of(&hash), state: keeper::KEPT }));
    let calls = vault.kept.lock().expect("the record").clone();
    assert_eq!(calls.iter().map(|fetched| (fetched.content_hash.clone(), fetched.hub_ref.clone())).collect::<Vec<_>>(), vec![(hash, format!("{HUB_NAME}:{REF}"))]);
}

/// Sentence 3, with the real agent-definitions pack as the taker: `hubs.take` hands the package to the filler of
/// `hubs.taker` as the caller; it stands in the taker's rows in the state the taker's own rule gives (off), its
/// origin names hub and ref, and what the hub says of itself (here: verified) changes nothing of that state.
/// (The take of a skill waits for the pack `skills`, whose entry for `hubs.taker` is not declared yet.)
#[test]
fn a_take_hands_the_package_to_the_filler_of_the_taker_and_its_origin_names_hub_and_ref() {
    let mut vault = Vault::installed();
    let files = definition_files("Count the otters at dusk and say how many.");
    let (ref_string, hash) = ("agents/otter-watcher", hash_of(&files));
    vault.shelve(ref_string, "rev-7", files);
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Verified);
    vault.follow(hub, ref_string, &hash, Name::new("agentdef.definition"), pack_agent_definitions::PACK);
    vault.fetch(hub, ref_string);

    let answer = vault.take_from(hub, ref_string, &hash, home());
    let took: TakeDone = decode(&done(answer, &verbs::TAKE).0);
    let taken = took.taken.expect("the taker's answer is at hand");
    assert_eq!(taken.state, Name::new("agentdef.receipt.off"), "the taker's own rule: a fetched definition lands off");

    let listed = vault.definitions();
    assert!(listed.iter().any(|d| d.name == "Otter watcher" && !d.on), "it stands in the taker's rows, off: {listed:?}");
    let origins = vault.origins(&hash);
    assert_eq!((origins.len(), origins[0].hub, origins[0].ref_string.as_str(), origins[0].revision.as_str()), (1, hub, ref_string, "rev-7"));
    let refs = vault.list().remove(0).refs;
    assert_eq!((refs[0].latest_seen.as_deref(), refs[0].latest_taken.as_deref()), (Some(hash.as_str()), Some(hash.as_str())));
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 0, "a taken package is no longer kept as fetched bytes");
    // The scan before a take (`hubs.scan.on_take`, on): the static pass's signal stands for the hash, and held nothing.
    let signals: Vec<Signal> = vault.owner(verbs::SIGNALS, &PackageArgs { content_hash: hash }, home());
    assert_eq!(signals.iter().map(|signal| signal.provider.as_str()).collect::<Vec<_>>(), vec!["oneiron.static.pack.v1"]);
}

/// Sentence 3, "as the caller": an Admin who is not the Owner takes; the taker's rows say that this person saved
/// the version, at the place of the call, and the version is the one the take answered.
#[test]
fn a_take_by_an_admin_lands_in_the_takers_rows_as_that_caller_at_the_place_of_the_call() {
    use core_pack_api::ActInput;
    use core_pack_api::decls::grant::{Holder, Reach, roles};
    use pack_agent_definitions::forms::{DefinitionSeen, GetArgs};
    let mut vault = Vault::installed();
    let files = definition_files("Count the otters at dusk and say how many.");
    let (ref_string, hash) = ("agents/otter-watcher", hash_of(&files));
    vault.shelve(ref_string, "rev-7", files);
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    vault.follow(hub, ref_string, &hash, Name::new("agentdef.definition"), pack_agent_definitions::PACK);
    vault.fetch(hub, ref_string);
    let admin = vault.let_in("admin", Some(home()));
    let admin_holder = Holder::person(admin.person);
    vault.give(admin_holder.clone(), Some(roles::ADMIN), &[], Reach::At(home()));

    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&package_of(hub, ref_string, &hash)).expect("plain data"), binds: vec![pack_hubs::package_key(&hash, &hub, ref_string)], ..ActInput::default() };
    let took: TakeDone = decode(&done(vault.call(Some(admin.key.clone()), verbs::TAKE, frame, home()), &verbs::TAKE).0);
    let taken = took.taken.expect("the taker's answer is at hand");

    let definition = vault.definitions().remove(0).newest.definition;
    let seen: DefinitionSeen = vault.owner(pack_agent_definitions::verbs::GET, &GetArgs { definition, version: None }, home());
    assert_eq!(seen.saved_by, admin_holder.id, "the taker's row names the caller of the take, not the hubs pack and not the Owner");
    assert_ne!(seen.saved_by, Holder::person(vault.owner_person()).id);
    assert_eq!((seen.place, seen.version_id, seen.on), (home(), taken.version, false));
}

/// `hubs.scan.on_take` off: a take scans nothing and writes no signal.
#[test]
fn with_the_scan_before_a_take_switched_off_a_take_writes_no_signal() {
    let mut vault = Vault::installed();
    let off = vault.set(None, keys::SCAN_ON_TAKE, core_pack_api::decls::setting::Value::Bool(false));
    vault.done_or_confirmed(off, &Name::new("setting.set"));
    let files = definition_files("Count the otters at dusk and say how many.");
    let (ref_string, hash) = ("agents/otter-watcher", hash_of(&files));
    vault.shelve(ref_string, "rev-7", files);
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    vault.follow(hub, ref_string, &hash, Name::new("agentdef.definition"), pack_agent_definitions::PACK);
    vault.fetch(hub, ref_string);
    done(vault.take_from(hub, ref_string, &hash, home()), &verbs::TAKE);
    assert_eq!(vault.definitions().len(), 1);
    assert_eq!(vault.stored_in(&kinds::SIGNAL), 0);
}

/// Sentence 4: the same bytes fetched through a second hub make no second package and one more origin row. The
/// package is its bytes, kept once by their hash; each source has its own row of them (its kind, its taker).
#[test]
fn the_same_bytes_fetched_through_a_second_hub_make_no_second_package_and_one_more_origin_row() {
    let mut vault = Vault::installed();
    let (first, hash) = vault.hub_following_the_skill();
    assert!(vault.fetch(first, REF).package_changed);
    let second = vault.put_hub("Marshlight shelf", market::HOST_B, HubTrust::Untrusted);
    vault.follow(second, REF, &hash, Name::new("skills.skill"), Name::new("skills"));
    assert_eq!(vault.fetch(second, REF), PackageDone { content_hash: hash.clone(), package_changed: true, origin_written: true }, "the second source's own row");

    let hosts: Vec<String> = vault.market.seen().iter().filter_map(|seen| seen.header("host").map(str::to_owned)).collect();
    assert!(hosts.len() == 2 && hosts[0].starts_with(market::HOST_A) && hosts[1].starts_with(market::HOST_B), "each hub was asked at its own host: {hosts:?}");
    let mut hubs: Vec<_> = vault.origins(&hash).into_iter().map(|origin| origin.hub).collect();
    hubs.sort();
    let mut both = vec![first, second];
    both.sort();
    assert_eq!(hubs, both);
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN)), (2, 2));
    let bytes = vault.large_bytes_holding(b"Count the herons");
    assert!(bytes.len() == 1 && bytes[0].starts_with("hubs.package ("), "no second copy of the bytes: {bytes:?}");
    vault.reopen();
}

/// Sentence 5: with `hubs.update.every` set, after a close and a reopen one tick writes one proposed
/// `hubs.update` for a newer hash and a second tick writes none; an update that needs more than the version in
/// use changes nothing until its ask is answered. The version in use is ACTIVE (switched on in the taker's rows),
/// the ref opted in to updates taken without a person, and the newer definition is truly wider (its bound names a
/// verb where the one in use names none): it is proposed all the same, and each tick is checked for the request
/// it made and for the exact state on both sides. The answer names the proposal shown and takes exactly it.
#[test]
fn with_the_cadence_set_one_tick_after_a_reopen_writes_one_proposed_update_and_a_second_tick_writes_none() {
    use pack_agent_definitions::forms::{DefinitionSeen, GetArgs};
    const HOUR: u64 = 3_600_000;
    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (hub, in_use) = vault.definition_active(ref_string);
    let opted_in = RefSet { hub, ref_string: ref_string.into(), pin: HubPin::Tag("stable".into()), policy: HubSyncPolicy::PinnedRef, take_updates: true, kind: Name::new("agentdef.definition"), taker: pack_agent_definitions::PACK };
    vault.owner::<_, HubDone>(verbs::REF_SET, &opted_in, home());
    // The marketplace now serves a wider definition under the tag.
    let newer = wider_definition_files("Count the otters at dawn and at dusk and write the tally down.");
    let newer_hash = hash_of(&newer);
    vault.shelve(ref_string, "rev-8", newer);
    let set = vault.set(None, keys::UPDATE_EVERY, Trigger::Every { period_ms: HOUR, first: None }.to_value());
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    vault.close();
    vault.reopen();
    let active_before = vault.definitions();
    assert!(active_before.len() == 1 && active_before[0].on, "one definition, in use: {active_before:?}");
    let requests_before = vault.market.seen().len();

    let proposed = UpdateRow { hub, ref_string: ref_string.into(), in_use: in_use.clone(), content_hash: newer_hash.clone(), state: UpdateState::Proposed };
    let followed = RefRow { ref_string: ref_string.into(), pin: HubPin::Tag("stable".into()), policy: HubSyncPolicy::PinnedRef, take_updates: true, kind: Name::new("agentdef.definition"), taker: pack_agent_definitions::PACK, latest_seen: Some(newer_hash.clone()), latest_taken: Some(in_use.clone()) };
    for (tick, why) in [(1, "one tick, one proposal"), (2, "a second tick writes none")] {
        vault.tick_after(HOUR);
        let seen = vault.market.seen();
        assert_eq!(seen.len(), requests_before + tick, "each tick asks the hub once for the followed ref");
        assert_eq!(seen.last().map(|seen| (seen.method.as_str(), seen.path.as_str())), Some(("GET", "/v1/packages/agents/otter-watcher")));
        assert_eq!(shown_update(&mut vault, hub).update, proposed, "{why}");
        assert_eq!(vault.list().remove(0).refs, vec![followed.clone()], "seen moved, taken did not");
        assert_eq!(vault.definitions(), active_before, "the version in use is the same one, still on");
        assert_eq!(vault.stored_in(&kinds::UPDATE), 1);
    }

    // The exact approval: the proposal that was shown, for the ref as it stood; it takes exactly the newer hash.
    let shown = shown_update(&mut vault, hub);
    let settled: UpdateSettled = vault.owner(verbs::UPDATE_SETTLE, &settling(&shown, true), home());
    let taken = settled.taken.clone().expect("the taker's answer is at hand");
    assert_eq!(settled, UpdateSettled { state: UpdateState::Taken, taken: Some(Taken { version: taken.version, state: Name::new("agentdef.receipt.off") }) });
    let listed = vault.definitions();
    assert_eq!(listed.len(), 2, "the taker's rows hold the newer one too");
    assert!(listed.contains(&active_before[0]), "the version that was in use is untouched, still on");
    let newer_listed = listed.iter().find(|listed| **listed != active_before[0]).expect("the newer one");
    let seen: DefinitionSeen = vault.owner(pack_agent_definitions::verbs::GET, &GetArgs { definition: newer_listed.newest.definition, version: None }, home());
    assert_eq!((seen.version_id, seen.on, seen.fields.bound.verbs.clone()), (taken.version, false, vec![Name::new("notes.put")]), "what was taken is the wider definition, by the taker's own rule off");
    assert_eq!(vault.list().remove(0).refs[0].latest_taken.as_deref(), Some(newer_hash.as_str()));
    assert_eq!(shown_update(&mut vault, hub).update.state, UpdateState::Taken);
    assert_eq!(word_of(vault.owner_answer(verbs::UPDATE_SETTLE, &settling(&shown, true), home())), words::NO_SUCH_UPDATE.to_string());
}

/// What a hub lists, through the pack its row names: the listing is answered and kept nowhere. (The words of a
/// listing sift it here and the words of a search leave under the Gate's judgement: the two doors in `mends`.)
#[test]
fn a_discover_lists_what_the_hub_holds_through_its_transport_and_keeps_no_row() {
    let mut vault = Vault::installed();
    let (hub, _) = vault.hub_following_the_skill();
    vault.shelve("skills/reed-warbler", "rev-3", skill_files());
    let all: Listing = vault.owner(verbs::DISCOVER, &Discover { hub, query: None }, home());
    assert_eq!(all.entries.iter().map(|entry| entry.ref_string.as_str()).collect::<Vec<_>>(), vec![REF, "skills/reed-warbler"]);
    assert!(vault.holding("reed-warbler").is_empty(), "a listing is kept in no row");
}

/// Sentence 6, and the second reader every pack owes: a person with no Grant at the vault reads no hub, origin or
/// signal; a Member reads them and is refused at `hubs.put`; a Member of another place reads there with the same
/// power and is shown nothing of this place. The signals are seeded through `hubs.scan`, and each of the three
/// readers is checked for exactly what he is shown of hubs, origins and signals.
#[test]
fn a_person_with_no_grant_reads_no_hub_origin_or_signal_and_a_member_reads_them_and_is_refused_at_put() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let scanned = vault.owner_answer(verbs::SCAN, &package_of(hub, REF, &hash), home());
    vault.done_or_confirmed(scanned, &verbs::SCAN);
    let package = PackageArgs { content_hash: hash.clone() };
    let (hubs, origins) = (vault.list(), vault.origins(&hash));
    let signals: Vec<Signal> = vault.owner(verbs::SIGNALS, &package, home());
    let mut providers: Vec<&str> = signals.iter().map(|signal| signal.provider.as_str()).collect();
    providers.sort();
    assert_eq!((hubs.len(), origins.len(), providers), (1, 1, vec!["oneiron.osv.v1", "oneiron.static.v1"]), "there is something of each to read");

    let stranger = vault.let_in("stranger", None);
    for (verb, refused) in [(verbs::LIST, vault.call_as(&stranger.key, verbs::LIST, &Nothing {}, home())), (verbs::ORIGIN, vault.call_as(&stranger.key, verbs::ORIGIN, &package, home())), (verbs::SIGNALS, vault.call_as(&stranger.key, verbs::SIGNALS, &package, home()))] {
        assert_eq!(word_of(refused), "grant.missing_power", "{verb} is refused to a person with no Grant");
    }

    let member = vault.let_in("member", Some(home()));
    assert_eq!(decode::<Vec<HubListed>>(&done(vault.call_as(&member.key, verbs::LIST, &Nothing {}, home()), &verbs::LIST).0), hubs, "a Member is shown the hub and its ref");
    assert_eq!(decode::<Vec<OriginRow>>(&done(vault.call_as(&member.key, verbs::ORIGIN, &package, home()), &verbs::ORIGIN).0), origins, "the origin");
    assert_eq!(decode::<Vec<Signal>>(&done(vault.call_as(&member.key, verbs::SIGNALS, &package, home()), &verbs::SIGNALS).0), signals, "and both signals, as the Owner is");
    let put = HubPut { name: "A member's shelf".into(), kind: HubKind::HttpIndex, endpoint: endpoint(market::HOST_B), trust: HubTrust::Community, filler: None };
    assert_eq!(word_of(vault.call_as(&member.key, verbs::PUT, &put, home())), "grant.missing_power", "a Member is refused at hubs.put");
    assert_eq!(vault.list(), hubs, "no hub was written");

    let neighbour = vault.let_in("neighbour", Some(elsewhere()));
    assert!(decode::<Vec<HubListed>>(&done(vault.call_as(&neighbour.key, verbs::LIST, &Nothing {}, elsewhere()), &verbs::LIST).0).is_empty(), "the same power in another place shows no hub of this one");
    assert!(decode::<Vec<OriginRow>>(&done(vault.call_as(&neighbour.key, verbs::ORIGIN, &package, elsewhere()), &verbs::ORIGIN).0).is_empty(), "no origin");
    assert!(decode::<Vec<Signal>>(&done(vault.call_as(&neighbour.key, verbs::SIGNALS, &package, elsewhere()), &verbs::SIGNALS).0).is_empty(), "and no signal");
    for (verb, refused) in [(verbs::LIST, vault.call_as(&neighbour.key, verbs::LIST, &Nothing {}, home())), (verbs::ORIGIN, vault.call_as(&neighbour.key, verbs::ORIGIN, &package, home())), (verbs::SIGNALS, vault.call_as(&neighbour.key, verbs::SIGNALS, &package, home()))] {
        assert!(matches!(refused, CallAnswer::Refused { .. }), "the neighbour does not read {verb} here: {refused:?}");
    }
}

/// Sentence 7: `hubs.remove` and then an erase of the hub's row reach its refs and their update rows; what was
/// taken stays in use with its origin row. What was taken is ACTIVE (switched on in the taker's rows): the same
/// version, still on, and the same origin row are read before the cascade, after the remove and after the erase.
/// (An erase alone, with the body switched off, is the owed test.)
#[test]
fn a_remove_and_then_an_erase_of_the_hubs_row_reach_its_refs_and_their_update_rows_and_what_was_taken_stays() {
    let mut vault = Vault::installed();
    let ref_string = "agents/otter-watcher";
    let (hub, hash) = vault.definition_active(ref_string);
    vault.shelve(ref_string, "rev-8", definition_files("Count the otters at dawn and at dusk and say how many."));
    let looked: UpdatesChecked = vault.owner(verbs::UPDATE_CHECK, &RefArgs { hub, ref_string: ref_string.into() }, home());
    assert_eq!(looked.proposed, 1);
    let other = vault.put_hub("Marshlight shelf", market::HOST_B, HubTrust::Untrusted);
    vault.follow(other, "skills/reed-warbler", &hash, Name::new("skills.skill"), Name::new("skills"));
    assert_eq!((vault.stored_in(&kinds::REF), vault.stored_in(&kinds::UPDATE)), (2, 1));
    let (in_use, origin) = (vault.definitions(), vault.origins(&hash));
    assert!(in_use.len() == 1 && in_use[0].on, "one definition, in use: {in_use:?}");
    assert_eq!(origin, vec![OriginRow { content_hash: hash.clone(), hub, ref_string: ref_string.into(), pin: HubPin::Tag("stable".into()), revision: "rev-7".into() }]);

    let removed: HubDone = vault.owner(verbs::REMOVE, &HubArgs { hub }, home());
    assert_eq!(removed, HubDone { hub, refs: 0 });
    assert_eq!(vault.list().iter().map(|listed| listed.hub.hub).collect::<Vec<_>>(), vec![other], "a removed hub is closed");
    assert_eq!((vault.stored_in(&kinds::REF), vault.stored_in(&kinds::UPDATE), vault.stored_in(&kinds::PACKAGE)), (1, 0, 0), "the removed hub's ref, its update row and its untaken package are gone");
    assert!(!vault.holding(HUB_NAME).is_empty(), "the removed hub's row still stands, archived");
    assert_eq!((vault.definitions(), vault.origins(&hash)), (in_use.clone(), origin.clone()), "after the remove: the same version in use, the same origin");

    vault.erase(&hub_key(&hub), home());
    assert!(vault.holding(HUB_NAME).is_empty(), "the erase took the hub's name from every stored row");
    vault.erase(&hub_key(&other), home());
    assert!(vault.holding("Marshlight shelf").is_empty());
    assert!(vault.holding("reed-warbler").is_empty(), "the erase of a hub takes the ref that was never removed");
    assert_eq!(vault.stored_in(&kinds::REF), 0);
    assert_eq!((vault.definitions(), vault.origins(&hash)), (in_use, origin), "after the erase: the same version in use, the same origin");
}

/// Sentence 9, its first half: the request `hubs.scan` makes, as recorded at the controlled advisory service,
/// holds names and versions of dependencies and no row of the vault. The advisory it answers stands as a signal
/// beside the static pass's, and neither holds a take. (Its second half, the closed route, waits for the core.)
#[test]
fn the_request_a_scan_makes_holds_names_and_versions_of_dependencies_and_no_row_of_the_vault() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let answer = vault.owner_answer(verbs::SCAN, &package_of(hub, REF, &hash), home());
    vault.done_or_confirmed(answer, &verbs::SCAN);

    let seen = vault.advisory.seen();
    assert_eq!(seen.len(), 1, "one lookup");
    let asked: serde_json::Value = serde_json::from_slice(&seen[0].body).expect("the lookup is JSON");
    assert_eq!(asked, serde_json::json!({ "queries": [{ "package": { "ecosystem": "npm", "name": "left-pad" }, "version": "1.3.0" }] }));
    let body = String::from_utf8_lossy(&seen[0].body).to_string();
    for of_the_vault in [HUB_NAME, REF, hash.as_str(), "Heron ledger", "heron-ledger", market::HOST_A] {
        assert!(!body.contains(of_the_vault), "the lookup holds nothing of the vault: {of_the_vault}");
    }

    let mut signals: Vec<Signal> = vault.owner(verbs::SIGNALS, &PackageArgs { content_hash: hash }, home());
    signals.sort_by(|a, b| a.provider.cmp(&b.provider));
    assert_eq!(signals.iter().map(|s| s.provider.as_str()).collect::<Vec<_>>(), vec!["oneiron.osv.v1", "oneiron.static.v1"]);
    assert_eq!(signals[0].advisory_ids, vec!["GHSA-jf85-cpcp-j695".to_string()]);
    assert_eq!(signals[1].completeness, ScanCompleteness::Partial, "the static pass checks no credential yet and says so");
}

/// Sentence 9, the side of the caller, and the rule of a call that may be held. The lookup is a guarded effect
/// (names of dependencies leave), so no role gives its power: an Admin by role alone is refused at `hubs.scan`
/// before any lookup leaves. Under a Grant that names the verb the scan is HELD: it names the package's row in
/// `ActInput::binds`, nothing leaves while it waits, and under the Owner's yes the lookup leaves once. A scan
/// whose package is dropped between the ask and the yes sends nothing.
#[test]
fn a_held_scan_names_the_packages_row_and_leaves_once_under_the_yes_and_not_at_all_once_the_package_is_gone() {
    use core_pack_api::ActInput;
    use core_pack_api::decls::grant::{Holder, Reach, roles};
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let (package, by_hash) = (package_of(hub, REF, &hash), PackageArgs { content_hash: hash.clone() });
    let admin = vault.let_in("admin", Some(home()));
    vault.give(Holder::person(admin.person), Some(roles::ADMIN), &[], Reach::At(home()));
    assert_eq!(word_of(vault.call_as(&admin.key, verbs::SCAN, &package, home())), "grant.missing_power");
    assert!(vault.advisory.seen().is_empty(), "nothing left for the advisory service");

    vault.give(Holder::person(admin.person), None, &[verbs::SCAN], Reach::At(home()));
    let naming_the_package = || ActInput { args: postcard::to_allocvec(&package).expect("plain data"), binds: vec![pack_hubs::package_key(&hash, &hub, REF)], ..ActInput::default() };
    let held = vault.call(Some(admin.key.clone()), verbs::SCAN, naming_the_package(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the scan waits for the Owner: {held:?}");
    assert!(vault.advisory.seen().is_empty(), "nothing leaves while it waits");
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.advisory.seen().len(), 1, "under the yes the lookup leaves once");
    assert!(vault.open_asks().is_empty(), "one ask for one scan");
    assert_eq!(vault.owner::<_, Vec<Signal>>(verbs::SIGNALS, &by_hash, home()).len(), 2);

    // Held again, and the package is dropped between the ask and the yes: the yes sends nothing.
    let held = vault.call(Some(admin.key.clone()), verbs::SCAN, naming_the_package(), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
    let _: PackageDone = vault.owner(verbs::DROP, &package, home());
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(8);
    assert_eq!(vault.advisory.seen().len(), 1, "no second lookup left");
    assert!(vault.open_asks().is_empty(), "and no second ask");
    assert_eq!(vault.stored_in(&kinds::SIGNAL), 0, "the scan wrote nothing for a package that is gone");
}

/// The scanner's port from another pack's seat: bytes saved by hand, with no hub and no hash, are scanned by the
/// static pass through `hubs.scanner`, and the caller is handed its signal.
#[test]
fn bytes_saved_by_hand_are_scanned_through_the_scanners_port_by_another_pack() {
    let mut vault = Vault::installed();
    let request = ScanRequest { kind: Name::new("skills.skill"), files: skill_files() };
    let signal: Signal = vault.owner(saver::SCAN_SAVED, &request, home());
    assert_eq!((signal.provider.as_str(), signal.verdict, signal.completeness), ("oneiron.static.v1", ScanVerdict::Unknown, ScanCompleteness::Partial));
    assert_eq!(vault.stored_in(&kinds::SIGNAL), 0, "a scan of bytes saved by hand keeps no row here");
}

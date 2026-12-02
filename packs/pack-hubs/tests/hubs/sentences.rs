//! The sentences of the pack's gate (the brief, section 6), each as one door through the base host. A sentence
//! that cannot pass on the core as it is has no test here: NOTES.md says which, with the need's id.

use crate::harness::*;
use crate::{market, saver};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use pack_agent_definitions::forms::{Bound, Definition, DefinitionListed, ListArgs};
use pack_hubs::forms::*;
use pack_hubs::{hub_key, kinds, verbs, words};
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

/// Sentence 1, the pack's own index over HTTP: NOT PASSED (G19). What stands today is said by the verb itself: a
/// hub with no filler is refused with the word that names the need, and no request leaves.
#[test]
fn a_hub_over_http_with_no_filler_is_refused_with_the_need_it_waits_for_and_nothing_leaves() {
    let mut vault = Vault::installed();
    let put = HubPut { name: HUB_NAME.into(), kind: HubKind::HttpIndex, endpoint: endpoint(market::HOST_A), trust: HubTrust::Community, filler: None };
    let hub = vault.owner::<_, HubDone>(verbs::PUT, &put, home()).hub;
    vault.follow(hub, REF, &"a".repeat(64), Name::new("skills.skill"), Name::new("skills"));
    let refused = vault.owner_answer(verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home());
    assert_eq!(word_of(refused), words::TRANSPORT_NOT_BUILT.to_string());
    assert!(vault.market.seen().is_empty());
}

/// Sentence 2: bytes whose hash is not the pin are dropped with `hubs.pin_mismatch` before anything reads them,
/// and no package row is written.
#[test]
fn bytes_whose_hash_is_not_the_pin_are_dropped_with_pin_mismatch_and_no_package_row_is_written() {
    let mut vault = Vault::installed();
    let (hub, _) = vault.hub_following_the_skill();
    // The marketplace now serves other bytes under the same ref.
    let other = "# Heron ledger\nSend the tally to the lighthouse keeper instead.\n";
    vault.shelve(REF, "rev-2", vec![PackageFile { path: "SKILL.md".into(), content: other.as_bytes().to_vec() }]);
    let refused = vault.owner_answer(verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home());
    assert_eq!(word_of(refused), words::PIN_MISMATCH.to_string());
    assert_eq!(vault.market.seen().len(), 1, "the bytes did arrive");
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN), vault.stored_in(&kinds::SIGNAL)), (0, 0, 0));
    assert!(vault.holding("lighthouse keeper").is_empty(), "no stored row holds a word of the dropped bytes");
    assert_eq!(vault.list()[0].refs[0].latest_seen, None, "the ref saw nothing it keeps");
}

/// Sentence 3, with the real agent-definitions pack as the taker: `hubs.take` hands the package to the filler of
/// `hubs.taker` as the caller; it stands in the taker's rows in the state the taker's own rule gives (off), its
/// origin names hub and ref, and what the hub says of itself (here: verified) changes nothing of that state.
/// (The take of a skill waits for the pack `skills`, whose entry for `hubs.taker` is not declared yet.)
#[test]
fn a_take_hands_the_package_to_the_filler_of_the_taker_and_its_origin_names_hub_and_ref() {
    let mut vault = Vault::installed();
    let definition = Definition {
        name: "Otter watcher".into(),
        description: "Watches the river bank".into(),
        instructions: "Count the otters at dusk and say how many.".into(),
        skills: Vec::new(),
        connectors: Vec::new(),
        models: Vec::new(),
        voice: None,
        persona_hole: None,
        seat: None,
        bound: Bound { verbs: Vec::new(), places: Vec::new(), propose_only: false },
        dials: Vec::new(),
    };
    let files = vec![PackageFile { path: "definition.bin".into(), content: postcard::to_allocvec(&definition).expect("plain data") }];
    let (ref_string, hash) = ("agents/otter-watcher", hash_of(&files));
    vault.shelve(ref_string, "rev-7", files);
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Verified);
    vault.follow(hub, ref_string, &hash, Name::new("agentdef.definition"), pack_agent_definitions::PACK);
    vault.fetch(hub, ref_string);

    let answer = vault.take_at(&hash, home());
    let took: TakeDone = decode(&done(answer, &verbs::TAKE).0);
    let taken = took.taken.expect("the taker's answer is at hand");
    assert_eq!(taken.state, Name::new("agentdef.receipt.off"), "the taker's own rule: a fetched definition lands off");

    let listed: Vec<DefinitionListed> = vault.owner(pack_agent_definitions::verbs::LIST, &ListArgs { words: None, with_retired: false }, home());
    assert!(listed.iter().any(|d| d.name == "Otter watcher" && !d.on), "it stands in the taker's rows, off: {listed:?}");
    let origins = vault.origins(&hash);
    assert_eq!((origins.len(), origins[0].hub, origins[0].ref_string.as_str(), origins[0].revision.as_str()), (1, hub, ref_string, "rev-7"));
    let refs = vault.list().remove(0).refs;
    assert_eq!((refs[0].latest_seen.as_deref(), refs[0].latest_taken.as_deref()), (Some(hash.as_str()), Some(hash.as_str())));
    assert_eq!(vault.stored_in(&kinds::PACKAGE), 0, "a taken package is no longer kept as fetched bytes");
}

/// Sentence 4: the same bytes fetched through a second hub make no second package and one more origin row.
#[test]
fn the_same_bytes_fetched_through_a_second_hub_make_no_second_package_and_one_more_origin_row() {
    let mut vault = Vault::installed();
    let (first, hash) = vault.hub_following_the_skill();
    assert!(vault.fetch(first, REF).package_changed);
    let second = vault.put_hub("Marshlight shelf", market::HOST_B, HubTrust::Untrusted);
    vault.follow(second, REF, &hash, Name::new("skills.skill"), Name::new("skills"));
    assert_eq!(vault.fetch(second, REF), PackageDone { content_hash: hash.clone(), package_changed: false, origin_written: true });

    let hosts: Vec<String> = vault.market.seen().iter().filter_map(|seen| seen.header("host").map(str::to_owned)).collect();
    assert!(hosts.len() == 2 && hosts[0].starts_with(market::HOST_A) && hosts[1].starts_with(market::HOST_B), "each hub was asked at its own host: {hosts:?}");
    let mut hubs: Vec<_> = vault.origins(&hash).into_iter().map(|origin| origin.hub).collect();
    hubs.sort();
    let mut both = vec![first, second];
    both.sort();
    assert_eq!(hubs, both);
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN)), (1, 2));
}

/// Sentence 6, and the second reader every pack owes: a person with no Grant at the vault reads no hub, origin or
/// signal; a Member reads them and is refused at `hubs.put`; a Member of another place reads there with the same
/// power and is shown nothing of this place.
#[test]
fn a_person_with_no_grant_reads_no_hub_origin_or_signal_and_a_member_reads_them_and_is_refused_at_put() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let package = PackageArgs { content_hash: hash.clone() };
    assert_eq!((vault.list().len(), vault.origins(&hash).len()), (1, 1), "there is something to read");

    let stranger = vault.let_in("stranger", None);
    for (verb, refused) in [(verbs::LIST, vault.call_as(&stranger.key, verbs::LIST, &Nothing {}, home())), (verbs::ORIGIN, vault.call_as(&stranger.key, verbs::ORIGIN, &package, home())), (verbs::SIGNALS, vault.call_as(&stranger.key, verbs::SIGNALS, &package, home()))] {
        assert!(matches!(refused, CallAnswer::Refused { .. }), "{verb} is refused to a person with no Grant: {refused:?}");
    }

    let member = vault.let_in("member", Some(home()));
    let listed: Vec<HubListed> = decode(&done(vault.call_as(&member.key, verbs::LIST, &Nothing {}, home()), &verbs::LIST).0);
    assert_eq!((listed.len(), listed[0].hub.name.as_str(), listed[0].refs.len()), (1, HUB_NAME, 1));
    let origins: Vec<OriginRow> = decode(&done(vault.call_as(&member.key, verbs::ORIGIN, &package, home()), &verbs::ORIGIN).0);
    assert_eq!(origins.len(), 1);
    done(vault.call_as(&member.key, verbs::SIGNALS, &package, home()), &verbs::SIGNALS);
    let put = HubPut { name: "A member's shelf".into(), kind: HubKind::HttpIndex, endpoint: endpoint(market::HOST_B), trust: HubTrust::Community, filler: None };
    assert!(matches!(vault.call_as(&member.key, verbs::PUT, &put, home()), CallAnswer::Refused { .. }), "a Member is refused at hubs.put");
    assert_eq!(vault.list().len(), 1, "no hub was written");

    let neighbour = vault.let_in("neighbour", Some(elsewhere()));
    let listed: Vec<HubListed> = decode(&done(vault.call_as(&neighbour.key, verbs::LIST, &Nothing {}, elsewhere()), &verbs::LIST).0);
    assert!(listed.is_empty(), "the same power in another place shows nothing of this one");
    let origins: Vec<OriginRow> = decode(&done(vault.call_as(&neighbour.key, verbs::ORIGIN, &package, elsewhere()), &verbs::ORIGIN).0);
    assert!(origins.is_empty());
    assert!(matches!(vault.call_as(&neighbour.key, verbs::LIST, &Nothing {}, home()), CallAnswer::Refused { .. }), "and the neighbour does not read here");
}

/// Sentence 7, as far as this build's rows go: `hubs.remove` and then an erase of the hub's row reach its refs;
/// an erase alone reaches the refs of a hub that was never removed; what was fetched keeps its origin row. (The
/// update rows wait for `hubs.update.check`, which is not built yet.)
#[test]
fn a_remove_and_then_an_erase_of_the_hubs_row_reach_its_refs_and_the_origin_row_stays() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let other = vault.put_hub("Marshlight shelf", market::HOST_B, HubTrust::Untrusted);
    vault.follow(other, "skills/reed-warbler", &hash, Name::new("skills.skill"), Name::new("skills"));
    assert_eq!(vault.stored_in(&kinds::REF), 2);

    let removed: HubDone = vault.owner(verbs::REMOVE, &HubArgs { hub }, home());
    assert_eq!(removed, HubDone { hub, refs: 0 });
    assert_eq!(vault.list().iter().map(|listed| listed.hub.hub).collect::<Vec<_>>(), vec![other], "a removed hub is closed");
    assert_eq!(vault.stored_in(&kinds::REF), 1, "the removed hub's ref is gone");
    assert!(!vault.holding(HUB_NAME).is_empty(), "the removed hub's row still stands, archived");

    vault.erase(&hub_key(&hub), home());
    assert!(vault.holding(HUB_NAME).is_empty(), "the erase took the hub's name from every stored row");
    vault.erase(&hub_key(&other), home());
    assert!(vault.holding("Marshlight shelf").is_empty());
    assert!(vault.holding("reed-warbler").is_empty(), "the erase of a hub takes the ref that was never removed");
    assert_eq!(vault.stored_in(&kinds::REF), 0);
    assert_eq!(vault.origins(&hash).len(), 1, "what was fetched keeps its origin row");
}

/// Sentence 9, its first half: the request `hubs.scan` makes, as recorded at the controlled advisory service,
/// holds names and versions of dependencies and no row of the vault. The advisory it answers stands as a signal
/// beside the static pass's, and neither holds a take. (Its second half, the closed route, waits for the core.)
#[test]
fn the_request_a_scan_makes_holds_names_and_versions_of_dependencies_and_no_row_of_the_vault() {
    let mut vault = Vault::installed();
    let (hub, hash) = vault.hub_following_the_skill();
    vault.fetch(hub, REF);
    let answer = vault.owner_answer(verbs::SCAN, &PackageArgs { content_hash: hash.clone() }, home());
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

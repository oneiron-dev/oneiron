//! The sentences of the pack's gate (the brief, section 6), each as one door through the base host. A sentence
//! that cannot pass on the core as it is has no test here: NOTES.md says which, with the need's id.

use crate::harness::*;
use crate::{keeper, market, saver};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_hubs::forms::*;
use pack_hubs::{keys, kinds, verbs, words};
use proofs_host::{decode, done, refused};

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

// Guards against drifted bytes being kept and taken as the pinned-commit package.
#[test]
fn bytes_fetched_for_a_commit_pinned_ref_are_dropped_when_the_hub_revision_is_not_that_commit() {
    let mut vault = Vault::installed();
    let hub = vault.put_hub(HUB_NAME, market::HOST_A, HubTrust::Community);
    let pinned = "c".repeat(40);
    let set = RefSet { hub, ref_string: REF.into(), pin: HubPin::Commit(pinned.clone()), policy: HubSyncPolicy::PinnedCommit, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills") };
    vault.owner::<_, HubDone>(verbs::REF_SET, &set, home());
    vault.shelve(REF, &"e".repeat(40), skill_files());
    let refused = vault.owner_answer(verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home());
    assert_eq!(word_of(refused), words::PIN_MISMATCH.to_string(), "the bytes came from another revision than the pinned commit");
    assert_eq!((vault.stored_in(&kinds::PACKAGE), vault.stored_in(&kinds::ORIGIN)), (0, 0), "nothing was kept");
}

/// Nothing set, a hub's listing and its package are as large as the hub serves them. A number the Owner sets binds,
/// and the refusal names its key.
#[test]
fn a_listing_and_a_package_have_no_bound_until_the_owner_sets_one() {
    let mut vault = Vault::installed();
    vault.build.network.largest_answer = usize::MAX;
    vault.reopen();
    let (hub, _) = vault.hub_following_the_skill();
    // Past the 2 MiB an index once had: 600 more refs, each some 4 KB in its ref and again in its name.
    for n in 0..600 {
        vault.shelve(
            &format!("skills/{n}-{}", "x".repeat(4_000)),
            "rev-1",
            Vec::new(),
        );
    }
    let (discover, follow) = (
        Discover { hub, query: None },
        RefArgs {
            hub,
            ref_string: REF.into(),
        },
    );
    let listing: Listing = vault.owner(verbs::DISCOVER, &discover, home());
    assert_eq!(listing.entries.len(), 601);
    vault.fetch(hub, REF);
    for (key, bound) in [
        (keys::INDEX_MAX_BYTES, 2 * 1024 * 1024),
        (keys::PACKAGE_FILE_MAX_BYTES, 8),
    ] {
        done(
            vault.set(None, key, Value::Int(bound)),
            &Name::new("setting.set"),
        );
    }
    let listing = refused(vault.owner_answer(verbs::DISCOVER, &discover, home()));
    assert!(
        listing.word == words::HUB_ANSWER_UNREADABLE
            && listing.why.contains(keys::INDEX_MAX_BYTES.as_str()),
        "{listing:?}"
    );
    let package = refused(vault.owner_answer(verbs::FETCH, &follow, home()));
    assert!(
        package.word == words::PACKAGE_INVALID
            && package.why.contains(keys::PACKAGE_FILE_MAX_BYTES.as_str()),
        "{package:?}"
    );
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

/// Proves `hubs.scan` dispatches through `hubs.scanner.scan` (`verbs::STATIC_SCAN`), parses
/// `SKILL.md`'s declared surface, detects secret patterns (`sk-...`) via `core.first_secret_pattern`
/// returning a non-clean/discouraged signal, respects `request.kind`, and marks clean scans
/// `ScanCompleteness::Complete`.
#[test]
fn hubs_scan_uses_core_secret_detector_and_scanner_port() {
    use core_pack_api::base::register::Refusal;
    use core_pack_api::rows::store::View;
    use core_pack_api::{
        ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, PortCall,
    };
    use pack_hubs::{ADVISORY_HOST, declaration, ports};
    use proofs_host::{Build, Route, Service};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // 1. Declaration: `hubs.scan` declares `.calling(ports::SCANNER, ports::SCANNER_SCAN)`.
    let decl = declaration();
    let scan_verb = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::SCAN)
        .expect("hubs.scan declared");
    assert!(
        scan_verb
            .ports
            .contains(&PortCall::new(ports::SCANNER, ports::SCANNER_SCAN)),
        "hubs.scan must declare calling hubs.scanner.scan: {:?}",
        scan_verb.ports
    );

    // 2. Real vault observing every `hubs.static_scan` port dispatch through the Gate.
    struct ObservedHubs {
        inner: pack_hubs::HubsBody,
        static_scan_calls: Arc<AtomicUsize>,
    }
    impl CompiledBody for ObservedHubs {
        fn pin(&self) -> Pin {
            self.inner.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &verbs::STATIC_SCAN {
                self.static_scan_calls.fetch_add(1, Ordering::SeqCst);
            }
            self.inner.call(name, cx, view, input, core)
        }
        fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
            self.inner.reads_input(verb, input)
        }
        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let shelf = market::Shelf::default();
    let market_service = market::service(&shelf);
    let advisory = Service::start(vec![Route::new("POST", "/v1/querybatch", |_| {
        proofs_host::Answer::new(200, r#"{"results":[]}"#)
    })]);
    let (market_decl, market_body) = market::market();
    let (saver_decl, saver_body) = saver::saver();
    let observed = ObservedHubs {
        inner: pack_hubs::body(),
        static_scan_calls: calls.clone(),
    };
    let build = Build::default()
        .with_pack(decl.clone(), observed)
        .with_pack(market_decl.clone(), market_body)
        .with_pack(saver_decl.clone(), saver_body)
        .reaching(market::HOST_A, &market_service)
        .reaching(ADVISORY_HOST, &advisory);
    let mut vault = proofs_host::Vault::open(build);
    for d in [decl, market_decl, saver_decl] {
        vault.install(&d);
    }

    // 3. Clean skill package fetched and scanned via `hubs.scan` -> dispatches through
    //    `hubs.scanner.scan` and records `ScanCompleteness::Complete` with `ScanRisk::None`.
    let clean_skill = concat!(
        "---\n",
        "name: heron-clean\n",
        "description: Clean skill.\n",
        "version: 1.0.0\n",
        "---\n",
        "# Clean\n",
        "Count herons.\n",
    );
    let clean_files = vec![PackageFile {
        path: "SKILL.md".into(),
        content: clean_skill.as_bytes().to_vec(),
    }];
    let clean_hash = hash_of(&clean_files);
    shelf
        .lock()
        .expect("shelf")
        .insert("skills/clean".into(), ("rev-1".into(), clean_files));
    let hub_put = HubPut {
        name: HUB_NAME.into(),
        kind: HubKind::HttpIndex,
        endpoint: endpoint(market::HOST_A),
        trust: HubTrust::Community,
        filler: Some(market::PACK),
    };
    let hub = vault.owner::<_, HubDone>(verbs::PUT, &hub_put, home()).hub;
    let follow_clean = RefSet {
        hub,
        ref_string: "skills/clean".into(),
        pin: HubPin::ContentHash(clean_hash.clone()),
        policy: HubSyncPolicy::ContentHashFrozen,
        take_updates: false,
        kind: Name::new("skills.skill"),
        taker: Name::new("skills"),
    };
    vault.owner::<_, HubDone>(verbs::REF_SET, &follow_clean, home());
    let fetch_clean = RefArgs {
        hub,
        ref_string: "skills/clean".into(),
    };
    vault.owner::<_, PackageDone>(verbs::FETCH, &fetch_clean, home());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let scan_arg = package_of(hub, "skills/clean", &clean_hash);
    let scan_ans = vault.owner_answer(verbs::SCAN, &scan_arg, home());
    vault.done_or_confirmed(scan_ans, &verbs::SCAN);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "hubs.scan must dispatch through hubs.scanner.scan"
    );
    let signals: Vec<Signal> = vault.owner(
        verbs::SIGNALS,
        &PackageArgs {
            content_hash: clean_hash,
        },
        home(),
    );
    let static_sig = signals
        .iter()
        .find(|s| s.provider == "oneiron.static.v1")
        .expect("skill static signal");
    assert_eq!(
        (
            static_sig.verdict,
            static_sig.risk,
            static_sig.completeness,
            static_sig.governance,
        ),
        (
            ScanVerdict::Unknown,
            ScanRisk::None,
            ScanCompleteness::Complete,
            ScanGovernance::Recommended,
        )
    );

    // 4. Skill package declaring `requires-env` parses DeclaredSurface from SKILL.md -> Medium.
    let env_skill = concat!(
        "---\n",
        "name: heron-env\n",
        "description: Needs an env var.\n",
        "version: 1.0.0\n",
        "requires-env: [\"HERON_TOKEN\"]\n",
        "---\n",
        "# Env\n",
        "Read the env.\n",
    );
    let env_files = vec![PackageFile {
        path: "SKILL.md".into(),
        content: env_skill.as_bytes().to_vec(),
    }];
    let env_hash = hash_of(&env_files);
    shelf
        .lock()
        .expect("shelf")
        .insert("skills/env".into(), ("rev-1".into(), env_files));
    let follow_env = RefSet {
        hub,
        ref_string: "skills/env".into(),
        pin: HubPin::ContentHash(env_hash.clone()),
        policy: HubSyncPolicy::ContentHashFrozen,
        take_updates: false,
        kind: Name::new("skills.skill"),
        taker: Name::new("skills"),
    };
    vault.owner::<_, HubDone>(verbs::REF_SET, &follow_env, home());
    let fetch_env = RefArgs {
        hub,
        ref_string: "skills/env".into(),
    };
    vault.owner::<_, PackageDone>(verbs::FETCH, &fetch_env, home());
    let scan_env_arg = package_of(hub, "skills/env", &env_hash);
    let scan_ans = vault.owner_answer(verbs::SCAN, &scan_env_arg, home());
    vault.done_or_confirmed(scan_ans, &verbs::SCAN);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let env_signals: Vec<Signal> = vault.owner(
        verbs::SIGNALS,
        &PackageArgs {
            content_hash: env_hash,
        },
        home(),
    );
    let env_sig = env_signals
        .iter()
        .find(|s| s.provider == "oneiron.static.v1")
        .expect("env skill static signal");
    assert_eq!(
        (env_sig.verdict, env_sig.risk, env_sig.completeness),
        (
            ScanVerdict::Unknown,
            ScanRisk::Medium,
            ScanCompleteness::Complete,
        )
    );

    // 5. Through `hubs.scanner.scan` (`saver.scan_saved`), a secret pattern (`sk-...`) is caught
    //    by `core.first_secret_pattern` and returns Suspicious/High/Discouraged (never Clean),
    //    while respecting `request.kind` (skill vs agentdef.definition).
    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));
    let leaky_skill = format!(
        "---\nname: leaky\ndescription: Carries a key.\nversion: 1.0.0\n---\nUse {secret}\n"
    );
    let leaky_sig: Signal = vault.owner(
        saver::SCAN_SAVED,
        &ScanRequest {
            kind: Name::new("skills.skill"),
            files: vec![PackageFile {
                path: "SKILL.md".into(),
                content: leaky_skill.into_bytes(),
            }],
        },
        home(),
    );
    assert_eq!(leaky_sig.provider, "oneiron.static.v1");
    assert_ne!(leaky_sig.verdict, ScanVerdict::Clean);
    assert_eq!(
        (
            leaky_sig.verdict,
            leaky_sig.risk,
            leaky_sig.governance,
            leaky_sig.completeness,
        ),
        (
            ScanVerdict::Suspicious,
            ScanRisk::High,
            ScanGovernance::Discouraged,
            ScanCompleteness::Complete,
        )
    );

    // Secret in a side file of a skill is also caught.
    let side_sig: Signal = vault.owner(
        saver::SCAN_SAVED,
        &ScanRequest {
            kind: Name::new("skills.skill"),
            files: vec![
                PackageFile {
                    path: "SKILL.md".into(),
                    content: clean_skill.as_bytes().to_vec(),
                },
                PackageFile {
                    path: "notes/key.txt".into(),
                    content: format!("token {secret}\n").into_bytes(),
                },
            ],
        },
        home(),
    );
    assert_eq!(
        (side_sig.verdict, side_sig.risk, side_sig.governance),
        (
            ScanVerdict::Suspicious,
            ScanRisk::High,
            ScanGovernance::Discouraged,
        )
    );

    // Non-skill kind (`agentdef.definition`) uses `oneiron.static.pack.v1` and catches secrets.
    let def_clean: Signal = vault.owner(
        saver::SCAN_SAVED,
        &ScanRequest {
            kind: Name::new("agentdef.definition"),
            files: vec![PackageFile {
                path: "SKILL.md".into(),
                content: clean_skill.as_bytes().to_vec(),
            }],
        },
        home(),
    );
    assert_eq!(
        (
            def_clean.provider.as_str(),
            def_clean.verdict,
            def_clean.risk,
            def_clean.completeness,
        ),
        (
            "oneiron.static.pack.v1",
            ScanVerdict::Unknown,
            ScanRisk::None,
            ScanCompleteness::Complete,
        )
    );

    let def_leaky: Signal = vault.owner(
        saver::SCAN_SAVED,
        &ScanRequest {
            kind: Name::new("agentdef.definition"),
            files: vec![PackageFile {
                path: "definition.bin".into(),
                content: format!("key={secret}").into_bytes(),
            }],
        },
        home(),
    );
    assert_eq!(
        (
            def_leaky.provider.as_str(),
            def_leaky.verdict,
            def_leaky.risk,
            def_leaky.governance,
            def_leaky.completeness,
        ),
        (
            "oneiron.static.pack.v1",
            ScanVerdict::Suspicious,
            ScanRisk::High,
            ScanGovernance::Discouraged,
            ScanCompleteness::Complete,
        )
    );
}

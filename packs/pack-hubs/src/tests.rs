use crate::{body, declaration, forms::*, keys, kinds, ports, receipt_words, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::{
    grant::roles,
    setting::{Loss, Value},
};
use core_pack_api::rows::scope::Place;
use core_pack_api::{Access, PortAnswer, PortCall, Undo};
use proofs_host::{
    decode,
    models::{BodyAlone, Rows, call_of_a_person, encode, id},
    openings::at,
};
use proptest::prelude::*;

#[test]
fn only_declared_search_and_scan_may_send_data_and_fetched_bytes_stay_local() {
    use core_pack_api::{FormNames, forms::Walked};
    let d = declaration();
    let mut walked = FormNames::default();
    crate::forms(&mut walked);
    walked.against(&d).unwrap();
    assert!(walked.0.iter().all(|(_, w)| matches!(w, Walked::Form(_))));
    let verb = |name| d.verbs.iter().find(|v| v.name == name).unwrap();
    let leaving: Vec<_> = d.verbs.iter().filter(|v| !v.losses.is_empty()).collect();
    assert_eq!(leaving.iter().map(|v| &v.name).collect::<Vec<_>>(), [&verbs::SCAN, &verbs::SEARCH]);
    for v in leaving {
        assert!(v.is_write() && v.effects.iter().any(|e| d.effects.iter().any(|f| f.guarded && f.name == *e)));
        assert_eq!(v.losses, [Loss::SecretLeaving]);
    }
    let search = verb(verbs::SEARCH);
    assert!(search.holds_on_silence() && search.answer_not_kept);
    let discover = verb(verbs::DISCOVER);
    assert!(!discover.is_write() && discover.effects.is_empty() && discover.losses.is_empty());
    assert!(!d.kinds.iter().find(|k| k.name == kinds::PACKAGE).unwrap().travels());
    assert!(verb(verbs::SCAN).ports.contains(&PortCall::new(ports::SCANNER, ports::SCANNER_SCAN)));
    for name in [verbs::FETCH, verbs::DROP, verbs::UPDATE_SETTLE] {
        assert!(matches!(verb(name).access, Access::Write { undo: Undo::Unstated, .. }));
    }
    let roles = &d.words.role_presets;
    assert!(roles.iter().all(|r| !r.powers.contains(&verbs::SEARCH)));
    let powers = |role| &roles.iter().find(|p| p.role == role).unwrap().powers;
    assert_eq!(
        powers(roles::MEMBER).as_slice(),
        [verbs::LIST, verbs::ORIGIN, verbs::SIGNALS, verbs::REPO_LIST, verbs::BUNDLE_LIST, verbs::BUNDLE_PREVIEW]
    );
    let admin = powers(roles::ADMIN);
    assert!(admin.contains(&verbs::UPDATES) && !admin.contains(&verbs::SCAN));
    for name in [
        verbs::REPO_ADD, verbs::REPO_REMOVE, verbs::REPO_SYNC, verbs::BUNDLE_INSTALL, verbs::BUNDLE_SET_ENABLED,
        verbs::BUNDLE_REMOVE, verbs::BUNDLE_PIN_PACK, verbs::BUNDLE_UNPIN_PACK,
    ] {
        assert!(verb(name.clone()).is_write() && admin.contains(&name), "{name}");
    }
    for name in [verbs::REPO_LIST, verbs::BUNDLE_LIST, verbs::BUNDLE_PREVIEW] {
        assert!(!verb(name.clone()).is_write() && admin.contains(&name), "{name}");
    }
}

/// Two changes of who owns what, made from the same rows, both expect the one row that either of them moves.
#[test]
fn two_changes_made_from_the_same_edges_cannot_both_stand() {
    use core_pack_api::rows::store::{Batch, Expected, RowKey, Want};
    use proofs_host::models::stamp;
    let hubs = body();
    let mut core = bench(&hubs, []);
    let moved = |batch: &Batch| {
        let revision = |key: &RowKey| key.table == kinds::BUNDLE_OWNER && key.key == b"revision";
        batch.expects.iter().find(|e| revision(&e.key)).expect("the row every change moves").is
    };
    let apply = |core: &mut BodyAlone<'_>, batch: Batch, label: &str| {
        for want in batch.wants {
            match want {
                Want::Put(draft) => {
                    let (key, row) = draft.stamped(&stamp(label));
                    core.rows.0.insert(key, row);
                }
                Want::Delete(key) => drop(core.rows.0.remove(&key)),
                Want::Owe { .. } => panic!("no work is owed"),
            }
        }
    };
    for (n, bundle_id) in ["core-vault", "company-ops"].into_iter().enumerate() {
        let args = BundleInstallArgs {
            bundle_id: bundle_id.into(),
            approval_plan_digest: None,
            risk_ack_digest: None,
            packs_already_present: None,
        };
        let batch = core.call(&verbs::BUNDLE_INSTALL, encode(&args)).unwrap().batch;
        assert_eq!(moved(&batch) == Expected::Absent, n == 0);
        apply(&mut core, batch, bundle_id);
    }
    let remove = |bundle_id: &str| {
        let args = BundleRemoveArgs { bundle_id: bundle_id.into() };
        core.call(&verbs::BUNDLE_REMOVE, encode(&args)).unwrap()
    };
    let (a, b) = (remove("core-vault"), remove("company-ops"));
    for answer in [&a, &b] {
        let out: BundleRemoveOut = decode(&answer.output);
        assert!(
            out.kept_shared_packs.iter().any(|pack| pack.pack_id == "artifacts"),
            "each alone leaves the other's packs",
        );
    }
    assert!(matches!(moved(&a.batch), Expected::Version(_)));
    assert_eq!(moved(&a.batch), moved(&b.batch));
    apply(&mut core, a.batch, "first");
    let again_args = BundleRemoveArgs {
        bundle_id: "company-ops".into(),
    };
    let again: BundleRemoveOut = decode(
        &core
            .call(&verbs::BUNDLE_REMOVE, encode(&again_args))
            .unwrap()
            .output,
    );
    assert!(
        again.removed_packs.contains(&"artifacts".to_owned()),
        "made again from the rows that stand, it is the last owner's",
    );
}

/// The row every change moves binds a write to its place even where no edge stands beside it.
#[test]
fn a_bundle_write_that_does_not_reach_the_row_every_change_moves_is_refused() {
    use core_pack_api::rows::store::{Draft, RowKey};
    use proofs_host::models::stamp;
    let hubs = body();
    let mut core = bench(&hubs, []);
    let elsewhere = Place::whole_world(id("elsewhere"));
    let revision = Draft::in_form(
        RowKey::new(kinds::BUNDLE_OWNER, b"revision".to_vec()),
        kinds::BUNDLE_OWNER,
        elsewhere,
        &OwnershipRevision { revision: 2 },
    );
    let (key, row) = revision.unwrap().stamped(&stamp("left behind"));
    core.rows.0.insert(key, row);
    let args = PackPinArgs {
        pack_id: "gpu".into(),
        pin: None,
    };
    let why = core.call(&verbs::BUNDLE_PIN_PACK, encode(&args));
    assert_eq!(why.unwrap_err().word, words::ROW_INVALID);
}

#[test]
fn pin_tags_and_definition_taker_bytes_are_stable() {
    for (tag, pin) in [
        HubPin::Semver("1.2.3".into()),
        HubPin::Tag("v1".into()),
        HubPin::Commit("c".repeat(40)),
        HubPin::ContentHash("a".repeat(64)),
        HubPin::None,
    ]
    .into_iter()
    .enumerate()
    {
        let bytes = encode(&pin);
        assert_eq!(bytes[0], tag as u8);
        assert_eq!(decode::<HubPin>(&bytes), pin);
    }
    let fetched = Fetched {
        kind: Name::new("agentdef.definition"),
        bytes: b"payload".to_vec(),
        files: vec![file("extra.txt", b"side")],
        content_hash: "b".repeat(64),
        hub_ref: "shelf:agents/otter".into(),
        trust: HubTrust::Verified,
        scan: Some(StaticScan {
            verdict: ScanVerdict::Unknown,
            risk: ScanRisk::Low,
            governance: ScanGovernance::Recommended,
        }),
        advisory_ids: vec!["GHSA-1111".into(), "GHSA-2222".into()],
        expected: Some(ExpectedPackage {
            name: "Otter".into(),
            description: "Watches otters".into(),
            version: Some("1.0.0".into()),
        }),
    };
    let bytes = encode(&fetched);
    let received: pack_agent_definitions::forms::Fetched = decode(&bytes);
    assert_eq!(encode(&received), bytes);
    assert_eq!(received.expected, fetched.expected);
    assert_eq!(received.hub_ref, fetched.hub_ref);
    assert_eq!(received.advisory_ids, fetched.advisory_ids);
}

fn file(path: &str, content: &[u8]) -> PackageFile {
    PackageFile { path: path.into(), content: content.to_owned() }
}

fn bench(hubs: &crate::HubsBody, ports: impl IntoIterator<Item = PortAnswer>) -> BodyAlone<'_> {
    let cx = call_of_a_person(Place::whole_world(id("home")), 1_000, Default::default());
    BodyAlone::new(hubs, cx, Rows::default(), ports)
}

#[test]
fn a_detector_failure_is_a_partial_high_risk_signal() {
    use crate::static_scan::{DeclaredSurface, parse_declared_surface};
    let record = br#"---
name: surface-test
description: Declares needs.
allowed-tools: ["mail.read", "mail.list"]
requires-bins: jq
metadata:
  requires:
    env: ["API_KEY"]
    anyBins: ["git", "jq"]
    mcp: ["github"]
---
# Body
"#;
    assert_eq!(parse_declared_surface(record), DeclaredSurface { env: 1, bins: 2, mcp: 1, allowed_tools: 2 });
    let hubs = body();
    // BodyAlone has no secret detector.
    let scan = ScanRequest { kind: Name::new("skills.skill"), files: vec![file("SKILL.md", record)] };
    let out = bench(&hubs, []).call(&verbs::STATIC_SCAN, encode(&scan)).unwrap();
    let sig: Signal = decode(&out.output);
    assert_eq!((sig.verdict, sig.risk), (ScanVerdict::Suspicious, ScanRisk::High));
    assert_eq!((sig.governance, sig.completeness), (ScanGovernance::Discouraged, ScanCompleteness::Partial));
}

fn shipped(folder: &str, member: &str, files: Vec<PackageFile>) -> ShippedMemberTake {
    ShippedMemberTake { pack: Name::new("demo-pack"), folder: folder.into(), member: member.into(), files }
}

// Capture exactly what the public take verb gives its taker.
fn take(args: &ShippedMemberTake, limits: &[(Name, usize)]) -> Result<Fetched, Refusal> {
    let hubs = body();
    let state = if args.folder == "skills" { "skills.candidate" } else { "proposed" };
    let taken = Taken { version: id("version"), state: Name::new(state) };
    let mut core = bench(&hubs, [PortAnswer::Answered(encode(&taken))]);
    core.cx.settings.extend(limits.iter().map(|(k, v)| (k.clone(), Value::Int(*v as i64))));
    let input = at(core.cx.place, args).encode();
    let result = core.body.call(&verbs::TAKE_SHIPPED, &core.cx, &core.rows, &input, &core);
    let calls = core.ports.into_inner();
    if result.is_err() {
        assert!(calls.is_empty(), "nothing reached the taker");
    }
    let reply = result?;
    assert_eq!(reply.ends_in, Some(receipt_words::TAKEN));
    assert_eq!(reply.batch.wants.len(), 1, "one static signal");
    let done: TakeDone = decode(&reply.output);
    assert_eq!(done.taken, Some(taken));
    let [(port, bytes, None)] = calls.as_slice() else { panic!("expected one unbound fill") };
    let (taker, kind) = match args.folder.as_str() {
        "skills" => ("skills", "skills.skill"),
        "lenses" => ("lens", "lens.lens"),
        folder => panic!("accepted {folder}"),
    };
    assert_eq!(*port, PortCall::new(ports::TAKER, ports::TAKER_TAKE).filled_by(Name::new(taker)));
    let fetched: Fetched = decode(bytes);
    assert_eq!(fetched.kind, Name::new(kind));
    assert_eq!(fetched.hub_ref, "shipped:demo-pack/triage");
    assert_eq!(fetched.trust, HubTrust::Untrusted);
    assert!(fetched.expected.is_none() && fetched.scan.is_some());
    assert_eq!(fetched.content_hash, done.content_hash);
    Ok(fetched)
}

fn limited(args: &ShippedMemberTake, key: Name, n: usize) {
    let err = take(args, &[(key.clone(), n)]).unwrap_err();
    assert_eq!(err.word, words::PACKAGE_INVALID);
    assert!(err.why.contains(key.as_str()), "{err:?}");
}

#[test]
fn a_package_one_file_past_the_old_cap_of_4096_files_is_kept_under_the_default_bounds() {
    let mut files: Vec<_> = (0..4096).map(|i| file(&format!("file-{i}"), b"")).collect();
    files.push(file("SKILL.md", b"main"));
    let args = shipped("skills", "triage", files);
    let kept = take(&args, &[]).unwrap();
    assert_eq!(kept.bytes, b"main");
    assert_eq!(kept.files.len(), 4096);
    limited(&args, keys::PACKAGE_MAX_FILES, 4096);
}

proptest! {
    #[test]
    fn a_tree_reaches_its_taker_in_path_order_only_within_every_bound(
        data in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..64), 1..8),
        skills in any::<bool>(),
    ) {
        let (folder, main) = if skills { ("skills", "SKILL.md") } else { ("lenses", "view.JsOn") };
        let expected: Vec<_> =
            data.into_iter().map(|(p, content)| PackageFile { path: format!("f/{p}"), content }).collect();
        let mut files = expected.clone();
        files.reverse();
        files.push(file(main, b"main"));
        let hash =
            crate::package_tree::tree_hash(files.iter().map(|f| (f.path.as_str(), f.content.as_slice()))).unwrap();
        let raw: usize = files.iter().map(|f| f.content.len()).sum();
        let encoded = raw + files.iter().map(|f| f.path.len() + 8).sum::<usize>();
        let bounds = [
            (keys::PACKAGE_MAX_FILES, files.len()),
            (keys::PACKAGE_FILE_MAX_BYTES, files.iter().map(|f| f.content.len()).max().unwrap()),
            (keys::PACKAGE_MAX_BYTES, raw),
            (keys::PACKAGE_EXPANDED_MAX_BYTES, encoded),
        ];
        let args = shipped(folder, "triage", files);
        let kept = take(&args, &bounds).unwrap();
        prop_assert_eq!(kept.bytes, b"main");
        prop_assert_eq!(kept.files, expected);
        prop_assert_eq!(kept.content_hash, hash);
        for (key, n) in bounds {
            limited(&args, key, n - 1);
        }
    }
}

#[test]
fn invalid_shipped_members_never_reach_a_taker() {
    let reject = |folder: &str, member: &str, paths: &[&str]| {
        let args = shipped(folder, member, paths.iter().map(|p| file(p, b"main")).collect());
        assert_eq!(take(&args, &[]).unwrap_err().word, words::PACKAGE_INVALID, "{args:?}");
    };
    reject("prompts", "triage", &["SKILL.md"]);
    for bad in ["", ".", "..", "../escape", "a/b", r"a\b", "a\0b", "foo:bar", "C:", "a\nb"] {
        reject("skills", bad, &["SKILL.md"]);
    }
    for paths in [
        &[][..],
        &["../up"],
        &["/abs"],
        &["a", "A"],
        &["a", "a/b"],
        &["nested/SKILL.md"],
        &["SKILL.md", "../notes"],
        &["SKILL.md", "skill.md"],
    ] {
        reject("skills", "triage", paths);
    }
    reject("lenses", "triage", &["one.json", "two.JSON"]);
    reject("lenses", "triage", &["one.txt", "two.md"]);
}

// The Gate refuses undeclared HTTP hosts (G19). Observe the requests a body would make
// on the real rows, scripting only the broker's replies.
mod index_over_http {
    use super::*;
    use core_pack_api::{FarAnswer, RequestFrame};
    use proofs_host::{Build, Vault};
    #[test]
    fn discovery_filters_locally_and_fetch_never_requests_another_origin() {
        let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
        v.install(&declaration());
        let place = Place::whole_world(id("home"));
        let put = HubPut {
            name: "heron".into(),
            kind: HubKind::HttpIndex,
            endpoint: "https://hub.example.org/shelf/index.json".into(),
            trust: HubTrust::Community,
            filler: None,
        };
        let hub = v.owner::<_, HubDone>(verbs::PUT, &put, place).hub;
        let hash = crate::package_tree::tree_hash([("SKILL.md", b"# a skill\n".as_slice())]).unwrap();
        let set = RefSet {
            hub,
            ref_string: "skills/heron".into(),
            pin: HubPin::ContentHash(hash.clone()),
            policy: HubSyncPolicy::ContentHashFrozen,
            take_updates: false,
            kind: Name::new("skills.skill"),
            taker: Name::new("skills"),
        };
        v.owner::<_, HubDone>(verbs::REF_SET, &set, place);
        let index = |url: &str| {
            let value = serde_json::json!({
                "schema": 1,
                "packages": [{
                    "name": "heron", "description": "counts herons", "version": "1.2.0",
                    "content_hash": hash, "ref_string": "skills/heron",
                    "files": [{"path": "SKILL.md", "url": url}],
                }],
            });
            PortAnswer::Answered(
                FarAnswer { status: 200, body: value.to_string().into_bytes(), headers: vec![] }.encode(),
            )
        };
        let hubs = body();
        let local = index("heron/SKILL.md");
        let mut core = bench(
            &hubs,
            [local.clone(), local.clone(), local, index("https://elsewhere.example.org/heron/SKILL.md")],
        );
        core.rows = Rows(v.stored_rows().into_iter().collect());
        let entry = ListedEntry {
            ref_string: set.ref_string.clone(),
            name: "heron".into(),
            version: "1.2.0".into(),
            content_hash: Some(hash),
        };
        for query in [None, Some("HER"), Some("otter")] {
            let out =
                core.call(&verbs::DISCOVER, encode(&Discover { hub, query: query.map(str::to_owned) })).unwrap();
            let listing: Listing = decode(&out.output);
            if query == Some("otter") {
                assert!(listing.entries.is_empty());
            } else {
                assert_eq!(listing.entries, [entry.clone()]);
            }
        }
        let args = RefArgs { hub, ref_string: set.ref_string };
        let err = core.call(&verbs::FETCH, encode(&args)).unwrap_err();
        assert_eq!(err.why, "cross-origin package URL refused");
        let requests = core.ports.into_inner();
        assert_eq!(requests.len(), 4);
        for (port, bytes, bound) in requests {
            assert_eq!(port, PortCall::new(ports::TRANSPORT, ports::TRANSPORT_GET));
            assert!(bound.is_none());
            let frame = RequestFrame::read(&bytes).unwrap();
            assert_eq!(
                (frame.method.as_str(), frame.host.as_str(), frame.path.as_str()),
                ("GET", "hub.example.org", "/shelf/index.json")
            );
            assert!(frame.login.is_none() && frame.headers.is_empty() && frame.query.is_empty());
        }
    }

    #[test]
    fn hub_names_cannot_supply_a_shipped_reference() {
        let hubs = body();
        let core = bench(&hubs, []);
        for name in ["shipped", "  ShiPPed  ", "shipped:demo", " ShIpPeD:demo/triage "] {
            let put = HubPut {
                name: name.into(),
                kind: HubKind::HttpIndex,
                endpoint: "https://hub.example/".into(),
                trust: HubTrust::Verified,
                filler: None,
            };
            assert_eq!(core.call(&verbs::PUT, encode(&put)).unwrap_err().word, words::ROW_INVALID);
        }
    }
}
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.7.0 3c9a2c09971466c96071d2c6b94307924bce6e6a88ae800bb5bf1a22a3717766");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

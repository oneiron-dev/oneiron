use super::*;
use crate::starter_bundles::{starter_bundle, system_protected_packs};
use proptest::prelude::*;

fn starter(id: &str) -> BundleManifest {
    starter_bundle(id).unwrap()
}

fn bundle(id: &str, packs: &[(&str, HubPin)]) -> BundleManifest {
    let pack = |(pack_id, pin): &(&str, HubPin)| PackRef {
        pack_id: (*pack_id).into(),
        min_version: None,
        pin: pin.clone(),
        integrity: None,
        required: true,
    };
    sealed(BundleManifest {
        id: id.into(),
        name: id.into(),
        description: String::new(),
        packs: packs.iter().map(pack).collect(),
        tags: vec![],
        origin_hub: "heron/shelf".into(),
        publisher: "heron".into(),
        revision: "1".into(),
        manifest_digest: String::new(),
    })
}

fn sealed(mut manifest: BundleManifest) -> BundleManifest {
    manifest.manifest_digest = canonical_bundle_digest(&manifest);
    manifest
}

fn scan(powers: &[&str]) -> ScanEvidence {
    let summary = BundleScanSummary {
        verdict: ScanVerdict::Unknown,
        completeness: ScanCompleteness::Complete,
        risk: ScanRisk::Low,
        governance: ScanGovernance::Recommended,
        scan_input_digest: "a".repeat(64),
        blocked: false,
        blocked_reason: None,
    };
    ScanEvidence {
        summary: Some(summary),
        requested_powers: powers.iter().map(|p| (*p).into()).collect(),
    }
}

fn first(
    graph: &OwnershipGraph,
    manifest: &BundleManifest,
) -> Result<BundleTransitionPlan, &'static str> {
    graph.plan_install(
        manifest,
        None,
        &BTreeSet::new(),
        &ScanEvidence::default(),
        None,
    )
}

fn installed(graph: &OwnershipGraph, manifest: &BundleManifest) -> OwnershipGraph {
    graph.with(first(graph, manifest).unwrap().edges_after)
}

fn empty() -> OwnershipGraph {
    OwnershipGraph::default().protecting(system_protected_packs())
}

fn ids(kept: &[PackKept]) -> Vec<&str> {
    kept.iter().map(|pack| pack.pack_id.as_str()).collect()
}

#[test]
fn removing_one_bundle_keeps_what_another_shares_and_takes_what_it_held_alone() {
    let (core, ops) = (starter("core-vault"), starter("company-ops"));
    let graph = installed(&empty(), &core);
    let plan = first(&graph, &ops).unwrap();
    let fresh: Vec<_> = plan
        .packs_to_install
        .iter()
        .map(|pack| pack.pack_id.as_str())
        .collect();
    assert_eq!(
        fresh,
        ["agentdef", "budget", "dispatch", "fed", "skills", "slate"]
    );
    let shared = plan
        .packs_already_shared
        .iter()
        .find(|pack| pack.pack_id == "artifacts")
        .unwrap();
    assert_eq!(
        shared.owners,
        [PackOwner {
            owner_kind: PackOwnerKind::Bundle,
            owner_id: "core-vault".into()
        }]
    );

    let both = graph.with(plan.edges_after);
    assert_eq!((both.refcount("artifacts"), both.refcount("slate")), (2, 1));
    let plan = both.plan_remove("company-ops", &system_protected_packs());
    assert_eq!(
        plan.packs_to_remove,
        ["budget", "dispatch", "fed", "skills", "slate"],
        "agentdef is the vault's own"
    );
    for pack in ["artifacts", "talk", "tasks"] {
        assert!(ids(&plan.packs_kept_shared).contains(&pack));
        assert_eq!(both.without_bundle("company-ops").refcount(pack), 1);
    }
    let talk = plan
        .packs_kept_shared
        .iter()
        .find(|pack| pack.pack_id == "talk")
        .unwrap();
    assert_eq!(
        talk.owners
            .iter()
            .map(|o| o.owner_id.as_str())
            .collect::<Vec<_>>(),
        ["core-vault", SYSTEM_OWNER]
    );
    assert_eq!(
        both.without_bundle("company-ops"),
        graph,
        "no other edge moved"
    );
}

#[test]
fn a_direct_pin_outlives_every_bundle() {
    let pinned = empty().with([empty().plan_pin("artifacts", HubPin::None).unwrap()]);
    let mut graph = pinned.clone();
    let all = crate::starter_bundles::starter_bundles();
    for manifest in &all {
        graph = installed(&graph, manifest);
    }
    assert_eq!(graph.refcount("artifacts"), 5);
    for manifest in &all {
        let plan = graph.plan_remove(&manifest.id, &system_protected_packs());
        assert!(!plan.packs_to_remove.contains(&"artifacts".to_owned()));
        assert!(
            plan.packs_to_remove
                .iter()
                .all(|pack| !system_protected_packs().contains(pack))
        );
        graph = graph.without_bundle(&manifest.id);
    }
    assert_eq!(graph, pinned);
    assert_eq!(graph.without_pin("artifacts").refcount("artifacts"), 0);
}

#[test]
fn the_same_revision_again_and_an_absent_bundle_change_nothing() {
    let core = starter("core-vault");
    let graph = installed(&empty(), &core);
    let standing = InstalledBundle {
        manifest: &core,
        enabled: true,
    };
    let again = graph
        .plan_install(
            &core,
            Some(&standing),
            &BTreeSet::new(),
            &ScanEvidence::default(),
            None,
        )
        .unwrap();
    assert!(
        again.already_satisfied
            && again.packs_to_install.is_empty()
            && again.packs_to_remove.is_empty()
            && !again.requires_checkin
    );
    assert_eq!(graph.with(again.edges_after), graph);
    let absent = graph.plan_remove("company-ops", &system_protected_packs());
    assert!(
        !absent.was_installed
            && absent.packs_to_remove.is_empty()
            && absent.packs_kept_shared.is_empty()
    );

    let mut twice: Vec<_> = graph.edges().chain(graph.edges()).cloned().collect();
    twice.reverse();
    assert_eq!(
        OwnershipGraph::from_edges(twice).protecting(system_protected_packs()),
        graph
    );
}

#[test]
fn switching_a_bundle_off_is_not_removing_it() {
    let graph = installed(
        &installed(&empty(), &starter("core-vault")),
        &starter("company-ops"),
    );
    let count = graph.edges().count();
    let off = graph.plan_set_enabled("company-ops", false);
    assert!(off.packs_enabled.is_empty());
    assert_eq!(
        off.packs_disabled,
        ["budget", "dispatch", "fed", "skills", "slate"]
    );
    let one = graph.with(off.edges_after);
    assert!(one.pack_wanted_on("artifacts") && !one.pack_wanted_on("slate"));

    let off = one.plan_set_enabled("core-vault", false);
    assert!(
        off.packs_disabled.contains(&"artifacts".to_owned())
            && off.packs_disabled.contains(&"tasks".to_owned())
    );
    assert!(
        !off.packs_disabled.contains(&"talk".to_owned()),
        "the vault keeps its own packs on"
    );
    let none = one.with(off.edges_after);
    assert!(!none.pack_wanted_on("artifacts") && none.pack_wanted_on("talk"));
    assert_eq!(
        (none.edges().count(), none.refcount("artifacts")),
        (count, 2)
    );

    let on = none.plan_set_enabled("company-ops", true);
    assert!(on.packs_enabled.contains(&"artifacts".to_owned()) && on.packs_disabled.is_empty());
    assert!(none.plan_set_enabled("nobody", true).edges_after.is_empty());
}

#[test]
fn two_pins_of_one_pack_do_not_stand_together() {
    let (one, two) = (
        HubPin::ContentHash("1".repeat(64)),
        HubPin::ContentHash("2".repeat(64)),
    );
    let graph = installed(&empty(), &bundle("a", &[("heron", one.clone())]));
    assert_eq!(
        first(
            &graph,
            &bundle("b", &[("otter", HubPin::None), ("heron", two.clone())])
        ),
        Err(PIN_CONFLICT)
    );
    assert_eq!(
        first(
            &graph,
            &bundle("b", &[("otter", two.clone()), ("otter", one.clone())])
        ),
        Err(PIN_CONFLICT)
    );
    assert_eq!(graph.plan_pin("heron", two.clone()), Err(PIN_CONFLICT));
    assert!(first(&graph, &bundle("b", &[("heron", HubPin::None)])).is_ok());

    let twice = first(
        &graph,
        &bundle(
            "b",
            &[
                ("heron", one.clone()),
                ("heron", HubPin::None),
                ("heron", one.clone()),
            ],
        ),
    )
    .unwrap();
    assert_eq!(twice.edges_after.len(), 1);
    assert_eq!(twice.edges_after[0].requested_pin, one);

    // Its own earlier pin does not stand against a bundle's own new one.
    let (old, new) = (
        bundle("a", &[("heron", one)]),
        bundle("a", &[("heron", two)]),
    );
    let standing = InstalledBundle {
        manifest: &old,
        enabled: true,
    };
    let moved = graph
        .plan_install(&new, Some(&standing), &BTreeSet::new(), &scan(&[]), None)
        .unwrap();
    assert_eq!(
        moved.packs_to_install[0].pin,
        HubPin::ContentHash("2".repeat(64))
    );

    let mut hashed = bundle("c", &[("heron", HubPin::ContentHash("1".repeat(64)))]);
    hashed.packs[0].integrity = Some("2".repeat(64));
    assert_eq!(first(&empty(), &sealed(hashed)), Err(PIN_CONFLICT));
}

#[test]
fn a_manifest_that_breaks_a_rule_makes_no_plan() {
    let good = bundle("a", &[("heron", HubPin::None)]);
    assert!(first(&empty(), &good).is_ok());
    for broken in [
        bundle("", &[("heron", HubPin::None)]),
        bundle("a", &[]),
        bundle("a", &[("", HubPin::None)]),
        bundle("a", &[("No Name", HubPin::None)]),
        bundle("a", &[("heron", HubPin::ContentHash("x".into()))]),
    ] {
        assert!(first(&empty(), &broken).is_err(), "{broken:?}");
    }
    let drifted = BundleManifest {
        description: "another".into(),
        ..good
    };
    assert!(
        first(&empty(), &drifted)
            .unwrap_err()
            .starts_with("hubs.pin_mismatch: ")
    );
}

#[test]
fn an_upgrade_is_read_from_the_edges_after_it() {
    let pin = HubPin::None;
    let old = bundle(
        "a",
        &[
            ("heron", pin.clone()),
            ("otter", pin.clone()),
            ("lynx", pin.clone()),
        ],
    );
    let new = bundle("a", &[("heron", pin.clone()), ("crane", pin.clone())]);
    let graph = installed(&installed(&empty(), &old), &bundle("b", &[("otter", pin)]));
    let plan = graph
        .plan_upgrade(Some(&old), &new, true, &system_protected_packs())
        .unwrap();
    let set = |ids: &[&str]| {
        ids.iter()
            .map(|id| (*id).to_owned())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        (plan.added, plan.dropped, plan.kept),
        (set(&["crane"]), set(&["lynx", "otter"]), set(&["heron"]))
    );
    assert_eq!(
        plan.packs_to_install
            .iter()
            .map(|pack| pack.pack_id.as_str())
            .collect::<Vec<_>>(),
        ["crane"]
    );
    assert_eq!(plan.packs_to_remove, ["lynx"]);
    assert_eq!(ids(&plan.packs_kept_shared), ["otter"]);

    // A bundle that is off stays off through an upgrade.
    let standing = InstalledBundle {
        manifest: &old,
        enabled: false,
    };
    let plan = graph
        .plan_install(&new, Some(&standing), &BTreeSet::new(), &scan(&[]), None)
        .unwrap();
    assert!(plan.requires_checkin && plan.edges_after.iter().all(|edge| !edge.enabled_intent));
}

/// A pack that stays is named for the catalogue when what is asked of it moved, and only then.
#[test]
fn an_upgrade_names_each_kept_pack_whose_pin_integrity_or_version_moved() {
    let hash = |digit: &str| digit.repeat(64);
    let (one, two) = (
        HubPin::ContentHash(hash("1")),
        HubPin::ContentHash(hash("2")),
    );
    let old = bundle("a", &[("heron", one.clone()), ("otter", one.clone())]);
    let with = |change: fn(&mut PackRef)| {
        let mut new = BundleManifest {
            revision: "2".into(),
            ..old.clone()
        };
        change(&mut new.packs[0]);
        sealed(new)
    };
    let changed = |graph: &OwnershipGraph, new: &BundleManifest, enabled: bool| {
        let standing = InstalledBundle {
            manifest: &old,
            enabled,
        };
        let plan = graph
            .plan_install(new, Some(&standing), &BTreeSet::new(), &scan(&[]), None)
            .unwrap();
        assert!(
            !plan.already_satisfied
                && plan
                    .edges_after
                    .iter()
                    .all(|edge| edge.enabled_intent == enabled)
        );
        plan
    };
    let named = |plan: &BundleTransitionPlan| {
        plan.packs_to_install
            .iter()
            .map(|pack| pack.pack_id.clone())
            .collect::<Vec<_>>()
    };
    let on = installed(&empty(), &old);
    let off = on.with(on.plan_set_enabled("a", false).edges_after);
    let moves: [fn(&mut PackRef); 4] = [
        |pack| pack.pin = HubPin::ContentHash("2".repeat(64)),
        |pack| (pack.pin, pack.integrity) = (HubPin::Tag("v2".into()), Some("2".repeat(64))),
        |pack| pack.pin = HubPin::None,
        |pack| pack.min_version = Some("2.0".into()),
    ];
    for (graph, enabled) in [(&on, true), (&off, false)] {
        for change in moves {
            let plan = changed(graph, &with(change), enabled);
            assert_eq!(named(&plan), ["heron"]);
            assert_eq!(
                plan.packs_to_install[0].pin,
                plan.edges_after[0].requested_pin
            );
            assert!(plan.packs_already_shared.is_empty() && plan.packs_to_remove.is_empty());
        }
        // Another revision, and the same hash said as an integrity, move nothing.
        let same: [fn(&mut PackRef); 2] = [
            |_| (),
            |pack| pack.integrity = Some(format!("sha256:{}", "1".repeat(64))),
        ];
        for change in same {
            assert!(named(&changed(graph, &with(change), enabled)).is_empty());
        }
    }

    // Beside another owner: one that asks for the same pin keeps the pack, and one that asks for none lets it move.
    let same = installed(&on, &bundle("b", &[("heron", one.clone())]));
    let plan = changed(&same, &with(|_| ()), true);
    assert_eq!(
        (named(&plan), ids(&plan.packs_already_shared)),
        (vec![], vec!["heron"])
    );
    let any = installed(&on, &bundle("b", &[("heron", HubPin::None)]));
    let plan = changed(&any, &with(moves[0]), true);
    assert_eq!(
        (named(&plan), ids(&plan.packs_already_shared)),
        (vec!["heron".to_owned()], vec!["heron"])
    );
    // A first install that pins what another owner holds at no pin moves it as well.
    let free = installed(&empty(), &bundle("b", &[("heron", HubPin::None)]));
    assert_eq!(
        named(&first(&free, &bundle("a", &[("heron", two)])).unwrap()),
        ["heron"]
    );
    assert!(named(&first(&free, &bundle("a", &[("heron", HubPin::None)])).unwrap()).is_empty());
}

#[test]
fn an_approval_is_asked_for_what_is_new_and_names_one_plan() {
    let one = bundle("heron/shelf/kit", &[("heron", HubPin::None)]);
    let plan = |scan: &ScanEvidence, standing: Option<&BundleManifest>, approved: &[&str]| {
        let graph = standing.map_or_else(empty, |manifest| installed(&empty(), manifest));
        let standing = standing.map(|manifest| InstalledBundle {
            manifest,
            enabled: true,
        });
        let approved = approved.iter().map(|p| (*p).to_owned()).collect();
        graph
            .plan_install(&one, standing.as_ref(), &approved, scan, None)
            .unwrap()
    };
    let new = plan(&scan(&["heron:notes.read"]), None, &[]);
    assert!(new.requires_checkin && !new.scan_blocked);
    assert_eq!(new.widening_powers, ["heron:notes.read"]);
    let digest = new.plan_digest.as_str();
    assert_eq!(new.admit(None, None), Err(APPROVAL_REQUIRED));
    assert_eq!(new.admit(Some(&"0".repeat(64)), None), Err(PLAN_CHANGED));
    assert_eq!(new.admit(Some(digest), None), Ok(()));

    assert!(
        !plan(
            &scan(&["heron:notes.read"]),
            Some(&one),
            &["heron:notes.read"]
        )
        .requires_checkin
    );
    let wider = plan(
        &scan(&["heron:notes.read", "heron:notes.write"]),
        Some(&one),
        &["heron:notes.read"],
    );
    assert_eq!(wider.widening_powers, ["heron:notes.write"]);
    assert!(wider.requires_checkin && !wider.already_satisfied);
    assert_eq!(
        wider.admit(Some(digest), None),
        Err(PLAN_CHANGED),
        "the earlier approval is for the earlier plan"
    );
    // The same power on another pack is another power.
    assert!(
        plan(
            &scan(&["otter:notes.read"]),
            Some(&one),
            &["heron:notes.read"]
        )
        .requires_checkin
    );
    for other in [
        BundleManifest {
            publisher: "otter".into(),
            ..one.clone()
        },
        BundleManifest {
            revision: "0".into(),
            ..one.clone()
        },
    ] {
        assert!(plan(&scan(&[]), Some(&sealed(other)), &[]).requires_checkin);
    }
    assert!(
        !first(&empty(), &starter("core-vault"))
            .unwrap()
            .requires_checkin
    );
}

#[test]
fn a_bad_scan_stops_a_plan_until_the_risk_is_named_with_its_digest() {
    let one = bundle("heron/shelf/kit", &[("heron", HubPin::None)]);
    let with = |change: fn(&mut BundleScanSummary)| {
        let mut evidence = scan(&[]);
        change(evidence.summary.as_mut().unwrap());
        empty()
            .plan_install(&one, None, &BTreeSet::new(), &evidence, None)
            .unwrap()
    };
    let changes: [fn(&mut BundleScanSummary); 6] = [
        |s| s.risk = ScanRisk::High,
        |s| s.risk = ScanRisk::Critical,
        |s| s.completeness = ScanCompleteness::Partial,
        |s| s.verdict = ScanVerdict::Malicious,
        |s| s.governance = ScanGovernance::Prohibited,
        |s| s.blocked = true,
    ];
    for change in changes {
        let plan = with(change);
        let digest = Some(plan.plan_digest.as_str());
        assert_eq!(plan.admit(digest, None), Err(SCAN_BLOCKED));
        assert_eq!(plan.admit(digest, Some("yes")), Err(PLAN_CHANGED));
        assert_eq!(plan.admit(None, digest), Err(APPROVAL_REQUIRED));
        assert_eq!(plan.admit(digest, digest), Ok(()));
    }
    // Nobody scanned it: a bundle from outside is stopped, and one that ships is not.
    assert!(first(&empty(), &one).unwrap().scan_blocked);
    assert!(
        !first(&empty(), &starter("core-vault"))
            .unwrap()
            .scan_blocked
    );
}

#[test]
fn the_plan_digest_moves_with_all_it_binds_and_not_with_the_order_of_powers() {
    let one = bundle("a", &[("heron", HubPin::None)]);
    let powers = ["x:a".to_owned(), "x:b".to_owned()];
    let base = plan_digest(&one, "scan", &powers);
    assert_eq!(
        plan_digest(
            &one,
            "scan",
            &[powers[1].clone(), powers[0].clone(), powers[1].clone()]
        ),
        base
    );
    let mut seen = BTreeSet::from([base]);
    for other in [
        plan_digest(
            &BundleManifest {
                id: "b".into(),
                ..one.clone()
            },
            "scan",
            &powers,
        ),
        plan_digest(
            &BundleManifest {
                publisher: "b".into(),
                ..one.clone()
            },
            "scan",
            &powers,
        ),
        plan_digest(
            &BundleManifest {
                revision: "b".into(),
                ..one.clone()
            },
            "scan",
            &powers,
        ),
        plan_digest(
            &BundleManifest {
                manifest_digest: "b".into(),
                ..one.clone()
            },
            "scan",
            &powers,
        ),
        plan_digest(&one, "another", &powers),
        plan_digest(&one, "scan", &powers[..1]),
        plan_digest(&one, "scan", &["x:ax:b".to_owned()]),
    ] {
        assert!(seen.insert(other));
    }
}

proptest! {
    /// Against a plain model: which bundles are in, and which packs are pinned. After any run of changes the owners of
    /// a pack are exactly those of the model, and what a removal names is exactly what nobody in the model holds.
    #[test]
    fn owners_always_are_the_bundles_and_pins_that_stand(acts in prop::collection::vec((0..4u8, 0..5usize, 0..6usize), 0..40)) {
        let packs = ["heron", "otter", "lynx", "crane", "talk", "notes"];
        let named: [&[usize]; 5] = [&[0, 1, 4], &[1, 2], &[0, 1, 2, 3], &[4, 5], &[3, 5, 0]];
        let bundles: Vec<_> = (0..5)
            .map(|i| {
                let items: Vec<_> = named[i].iter().map(|p| (packs[*p], HubPin::None)).collect();
                bundle(&format!("b{i}"), &items)
            })
            .collect();
        let system = system_protected_packs();
        let (mut graph, mut on, mut pins) = (empty(), BTreeMap::new(), BTreeSet::new());
        for (act, b, p) in acts {
            let id = format!("b{b}");
            match act {
                0 => {
                    let standing = on.get(&b).map(|enabled| InstalledBundle {
                        manifest: &bundles[b],
                        enabled: *enabled,
                    });
                    let plan = graph
                        .plan_install(
                            &bundles[b],
                            standing.as_ref(),
                            &BTreeSet::new(),
                            &scan(&[]),
                            None,
                        )
                        .unwrap();
                    prop_assert_eq!(plan.already_satisfied, on.contains_key(&b));
                    graph = graph.without_bundle(&id).with(plan.edges_after);
                    on.entry(b).or_insert(true);
                }
                1 => {
                    let plan = graph.plan_remove(&id, &system);
                    let was = on.remove(&b).is_some();
                    prop_assert_eq!(plan.was_installed, was);
                    let gone: BTreeSet<_> =
                        plan.packs_to_remove.iter().map(String::as_str).collect();
                    let expected: BTreeSet<_> = named[b]
                        .iter()
                        .filter(|p| {
                            was && !pins.contains(*p) && !on.keys().any(|o| named[*o].contains(p))
                        })
                        .map(|p| packs[*p])
                        .filter(|p| !system.contains(*p))
                        .collect();
                    prop_assert_eq!(gone, expected);
                    graph = graph.without_bundle(&id);
                }
                2 => {
                    if let Some(enabled) = on.get_mut(&b) {
                        *enabled = !*enabled;
                        graph = graph.with(graph.plan_set_enabled(&id, *enabled).edges_after);
                    }
                }
                _ => {
                    if pins.remove(&p) {
                        graph = graph.without_pin(packs[p]);
                    } else {
                        pins.insert(p);
                        graph = graph.with([graph.plan_pin(packs[p], HubPin::None).unwrap()]);
                    }
                }
            }
            for (p, pack) in packs.iter().enumerate() {
                let owners = on.keys().filter(|b| named[**b].contains(&p)).count()
                    + usize::from(pins.contains(&p));
                prop_assert_eq!(graph.refcount(pack) as usize, owners);
                let wanted = system.contains(*pack)
                    || pins.contains(&p)
                    || on.iter().any(|(b, enabled)| *enabled && named[*b].contains(&p));
                prop_assert_eq!(graph.pack_wanted_on(pack), wanted);
            }
        }
    }
}

use super::*;
use crate::view::run_sight::{FrozenReader, RunSight};
use core_scope::disclosure::{
    DisclosureProfile::{MeetAllReaders, OwnerPresentTierB},
    Tier,
};

fn sight(name: &str, place: Place, window: Window) -> ScopeValue {
    reader_scope(
        id(name),
        Moment(100),
        ProvedReader::Sights(&[Sight {
            place,
            window,
            floor: level::RESTRICTED,
        }]),
    )
}

fn launch(places: Option<BTreeSet<Place>>, frozen: &[Reader]) -> RunSight {
    RunSight {
        places,
        frozen_readers: frozen
            .iter()
            .map(|r| FrozenReader::from_reader(r, Vec::new()))
            .collect(),
        incarnation: id("launch"),
        case_sources: None,
    }
}

#[test]
fn cover_requires_a_common_point_in_the_place_for_live_and_launch_readers() {
    let a = world("a");
    let b = world("b");
    let alpha = project_place(a, ProjectId(id("alpha")));
    let beta = project_place(a, ProjectId(id("beta")));
    let facet = Place {
        facet: Axis::One(id("f1")),
        ..a
    };
    let at = Moment(100);
    let blind = Reader::Value(ScopeValue::nothing(id("blind"), at));
    let restricted = |name, place| Reader::Value(sight(name, place, Window::ALWAYS));
    let readers = [
        (
            Reader::Everything {
                reader: id("owner"),
                at,
            },
            vec![a, b],
        ),
        (
            Reader::EveryWorld {
                reader: id("admin"),
                at,
            },
            vec![a, b],
        ),
        (restricted("world", a), vec![a]),
        (restricted("alpha", alpha), vec![alpha]),
        (restricted("beta", beta), vec![beta]),
        (restricted("f1", facet), vec![facet]),
        (blind.clone(), vec![]),
    ];
    // One point for every distinguishable region, including the project/facet intersections.
    let points = [
        alpha,
        beta,
        Place {
            facet: facet.facet,
            ..alpha
        },
        Place {
            facet: facet.facet,
            ..beta
        },
        b,
    ];
    let frozen = [
        (vec![], vec![a, b]),
        (vec![restricted("frozen-a", alpha)], vec![alpha]),
        (vec![restricted("frozen-b", beta)], vec![beta]),
        (vec![restricted("frozen-a", alpha), blind], vec![]),
    ];
    let cuts = [
        None,
        Some(BTreeSet::new()),
        Some(BTreeSet::from([alpha])),
        Some(BTreeSet::from([beta, b])),
    ];
    assert!(!effective_readers_cover_place(&[], &[], &a));
    assert!(!effective_readers_cover_place_under_sight(
        &[],
        &[],
        None,
        &a
    ));
    for place in [a, b, alpha, beta, facet] {
        for (who, sees) in &readers {
            let caller = std::slice::from_ref(who);
            for (audience, allowed) in readers
                .iter()
                .map(|(r, v)| (std::slice::from_ref(r), v.as_slice()))
                .chain([(&[][..], &[a, b][..])])
            {
                let common = |point: &Place| {
                    point.is_inside(&place)
                        && sees.iter().any(|p| point.is_inside(p))
                        && allowed.iter().any(|p| point.is_inside(p))
                };
                let expected = points.iter().any(common);
                assert_eq!(
                    effective_readers_cover_place(caller, audience, &place),
                    expected
                );
                assert_eq!(
                    effective_readers_cover_place_under_sight(caller, audience, None, &place),
                    expected
                );
                for (initial, scope) in &frozen {
                    for cut in &cuts {
                        let run = launch(cut.clone(), initial);
                        let expected = points.iter().any(|p| {
                            common(p)
                                && scope.iter().any(|s| p.is_inside(s))
                                && cut
                                    .as_ref()
                                    .is_none_or(|xs| xs.iter().any(|x| p.is_inside(x)))
                        });
                        assert_eq!(
                            effective_readers_cover_place_under_sight(
                                caller,
                                audience,
                                Some(&run),
                                &place
                            ),
                            expected,
                            "at {place:?}, caller {sees:?}, audience {allowed:?}, frozen {scope:?}, cut {cut:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn requires_read_sight_refuses_missing_and_disjoint_subplace_sight() {
    let mut pack = notes();
    pack.verb_marks
        .push((n("notes.list"), core_pack_api::VerbMark::RequiresReadSight));
    let v = vault_with(&core_declaration(), pack, None, Batch::new());
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.holder("bob");
    let a = world("a");
    p.give(bob, &[n("notes.list")], Reach::At(a));
    let mut req = request(&p, "bob", "notes.list", ActInput::default());
    let refusal = judged(&v.read(&p), &req).unwrap_err();
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    assert_eq!(
        refusal.why,
        "the readers of this act lack read sight at its place"
    );
    let sub = |name| Place {
        facet: Axis::One(id(name)),
        ..a
    };
    p.give(bob, &[powers::READ], Reach::At(sub("alpha")));
    let read = v.read(&p);
    judged(&read, &req).unwrap();
    req.place = sub("beta");
    assert_eq!(
        judged(&read, &req).unwrap_err().word,
        core_grant::words::MISSING_POWER
    );
}

#[test]
fn exclusions_follow_a_grant_and_its_delegate_but_leave_independent_sights_intact() {
    use core_scope::ScopeValueRules;
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let mut db = TestStore::new(&p, &delegation_core(), &[]);
    let bob = p.holder("bob");
    let cy = p.holder("cy");
    let w = world("a");
    let [a, b] = ["a", "b"].map(|name| {
        let project = ProjectId(id(name));
        let place = project_place(w, project);
        db.owner_project(&p, project, place, &[], 10);
        place
    });
    let nested = Place {
        facet: Axis::One(id("nested")),
        ..b
    };
    let c = Place {
        facet: Axis::One(id("c")),
        ..w
    };
    let first = p.give(bob, &[powers::READ, powers::GIVE], Reach::At(w));
    p.delegate("bob", cy, &[powers::READ], Reach::At(w));
    for reach in [Reach::At(w), Reach::Vault] {
        p.give(bob, &[n("notes.write")], reach);
    }
    p.narrow(first, b, powers::READ);
    let read = db.read_at(&p, 100);
    for holder in [bob, cy] {
        let reader = scope_of(&read, &holder, read.folded.role_value());
        let readers = std::slice::from_ref(&reader);
        assert!(!matches!(reader, Reader::EveryWorld { .. }));
        for (place, expected) in [(w, true), (a, true), (b, false), (nested, false)] {
            assert_eq!(
                reader.admits_at_in(Some(&read.snapshot), &place, Moment(10), level::PRIVATE),
                expected
            );
            assert_eq!(
                effective_readers_cover_place(readers, &[], &place),
                expected
            );
        }
        assert!(!reader.value_over(&BTreeSet::from([w.world])).admits(
            &b,
            Moment(10),
            level::PRIVATE
        ));
        let only_b = Reader::Value(sight("only-b", b, Window::ALWAYS));
        assert!(!effective_readers_cover_place(readers, &[only_b], &w));
    }
    p.narrow(first, c, powers::READ);
    let second = p.give(bob, &[powers::READ], Reach::At(w));
    for place in [a, c] {
        p.narrow(second, place, powers::READ);
    }
    let read = db.read_at(&p, 100);
    for (place, expected) in [(a, true), (b, true), (c, false)] {
        assert_eq!(private_at(&read, bob, place), expected);
    }
    p.give(bob, &[powers::READ], Reach::At(c));
    let restored = db.read_at(&p, 100);
    assert!(private_at(&restored, bob, c));
    assert!(!private_at(&restored, cy, b));
    assert!(!private_at(&read, bob, c));
}

#[test]
fn quorum_holders_setting_flows_into_both_wait_judgements() {
    let mut p = People::new(&["ann", "bea"], &["scribe"]);
    p.give(
        p.holder("scribe"),
        &[powers::READ, n("notes.write"), n("notes.list")],
        Reach::At(world("a")),
    );
    for (setting, expected) in [
        (None, None),
        (Some(1), None),
        (Some(2), Some(2)),
        (Some(-1), Some(u32::MAX)),
    ] {
        let mut v = vault();
        if let Some(value) = setting {
            v.db.set(
                core_checkin::keys::QUORUM_HOLDERS,
                core_setting::SettingPlace::Vault,
                Value::Int(value),
            );
        }
        let read = v.read(&p);
        for verb in ["notes.write", "notes.list"] {
            let (power, mut facts) = wait_case(&read, &p, "scribe", verb);
            facts.run_proposal = true;
            let plain = does_it_wait(&read, &facts, &power, None).unwrap();
            let (with_contributors, _) =
                does_it_wait_with_contributors(&read, &facts, &power, None, None, &[]).unwrap();
            for decision in [plain, with_contributors] {
                if verb == "notes.list" {
                    assert!(matches!(decision, Waits::Go(GoBasis::Read)));
                } else {
                    let Waits::Ask { plan, .. } = decision else {
                        panic!("write proposal must ask");
                    };
                    assert_eq!(plan.to, core_checkin::AskTo::Ladder);
                    assert_eq!(plan.proof.quorum, expected, "{setting:?}");
                }
            }
        }
    }
}

#[test]
fn only_a_present_owner_can_cover_excluded_tier_b_rows() {
    let w = world("a");
    let a = project_place(w, ProjectId(id("a")));
    let b = project_place(w, ProjectId(id("b")));
    let mut p = People::new(&["ann", "bob"], &[]);
    let bob = p.person("bob");
    let grant = p.give(Holder::person(bob), &[powers::READ], Reach::At(w));
    p.narrow(grant, b, powers::READ);
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    db.profile(OwnerPresentTierB);
    let mixed = [
        shown("permitted", a, level::RESTRICTED),
        shown("public", b, level::PUBLIC),
    ];
    let excluded = [shown("excluded", b, level::RESTRICTED), mixed[1]];
    let whole = [shown("whole", w, level::RESTRICTED), mixed[1]];
    for (name, maker, others, present) in [
        ("with-owner", p.person("ann"), vec![bob], true),
        ("without-owner", bob, vec![], false),
    ] {
        let place = Place {
            relationship: Axis::One(id(name)),
            ..w
        };
        db.room(&room(id(name), place, maker, &others));
        let read = db.read(&p);
        let audience = show_to(&read, place, &[]);
        let projected = project_audience(&read, &place, &[], OwnerPresentTierB);
        let revalidate = |rows: &[Shown], tier| {
            revalidate_projected_audience_with_clamp(
                &read,
                &projected,
                &place,
                &[],
                read.folded.role_value(),
                &[],
                rows,
                None,
                tier,
            )
        };
        for (rows, expected) in [(&mixed, present), (&whole, present), (&excluded, false)] {
            let bind = |profile| audience.bind_with_profile(rows, Moment(50), profile);
            assert_eq!(
                bind(MeetAllReaders).unwrap_err().word,
                core_scope::words::AUDIENCE_WIDER
            );
            let bound = bind(OwnerPresentTierB);
            let stream = revalidate(rows, Tier::B);
            if expected {
                assert_eq!(bound.unwrap().readers, stream.as_ref().unwrap().0.readers);
                assert!(stream.unwrap().1.presence_notice);
            } else {
                assert_eq!(bound.unwrap_err().word, core_scope::words::AUDIENCE_WIDER);
                assert_eq!(stream.unwrap_err().word, core_scope::words::AUDIENCE_WIDER);
            }
        }
        assert_eq!(
            revalidate(&mixed[1..], Tier::A).unwrap_err().word,
            core_scope::words::AUDIENCE_WIDER
        );
    }
}

#[test]
fn narrower_base_sights_must_overlap_in_time_even_at_a_wider_place() {
    use crate::view::{NarrowedGrantSight, NarrowedReader};
    let w = world("a");
    let b = project_place(w, ProjectId(id("b")));
    let reader = |name, from, until, narrow| {
        let base = sight(
            name,
            b,
            Window {
                from: Some(Moment(from)),
                until: Some(Moment(until)),
            },
        );
        if narrow {
            let grant = NarrowedGrantSight::new(Reach::At(w), vec![b]).unwrap();
            NarrowedReader::into_reader(base, vec![grant])
        } else {
            Reader::Value(base)
        }
    };
    let cut = launch(Some(BTreeSet::from([b])), &[]);
    for until in [20, 30, 31, 35] {
        let first = [reader("first", 10, until, true)];
        for narrow in [false, true] {
            let second = [reader("second", 30, 40, narrow)];
            for (place, run) in [(b, None), (w, Some(&cut)), (w, None)] {
                let expected = until > 30 || (place == w && run.is_none() && narrow);
                assert_eq!(
                    effective_readers_cover_place_under_sight(&first, &second, run, &place),
                    expected,
                    "end {until}, narrow {narrow}, place {place:?}, cut {}",
                    run.is_some()
                );
            }
        }
    }
}

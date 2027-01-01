use super::*;
use core_scope::audience::{AccessContextSignals, ProjectedAudience};
use core_scope::disclosure::{
    DisclosureProfile::{MeetAllReaders, OwnerPresentTierB},
    Tier,
};
use core_scope::{AreaMembershipInput, CircleLabelVisibility};

const PRIVATE_LABEL: &str = "private circle label";

fn membership(area: Place, person: PersonId) -> AreaMembershipInput {
    AreaMembershipInput {
        circle_id: id("private-circle"),
        area,
        subject: person.0,
        label: PRIVATE_LABEL.to_string(),
        visibility: CircleLabelVisibility::Private,
        active: true,
    }
}

fn assert_revoked(err: Refusal) {
    assert_eq!(err.word, core_scope::words::AUDIENCE_REVOKED);
    assert!(!err.why.contains(PRIVATE_LABEL));
}

#[test]
fn revoking_either_grant_or_membership_invalidates_delivery_without_disclosing_labels() {
    use core_rows::readers::Readers;
    use core_scope::row_readers::{HeldAt, row_readers_admit_live};
    use core_scope::{AreaLabelAuth, filter_memberships_for_area};
    let mut p = People::new(&["owner", "alice"], &[]);
    let owner = p.person("owner");
    let alice = p.person("alice");
    let grant = p.give(Holder::person(alice), &[powers::READ], Reach::Vault);
    let mut db = TestStore::open(owner, &room_declaration(), &[]);
    let place = Place {
        relationship: Axis::One(id("room")),
        ..world("w")
    };
    let members = room(id("room"), place, owner, &[alice]);
    db.room(&members);
    let labels = filter_memberships_for_area(
        &place,
        &[membership(place, alice)],
        AreaLabelAuth::default(),
    );
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].label, None);
    let row = Shown {
        written: Moment(20),
        ..shown("message", place, level::UNSTAMPED)
    };
    let role = default_role_table();
    let deliver = |read: &ReadState, projection: &ProjectedAudience| {
        revalidate_projected_audience(read, projection, &place, &[], &role, &[], &[row])
    };
    let before = db.read_at(&p, 30);
    let subscribed = project_audience(&before, &place, &[], MeetAllReaders);
    assert!(subscribed.readers.contains(&alice.0));
    deliver(&before, &subscribed).unwrap();

    // Revoke each source independently, starting from the same subscription.
    p.take_back("owner", grant);
    let revoked = db.read_at(&p, 35);
    let epoch = audience_epoch(&revoked, &place);
    assert_eq!(epoch.membership_rev, subscribed.epoch.membership_rev);
    assert_ne!(epoch.grant_rev, subscribed.epoch.grant_rev);
    assert_revoked(deliver(&revoked, &subscribed).unwrap_err());
    let scope = scope_of(&revoked, &Holder::person(alice), &role)
        .value_over(&BTreeSet::from([place.world]));
    let result = row_readers_admit_live(
        &scope,
        Some(alice.0),
        &Readers::named([alice.0]),
        HeldAt {
            place,
            written: row.written,
        },
        subscribed.epoch,
        epoch,
        &|_, _, _| false,
    );
    assert_revoked(result.unwrap_err());

    db.room(
        &members
            .remove(&human(owner), alice.0, Moment(40))
            .unwrap()
            .roster,
    );
    let mut removed = db.snapshot((*before.folded).clone());
    removed.times = Times {
        authority: Moment(45),
        recording: Moment(45),
    };
    assert_eq!(
        audience_epoch(&removed, &place).grant_rev,
        subscribed.epoch.grant_rev
    );
    assert_revoked(deliver(&removed, &subscribed).unwrap_err());
    let fresh = project_audience(&removed, &place, &[], MeetAllReaders);
    assert!(!fresh.readers.contains(&alice.0));
    assert!(fresh.readers.contains(&owner.0));
    deliver(&removed, &fresh).unwrap();

    deliver(&before, &subscribed).unwrap();
}

#[test]
fn transport_consent_and_visitor_labels_neither_grant_nor_clip_powers() {
    let mut p = People::new(&["owner", "resident", "visitor"], &[]);
    let candidates = [powers::READ, powers::WORK, powers::GIVE];
    p.give(p.holder("visitor"), &candidates, Reach::Vault);
    let place = Place {
        relationship: Axis::One(id("room")),
        ..world("w")
    };
    let mut db = TestStore::open(p.person("owner"), &room_declaration(), &[]);
    db.room(&room(id("room"), place, p.person("owner"), &[]));
    let read = db.read_at(&p, 30);
    for resident in [true, false] {
        for consent_present in [true, false] {
            for labeled_visitor in [true, false] {
                let signals = AccessContextSignals {
                    transport_identity: if resident {
                        "local-unix-socket-resident"
                    } else {
                        "remote-visitor-relay"
                    }
                    .into(),
                    transport_claims_resident: resident,
                    place,
                    consent_present,
                    labeled_visitor,
                };
                for (person, granted) in [("resident", false), ("visitor", true)] {
                    let access = evaluate_effective_access_without_implicit_privilege(
                        &read,
                        &p.holder(person),
                        &place,
                        &default_role_table(),
                        &candidates,
                        BTreeSet::new(),
                        &signals,
                    );
                    let expected = if granted {
                        BTreeSet::from(candidates.clone())
                    } else {
                        BTreeSet::new()
                    };
                    assert_eq!(access.granted_powers, expected);
                    assert_eq!(!access.effective_scope.sights.is_empty(), granted);
                }
            }
        }
    }
}

#[test]
fn destination_pause_and_live_profile_constrain_projection_and_delivery() {
    let mut p = People::new(&["owner", "guest"], &["agent"]);
    let w = world("w");
    let place = Place {
        relationship: Axis::One(id("room")),
        ..w
    };
    let home = Place {
        facet: Axis::One(id("owner-private")),
        ..w
    };
    let agent = p.person("agent");
    let grant = p.give(Holder::person(agent), &[powers::READ], Reach::At(place));
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    db.room(&room(
        id("room"),
        place,
        p.person("owner"),
        &[agent, p.person("guest")],
    ));
    db.profile(OwnerPresentTierB);
    db.pause_after(20);
    db.last_use(grant, w, 50);
    let role = default_role_table();
    let read = db.read_at(&p, 55);
    let audience = show_to(&read, place, &[]);
    let initial = project_audience(&read, &place, &[], OwnerPresentTierB);
    let tier_b = shown("tier-b", home, level::PRIVATE);
    let tier_a = shown("tier-a", home, level::RESTRICTED);
    let deliver = |read: &ReadState, projection: &ProjectedAudience, row, tier| {
        revalidate_projected_audience_with_clamp(
            read,
            projection,
            &place,
            &[],
            &role,
            &[],
            &[row],
            None,
            tier,
        )
    };
    let (_, verdict) = deliver(&read, &initial, tier_b, Tier::B).unwrap();
    assert!(verdict.admitted && verdict.presence_notice);
    assert_eq!(
        deliver(&read, &initial, tier_a, Tier::A).unwrap_err().word,
        core_scope::words::AUDIENCE_WIDER
    );
    let bind = |read: &ReadState, row| audience.bind_with_read(read, &[row], Moment(55));
    bind(&read, tier_b).unwrap();
    assert_eq!(
        bind(&read, tier_a).unwrap_err().word,
        core_scope::words::AUDIENCE_WIDER
    );

    let other = Place {
        relationship: Axis::One(id("other")),
        ..w
    };
    let row = shown("message", place, level::UNSTAMPED);
    assert_revoked(
        revalidate_projected_audience(&read, &initial, &other, &[], &role, &[], &[row])
            .unwrap_err(),
    );
    deliver(&db.read_at(&p, 69), &initial, tier_b, Tier::B).unwrap();
    for now in [70, 80] {
        assert_revoked(deliver(&db.read_at(&p, now), &initial, tier_b, Tier::B).unwrap_err());
    }

    db.profile(MeetAllReaders);
    let strict = db.read_at(&p, 56);
    assert_revoked(deliver(&strict, &initial, tier_b, Tier::B).unwrap_err());
    let fresh = project_audience(&strict, &place, &[], MeetAllReaders);
    assert_eq!(
        deliver(&strict, &fresh, tier_b, Tier::B).unwrap_err().word,
        core_scope::words::AUDIENCE_WIDER
    );
    assert_eq!(
        bind(&strict, tier_b).unwrap_err().word,
        core_scope::words::AUDIENCE_WIDER
    );
}

#[test]
fn epochs_track_grants_roles_project_seats_and_contact_edits() {
    use core_scope::contact::Giver;
    let mut p = People::new(&["ann", "bob", "eve"], &["bot"]);
    let ann = p.person("ann");
    let bob = p.person("bob");
    let w = world("a");
    let project = ProjectId(id("project"));
    let place = project_place(w, project);
    let grant = p.give(p.holder("bob"), &[powers::READ], Reach::At(w));
    let bot = p.give(
        p.holder("bot"),
        &[powers::READ, core_setting::CIRCLE_VISIBILITY],
        Reach::At(w),
    );
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    db.pause_after(50);
    db.last_use(bot, w, 10);
    db.project(&p, project, place, led_by(ann, &[ann, bob], &[]), 10);
    let epoch = |db: &TestStore, p: &People| {
        let mut read = db.read_at(p, 100);
        read.times.recording = Moment(50);
        audience_epoch(&read, &place)
    };
    let baseline = epoch(&db, &p);
    p.narrow(
        grant,
        Place {
            facet: Axis::One(id("facet")),
            ..place
        },
        powers::READ,
    );
    let narrowed = epoch(&db, &p);
    assert_ne!(baseline.grant_rev, narrowed.grant_rev);

    db.change_seats(
        &p,
        project,
        led_by(ann, &[ann, bob, p.person("eve")], &[]),
        20,
    );
    let mut previous = epoch(&db, &p);
    assert_ne!(previous.membership_rev, narrowed.membership_rev);
    let contact = id("hana");
    let giver = Giver {
        who: ann.0,
        is_owner: true,
    };
    let sight = |place, floor| {
        vec![Sight {
            place,
            window: Window::ALWAYS,
            floor,
        }]
    };
    let original =
        ContactScope::give(contact, sight(w, level::PRIVATE), &giver, Moment(25)).unwrap();
    let narrow = original
        .narrow(sight(place, level::PUBLIC), ann.0, Moment(30))
        .unwrap();
    for (scope, when) in [(original, 25), (narrow, 30)] {
        let key = RowKey::by_id(core_scope::TABLE_CONTACT, contact);
        let row = Draft::new(key, n("scope.contact_scope"), w, scope.to_bytes());
        db.apply_at(Batch::new().put(row), "contact", when);
        let current = epoch(&db, &p);
        assert_ne!(current.membership_rev, previous.membership_rev);
        previous = current;
    }
    let Value::Map(mut roles) = default_role_table() else {
        panic!("expected a role table map");
    };
    roles.insert(
        "custom_role".into(),
        Value::List(vec![Value::Text(powers::READ.as_str().into())]),
    );
    db.set(
        KEY_ROLE_TABLE,
        core_setting::SettingPlace::Vault,
        Value::Map(roles),
    );
    assert_ne!(epoch(&db, &p).grant_rev, previous.grant_rev);

    use core_scope::{OpenPoint, OpenPointRegistry};
    let registry = OpenPointRegistry::new();
    let labels = [membership(place, bob)];
    let check = |read: &ReadState, viewer, allowed| {
        let (context, _) = dispatch_open_point(
            read,
            &registry,
            OpenPoint::Checkin,
            place,
            Some(bob.0),
            Some(viewer),
            false,
            &labels,
            None,
            &BTreeMap::new(),
        );
        if allowed {
            assert!(
                context
                    .memberships
                    .iter()
                    .any(|m| m.label.as_deref() == Some(PRIVATE_LABEL))
            );
        } else {
            assert!(context.memberships.iter().all(|m| m.label.is_none()));
        }
    };
    let mut read = db.read_at(&p, 100);
    for (now, allowed) in [(50, true), (59, true), (60, false), (100, false)] {
        read.times.recording = Moment(now);
        check(&read, p.holder("bot"), allowed);
    }
    let mut core = room_declaration();
    core.keys.retain(|key| key.name != KEY_ROLE_TABLE);
    let mut missing = db.read_at(&p, 100);
    missing.times.recording = Moment(50);
    missing.tables = Arc::new(put_together(&core, &[]).unwrap());
    Arc::make_mut(&mut missing.folded).refresh_role_table(&missing.snapshot, &missing.tables.keys);
    assert!(role_table_in_force(&missing, &ParentChain::alone(place)).is_err());
    check(&missing, p.holder("bot"), false);
    check(&missing, p.holder("ann"), true);
}

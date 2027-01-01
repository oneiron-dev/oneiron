use super::*;
use core_scope::disclosure::{
    DisclosureProfile::{MeetAllReaders, OwnerPresentTierB},
    Tier,
};
use core_scope::log::History;

impl TestStore {
    fn index_destinations(&mut self) {
        self.write.keep_index(ROOMS_BY_PLACE);
        self.write.keep_index(THREADS_BY_PLACE);
    }
}

fn root_seats(owner: PersonId, members: &[PersonId]) -> Seats {
    Seats {
        board: vec![owner],
        ..seats(members, &[])
    }
}

fn relation(place: Place, rel: &str) -> Place {
    Place {
        relationship: Axis::One(id(rel)),
        ..place
    }
}

fn facet(place: Place) -> Place {
    Place {
        facet: Axis::One(id("sub")),
        ..place
    }
}

fn thread(
    parent: Id,
    place: Place,
    starter: PersonId,
    member: PersonId,
    when: u64,
) -> PrivateThread {
    let actor = human(starter);
    let thread_id = PrivateThread::id_of(&parent, &place, &actor.who, Moment(when));
    PrivateThread::start(thread_id, parent, place, &actor, Moment(when))
        .unwrap()
        .roster
        .add(&actor, member.0, History::Full, Moment(when + 1))
        .unwrap()
        .roster
}

fn assert_members(read: &ReadState, place: Place, expected: &[PersonId]) {
    let actual = destination_roster_for_read(read, &place);
    let ids: BTreeSet<_> = actual.members.iter().map(|m| m.who).collect();
    assert_eq!(
        ids,
        expected.iter().map(|id| id.0).collect(),
        "at {place:?}"
    );
    assert_eq!(ids.len(), actual.members.len(), "duplicate at {place:?}");
}

fn assert_changed(before: &ReadState, after: &ReadState, place: Place) {
    assert_ne!(
        audience_epoch(before, &place).membership_rev,
        audience_epoch(after, &place).membership_rev,
        "at {place:?}"
    );
}

#[test]
fn co_located_destinations_include_each_standing_member_once() {
    let names = ["ann", "bob", "cy", "dave", "eve", "departed"];
    let mut p = People::new(&names, &[]);
    let [ann, bob, cy, dave, eve, departed] = names.map(|name| p.person(name));
    p.people.put_out(&departed);
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    let w = world("a");
    let shared = ProjectId(id("shared"));
    let alone = ProjectId(id("alone"));
    let rooms = relation(w, "rooms");
    let place = project_place(w, shared);
    for (dest, first, second) in [(place, "r1", "r2"), (rooms, "ra", "rb")] {
        db.room(&room(id(first), dest, ann, &[bob]));
        db.room(&room(id(second), dest, ann, &[cy, departed]));
    }
    db.thread(&thread(id("r1"), place, ann, dave, 10));
    for project in [shared, alone] {
        db.project(
            &p,
            project,
            project_place(w, project),
            led_by(ann, &[ann, eve, departed], &[]),
            10,
        );
    }
    let read = db.read(&p);
    assert_members(&read, place, &[ann, bob, cy, dave, eve]);
    assert_members(&read, rooms, &[ann, bob, cy]);
    assert_members(&read, project_place(w, alone), &[ann, eve]);
}

#[test]
fn enclosing_membership_changes_reach_subplaces_with_or_without_indexes() {
    let names = ["ann", "room", "project", "world", "thread", "extra"];
    let p = People::new(&names, &["bot"]);
    let [ann, in_room, in_project, in_world, in_thread, extra] = names.map(|name| p.person(name));
    let w = world("a");
    let project = ProjectId(id("p"));
    let branch = project_place(w, project);
    let sub = facet(relation(branch, "sub"));
    let r = relation(w, "parent");
    let t = relation(w, "thread");
    let house = crate::folded::house_room_place();
    let parent = ProjectId(id("world"));
    let child = ProjectId(id("child"));
    let other = world("p");
    let nested = project_place(other, child);
    for indexed in [false, true] {
        let mut db = TestStore::new(&p, &room_declaration(), &[]);
        if indexed {
            db.index_destinations();
        }
        let parent_room = room(id("room"), r, ann, &[in_room]);
        let private = thread(parent_room.room(), t, ann, in_thread, 10);
        db.room(&parent_room);
        db.room(&room(id("house"), house, ann, &[]));
        db.thread(&private);
        db.project(
            &p,
            project,
            branch,
            led_by(ann, &[ann, in_project], &[]),
            10,
        );
        db.project(&p, parent, other, led_by(ann, &[ann, in_world], &[]), 10);
        db.project(&p, child, nested, led_by(ann, &[ann], &[parent]), 11);
        let before = db.read(&p);
        for (place, who) in [
            (facet(r), in_room),
            (facet(house), p.person("bot")),
            (sub, in_project),
            (nested, in_world),
            (facet(t), in_thread),
        ] {
            assert_members(&before, place, &[ann, who]);
        }
        let actor = human(ann);
        db.room(
            &parent_room
                .add(&actor, extra.0, History::Full, None, Moment(20))
                .unwrap()
                .roster,
        );
        let with_room = db.read(&p);
        db.thread(
            &private
                .add(&actor, extra.0, History::Full, Moment(21))
                .unwrap()
                .roster,
        );
        let with_thread = db.read(&p);
        db.change_seats(&p, project, led_by(ann, &[ann, in_project, extra], &[]), 22);
        let with_project = db.read(&p);
        for (place, who, prior, after) in [
            (facet(r), in_room, &before, &with_room),
            (facet(t), in_thread, &with_room, &with_thread),
            (sub, in_project, &with_thread, &with_project),
        ] {
            assert_changed(prior, after, place);
            assert_members(after, place, &[ann, who, extra]);
        }
    }
}

#[test]
fn room_history_preserves_membership_gaps_without_excluding_current_readers() {
    use core_scope::ScopeValueRules;
    use proofs_harness::{claim, hold, proptest::option::of};

    let core = room_declaration();
    let p = People::new(&["ann", "bob"], &[]);
    let ann = p.person("ann");
    let bob = p.person("bob");
    let actor = human(ann);
    let place = world("a");
    let joined = |label, when| {
        room(id(label), place, ann, &[])
            .add(&actor, bob.0, History::FromNow, None, Moment(when))
            .unwrap()
            .roster
    };
    let check = |(start, end, active, extra): (u64, u64, u64, Option<u64>)| {
        let present = |t| t >= active || extra.is_some_and(|x| t >= x);
        let readable = |t| present(t) || (start..end).contains(&t);
        for (past, live) in [("r1", "r2"), ("r2", "r1")] {
            let mut db = TestStore::new(&p, &core, &[]);
            let left = joined(past, start)
                .remove(&actor, bob.0, Moment(end))
                .unwrap();
            db.room(&left.roster);
            db.room(&joined(live, active));
            if let Some(another) = extra {
                db.room(&joined("r3", another));
            }
            let read = db.read(&p);
            let audience = show_to(&read, place, &[]);
            assert!(audience.proved_members.contains(&bob.0));
            let roster = &audience.destination;
            assert_eq!(roster.members.iter().filter(|m| m.who == bob.0).count(), 1);
            let current = roster.member(&bob.0).unwrap();
            let scope = scope_now(&read, &Holder::person(bob), &place).unwrap();
            for t in 0..=100 {
                assert_eq!(current.window.contains(Moment(t)), present(t));
                assert_eq!(scope.admits(&place, Moment(t), level::PRIVATE), readable(t));
                if extra.is_none() && end <= active {
                    let hits = scope.sights.iter().filter(|s| s.window.contains(Moment(t)));
                    assert_eq!(hits.count(), usize::from(readable(t)));
                }
            }
            let mut row = shown("entry", place, level::PRIVATE);
            for edge in [start, end, active].into_iter().chain(extra) {
                for t in [edge - 1, edge] {
                    row.written = Moment(t);
                    let correct = match audience.bind(&[row], read.times.authority) {
                        Ok(bound) => readable(t) && bound.readers.contains(&bob.0),
                        Err(err) => !readable(t) && err.word == core_scope::words::AUDIENCE_WIDER,
                    };
                    claim(correct, "wrong disclosure at a membership boundary")?;
                }
            }
        }
        Ok(())
    };
    for extra in [None, Some(50), Some(30)] {
        check((10, 50, 80, extra)).unwrap();
    }
    hold(
        "room history",
        (10..50u64, 50..90u64, 10..=100u64, of(10..=100u64)),
        check,
    )
    .unwrap();
}

#[test]
fn room_and_project_membership_override_a_future_thread_window_once() {
    let names = ["ann", "bob", "cy"];
    let p = People::new(&names, &[]);
    let [ann, bob, cy] = names.map(|name| p.person(name));
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    let project = ProjectId(id("windows"));
    let place = project_place(world("a"), project);
    let actor = human(ann);
    let mut later = room(id("later"), place, ann, &[]);
    let mut private = PrivateThread::start(id("thread"), later.room(), place, &actor, Moment(10))
        .unwrap()
        .roster;
    for person in [bob, cy] {
        later = later
            .add(&actor, person.0, History::FromNow, None, Moment(200))
            .unwrap()
            .roster;
        private = private
            .add(&actor, person.0, History::FromNow, Moment(200))
            .unwrap()
            .roster;
    }
    db.thread(&private);
    db.room(&later);
    let before = db.read(&p);
    let inactive = destination_roster_for_read(&before, &place);
    db.room(
        &room(id("active"), place, ann, &[])
            .add(&actor, bob.0, History::FromNow, None, Moment(50))
            .unwrap()
            .roster,
    );
    db.project(&p, project, place, led_by(ann, &[ann, cy], &[]), 10);
    let after = db.read(&p);
    let now = after.times.authority;
    assert_changed(&before, &after, place);
    let roster = destination_roster_for_read(&after, &place);
    let audience = show_to(&after, place, &[]);
    let projected = project_audience(&after, &place, &[], MeetAllReaders);
    let active = audience
        .bind_with_profile(&[], now, OwnerPresentTierB)
        .unwrap();
    for who in [bob.0, cy.0] {
        assert!(!inactive.member(&who).unwrap().window.contains(now));
        assert!(roster.member(&who).unwrap().window.contains(now));
        assert_eq!(
            roster
                .members
                .iter()
                .filter(|m| m.who == who && m.window.contains(now))
                .count(),
            1
        );
        assert!(audience.proved_members.contains(&who));
        assert!(active.readers.contains(&who));
        assert_eq!(
            audience
                .named(now)
                .iter()
                .filter(|n| **n == Named::Person(who))
                .count(),
            1
        );
        assert!(audience.readers.iter().any(|r| r.id() == who));
        assert!(projected.readers.contains(&who));
    }
}

#[test]
fn root_seats_follow_standing_and_ownership_at_vault_and_subroom() {
    let names = ["owner", "bob", "bob2", "guest"];
    let mut p = People::new(&names, &[]);
    let [owner, bob, bob2, guest] = names.map(|name| p.person(name));
    let vault = core_vault::log::log_place();
    let sub = relation(vault, "guest-room");
    let other = world("other");
    for place in [vault, other] {
        p.give(Holder::person(guest), &[powers::READ], Reach::At(place));
    }
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    let root = db.root(vault);
    db.room(&room(id("room"), sub, guest, &[]));
    let before = db.read(&p);
    assert_eq!(
        core_project::read::root_project(&before.snapshot),
        Some(root)
    );
    assert!(
        core_project::roster(&before.snapshot, root)
            .unwrap()
            .member(&owner.0)
            .is_some()
    );
    assert_members(&before, vault, &[]);
    assert_members(&before, sub, &[guest]);
    assert!(
        show_to(&before, vault, &[owner.0, guest.0])
            .proved_members
            .is_empty()
    );
    db.change_seats(&p, root, root_seats(owner, &[owner, bob]), 15);
    let seated = db.read(&p);
    assert!(
        core_project::roster(&seated.snapshot, root)
            .unwrap()
            .member(&bob.0)
            .is_some()
    );
    for place in [vault, sub] {
        assert_changed(&before, &seated, place);
        let audience = show_to(&seated, place, &[]);
        for (person, expected) in [(bob, true), (owner, false), (guest, place == sub)] {
            assert_eq!(audience.destination.member(&person.0).is_some(), expected);
            assert_eq!(audience.proved_members.contains(&person.0), expected);
            assert_eq!(
                audience.readers.iter().any(|r| r.id() == person.0),
                expected
            );
        }
        let named = show_to(&seated, place, &[owner.0]);
        assert!(named.destination.member(&owner.0).is_some());
        assert!(!named.proved_members.contains(&owner.0));
    }
    let projected = project_audience(&seated, &sub, &[], MeetAllReaders);
    let role = role_table_in_force(&seated, &parent_chain_of(&seated, &sub).unwrap()).unwrap();
    let deliver = |place| {
        revalidate_projected_audience(
            &seated,
            &projected,
            &sub,
            &[],
            &role,
            &[],
            &[shown("private", place, level::PRIVATE)],
        )
    };
    assert_eq!(
        deliver(other).unwrap_err().word,
        core_scope::words::AUDIENCE_WIDER
    );
    deliver(sub).unwrap();

    p.people.put_out(&bob);
    let out = db.read(&p);
    db.change_seats(&p, root, root_seats(owner, &[owner, bob2]), 25);
    let replacement = db.read(&p);
    db.change_seats(&p, root, root_seats(owner, &[owner]), 30);
    let removed = db.read(&p);
    db.change_seats(&p, root, root_seats(owner, &[owner, bob2]), 35);
    let restored = db.read(&p);
    p.make_owner(bob2);
    let promoted = db.read(&p);
    for place in [vault, sub] {
        let mut previous = &seated;
        for (current, includes_bob2) in [
            (&out, false),
            (&replacement, true),
            (&removed, false),
            (&restored, true),
            (&promoted, false),
        ] {
            let mut expected = Vec::new();
            if place == sub {
                expected.push(guest);
            }
            if includes_bob2 {
                expected.push(bob2);
            }
            assert_members(current, place, &expected);
            assert_changed(previous, current, place);
            previous = current;
        }
    }
}

#[test]
fn non_root_project_members_reach_every_linked_place_including_the_vault() {
    let names = ["owner", "guest", "root-extra", "member", "extra", "other"];
    let p = People::new(&names, &[]);
    let [owner, guest, root_extra, member, extra, other] = names.map(|name| p.person(name));
    let vault = core_vault::log::log_place();
    let sub = relation(vault, "guest-room");
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    let root = db.root(vault);
    db.room(&room(id("room"), sub, guest, &[]));
    let child = ProjectId(id("real"));
    let place = project_place(world("real"), child);
    db.project(&p, child, place, led_by(member, &[member], &[root]), 12);
    db.change_seats(&p, root, root_seats(owner, &[owner, root_extra]), 20);
    let before = db.read(&p);
    db.change_seats(&p, child, led_by(member, &[member, extra], &[root]), 25);
    let expanded = db.read(&p);
    for dest in [place, facet(relation(place, "child-room"))] {
        assert_members(&before, dest, &[member]);
        assert_members(&expanded, dest, &[member, extra]);
        assert_changed(&before, &expanded, dest);
    }
    db.project(
        &p,
        ProjectId(id("other")),
        vault,
        led_by(other, &[other], &[root]),
        30,
    );
    let linked = db.read(&p);
    assert_members(&linked, vault, &[root_extra, other]);
    assert_members(&linked, sub, &[root_extra, other, guest]);
    for dest in [vault, sub] {
        assert_changed(&before, &linked, dest);
    }
}

#[test]
fn owner_only_seat_changes_neither_prove_presence_nor_change_epochs() {
    let names = ["owner", "second", "guest", "bob"];
    let mut p = People::new(&names, &[]);
    let [owner, second, guest, bob] = names.map(|name| p.person(name));
    p.make_owner(second);
    let vault = core_vault::log::log_place();
    let sub = relation(vault, "guest-room");
    let mut db = TestStore::new(&p, &room_declaration(), &[]);
    db.profile(OwnerPresentTierB);
    let root = db.root(vault);
    db.room(&room(id("room"), sub, guest, &[]));
    let one = db.read(&p);
    let co_owners = |members: &[PersonId]| Seats {
        lead: Some(second),
        board: vec![owner, second],
        ..seats(members, &[])
    };
    db.change_seats(&p, root, co_owners(&[owner, second]), 20);
    let two = db.read(&p);
    db.change_seats(&p, root, co_owners(&[owner, second, bob]), 25);
    let both_with_bob = db.read(&p);
    db.change_seats(&p, root, root_seats(owner, &[owner, bob]), 30);
    let one_with_bob = db.read(&p);
    let row = shown("private", world("private"), level::PRIVATE);
    for place in [vault, sub] {
        assert_eq!(audience_epoch(&one, &place), audience_epoch(&two, &place));
        assert_eq!(
            audience_epoch(&both_with_bob, &place),
            audience_epoch(&one_with_bob, &place)
        );
        assert_changed(&two, &both_with_bob, place);
        for read in [&one, &two, &both_with_bob, &one_with_bob] {
            let roster = destination_roster_for_read(read, &place);
            let audience = show_to(read, place, &[owner.0, second.0, guest.0]);
            for who in [owner, second] {
                assert!(roster.member(&who.0).is_none());
                assert!(!audience.proved_members.contains(&who.0));
            }
            let contact = [id("external")];
            let contacts: &[Id] = if roster.members.is_empty() {
                &contact
            } else {
                &[]
            };
            let proj = project_audience(read, &place, contacts, OwnerPresentTierB);
            let role = role_table_in_force(read, &parent_chain_of(read, &place).unwrap()).unwrap();
            let err = revalidate_projected_audience_with_clamp(
                read,
                &proj,
                &place,
                contacts,
                &role,
                &[],
                &[row],
                None,
                Tier::B,
            )
            .unwrap_err();
            assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
        }
    }
}

#[test]
fn nested_rooms_and_threads_shield_their_rows_and_invalidate_cached_sights() {
    use core_grant::{Change as GrantChange, ChangeSet, Limit, LimitKind};
    use core_rows::store::ReaderRule;
    for indexed in [false, true] {
        let names = ["ann", "outer", "windowed", "inner", "thread", "dual"];
        let mut p = People::new(&names, &[]);
        let [ann, outer, windowed, inner, private, dual] = names.map(|name| p.person(name));
        let mut notes = notes();
        notes.kinds.push(
            KindDecl::new(n("notes.plain"), n("notes.plain"), Shape::Table)
                .read_by(ReaderRule::AnyoneInThePlace),
        );
        let mut db = TestStore::new(&p, &room_declaration(), &[notes]);
        if indexed {
            db.index_destinations();
            db.write.keep_index(THREADS_BY_MEMBER);
        }
        let actor = human(ann);
        let w = world("a");
        let child = relation(w, "child");
        let restricted = relation(w, "thread");
        let later_child = relation(w, "later-child");
        let later_thread = relation(w, "later-thread");
        let main = room(id("outer"), w, ann, &[outer, dual])
            .add(&actor, windowed.0, History::FromNow, None, Moment(20))
            .unwrap()
            .roster
            .remove(&actor, windowed.0, Moment(40))
            .unwrap()
            .roster;
        db.room(&main);
        db.room(
            &room(id("child"), child, ann, &[inner])
                .add(&actor, dual.0, History::FromNow, None, Moment(50))
                .unwrap()
                .roster,
        );
        db.thread(&thread(main.room(), restricted, ann, private, 10));

        let mut write_pair = |place, when| {
            let label = format!("{place:?}-{when}");
            let (memo, batch) = db.memo(place, &label, when, vec![]);
            let plain = RowKey::by_id(n("notes.plain"), id(&label));
            let row = Draft::new(
                plain.clone(),
                n("notes.plain"),
                place,
                label.as_bytes().to_vec(),
            );
            db.apply_at(batch.put(row), &label, when);
            (place, when, [memo, plain])
        };
        let rows = [
            write_pair(w, 30),
            write_pair(facet(w), 15),
            write_pair(facet(w), 20),
            write_pair(facet(w), 30),
            write_pair(facet(w), 40),
            write_pair(facet(w), 45),
            write_pair(child, 30),
            write_pair(child, 50),
            write_pair(child, 60),
            write_pair(facet(child), 30),
            write_pair(restricted, 30),
            write_pair(later_child, 30),
            write_pair(later_thread, 30),
        ];
        let before = db.read(&p);
        for place in [child, facet(child)] {
            assert_members(&before, place, &[ann, inner, dual]);
        }
        assert_members(&before, restricted, &[ann, private]);
        for place in [w, facet(w)] {
            assert_members(&before, place, &[ann, outer, dual]);
        }

        let check = |read: &ReadState, person: PersonId, visible: &dyn Fn(Place, u64) -> bool| {
            let reader = scope_of(read, &Holder::person(person), read.folded.role_value());
            let view =
                NarrowedView::new(read, BodyOf::Pack(n("notes")), reader.clone(), Vec::new());
            for (place, when, keys) in &rows {
                let expected = visible(*place, *when);
                assert_eq!(
                    reader.admits_at_in(Some(&read.snapshot), place, Moment(*when), level::PRIVATE),
                    expected,
                    "indexed {indexed}, reader {person:?}, place {place:?}, t={when}"
                );
                for key in keys {
                    assert_eq!(
                        view.get(key).is_some(),
                        expected,
                        "indexed {indexed}, reader {person:?}, row {key:?}"
                    );
                }
            }
        };
        let in_outer = |place: Place| !place.is_inside(&child) && place != restricted;
        check(&before, outer, &|place, _| in_outer(place));
        check(&before, windowed, &|place, when| {
            in_outer(place) && (20..40).contains(&when)
        });
        check(&before, dual, &|place, when| {
            in_outer(place) || (place.is_inside(&child) && when >= 50)
        });

        let new_room = RoomRoster::make(
            id("later"),
            later_child,
            core_scope::roles::RoomRoles::shipped(),
            &actor,
            Moment(65),
        )
        .unwrap()
        .roster
        .add(&actor, inner.0, History::Full, None, Moment(66))
        .unwrap()
        .roster;
        db.room(&new_room);
        let with_child = db.read(&p);
        assert_members(&with_child, later_child, &[ann, inner]);
        check(&with_child, outer, &|place, _| {
            in_outer(place) && place != later_child
        });
        db.thread(&thread(main.room(), later_thread, ann, private, 68));
        let with_thread = db.read(&p);
        assert_members(&with_thread, later_thread, &[ann, private]);
        check(&with_thread, outer, &|place, _| {
            place == w || place == facet(w)
        });
        check(&before, outer, &|place, _| in_outer(place));

        let owner_grant = p
            .grants
            .standing_of(&p.holder("ann"))
            .into_iter()
            .find(|g| g.role == Some(core_grant::roles::OWNER))
            .unwrap()
            .id;
        let deny = ChangeSet {
            change_set_id: id("deny-outer"),
            authored_under: Some(owner_grant),
            change: GrantChange::Block(Limit {
                subject: Holder::person(outer),
                reach: Reach::At(w),
                kind: LimitKind::Deny,
                expires: None,
            }),
        };
        p.fold("ann", deny.kind(), payload(&deny)).unwrap();
        check(&db.read(&p), outer, &|_, _| false);
    }
}

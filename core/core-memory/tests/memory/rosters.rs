use super::fixture::{Vault, card_kind, human, id, whole};
use core_memory::kept_readers::{given_to_the_owner_alone, roster_admits_row};
use core_memory::shapes::KIND_RECORD;
use core_memory::*;
use core_rows::conversation::{
    ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody, TurnId,
    Within, conversation_key, turn_key,
};
use core_rows::scope::level::{PRIVATE, RESTRICTED, SEALED, UNSTAMPED};
use core_rows::scope::{Axis, Moment, Place, Sight, Window};
use core_rows::store::{Batch, Draft, Expected, ReaderRule, RowKey, View};
use core_scope::log::History;
use core_scope::reader::{Proved, reader_scope};
use core_scope::roles::RoomRoles;
use core_scope::room::RoomRoster;
use core_scope::thread::PrivateThread;
use core_scope::{
    Actor, ActorKind, KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, ScopeValue, TABLE_ROOM, TABLE_THREAD,
    VaultStanding,
};

fn place(name: &str) -> Place {
    Place {
        relationship: Axis::One(id(name)),
        ..whole()
    }
}

fn person(name: &str) -> Actor {
    Actor {
        who: id(name),
        kind: ActorKind::Human,
    }
}

pub(super) fn room(place: Place, creator: &str) -> RoomRoster {
    RoomRoster::make_at(place, RoomRoles::shipped(), &person(creator), Moment(1))
        .unwrap()
        .roster
}

fn add(to: &RoomRoster, by: &str, who: &str) -> RoomRoster {
    to.add(&person(by), id(who), History::Full, None, Moment(2))
        .unwrap()
        .roster
}

fn thread(room: &RoomRoster) -> PrivateThread {
    PrivateThread::start_in(
        room,
        place("private"),
        &person("ana"),
        VaultStanding::Other,
        Moment(3),
    )
    .unwrap()
    .roster
}

pub(super) fn roster(r: &RoomRoster) -> Draft {
    Draft::new(
        RowKey::by_id(TABLE_ROOM, r.room()),
        KIND_ROOM_ROSTER,
        *r.place(),
        r.to_bytes(),
    )
}

fn rosters(room: &RoomRoster, thread: &PrivateThread) -> Batch {
    let key = RowKey::by_id(TABLE_THREAD, id("thread"));
    Batch::new().put(roster(room)).put(Draft::new(
        key,
        KIND_THREAD_AUDIENCE,
        *thread.place(),
        thread.to_bytes(),
    ))
}

fn reader(who: &str, sights: &[Sight]) -> ScopeValue {
    reader_scope(id(who), Moment(100), Proved::Sights(sights))
}
pub(super) fn member(room: &RoomRoster, who: &str) -> ScopeValue {
    reader(who, &room.sights_of(&id(who)))
}
pub(super) fn broad(who: &str) -> ScopeValue {
    reader(
        who,
        &[Sight {
            place: whole(),
            window: Window::ALWAYS,
            floor: RESTRICTED,
        }],
    )
}
pub(super) fn owner() -> ScopeValue {
    reader_scope(
        id("owner"),
        Moment(100),
        Proved::Owner {
            worlds: &[whole().world],
        },
    )
}

impl Vault {
    fn turn(
        &mut self,
        at: u64,
        within: Option<Within>,
        place: Place,
        text: &str,
        level: u8,
    ) -> RowKey {
        let address = format!("{within:?}/{place:?}");
        let conversation = ConversationId::of(&[address.as_bytes()]);
        let key = turn_key(conversation, TurnId::of(&[text.as_bytes()]));
        let body = TurnBody {
            conversation,
            session: SessionId::of(&[b"s"]),
            author: id("ana"),
            at: Moment(at),
            follows: None,
            thread: None,
            text: text.into(),
            level,
            kept: Vec::new(),
        };
        let parent = ConversationBody {
            person: id("ana"),
            at: Moment(at),
            level: PRIVATE,
            within,
            kept: Vec::new(),
        };
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::in_form(key.clone(), TABLE_TURN, place, &body).unwrap())
            .put(
                Draft::in_form(
                    conversation_key(conversation),
                    TABLE_CONVERSATION,
                    place,
                    &parent,
                )
                .unwrap(),
            );
        self.apply(&human(at), batch);
        key
    }
}

fn from(view: &dyn View, source: &RowKey, summary: &RowKey, place: Place) -> Draft {
    let lineage = lineage_for(view, std::slice::from_ref(source)).unwrap();
    lineage_draft(summary, place, &lineage)
}

fn summary(view: &dyn View, source: &RowKey, place: Place, origin: &str) -> (RowKey, Batch) {
    let key = record_key(record_id(&KIND_RECORD, origin.as_bytes()));
    let body = RecordBody {
        text: "room digest".into(),
        fields: Default::default(),
        writer: Writer {
            id: id("ana"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: PRIVATE,
        occurred: None,
    };
    let batch = Batch::new()
        .put(Draft::of(key.clone(), KIND_RECORD, place, &body))
        .put(from(view, source, &key, place));
    (key, batch)
}

fn card(view: &dyn View, source: &RowKey, place: Place, key: &RowKey, body: &[u8]) -> Batch {
    Batch::new()
        .put(Draft::new(
            key.clone(),
            card_kind().name,
            place,
            body.to_vec(),
        ))
        .put(from(view, source, key, place))
}

fn sees(view: &dyn View, scope: &ScopeValue, key: &RowKey, expected: bool) {
    let rows = read_rows(view, scope, &key.table, &Filter::default(), 0);
    for (door, seen) in [
        (
            "individual",
            read_row_by_one_reader(view, scope, key).is_some(),
        ),
        ("scope", read_row(view, scope, key).is_some()),
        ("write", write_target(view, scope, key, false).is_ok()),
        ("roster", roster_admits_row(view, scope, key)),
        ("scan", rows.iter().any(|row| row.key == *key)),
    ] {
        assert_eq!(seen, expected, "{door} {key:?} by {:?}", scope.reader);
    }
}

#[test]
fn repeat_reads_use_the_roster_of_each_snapshot() {
    let mut v = Vault::new();
    let here = place("room");
    let room = room(here, "ana");
    v.apply(&human(1), Batch::new().put(roster(&room)));
    let tea = v.turn(2, Some(Within::Room(room.room())), here, "tea", PRIVATE);
    let before = v.view();
    let bea = reader_scope(
        id("bea"),
        Moment(5),
        Proved::Sights(&[Sight {
            place: here,
            window: Window::ALWAYS,
            floor: PRIVATE,
        }]),
    );
    let joined = room
        .add(&person("ana"), bea.reader, History::Full, None, Moment(3))
        .unwrap()
        .roster;
    v.apply(&human(3), Batch::new().put(roster(&joined)));
    let after = v.view();
    for _ in 0..3 {
        sees(&before, &bea, &tea, false);
        sees(&after, &bea, &tea, true);
    }
}

#[test]
fn a_private_source_restricts_summaries_cycles_and_long_chains_after_deletion() {
    let mut v = Vault::new();
    let room = add(&room(place("room"), "ana"), "ana", "eve");
    let thread = thread(&room);
    let here = *thread.place();
    let private = |v: &mut Vault, at, text| {
        v.turn(at, Some(Within::Thread(id("thread"))), here, text, PRIVATE)
    };
    let first = private(&mut v, 5, "private");
    v.apply(&human(6), rosters(&room, &thread));
    let (row, batch) = summary(&v.view(), &first, *room.place(), "summary");
    v.apply(&human(7), batch.clone());
    let kind = card_kind();
    let stub = RowKey::new(kind.table.clone(), b"stub");
    let undeclared = card_kind().read_by(ReaderRule::Undeclared);
    let stub_batch = card(&v.view(), &first, *room.place(), &stub, b"private");
    v.apply(&human(7), stub_batch);
    let eve = broad("eve");
    let ana = reader(
        "ana",
        &[room.sights_of(&id("ana")), thread.sights_of(&id("ana"))].concat(),
    );
    let allowed = [(&eve, false), (&ana, true), (&owner(), true)];
    let before = v.view();
    let draft = before.get(&stub).unwrap();
    for (reader, show) in allowed {
        sees(&before, reader, &row, show);
        for table in [&undeclared, &kind] {
            assert_eq!(
                plain_row_shown_to(&before, table, &stub, &draft, [reader]),
                show
            );
        }
    }
    let mut replica = Vault::new();
    replica.apply(&human(7), batch);
    for (reader, show) in [(&eve, false), (&ana, false), (&owner(), true)] {
        sees(&replica.view(), reader, &row, show)
    }

    let itself = private(&mut v, 8, "self");
    let a = private(&mut v, 9, "a");
    let b = private(&mut v, 10, "b");
    for (source, key) in [(&itself, &itself), (&b, &a), (&a, &b)] {
        v.apply(
            &human(11),
            Batch::new().put(from(&v.view(), source, key, here)),
        );
    }
    let mut end = first.clone();
    for n in 0..64 {
        let (next, batch) = summary(&v.view(), &end, here, &format!("link {n}"));
        v.apply(&human(12 + n), batch);
        end = next;
    }
    let standing = v.view();
    assert!(
        lineage_of(&standing, &end)
            .unwrap()
            .sources
            .contains_key(&first)
    );
    for key in [&itself, &a, &b, &end] {
        for (reader, show) in allowed {
            sees(&standing, reader, key, show)
        }
    }
    v.apply(
        &human(200),
        Batch::new().delete(first.clone()).delete(itself),
    );
    let gone = v.view();
    assert!(gone.get(&first).is_none());
    for key in [&row, &end] {
        for (reader, show) in allowed {
            sees(&gone, reader, key, show)
        }
    }
}

#[test]
fn root_membership_does_not_open_missing_child_or_thread_sources() {
    let mut src = Vault::new();
    let child = add(&room(place("child"), "ana"), "ana", "child");
    let thread = thread(&child)
        .add(&person("ana"), id("member"), History::Full, Moment(4))
        .unwrap()
        .roster;
    let c = src.turn(
        10,
        Some(Within::Room(child.room())),
        *child.place(),
        "child",
        PRIVATE,
    );
    let t = src.turn(
        11,
        Some(Within::Thread(id("thread"))),
        *thread.place(),
        "thread",
        PRIVATE,
    );
    let (c, one) = summary(&src.view(), &c, whole(), "child");
    let (t, two) = summary(&src.view(), &t, whole(), "thread");
    let mut dst = Vault::new();
    let house = add(&room(whole(), "ana"), "ana", "house");
    let resident = member(&house, "house");
    dst.apply(&human(5), Batch::new().put(roster(&house)));
    dst.apply(&human(12), one.and(two));
    let before = dst.view();
    assert_eq!(
        count_rows(&before, &resident, &c.table, &Filter::default()),
        0
    );
    dst.apply(&human(13), rosters(&child, &thread));
    let after = dst.view();
    for (key, who) in [(&c, "child"), (&t, "member")] {
        for (snapshot, folded) in [(&before, false), (&after, true)] {
            sees(snapshot, &resident, key, false);
            sees(snapshot, &broad("eve"), key, false);
            sees(snapshot, &owner(), key, true);
            sees(snapshot, &broad(who), key, folded);
            assert_eq!(given_to_the_owner_alone(snapshot, key), !folded);
        }
    }
}

#[test]
fn a_child_member_keeps_subproject_access_without_joining_the_house() {
    let mut v = Vault::new();
    let house = add(&room(whole(), "ana"), "ana", "house");
    let child = add(&room(place("child"), "ana"), "ana", "child");
    v.apply(
        &human(3),
        Batch::new().put(roster(&house)).put(roster(&child)),
    );
    let sub = Place {
        project: Axis::One(id("subproject")),
        ..*child.place()
    };
    let key = v.turn(
        10,
        Some(Within::Room(child.room())),
        sub,
        "private",
        PRIVATE,
    );
    let (record, batch) = summary(&v.view(), &key, sub, "summary");
    v.apply(&human(11), batch);
    let before = v.view();
    v.apply(&human(12), Batch::new().delete(key.clone()));
    let gone = v.view();
    for (view, row) in [(&before, &key), (&before, &record), (&gone, &record)] {
        sees(view, &member(&child, "child"), row, true);
        sees(view, &member(&house, "house"), row, false);
        sees(view, &owner(), row, true);
        assert!(!given_to_the_owner_alone(view, row));
    }
}

#[test]
fn home_conversations_at_root_and_in_child_places_follow_the_person() {
    let mut v = Vault::new();
    let house = add(&room(whole(), "founder"), "founder", "house");
    v.apply(&human(5), Batch::new().put(roster(&house)));
    for (at, here, tag, who, show) in [
        (10, place("child"), "child", broad("eve"), true),
        (11, whole(), "root", member(&house, "house"), false),
    ] {
        let key = v.turn(at, None, here, tag, PRIVATE);
        let (row, batch) = summary(&v.view(), &key, here, tag);
        v.apply(&human(at + 2), batch);
        let view = v.view();
        for key in [&key, &row] {
            sees(&view, &who, key, show);
            sees(&view, &broad("ana"), key, true);
            sees(&view, &owner(), key, true);
            assert!(!given_to_the_owner_alone(&view, key));
        }
    }
}

#[test]
fn a_pack_needs_an_admitted_caller_and_its_own_band_for_turns_and_derived_rows() {
    let mut v = Vault::new();
    let here = place("room");
    let room = add(&room(here, "ana"), "ana", "full");
    let within = Some(Within::Room(room.room()));
    let before = v.turn(5, within, here, "early", PRIVATE);
    let room = room
        .add(
            &person("ana"),
            id("late"),
            History::FromNow,
            None,
            Moment(10),
        )
        .unwrap()
        .roster;
    let after = v.turn(15, within, here, "later", PRIVATE);
    let sealed = v.turn(16, within, here, "sealed", SEALED);
    v.apply(&human(17), Batch::new().put(roster(&room)));
    let kind = card_kind();
    let key = RowKey::by_id(kind.table.clone(), id("cursor"));
    let batch = card(&v.view(), &after, here, &key, b"cur");
    v.apply(&human(18), batch);
    let view = v.view();
    let row = view.get(&key).unwrap();
    let (pack, full, late, outsider) = (
        broad("pack"),
        member(&room, "full"),
        member(&room, "late"),
        broad("eve"),
    );
    for (who, early, now) in [
        (&full, true, true),
        (&late, false, true),
        (&outsider, false, false),
        (&owner(), true, true),
    ] {
        for (turn, show) in [(&before, early), (&after, now), (&sealed, false)] {
            assert_eq!(
                read_row_for_its_caller(&view, &pack, who, turn).is_some(),
                show
            );
        }
    }
    assert!(read_row_by_one_reader(&view, &pack, &after).is_none());
    assert!(read_row_acting_for_its_holder(&view, &pack, &after).is_none());
    let shown = |readers: &[&ScopeValue], packs: &[bool]| {
        plain_row_shown_to_with_packs(&view, &kind, &key, &row, readers, packs)
    };
    let evidence = lineage_held(&view, &key);
    for (who, expected) in [
        (&full, true),
        (&late, true),
        (&outsider, false),
        (&owner(), true),
    ] {
        let readers = [who, &pack];
        let route = [false, true];
        assert_eq!(shown(&readers, &route), expected);
        let admission = lineage::admitted_plain_row(&view, &kind, &key, &row, &readers, &route);
        assert_eq!(admission, expected.then(|| (UNSTAMPED, evidence.clone())));
        assert_eq!(
            plain_row_shown_to_acting_for_its_holder(&view, &kind, &key, &row, who),
            expected
        );
    }
    assert!(!shown(&[], &[]));
    assert!(!shown(&[&pack], &[true]));
    assert!(!shown(&[&full, &pack, &outsider], &[false, true, false]));
}

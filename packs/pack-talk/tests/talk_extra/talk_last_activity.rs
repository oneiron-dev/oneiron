//! `talk.read.last_activity`: for each room asked, in that order, the moment of the newest turn the caller is shown.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::call::{Measurement, measurement_key};
use core_gate::kinds::TABLE_MEASUREMENT;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::verbs;

fn last(lab: &mut Lab, who: LetIn, at: Place, rooms: &[Room]) -> Vec<Option<Moment>> {
    let rooms: Vec<Id> = rooms.iter().map(|room| room.id).collect();
    let args = ReadLastActivityArgs {
        rooms: rooms.clone(),
    };
    let answer = lab.call_at(at, Some(who.key), verbs::READ_LAST_ACTIVITY, &args);
    let told: LastActivities = decode(&done(answer, &verbs::READ_LAST_ACTIVITY).0);
    assert_eq!(told.rooms.iter().map(|r| r.room).collect::<Vec<_>>(), rooms);
    told.rooms.iter().map(|r| r.last_activity_at).collect()
}

/// One who left is given the newest turn of before; a room the caller is not in, or asked for at another place, gives
/// none; the same with the room's index and without it.
#[test]
fn a_turn_the_caller_is_not_shown_never_gives_its_moment_and_a_room_it_cannot_read_gives_none() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        let (a, c) = (lab.room, lab.make_room(world("room c")));
        let (stays, left) = (lab.person("stays"), lab.person("left"));
        pack_talk::writes_room_index(indexed);
        let mut post = |lab: &mut Lab| {
            let turn = lab.post(None, lab.to(&[]), "words").turn;
            lab.vault.machine.later(1_000);
            lab.read_turn(None, turn).turn.unwrap().row.at
        };
        let before = post(&mut lab);
        lab.leave(left);
        let after = post(&mut lab);
        lab.enter(c);
        let member = lab.person("of room c");
        let elsewhere = post(&mut lab);
        pack_talk::writes_room_index(true);
        assert_eq!(last(&mut lab, stays, a.place, &[a, c]), [Some(after), None]);
        assert_eq!(last(&mut lab, left, a.place, &[c, a]), [None, Some(before)]);
        assert_eq!(
            last(&mut lab, member, c.place, &[a, c]),
            [None, Some(elsewhere)]
        );
    }
}

#[test]
fn newest_turn_at_includes_visible_private_thread_turns_in_by_place_index() {
    let mut lab = Lab::open();
    let home = lab.room.place;
    let room = lab.make_room(inside(home, "trunk"));
    lab.enter(room);
    let [member, other] = ["member", "other"].map(|label| {
        let person = lab.vault.let_in(label, Some(home));
        lab.join(person);
        person
    });
    let anchor = lab.post(None, lab.to(&[]), "trunk").turn;
    let trunk = lab.read_turn(None, anchor).turn.unwrap().row.at;
    assert!(!lab.rows(&pack_talk::kinds::ROOM_INDEX).is_empty());

    lab.vault.machine.later(1_000);
    let at = inside(home, "private");
    lab.private_thread(at, member);
    let reply = TurnPlacing {
        thread: Some(anchor),
        ..placing(room.id, Some(anchor))
    };
    let post = turn(reply, "private reply");
    let answer = lab.call_at(at, Some(member.key), verbs::TURN_POST, &post);
    let (_, receipt) = done(answer, &verbs::TURN_POST);
    assert!(receipt.at > trunk);
    assert!(
        receipt
            .changed
            .iter()
            .any(|key| key.table == pack_talk::kinds::ROOM_BY_PLACE)
    );

    assert_eq!(last(&mut lab, member, at, &[room]), [Some(receipt.at)]);
    assert_eq!(last(&mut lab, other, at, &[room]), [None]);
    assert_eq!(last(&mut lab, member, room.place, &[room]), [Some(trunk)]);
}

/// Private threads are always disjoint from `room.place` (`core-scope` `scope.thread_place_in_room`),
/// so `Families::of` in `room_index::newest_turn_at` is guarded via `TABLE_MEASUREMENT` `served` rows
/// whenever `call.cx.place.is_inside(&marker.place)`: `newest_turn_at` must walk `ROOM_BY_PLACE` and
/// never read any legacy `ROOM_INDEX` time-family row.
#[test]
fn newest_turn_at_reads_by_place_index_not_legacy_room_index_when_marker_covers_place() {
    // An After hook adding a note makes the Gate record `TABLE_MEASUREMENT` for read-only acts
    // without touching the view (same pattern as `person_aliases.rs`).
    struct MeasureReads(Pin);
    impl CompiledBody for MeasureReads {
        fn pin(&self) -> Pin {
            self.0.clone()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::AddNote("observed".into())])
        }
    }

    let mut observer = Declaration::new(Name::new("last_activity_observer"), Version::new(1, 0, 0));
    observer.body = BodyForm::Compiled;
    observer.hooks = vec![HookDecl {
        name: Name::new("last_activity_observer.after"),
        at: HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Exact(verbs::READ_LAST_ACTIVITY)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let pin = observer.pin();
    let mut lab = Lab::with(
        pack_talk::declaration(),
        Build::default().with_pack(observer, MeasureReads(pin)),
    );
    let room = lab.room;
    let home = room.place;
    let member = lab.vault.let_in("member", Some(home));
    lab.join(member);

    let anchor = lab.post(None, lab.to(&[]), "trunk").turn;
    let trunk = lab.read_turn(None, anchor).turn.unwrap().row.at;
    assert!(!lab.rows(&pack_talk::kinds::ROOM_INDEX).is_empty());
    assert!(!lab.rows(&pack_talk::kinds::ROOM_BY_PLACE).is_empty());

    let served_of = |lab: &mut Lab, receipt: &core_gate::types::Receipt| -> Vec<RowKey> {
        let rows = lab.rows(&TABLE_MEASUREMENT);
        let row = rows
            .get(&measurement_key(&receipt.call))
            .expect("measurement row recorded for act");
        let measured: Measurement = row.read().expect("measurement decodes");
        measured.served
    };

    let conv = conversation_row_key(room.id).key;
    for (label, at) in [("home", home), ("inside(home, sub)", inside(home, "sub"))] {
        let args = ReadLastActivityArgs {
            rooms: vec![room.id],
        };
        let answer = lab.call_at(at, Some(member.key), verbs::READ_LAST_ACTIVITY, &args);
        let (bytes, receipt) = done(answer, &verbs::READ_LAST_ACTIVITY);
        let told: LastActivities = decode(&bytes);
        assert_eq!(
            told.rooms.iter().map(|r| r.room).collect::<Vec<_>>(),
            [room.id]
        );
        assert_eq!(
            told.rooms
                .iter()
                .map(|r| r.last_activity_at)
                .collect::<Vec<_>>(),
            [Some(trunk)],
            "at {label}: last_activity_at must return the trunk turn"
        );

        let served = served_of(&mut lab, &receipt);
        let by_place: Vec<&RowKey> = served
            .iter()
            .filter(|k| k.table == pack_talk::kinds::ROOM_BY_PLACE)
            .collect();
        assert!(
            !by_place.is_empty(),
            "at {label}: expected ROOM_BY_PLACE rows in served, saw {served:?}"
        );
        assert!(
            by_place.iter().any(|k| {
                k.key
                    .strip_prefix(conv.as_slice())
                    .and_then(|s| s.strip_prefix(b"/by_place/p/"))
                    .and_then(|s| s.get(33..))
                    .is_some_and(|tail| tail.starts_with(b"/d/"))
            }),
            "at {label}: expected a ROOM_BY_PLACE newest-first (/by_place/p/<place>/d/) row in served, saw {by_place:?}"
        );

        let room_index: Vec<&RowKey> = served
            .iter()
            .filter(|k| k.table == pack_talk::kinds::ROOM_INDEX)
            .collect();
        assert!(
            !room_index.is_empty(),
            "at {label}: expected the ROOM_INDEX marker row in served, saw {served:?}"
        );
        for key in &room_index {
            assert!(
                key.key.ends_with(b"/index"),
                "at {label}: every ROOM_INDEX row in served must be the marker row ending in /index, saw {room_index:?}"
            );
            let suffix = key
                .key
                .strip_prefix(conv.as_slice())
                .expect("ROOM_INDEX key starts with room conversation key");
            assert_eq!(
                suffix, b"/index",
                "at {label}: ROOM_INDEX served must contain only the marker row, saw {room_index:?}"
            );
            assert!(
                !suffix.windows(b"/d/".len()).any(|w| w == b"/d/"),
                "at {label}: ROOM_INDEX served must never contain a legacy /d/ time-family row, saw {room_index:?}"
            );
        }
    }
}

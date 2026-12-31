//! A signal the pack `tools` writes by its own job for one lead of one room (`tools.event_wake`) makes that lead's wake
//! due on an enrolled place, after everything else that is due, and is spent by one take.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::rows::memory::entity_id;
use laboratory::entity_writer::{Entity, EntityWriter};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{kinds, verbs};

const SIGNAL: Name = Name::new("tools.event_wake");
const TELL: Name = Name::new("tools.tell");
const PUT: Name = Name::new("tools.put");

/// The signal of the occurrence `name` for `lead`, and its id.
fn signal(lab: &Lab, lead: Id, name: &str) -> (Entity, Id) {
    let (room, occurrence) = (lab.room, id(name));
    let origin = raw(&(room.place, room.id, lead, occurrence));
    let facet = format!("tools-event/{}/{}", room.id.to_hex(), lead.to_hex());
    let field = |name: &str, value: String| (name.to_string(), value);
    let fields = [
        field("kind", facet),
        field("occurrence", occurrence.to_hex()),
    ];
    let told = entity_id(&SIGNAL, &origin).0;
    let entity = Entity {
        origin,
        label: "words from outside".into(),
        text: String::new(),
        fields: fields.into(),
    };
    (entity, told)
}

fn tell(lab: &mut Lab, entity: &Entity) {
    let _: () = decode(&done(lab.call(None, TELL, entity), &TELL).0);
    assert!(!lab.vault.ticks(4).is_empty(), "the pack's job writes it");
}

#[test]
fn piece() {
    let tools = EntityWriter::of("tools", SIGNAL);
    let more = Build::default().with_pack(tools.0.clone(), tools);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    let carrier = Some(lab.carrier("carrier").key);
    let [a, b] = ["a", "b"].map(|label| lab.person(label).person.0);
    let (first, told) = signal(&lab, a, "first");
    tell(&mut lab, &first);
    assert_eq!(
        lab.wake(carrier, a).line,
        "nothing due",
        "wakes by hand take no signal"
    );
    lab.enrol(30, 20);
    assert_eq!(lab.wake(carrier, a).line, "paused");
    lab.say_wakes(None, "resumed");

    // Due for its own lead alone, named by its id and never by its words; a turn in the room comes first.
    let due = lab.wake(carrier, a);
    let line = format!("external event {}", told.to_hex());
    assert_eq!(due.line, format!("due now: {line}"));
    assert!(due.clock.unwrap().due_token.is_some());
    assert_eq!(lab.wake(carrier, b).line, "nothing due");
    lab.post(None, lab.to(&[]), "a turn");
    assert_eq!(lab.take(carrier, a).line, "taken: an answer in the room");

    // Of two takes read at once one spends it; the room's cursor and the timer stay as they were.
    let before: WakeMark = lab.rows(&kinds::WAKE_MARK)[&mark_key(lab.room.id, Some(a))]
        .read()
        .unwrap();
    let kept = lab.steps.keep_aside(verbs::WAKE_TAKE);
    let args = lab.wake_args(a);
    assert_eq!(lab.refused(carrier, verbs::WAKE_TAKE, &args), KEPT_ASIDE);
    assert_eq!(lab.take(carrier, a).line, format!("taken: {line}"));
    kept.commit();
    assert_eq!(
        lab.refused(carrier, verbs::WAKE_TAKE, &args),
        core_gate::words::STALE
    );
    let marks = lab.rows(&kinds::WAKE_MARK);
    let after: WakeMark = marks[&mark_key(lab.room.id, Some(a))].read().unwrap();
    assert_eq!((after.read_on, after.wake), (before.read_on, before.wake));
    assert_eq!((after.took, after.takes), (vec![told], before.takes + 1));
    lab.post(None, lab.to(&[]), "a turn that turns the summary over");
    lab.take(carrier, a);
    assert_eq!(lab.wake(carrier, a).line, "nothing due", "spent for good");

    // One written by a person, or whose occurrence, facet or origin is not its own, is no signal.
    let (by_hand, _) = signal(&lab, a, "by hand");
    let _: Id = lab.done(None, PUT, &by_hand);
    let (mut upper, _) = signal(&lab, a, "upper case");
    upper.fields.insert(
        "occurrence".into(),
        id("upper case").to_hex().to_uppercase(),
    );
    let (mut other, _) = signal(&lab, a, "another origin");
    other.origin.push(0);
    for wrong in [&upper, &other] {
        tell(&mut lab, wrong);
    }
    assert_eq!(lab.wake(carrier, a).line, "nothing due");
    let (last, told) = signal(&lab, a, "last");
    tell(&mut lab, &last);
    assert!(lab.take(carrier, a).line.ends_with(&told.to_hex()));
    assert_eq!(
        lab.wake(carrier, a).line,
        "nothing due",
        "read past the ones that are none"
    );
}

fn open_with_tools() -> Lab {
    let tools = EntityWriter::of("tools", SIGNAL);
    let more = Build::default().with_pack(tools.0.clone(), tools);
    Lab::with(pack_talk::declaration(), more)
}

fn mark_and_tail(lab: &mut Lab, lead: Id) -> (WakeMark, Vec<Id>) {
    let key = mark_key(lab.room.id, Some(lead));
    let row = &lab.rows(&kinds::WAKE_MARK)[&key];
    let (mark, rest) = postcard::take_from_bytes::<WakeMark>(&row.body).unwrap();
    let tail = if rest.is_empty() {
        Vec::new()
    } else {
        postcard::from_bytes::<Vec<Id>>(rest).unwrap()
    };
    (mark, tail)
}

#[test]
fn wake_hold_tool_event_take_preserves_pinned_tail_and_first_mark_move_in_ids() {
    // (a) A pinned window whose pending turn disappears before a tool-event take (stop_turn == None)
    // must keep `taken_since_cursor` intact alongside the unadvanced `mark.read_on` so the
    // already-taken turn is never redelivered.
    {
        let mut lab = open_with_tools();
        let carrier = Some(lab.carrier("carrier").key);
        let lead_entry = lab.lead("lead");
        let lead = lead_entry.person.0;
        let peer = Some(lab.person("peer").key);
        lab.enrol(30, 20);
        lab.say_wakes(None, "resumed");
        let room = lab.room.id;

        let root_a = lab.post(Some(lead_entry.key), lab.to(&[]), "root A").turn;
        let root_b = lab.post(Some(lead_entry.key), lab.to(&[]), "root B").turn;
        assert!(!lab.take(carrier, lead).taken);
        let (baseline, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(baseline.read_on.unwrap().turn, root_b);
        assert!(tail.is_empty());

        // Pending peer turn in thread A precedes Owner turn in thread B.
        // Taking Owner words in B pins `read_on` at `root_b` and records `t_taken` in the tail.
        let reply = |root| TurnPlacing {
            thread: Some(root),
            ..placing(room, Some(root))
        };
        let t_pending = lab.post(peer, reply(root_a), "pending in A").turn;
        let t_taken = lab.post(None, reply(root_b), "Owner in B").turn;
        let first = lab.take(carrier, lead);
        assert!(first.taken);
        assert_eq!(
            first.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
            vec![t_taken]
        );
        let (pinned, pinned_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(pinned.read_on.unwrap().turn, root_b);
        assert_eq!(pinned_tail, vec![t_taken]);

        // Erase the pending turn so `!pending`, then deliver and take a tool event (stop_turn == None).
        lab.vault
            .erase(&turn_row_key(room, t_pending), lab.room.place);
        let (sig_a, told_a) = signal(&lab, lead, "pinned-window-event");
        tell(&mut lab, &sig_a);
        let read = lab.wake(carrier, lead);
        assert_eq!(
            read.line,
            format!("due now: external event {}", told_a.to_hex())
        );
        assert_eq!(read.stop_turn, None);
        let took_event = lab.take(carrier, lead);
        assert!(took_event.taken);
        assert_eq!(
            took_event.line,
            format!("taken: external event {}", told_a.to_hex())
        );
        assert_eq!(took_event.stop_turn, None);

        // Unadvanced cursor stays paired with the preserved tail; `t_taken` never replays.
        let (after_event, after_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(after_event.read_on.unwrap().turn, root_b);
        assert_eq!(after_tail, vec![t_taken]);
        let quiet = lab.wake(carrier, lead);
        assert_eq!(quiet.line, "nothing due");
        assert!(quiet.turns.is_empty());
        assert!(!lab.take(carrier, lead).taken);

        // When a `/stop` arrives alongside another tool event (`stop_turn.is_some()`),
        // the planned cursor and planned tail commit together cleanly.
        let stop = lab.post(None, lab.to(&[]), "/stop").turn;
        let (sig_stop, told_stop) = signal(&lab, lead, "tool-event-with-stop");
        tell(&mut lab, &sig_stop);
        let took_with_stop = lab.take(carrier, lead);
        assert!(took_with_stop.taken);
        assert_eq!(
            took_with_stop.line,
            format!("taken: external event {}", told_stop.to_hex())
        );
        assert_eq!(took_with_stop.stop_turn, Some(stop));
        let (post_stop, post_stop_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(post_stop.read_on.unwrap().turn, stop);
        assert!(post_stop_tail.is_empty());
        let after_stop = lab.wake(carrier, lead);
        assert_eq!(after_stop.line, "nothing due");
        assert_eq!(after_stop.stop_turn, None);
        assert!(after_stop.turns.is_empty());
    }

    // (b) On a lead's initial mark (WAKE_MARK absent) with `"wake-taken"` move-in notes covering
    // all existing room turns, taking a due tool event first must preserve the move-in IDs in
    // `WakeMarkTail` alongside `read_on: None` so none of the move-in turns replay on later wakes.
    {
        let mut lab = open_with_tools();
        let carrier = Some(lab.carrier("carrier").key);
        let lead = lab.lead("lead").person.0;
        lab.enrol(30, 20);
        lab.say_wakes(None, "resumed");

        let m1 = lab.post(None, lab.to(&[]), "move-in turn one").turn;
        let m2 = lab.post(None, lab.to(&[]), "move-in turn two").turn;
        lab.note(
            None,
            "moved in",
            &["wake-taken"],
            &format!("{} {} {}", m2.to_hex(), m1.to_hex(), m1.to_hex()),
        );
        assert!(
            !lab.rows(&kinds::WAKE_MARK)
                .contains_key(&mark_key(lab.room.id, Some(lead)))
        );

        let (sig_b, told_b) = signal(&lab, lead, "first-mark-event");
        tell(&mut lab, &sig_b);
        let read = lab.wake(carrier, lead);
        assert_eq!(
            read.line,
            format!("due now: external event {}", told_b.to_hex())
        );
        assert!(read.turns.is_empty());
        let took = lab.take(carrier, lead);
        assert!(took.taken);
        assert_eq!(
            took.line,
            format!("taken: external event {}", told_b.to_hex())
        );

        let mut expected_move_in = vec![m1, m2];
        expected_move_in.sort_unstable();
        let (first_mark, first_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(first_mark.read_on, None);
        assert_eq!(first_tail, expected_move_in);

        // Subsequent wakes must not replay either move-in turn.
        let quiet = lab.wake(carrier, lead);
        assert_eq!(quiet.line, "nothing due");
        assert!(quiet.turns.is_empty());
        assert!(!lab.take(carrier, lead).taken);

        // A brand-new turn delivers only itself and drains the move-in tail cleanly.
        let m3 = lab.post(None, lab.to(&[]), "after move-in").turn;
        let next = lab.take(carrier, lead);
        assert!(next.taken);
        assert_eq!(
            next.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
            vec![m3]
        );
        let (drained, drained_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(drained.read_on.unwrap().turn, m3);
        assert!(drained_tail.is_empty());
    }
}

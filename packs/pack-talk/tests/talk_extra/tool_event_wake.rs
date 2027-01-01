//! A `tools.event_wake` signal belongs to one lead and yields to pending room activity.

use crate::entity_writer::{Entity, entities};
use crate::history::{mark_key, reply_to};
use crate::laboratory::*;
use core_pack_api::rows::memory::entity_id;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{kinds, verbs};
use proofs_host::KEPT_ASIDE;

pub(super) const SIGNAL: Name = Name::new("tools.event_wake");
const TELL: Name = Name::new("tools.tell");
const PUT: Name = Name::new("tools.put");

/// The signal of the occurrence `name` for `lead`, and its id.
pub(super) fn signal(lab: &Lab, lead: Id, name: &str) -> (Entity, Id) {
    let (room, occurrence) = (lab.room, id(name));
    let origin = raw(&(room.place, room.id, lead, occurrence));
    let facet = format!("tools-event/{}/{}", room.id.to_hex(), lead.to_hex());
    let fields = [
        ("kind".into(), facet),
        ("occurrence".into(), occurrence.to_hex()),
    ];
    let told = entity_id(&SIGNAL, &origin).0;
    let entity = Entity {
        origin,
        label: "words from outside".into(),
        fields: fields.into(),
    };
    (entity, told)
}

pub(super) fn tell(lab: &mut Lab, entity: &Entity) {
    let _: () = lab.done(None, TELL, entity);
    assert!(!lab.vault.ticks(4).is_empty(), "the pack's job writes it");
}

#[test]
fn only_the_addressed_lead_spends_a_pack_event_once_after_room_turns() {
    let mut lab = open_with_tools();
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
    lab.say(None, "a turn");
    assert_eq!(lab.take(carrier, a).line, "taken: an answer in the room");

    // Of two takes read at once one spends it; the room's cursor and the timer stay as they were.
    let (before, _) = lab.mark(a);
    let kept = lab.steps.keep_aside(verbs::WAKE_TAKE);
    let args = lab.wake_args(a);
    assert_eq!(lab.refused(carrier, verbs::WAKE_TAKE, &args), KEPT_ASIDE);
    assert_eq!(lab.take(carrier, a).line, format!("taken: {line}"));
    kept.commit();
    assert_eq!(
        lab.refused(carrier, verbs::WAKE_TAKE, &args),
        core_gate::words::STALE
    );
    let (after, _) = lab.mark(a);
    assert_eq!((after.read_on, after.wake), (before.read_on, before.wake));
    assert_eq!((after.took, after.takes), (vec![told], before.takes + 1));
    lab.say(None, "a turn that turns the summary over");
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
    let tools = entities("tools", SIGNAL);
    let more = tools.install(Build::default());
    Lab::with(pack_talk::declaration(), more)
}

fn take_event(lab: &mut Lab, carrier: Who, lead: Id, event: &str, stop: Option<Id>) {
    let (signal, told) = signal(lab, lead, event);
    tell(lab, &signal);
    let reason = format!("external event {}", told.to_hex());
    let read = lab.wake(carrier, lead);
    assert_eq!(read.line, format!("due now: {reason}"));
    assert!(read.turns.is_empty());
    assert_eq!(read.stop_turn, stop);

    let take = lab.take(carrier, lead);
    assert!(take.taken);
    assert_eq!(take.line, format!("taken: {reason}"));
    assert_eq!(take.stop_turn, stop);
    let quiet = lab.wake(carrier, lead);
    assert_eq!(quiet.line, "nothing due");
    assert!(quiet.turns.is_empty());
    assert_eq!(quiet.stop_turn, None);
}

fn enrolled() -> (Lab, Who, LetIn) {
    let mut lab = open_with_tools();
    let carrier = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead");
    lab.enrol(30, 20);
    lab.say_wakes(None, "resumed");
    (lab, carrier, lead)
}

#[test]
fn a_tool_event_preserves_a_pinned_tail_until_a_stop_moves_the_cursor() {
    let (mut lab, carrier, author) = enrolled();
    let lead = author.person.0;
    let peer = Some(lab.person("peer").key);
    let room = lab.room.id;
    let [a, b] = ["root A", "root B"].map(|name| lab.say(Some(author.key), name).turn);
    assert!(!lab.take(carrier, lead).taken);
    lab.assert_cursor(lead, Some(b), &[]);

    let pending = lab.post(peer, reply_to(room, a, a), "pending in A").turn;
    let taken = lab.post(None, reply_to(room, b, b), "Owner in B").turn;
    let first = lab.take(carrier, lead);
    assert!(first.taken);
    assert_eq!(first.turns.len(), 1);
    assert_eq!(first.turns[0].turn, taken);
    lab.assert_cursor(lead, Some(b), &[taken]);

    // Erasing the earlier turn must not cause the already taken one to replay.
    lab.vault
        .erase(&turn_row_key(room, pending), lab.room.place);
    take_event(&mut lab, carrier, lead, "pinned-window-event", None);
    lab.assert_cursor(lead, Some(b), &[taken]);
    assert!(!lab.take(carrier, lead).taken);
    let stop = lab.say(None, "/stop").turn;
    take_event(&mut lab, carrier, lead, "tool-event-with-stop", Some(stop));
    lab.assert_cursor(lead, Some(stop), &[]);
}

#[test]
fn a_tool_event_first_mark_keeps_all_distinct_move_in_ids() {
    let (mut lab, carrier, author) = enrolled();
    let lead = author.person.0;
    let [a, b] = ["move-in turn one", "move-in turn two"].map(|name| lab.say(None, name).turn);
    lab.note(
        None,
        "moved in",
        &["wake-taken"],
        &format!("{} {} {}", b.to_hex(), a.to_hex(), a.to_hex()),
    );
    assert!(
        !lab.rows(&kinds::WAKE_MARK)
            .contains_key(&mark_key(lab.room.id, Some(lead)))
    );
    take_event(&mut lab, carrier, lead, "first-mark-event", None);
    let mut moved = [a, b];
    moved.sort_unstable();
    lab.assert_cursor(lead, None, &moved);
    assert!(!lab.take(carrier, lead).taken);
    let new = lab.say(None, "after move-in").turn;
    let next = lab.take(carrier, lead);
    assert!(next.taken);
    assert_eq!(next.turns.len(), 1);
    assert_eq!(next.turns[0].turn, new);
    lab.assert_cursor(lead, Some(new), &[]);
}

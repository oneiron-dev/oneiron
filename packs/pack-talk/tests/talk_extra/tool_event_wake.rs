//! A signal the pack `tools` writes by its own job for one lead of one room (`tools.event_wake`) makes that lead's wake
//! due on an enrolled place, after everything else that is due, and is spent by one take.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::rows::memory::entity_id;
use laboratory::entity_writer::{Entity, EntityWriter};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{kinds, verbs, words};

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

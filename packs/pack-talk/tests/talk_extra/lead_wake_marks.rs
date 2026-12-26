//! Each lead of a room has a wake mark of its own: what one lead takes or reads past is still due for the other, and a
//! room-wide mark of an earlier build is where every lead starts.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{kinds, verbs, words};

fn mark(lab: &mut Lab, lead: Id) -> WakeMark {
    let key = mark_key(lab.room.id, Some(lead));
    lab.rows(&kinds::WAKE_MARK)[&key].read().unwrap()
}

/// The line of a wake, whether it was taken, and how many takes came before.
fn told(line: WakeLine) -> (String, bool, u64) {
    (line.line, line.taken, line.takes)
}

fn is(line: &str, taken: bool, takes: u64) -> (String, bool, u64) {
    (line.into(), taken, takes)
}

#[test]
fn lead_wake_marks() {
    for legacy in [false, true] {
        let mut lab = Lab::open();
        let by = Some(lab.carrier("carrier").key);
        let [first, second] = ["first", "second"].map(|label| lab.person(label));
        let (a, b) = (first.person.0, second.person.0);
        let old = mark_key(lab.room.id, None);
        let base = u64::from(legacy);
        if legacy {
            let taken = lab.post(None, lab.to(&[]), "taken before the upgrade").turn;
            let at = lab.read_turn(None, taken).turn.unwrap().row.at;
            let read_on = Some(RoomAfter { at, turn: taken });
            let took = vec![taken];
            let mark = WakeMark {
                read_on,
                wake: Some(id("a timer taken before")),
                took,
                by: a,
                at,
                takes: 1,
            };
            let draft = Draft::of(old.clone(), kinds::WAKE_MARK, lab.room.place, &mark);
            lab.plant(vec![draft]);
        }
        let before = lab.rows(&kinds::WAKE_MARK).get(&old).cloned();

        // A lead's own turn wakes the other lead and not itself.
        let own = lab.post(Some(first.key), lab.to(&[]), "from a").turn;
        assert_eq!(told(lab.take(by, a)), is("nothing due", false, base));
        assert_eq!(mark(&mut lab, a).read_on.unwrap().turn, own);
        assert_eq!(
            told(lab.wake(by, b)),
            is("due now: an answer in the room", false, base)
        );
        let job = lab.job_end(None, "job ended").turn;
        let last = lab.post(Some(first.key), lab.to(&[]), "from a again").turn;
        assert_eq!(
            told(lab.take(by, a)),
            is("taken: a job's end in the room", true, base + 1)
        );
        lab.vault.reopen();
        assert_eq!(
            told(lab.take(by, b)),
            is("taken: an answer in the room", true, base + 1)
        );
        let (mine, other) = (mark(&mut lab, a), mark(&mut lab, b));
        assert_eq!((mine.took, other.took), (vec![job], vec![own, job, last]));
        assert_eq!(mine.read_on.unwrap().turn, last);
        assert_eq!(
            mine.wake.is_some(),
            legacy,
            "the timer taken before stays taken"
        );
        for lead in [a, b] {
            assert_eq!(told(lab.take(by, lead)), is("nothing due", false, base + 1));
        }
        let marks = lab.rows(&kinds::WAKE_MARK);
        assert_eq!(marks.get(&old).cloned(), before);
        let conversation = pack_talk::kept_forms::conversation_row_key(lab.room.id);
        lab.vault.erase(&conversation, lab.room.place);
        assert!(
            lab.rows(&kinds::WAKE_MARK).is_empty(),
            "the marks go with the room"
        );
    }
}

/// A mark names at most 64 of the turns it took, and its cursor still stands after the last it read; of all it
/// took, the Owner's own words are named first.
#[test]
fn a_take_reads_past_what_its_mark_names() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.person("lead").person.0;
    for n in 0..64 {
        lab.post(None, lab.to(&[]), &n.to_string());
    }
    lab.job_end(None, "last");
    let part = half(lab.to(&[]), "half");
    let tail = lab.post_with(None, verbs::TURN_POST, &part).turn;
    assert_eq!(
        told(lab.take(by, lead)),
        is("taken: the Owner's words in the room", true, 1)
    );
    let taken = mark(&mut lab, lead);
    assert_eq!((taken.took.len(), taken.read_on.unwrap().turn), (64, tail));
}

/// A mark that does not read back, or whose count is full, refuses the take and is left as it is.
#[test]
fn a_torn_mark_is_refused() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let [torn, full] = ["torn", "full"].map(|label| lab.person(label).person.0);
    let mark = |takes| WakeMark {
        read_on: None,
        wake: None,
        took: Vec::new(),
        by: torn,
        at: Moment(1),
        takes,
    };
    let short = raw(&mark(1))[1..].to_vec();
    let mut rows = Vec::new();
    for (lead, body) in [(torn, short), (full, raw(&mark(u64::MAX)))] {
        let key = mark_key(lab.room.id, Some(lead));
        rows.push(Draft::new(key, kinds::WAKE_MARK, lab.room.place, body));
    }
    lab.plant(rows);
    lab.post(None, lab.to(&[]), "an answer");
    let before = lab.rows(&kinds::WAKE_MARK);
    assert_eq!(lab.wake(by, full).takes, u64::MAX);
    for lead in [torn, full] {
        let args = lab.wake_args(lead);
        assert_eq!(
            lab.refused(by, verbs::WAKE_TAKE, &args),
            words::INPUT_UNREADABLE
        );
    }
    assert_eq!(lab.rows(&kinds::WAKE_MARK), before);
}

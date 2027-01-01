//! Each lead of a room has a wake mark of its own: what one lead takes or reads past is still due for the other, and a
//! room-wide mark of an earlier build is where every lead starts.

use crate::history::mark_key;
use crate::laboratory::*;
use pack_talk::forms::*;
use pack_talk::{kinds, verbs, words};

fn check(wake: WakeLine, line: &str, taken: bool, takes: u64) {
    assert_eq!(
        (wake.line.as_str(), wake.taken, wake.takes),
        (line, taken, takes)
    );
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
            let taken = lab.say(None, "taken before the upgrade").turn;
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
        let own = lab.say(Some(first.key), "from a").turn;
        check(lab.take(by, a), "nothing due", false, base);
        assert_eq!(lab.mark(a).0.read_on.unwrap().turn, own);
        check(
            lab.wake(by, b),
            "due now: an answer in the room",
            false,
            base,
        );
        let job = lab.job_end(None, "job ended").turn;
        let last = lab.say(Some(first.key), "from a again").turn;
        check(
            lab.take(by, a),
            "taken: a job's end in the room",
            true,
            base + 1,
        );
        lab.vault.reopen();
        check(
            lab.take(by, b),
            "taken: an answer in the room",
            true,
            base + 1,
        );
        let (mine, other) = (lab.mark(a).0, lab.mark(b).0);
        assert_eq!((mine.took, other.took), (vec![job], vec![own, job, last]));
        assert_eq!(mine.read_on.unwrap().turn, last);
        assert_eq!(
            mine.wake.is_some(),
            legacy,
            "the timer taken before stays taken"
        );
        for lead in [a, b] {
            check(lab.take(by, lead), "nothing due", false, base + 1);
        }
        if !legacy {
            // An unfinished tail advances the cursor even when the 64-id summary is full.
            for n in 0..64 {
                lab.say(None, &n.to_string());
            }
            lab.job_end(None, "last");
            let part = half(lab.to(&[]), "half");
            let tail = lab.post_with(None, verbs::TURN_POST, &part).turn;
            check(
                lab.take(by, a),
                "taken: the Owner's words in the room",
                true,
                2,
            );
            let (taken, _) = lab.mark(a);
            assert_eq!((taken.took.len(), taken.read_on.unwrap().turn), (64, tail));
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
    lab.say(None, "an answer");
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

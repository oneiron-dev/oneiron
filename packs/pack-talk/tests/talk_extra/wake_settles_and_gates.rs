//! Debounce deadlines and explicit admissions.

use crate::history::pings;
use crate::laboratory::*;
use pack_talk::forms::*;
use pack_talk::{WAKE_DEBOUNCE_MAX_MS, keys, verbs};
use serde_json::json;

#[test]
fn a_burst_wakes_its_lead_once_it_has_settled_and_no_later_than_the_cap() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead").person.0;
    lab.enrol(1, 100);
    lab.say_wakes(None, "resumed");
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(3_500));

    let first = lab.say(None, "one").turn;
    let read = lab.wake(by, lead);
    assert!(
        read.line.starts_with("not before ")
            && read.line.ends_with(": settling, an answer in the room"),
        "{}",
        read.line
    );
    assert_eq!(
        read.clock.as_ref().and_then(|c| c.due_token.clone()),
        None,
        "a settling burst names no due token: a clock reads a quiet line"
    );
    // A take while the burst settles takes nothing and moves no point past it.
    assert!(!lab.take(by, lead).taken);

    lab.vault.machine.later(2_000);
    let second = lab.say(None, "two").turn;
    lab.vault.machine.later(2_000);
    assert!(
        lab.wake(by, lead).line.starts_with("not before "),
        "the second turn holds the burst again"
    );
    lab.vault.machine.later(1_600);
    let due = lab.wake(by, lead);
    assert_eq!(due.line, "due now: an answer in the room");
    assert!(due.clock.and_then(|c| c.due_token).is_some());
    let taken = lab.take(by, lead);
    assert_eq!(taken.line, "taken: an answer in the room");
    let (mark, _) = lab.mark(lead);
    assert_eq!(
        mark.took,
        vec![first, second],
        "one take for the whole burst"
    );

    // A room that never falls quiet still wakes its lead, the cap after the burst's first turn.
    lab.vault.machine.later(10_000);
    for _ in 0..4 {
        lab.say(None, "and more");
        lab.vault.machine.later(3_000);
    }
    assert_eq!(lab.wake(by, lead).line, "due now: an answer in the room");
    lab.take(by, lead);

    // The Setting is read at most at the cap, and 0 wakes at the first turn.
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(600_000));
    lab.vault.machine.later(10_000);
    lab.say(None, "a long debounce");
    lab.vault.machine.later(WAKE_DEBOUNCE_MAX_MS + 1);
    assert_eq!(lab.wake(by, lead).line, "due now: an answer in the room");
    lab.take(by, lead);
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(0));
    lab.vault.machine.later(10_000);
    lab.say(None, "no debounce");
    assert_eq!(lab.wake(by, lead).line, "due now: an answer in the room");
}

#[test]
fn a_gated_lane_wakes_on_what_is_meant_for_its_lead_and_pings_the_rest() {
    // Separate vaults keep both observations on a fresh pair of undecided pings.
    for admit_first in [false, true] {
        let mut lab = Lab::open();
        let by = Some(lab.carrier("carrier").key);
        let lead = lab.lead("lead").person.0;
        let peer = lab.person("peer");
        let mentions = filter(WakeGate::Mentions, &[]);
        let read = |lab: &mut Lab, gate: &WakeFilter| lab.gated(by, verbs::WAKE_READ, lead, gate);
        let take = |lab: &mut Lab, gate: &WakeFilter| lab.gated(by, verbs::WAKE_TAKE, lead, gate);
        let first = lab.say(None, "a word to the room").turn;
        let second = lab.say(Some(peer.key), "chatter").turn;
        if admit_first {
            let empty = take(&mut lab, &mentions);
            assert!(!empty.taken);
            assert_eq!(pings(&empty), [first, second]);
        }
        let line = read(&mut lab, &mentions);
        assert_eq!(line.line, "nothing due");
        let authors: Vec<_> = line
            .pings
            .iter()
            .map(|p| (p.turn, p.author, p.owner))
            .collect();
        assert_eq!(
            authors,
            [(first, lab.owner, true), (second, peer.person.0, false)]
        );

        if admit_first {
            let admitted = filter(WakeGate::Mentions, &[first]);
            assert_eq!(
                read(&mut lab, &admitted).line,
                "due now: an answer in the room"
            );
            assert!(take(&mut lab, &admitted).taken);
            continue;
        }

        let all = lab.wake(by, lead);
        assert_eq!(all.line, "due now: the Owner's words in the room");
        assert!(all.pings.is_empty());
        let named = lab.post(Some(peer.key), lab.to(&[lead]), "lead, look").turn;
        let due = read(&mut lab, &mentions);
        assert_eq!(due.line, "due now: an answer in the room");
        assert_eq!(pings(&due), [first, second]);
        assert!(take(&mut lab, &mentions).taken);
        let (mark, _) = lab.mark(lead);
        assert_eq!(mark.took, [named]);
        assert_eq!(mark.read_on.unwrap().turn, named);
        assert_eq!(read(&mut lab, &mentions).line, "nothing due");

        let owners = filter(WakeGate::MentionsAndOwner, &[]);
        lab.say(None, "a word to the room again");
        assert_eq!(
            read(&mut lab, &owners).line,
            "due now: an answer in the room"
        );
        assert!(take(&mut lab, &owners).taken);

        let asked = lab.say(Some(peer.key), "is anyone on the engine?").turn;
        let waiting = read(&mut lab, &mentions);
        assert_eq!(waiting.line, "nothing due");
        assert_eq!(pings(&waiting), [asked]);
        let admitted = filter(WakeGate::Mentions, &[asked]);
        assert_eq!(
            read(&mut lab, &admitted).line,
            "due now: an answer in the room"
        );
        assert!(take(&mut lab, &admitted).taken);
        let stale = filter(WakeGate::Mentions, &[asked, id("no such turn")]);
        assert_eq!(read(&mut lab, &stale).line, "nothing due");

        lab.job_end(None, "the job ended");
        assert_eq!(
            read(&mut lab, &mentions).line,
            "due now: a job's end in the room"
        );
    }
}

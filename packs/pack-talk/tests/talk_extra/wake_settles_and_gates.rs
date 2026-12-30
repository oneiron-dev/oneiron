//! A burst of turns wakes the lead once it has settled (`talk.wake.debounce_ms`), and never later than
//! `WAKE_DEBOUNCE_MAX_MS` after its first turn. A gated lane (`WakeArgs::filter`) wakes at once on the turns meant for
//! its lead (they address it, they are a job's end, they are the Owner's words to a lead of the room's project, or its
//! host admitted them) and is pinged about the others: who wrote them and when, no word of them.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use laboratory::*;
use pack_talk::forms::*;
use pack_talk::placed::{
    WakeInput, decode_read_args, decode_take_args, encode_plain_args, encode_read_args,
};
use pack_talk::{WAKE_DEBOUNCE_MAX_MS, keys, verbs};
use serde_json::json;

/// A read of the wake through the lane's filter, as a clock sends it (`WakeInput::Plain`, the filter after the args).
fn gated(lab: &mut Lab, who: Who, verb: Name, lead: Id, filter: &WakeFilter) -> WakeLine {
    let args = WakeArgs {
        filter: Some(filter.clone()),
        ..lab.wake_args(lead)
    };
    lab.done(who, verb, &WakeInput::Plain(args))
}

fn filter(gate: WakeGate, admit: &[Id]) -> WakeFilter {
    WakeFilter {
        gate,
        admit: admit.to_vec(),
    }
}

#[test]
fn a_burst_wakes_its_lead_once_it_has_settled_and_no_later_than_the_cap() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead").person.0;
    lab.enrol(1, 100);
    lab.say_wakes(None, "resumed");
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(3_500));

    let first = lab.post(None, lab.to(&[]), "one").turn;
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
    let second = lab.post(None, lab.to(&[]), "two").turn;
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
    let mark: WakeMark = {
        let key = mark_key(lab.room.id, Some(lead));
        lab.rows(&pack_talk::kinds::WAKE_MARK)[&key].read().unwrap()
    };
    assert_eq!(
        mark.took,
        vec![first, second],
        "one take for the whole burst"
    );

    // A room that never falls quiet still wakes its lead, the cap after the burst's first turn.
    lab.vault.machine.later(10_000);
    for _ in 0..4 {
        lab.post(None, lab.to(&[]), "and more");
        lab.vault.machine.later(3_000);
    }
    assert_eq!(lab.wake(by, lead).line, "due now: an answer in the room");
    lab.take(by, lead);

    // The Setting is read at most at the cap, and 0 wakes at the first turn.
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(600_000));
    lab.vault.machine.later(10_000);
    lab.post(None, lab.to(&[]), "a long debounce");
    lab.vault.machine.later(WAKE_DEBOUNCE_MAX_MS + 1);
    assert_eq!(lab.wake(by, lead).line, "due now: an answer in the room");
    lab.take(by, lead);
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(0));
    lab.vault.machine.later(10_000);
    lab.post(None, lab.to(&[]), "no debounce");
    assert_eq!(lab.wake(by, lead).line, "due now: an answer in the room");
}

#[test]
fn a_gated_lane_wakes_on_what_is_meant_for_its_lead_and_pings_the_rest() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead").person.0;
    let peer = lab.person("peer");
    let owner = lab.owner;
    let mentions = filter(WakeGate::Mentions, &[]);

    // The Owner's words to the room and a peer's turn to nobody: pings, nothing due.
    let unaddressed = lab.post(None, lab.to(&[]), "a word to the room").turn;
    let chatter = lab.post(Some(peer.key), lab.to(&[]), "chatter").turn;
    let read = gated(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
    assert_eq!(read.line, "nothing due");
    let pinged: Vec<_> = read
        .pings
        .iter()
        .map(|p| (p.turn, p.author, p.owner))
        .collect();
    assert_eq!(
        pinged,
        vec![(unaddressed, owner, true), (chatter, peer.person.0, false)]
    );
    // The same room read with no filter wakes on every turn, as before.
    assert_eq!(
        lab.wake(by, lead).line,
        "due now: the Owner's words in the room"
    );
    assert!(lab.wake(by, lead).pings.is_empty());

    // A turn that names the lead wakes it; the take reads past the pings before it.
    let named = lab.post(Some(peer.key), lab.to(&[lead]), "lead, look").turn;
    let read = gated(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
    assert_eq!(read.line, "due now: an answer in the room");
    assert_eq!(read.pings.len(), 2);
    let taken = gated(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
    assert!(taken.taken, "{}", taken.line);
    let mark: WakeMark = {
        let key = mark_key(lab.room.id, Some(lead));
        lab.rows(&pack_talk::kinds::WAKE_MARK)[&key].read().unwrap()
    };
    assert_eq!(mark.took, vec![named]);
    assert_eq!(mark.read_on.unwrap().turn, named);
    assert_eq!(
        gated(&mut lab, by, verbs::WAKE_READ, lead, &mentions).line,
        "nothing due"
    );

    // In a room of a project the lead leads, its host gates the lane with the Owner's words too.
    let owners_words = filter(WakeGate::MentionsAndOwner, &[]);
    lab.post(None, lab.to(&[]), "a word to the room again");
    assert_eq!(
        gated(&mut lab, by, verbs::WAKE_READ, lead, &owners_words).line,
        "due now: an answer in the room"
    );
    gated(&mut lab, by, verbs::WAKE_TAKE, lead, &owners_words);

    // A ping the lead's decision model chose to wake on: the host admits it, and it wakes as any other turn.
    let asked = lab
        .post(Some(peer.key), lab.to(&[]), "is anyone on the engine?")
        .turn;
    let read = gated(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
    assert_eq!(
        (
            read.line.as_str(),
            read.pings.iter().map(|p| p.turn).collect::<Vec<_>>()
        ),
        ("nothing due", vec![asked])
    );
    let admitted = filter(WakeGate::Mentions, &[asked]);
    assert_eq!(
        gated(&mut lab, by, verbs::WAKE_READ, lead, &admitted).line,
        "due now: an answer in the room"
    );
    assert!(gated(&mut lab, by, verbs::WAKE_TAKE, lead, &admitted).taken);
    // An id of no waiting turn admits nothing.
    let stale = filter(WakeGate::Mentions, &[asked, id("no such turn")]);
    assert_eq!(
        gated(&mut lab, by, verbs::WAKE_READ, lead, &stale).line,
        "nothing due"
    );

    // A job's end is always for the lead.
    lab.job_end(None, "the job ended");
    assert_eq!(
        gated(&mut lab, by, verbs::WAKE_READ, lead, &mentions).line,
        "due now: a job's end in the room"
    );
}

#[test]
fn a_filter_rides_after_the_args_and_a_call_without_one_keeps_its_bytes() {
    let lab = Lab::open();
    let plain = lab.wake_args(id("lead"));
    let with = WakeArgs {
        filter: Some(filter(WakeGate::MentionsAndOwner, &[id("one"), id("two")])),
        ..plain.clone()
    };
    // No filter: the very bytes of before.
    assert_eq!(
        encode_plain_args(&plain),
        postcard::to_allocvec(&plain).unwrap()
    );
    assert_eq!(
        postcard::to_allocvec(&WakeInput::Plain(plain.clone())).unwrap(),
        postcard::to_allocvec(&plain).unwrap()
    );
    // A filter, plain and guarded, through both decoders and the walked form.
    let bytes = encode_plain_args(&with);
    assert_eq!(decode_read_args(&bytes), Ok(WakeInput::Plain(with.clone())));
    assert_eq!(decode_take_args(&bytes), Ok(WakeInput::Plain(with.clone())));
    assert_eq!(
        postcard::to_allocvec(&WakeInput::Plain(with.clone())).unwrap(),
        bytes
    );
    assert_eq!(
        postcard::from_bytes::<WakeInput>(&bytes).unwrap(),
        WakeInput::Plain(with.clone())
    );
    let seat = encode_read_args(&with);
    assert_eq!(
        decode_read_args(&seat),
        Ok(WakeInput::SeatRead(with.clone()))
    );
    assert_eq!(
        postcard::from_bytes::<WakeInput>(&seat).unwrap(),
        WakeInput::SeatRead(with.clone())
    );
    // A cut filter, an unknown tag, and trailing bytes are refused.
    for bad in [
        &bytes[..bytes.len() - 1],
        &[postcard::to_allocvec(&plain).unwrap().as_slice(), b"gat"].concat()[..],
        &[bytes.as_slice(), &[7]].concat()[..],
    ] {
        assert!(decode_read_args(bad).is_err());
        assert!(postcard::from_bytes::<WakeInput>(bad).is_err());
    }
    // JSON: the filter is a field of its own.
    let json = serde_json::to_value(WakeInput::Plain(with.clone())).unwrap();
    assert_eq!(json["filter"]["gate"], "mentions_and_owner");
    assert_eq!(
        serde_json::from_value::<WakeInput>(json).unwrap(),
        WakeInput::Plain(with)
    );
    // M-5: admit lists beyond WAKE_ADMIT_MAX are refused on decode.
    let too_many: Vec<Id> = (0..=WAKE_ADMIT_MAX).map(|i| id(&format!("t{i}"))).collect();
    let over = WakeArgs {
        filter: Some(filter(WakeGate::Mentions, &too_many)),
        ..plain
    };
    let over_bytes = encode_plain_args(&over);
    assert!(decode_read_args(&over_bytes).is_err());
    assert!(postcard::from_bytes::<WakeInput>(&over_bytes).is_err());
}

#[test]
fn an_empty_gated_take_never_advances_read_on_past_pending_pings() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead").person.0;
    let peer = lab.person("peer");
    let mentions = filter(WakeGate::Mentions, &[]);

    // Fresh room (WAKE_MARK absent): post two gated pings, then invoke WAKE_TAKE with nothing due (H-3).
    let first = lab.post(None, lab.to(&[]), "owner message to room").turn;
    let second = lab.post(Some(peer.key), lab.to(&[]), "peer chatter").turn;
    let took = gated(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
    assert!(!took.taken);
    assert_eq!(
        took.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
        vec![first, second]
    );
    // Subsequent read must still report both pending pings, and admitting `first` must wake the lead.
    let again = gated(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
    assert_eq!(
        again.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
        vec![first, second],
        "empty gated take must not advance mark.read_on past undecided pings"
    );
    let admitted = filter(WakeGate::Mentions, &[first]);
    assert_eq!(
        gated(&mut lab, by, verbs::WAKE_READ, lead, &admitted).line,
        "due now: an answer in the room"
    );
    assert!(gated(&mut lab, by, verbs::WAKE_TAKE, lead, &admitted).taken);
}

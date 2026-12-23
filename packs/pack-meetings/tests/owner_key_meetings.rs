//! What came of a meeting, and that an event is one, is the Owner's word or that of a person he opens it to: never an
//! agent's or another pack's. A word given under an opening stays when the opening goes.

#[allow(dead_code, unused_imports)]
#[rustfmt::skip]
#[path = "meetings/arrange.rs"]
mod arrange;
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "meetings/calendar_stand_in.rs"]
mod calendar_stand_in;

use arrange::*;
use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND, SeenRow};
use core_grant::{Holder, Reach};
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::decls::setting::Value;
use pack_meetings::forms::{Evidence, MeetingReason, OutcomeEvidence};
use pack_meetings::{calendar, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{decode, setting_key_power};

/// A meeting that ended, its grace over.
fn ended(v: &mut Vault, uid: &str) -> Id {
    let event = put_event(v, uid, MINUTE, &["guest@example.com"]);
    v.ticks(3);
    v.tick_after((MINUTE + HOUR + 30 * MINUTE + 1) * 1_000);
    event
}

/// An event that is no meeting: its one attendee is the Owner.
fn alone(v: &mut Vault, uid: &str) -> Id {
    let owner = owner_hex(v);
    put_event(v, uid, 2 * HOUR, &[&owner])
}

fn held(event: Id) -> OutcomeAnswer {
    let outcome = Outcome::Held;
    OutcomeAnswer { event, outcome }
}

fn head(v: &mut Vault, event: Id) -> Outcome {
    let seen: OutcomeSeen = v.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    seen.head
}

fn seen(v: &mut Vault, event: Id) -> MeetingSeen {
    v.owner(verbs::IS_MEETING, &EventRef { event }, home())
}

#[test]
fn owner_key_meetings() {
    let proved = Openings::of(declaration(), pack_meetings::body())
        .beside(pack_calendar::declaration(), pack_calendar::body())
        .role(roles::MEMBER)
        .ordinary(
            &[
                verbs::IS_MEETING,
                verbs::OUTCOME_RECORD,
                calendar::READ,
                powers::READ,
                powers::WORK,
            ],
            home(),
        )
        .verb(verbs::OUTCOME_ANSWER, words::NOT_THE_OWNER, |v, n| {
            plain(&held(ended(v, &format!("ended-{n}"))))
        })
        .open(|v, _, output| {
            let stated: OutcomeStated = decode(output);
            assert!(stated.believed);
            assert_eq!(head(v, stated.event), Outcome::Held);
        })
        .people_only(words::NOT_A_PERSON)
        .verb(verbs::OPT_IN_SET, words::NOT_THE_OWNER, |v, n| {
            plain(&OptIn {
                event: alone(v, &format!("alone-{n}")),
                wanted: true,
            })
        })
        .open(|v, _, output| {
            let stated: OptInStated = decode(output);
            assert_eq!(seen(v, stated.event).reasons, [MeetingReason::OptedIn]);
        })
        .people_only(words::NOT_A_PERSON)
        .hold();
    let (mut v, person) = (proved.vault, proved.person);
    // Briefs for meetings alone: which events are watched then says which are meetings.
    v.put_setting(pack_meetings::keys::BRIEF_EXTERNAL_ONLY, Value::Bool(true));
    let keys = [verbs::OUTCOME_ANSWER, verbs::OPT_IN_SET]
        .map(|verb| setting_key_power(&owner_open_key(verb.as_str()).unwrap()).unwrap());
    let opening = v.grant(Holder::person(person.person), None, &keys, Reach::Vault);
    let key = Some(person.key);

    // The newest word counts, whoever of them gave it; an unknown clears it.
    let event = ended(&mut v, "answered-again");
    let _: OutcomeStated = v.owner(verbs::OUTCOME_ANSWER, &held(event), home());
    for (who, outcome) in [(key, Outcome::NoShow), (None, Outcome::Unknown)] {
        v.tick_after(1_000);
        let args = OutcomeAnswer { event, outcome };
        let _: OutcomeStated = v.done_by(who, verbs::OUTCOME_ANSWER, &args, home());
        assert_eq!(head(&mut v, event), outcome);
    }
    let toggled = alone(&mut v, "toggled");
    for wanted in [true, false] {
        let args = OptIn {
            event: toggled,
            wanted,
        };
        let _: OptInStated = v.done_by(key, verbs::OPT_IN_SET, &args, home());
        assert_eq!(seen(&mut v, toggled).meeting, wanted);
    }

    // What the opening does not lift: the grace, the outcomes a person can say, and that there is an event.
    let early = put_event(&mut v, "early", 2 * HOUR, &["guest@example.com"]);
    let cancelled = OutcomeAnswer {
        event,
        outcome: Outcome::CancelledPreStart,
    };
    let absent = Id::of(TEST, &[b"no such event"]);
    for (args, word) in [
        (held(early), words::NOT_ANSWERABLE),
        (held(toggled), words::NOT_ANSWERABLE),
        (cancelled, words::NOT_ANSWERABLE),
        (held(absent), words::NO_SUCH_EVENT),
    ] {
        let answer = v.call_as(&person.key, verbs::OUTCOME_ANSWER, &args, home());
        assert_eq!(refused(answer).word, word);
    }

    // A machine's record is counted from the Owner alone.
    cancel(&mut v, pack_calendar::verbs::EVENT_CANCEL, early);
    let kind = calendar::STATUS;
    let claims: Vec<SeenRow> = v.owner(READ_BY_KIND, &KindSelection { kind, limit: 0 }, home());
    let status = claims.into_iter().find(|seen| {
        let claim: Option<ClaimBody> = seen.row.read();
        claim.is_some_and(|c| c.subject.0 == early && c.value.starts_with("cancelled;"))
    });
    let record = OutcomeEvidence {
        event: early,
        evidence: Evidence::CancelReceived,
        sources: vec![status.unwrap().key],
    };
    let answer = v.call_as(&person.key, verbs::OUTCOME_RECORD, &record, home());
    assert_eq!(refused(answer).word, words::RECORD_NOT_COUNTED);
    let _: OutcomeStated = v.owner(verbs::OUTCOME_RECORD, &record, home());
    assert_eq!(head(&mut v, early), Outcome::CancelledPreStart);

    // The words of the person stand after the opening is taken back.
    let (answered, opted) = (ended(&mut v, "kept"), alone(&mut v, "kept-alone"));
    let _: OutcomeStated = v.done_by(key, verbs::OUTCOME_ANSWER, &held(answered), home());
    let args = OptIn {
        event: opted,
        wanted: true,
    };
    let _: OptInStated = v.done_by(key, verbs::OPT_IN_SET, &args, home());
    v.take_back(opening);
    assert_eq!(head(&mut v, answered), Outcome::Held);
    assert!(seen(&mut v, opted).meeting);
    let rows = scan(&mut v);
    // The brief of a meeting that came near while the others were answered was told.
    assert!(rows.iter().any(|(_, row)| row.kind == kinds::BRIEF));
    let watches: Vec<WatchRow> = rows
        .into_iter()
        .filter(|(key, _)| key.table == kinds::WATCH)
        .map(|(_, row)| row.read_in_form().unwrap())
        .collect();
    let watched = |event| watches.iter().any(|watch| watch.event == event);
    assert!(watched(opted) && !watched(toggled));
}

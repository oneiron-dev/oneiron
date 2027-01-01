//! One effect from its hold to the word on it, and the tokens on every way a request can fail. Each provider's gate
//! proofs include this file beside their own bench and service.

use crate::bench::{Bench, LOOKED_UP_BY, purposes};
use crate::service::{Fault, On};
use core_gate::meter::Stage;
use core_line::HeldFor;
use core_pack_api::base::fingerprint::Id;
use forms_compute::names::op;
use forms_compute::rent::*;
use proofs_host::models::id;
use serde_json::json;

/// The hold, the journalled request and the word handed to the scheduler are of the one effect the create was asked
/// with, also when the vault closes between the act and the send. Another effect has nothing of it.
#[test]
fn the_hold_the_journal_and_the_word_are_of_one_effect() {
    for reopened in [false, true] {
        let mut b = Bench::new();
        let (ask, other) = (b.up_ask("a box"), b.up_ask("another box"));
        assert_eq!(b.up_act(&ask), RentState::Requested);
        assert_eq!(b.up_act(&other), RentState::Requested);
        let held = b.metered("a box").expect("its meter");
        assert_eq!(held.stage, Stage::Intended);
        assert_eq!(held.admission.lease.effect, ask.effect);
        assert_eq!(held.hold.amount, ask.offer.maximum);
        let [(key, _)] = held.intents.as_slice() else {
            panic!("one request: {:?}", held.intents);
        };
        // The hold is for the act that pays; neither it nor the act that sends stands for the effect.
        assert!(matches!(held.hold.held_for, HeldFor::Act(act) if act != ask.effect));
        assert_ne!(key.call.0, ask.effect);
        let parts = [
            key.call.0.as_bytes(),
            &u32::from(key.number).to_be_bytes()[..],
        ];
        let intent = Id::of(purposes::REQUEST, &parts);
        assert!(b.heard().ups.is_empty() && b.far.asked(On::Create) == 0);

        if reopened {
            b.v.reopen();
        }
        b.ticks();
        for (name, ask) in [("a box", &ask), ("another box", &other)] {
            let told: Vec<UpTold> = {
                let heard = b.heard();
                let of_it = heard.ups.iter().filter(|told| told.effect == ask.effect);
                of_it.cloned().collect()
            };
            let [told] = told.as_slice() else {
                panic!("one word: {told:?}");
            };
            assert_eq!(
                (told.create_key, told.outcome),
                (ask.create_key, UpOutcome::Sent)
            );
            assert_eq!(told.intent_id == intent, name == "a box");
            let sent = b.metered(name).expect("its meter");
            assert_eq!(sent.stage, Stage::Accepted);
            assert_eq!(sent.hold.amount, ask.offer.maximum);
        }
        assert_eq!(b.metered("a box").unwrap().intents[0].0, *key);
        assert_eq!(b.far.asked(On::Create), 2);

        // The same ask again makes no second hold, request or word.
        b.up(&ask);
        assert_eq!((b.far.asked(On::Create), b.heard().ups.len()), (2, 2));
        assert_eq!(b.metered("a box").unwrap().intents.len(), 1);
        assert!(b.metered("a third box").is_none());
    }
}

/// However a request ends, no error, answer, address, body or row shows a token: neither the one it left with nor the
/// other account's.
#[test]
fn no_fault_shows_a_token() {
    let faults = [
        Fault::Status(401),
        Fault::Status(403),
        Fault::Status(409),
        Fault::Status(500),
        Fault::TakenThen(500),
        Fault::Dropped,
        Fault::ReplyLost,
        Fault::Says(json!({ "error": "no such thing" })),
    ];
    let mut b = Bench::new();
    for _ in 0..2 {
        b.swap();
        for (at, fault) in faults.iter().enumerate() {
            let name = format!("{} {at}", b.ctx.account.to_hex());
            let ask = b.up_ask(&name);
            b.far.far().lay(On::Create, fault.clone());
            b.up(&ask);
            b.far.far().lay(LOOKED_UP_BY, fault.clone());
            let look_up = b.look_up_ask(&name);
            let _ = b.ask::<LookupReply>(op::LOOK_UP, &look_up);
            let mut wrong = ask.clone();
            wrong.ctx.binding_commit = id("an older enrolment");
            let refused = b.ask::<RentState>(op::UP, &wrong);
            assert!(refused.is_err());
            b.later(120_000);
            b.ticks();
        }
    }
    b.no_token_shows();
}

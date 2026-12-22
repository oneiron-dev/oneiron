//! The Owner's verdict on a triage is his; opened, another human judge settles it under their own name, and an agent
//! never does.

#[rustfmt::skip]
#[path = "critic_review/fixtures.rs"]
mod fixtures;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::line;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::{Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_vault::log::log_place;
use pack_critic_review::forms::*;
use pack_critic_review::{body, declaration, others, verbs, words};
use proofs_host::openings::{Openings, at, plain};
use proofs_host::{Vault, decode, done, refused};
use std::cell::Cell;
use std::rc::Rc;

const TEST: Purpose = Purpose::new("critic.tests");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"review"]))
}

fn verdict(v: &mut Vault, n: u32) -> OwnerVerdictArgs {
    let work = PutRecordInput {
        kind: TABLE_RECORD,
        text: format!("Finished report {n}"),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: vec![],
        origin: vec![],
    };
    let put = v.owner_frame(PUT_RECORD, at(home(), &work), home());
    let spec = LineSpec {
        payer: v.owner_person().0,
        unit: Unit::new(UnitClass::Credit, others::UNIT_MICRO_USD),
        place: home(),
        issuer: None,
    };
    let payer: LineId = v.owner(line::OPEN, &spec, log_place());
    let args = ReviewArgs {
        subject: decode(&done(put, &PUT_RECORD).0),
        critics: vec![CriticAsked {
            definition: Id::of(TEST, &[b"critic"]),
            lens: "accuracy".into(),
            hard_check: false,
        }],
        prompt: "report-check".into(),
    };
    let frame = ActInput {
        payer: Some(payer.0),
        amount: Some(1000),
        ..at(home(), &args)
    };
    let started = v.owner_frame(verbs::REVIEW_RUN, frame, home());
    let started: ReviewStarted = decode(&done(started, &verbs::REVIEW_RUN).0);
    let review = started.review;
    let made: Triaged = v.owner(verbs::TRIAGE_MAKE, &TriageArgs { review }, home());
    OwnerVerdictArgs {
        review,
        triage: made.triage,
        held: n.is_multiple_of(2),
    }
}

#[test]
fn owner_key_verdict() {
    let calls = Rc::new(Cell::new(None));
    let called = calls.clone();
    Openings::of(declaration(), body())
        .beside(fixtures::dispatch(), fixtures::DispatchBody::new())
        .ordinary(&[verbs::OUTCOME_RECORD, powers::READ], home())
        .verb_for(
            verbs::OUTCOME_OWNER_VERDICT,
            words::NOT_THE_OWNER,
            move |v, n, who| {
                let caller = who.map_or_else(|| v.owner_person(), |who| who.person);
                calls.set(Some(caller.0));
                plain(&verdict(v, n))
            },
        )
        .people_only(words::NOT_A_PERSON)
        .open(move |v, frame, output| {
            let caller: Id = called.get().expect("a call was made");
            let args: OwnerVerdictArgs = decode(&frame.args);
            let review = args.review;
            let recorded: OutcomeRecorded = decode(output);
            let seen: ReviewSeen = v.owner(verbs::GET, &GetArgs { review }, home());
            let [(outcome, body)] = seen.outcomes.as_slice() else {
                panic!("one outcome: {seen:?}")
            };
            assert_eq!((*outcome, true), (recorded.outcome, recorded.anchored));
            assert_eq!((body.held, body.scoring), (args.held, Scoring::Scores));
            // it is stored under the judge's own name, not under the Owner's who opened the verb
            assert_eq!(body.by, caller);
            assert_eq!(body.anchor, Some(Anchor::OwnerVerdict { by: caller }));
            // the anchor is the verb's: no input of the ordinary verb names it
            let forged = OutcomeArgs {
                review,
                triage: args.triage,
                held: args.held,
                anchor: body.anchor.clone(),
            };
            let forged = v.owner_answer(verbs::OUTCOME_RECORD, &forged, home());
            assert_eq!(refused(forged).word, words::INPUT_UNREADABLE);
        })
        .hold();
}

//! The person who attached a harness for an agent reads and answers in that agent's place only as the Owner, or
//! where he opened the verb to them (`seatattach.owner_open.*`); the same for a detach of another's attachment.

#[allow(dead_code)]
#[path = "seat_attach/stand_ins.rs"]
mod stand_ins;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use pack_seat_attach::declaration::LEASE_MS;
use pack_seat_attach::forms::*;
use pack_seat_attach::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, opening_of, plain};
use proofs_host::{LetIn, Vault, refused};
use stand_ins::*;
use std::sync::OnceLock;

/// The agent, attached anew to a harness by `by`, its try handed over with one wake.
fn carried(v: &mut Vault, by: Option<LetIn>, agent: Id, n: u32) -> SeatRun {
    let _ = v.owner_answer(verbs::DETACH, &AgentArgs { agent }, home());
    hand(v, &the_try(agent, u64::from(n) - 1, 1, Vec::new())); // the seat gives the end of the try before
    let harness = "a coding tool".to_string();
    let args = AttachArgs { agent, harness };
    let _: Attached = v.done_by(by.map(|p| p.key), verbs::ATTACH, &args, home());
    let handed = the_try(agent, n.into(), 0, vec![wake(&format!("wake {n}"), agent)]);
    assert!(matches!(hand(v, &handed).end, SeatEnd::Parked { .. }));
    handed
}

/// One valid call of each verb about a try that is carried.
fn call(verb: &Name, of: &SeatRun) -> ActInput {
    let (agent, run) = (of.agent, of.id);
    match verb {
        v if *v == verbs::TAKE => plain(&TakeArgs { agent, cursor: 0 }),
        v if *v == verbs::ALIVE => plain(&AliveArgs { agent, run }),
        v if *v == verbs::ACK => plain(&AckArgs {
            agent,
            run,
            wakes: vec![of.wakes[0].wake],
        }),
        v if *v == verbs::RESULT => plain(&ResultArgs {
            agent,
            run,
            end: HarnessEnd::Ended,
            streams: Vec::new(),
        }),
        _ => plain(&AgentArgs { agent }),
    }
}

const BOUND: [Name; 4] = [verbs::TAKE, verbs::ALIVE, verbs::ACK, verbs::RESULT];

/// The one agent of the law's vault.
fn agent(v: &mut Vault) -> Id {
    static AGENT: OnceLock<Id> = OnceLock::new();
    *AGENT.get_or_init(|| v.let_in_agent("Agent", Some(home())).person.0)
}

#[test]
fn owner_key_attachment() {
    let law = Openings::of(declaration(), body())
        .beside(
            dispatch(),
            dispatcher(OutsidePark::StaysLiveUnderTheTryLease),
        )
        .ordinary(&[verbs::ATTACH, powers::READ, powers::WORK], home());
    BOUND
        .into_iter()
        .fold(law, |law, verb| {
            let of = verb.clone();
            law.verb_for(verb, words::NOT_ATTACHED, move |v, n, who| {
                let agent = agent(v);
                call(&of, &carried(v, who, agent, n))
            })
        })
        .verb(verbs::DETACH, words::NOT_ATTACHED, |v, n| {
            let agent = agent(v);
            call(&verbs::DETACH, &carried(v, None, agent, n))
        })
        .hold();
}

/// The four openings are the attacher's: with all of them another person is still nobody to the seat, and what
/// they were refused did not keep the try alive.
#[test]
fn an_opening_binds_the_attacher_alone_and_a_refused_call_renews_no_lease() {
    let mut v = installed(OutsidePark::StaysLiveUnderTheTryLease);
    let (attacher, other) = (v.let_in("Attacher", None), v.let_in("Other", None));
    let ordinary = [&BOUND[..], &[verbs::ATTACH, verbs::DETACH, powers::READ]].concat();
    let opened = BOUND.map(|verb| opening_of(&verb));
    for (person, own) in [
        (attacher, &ordinary),
        (other, &[&ordinary[..], &opened].concat()),
    ] {
        v.give(Holder::person(person.person), None, own, Reach::Vault);
    }
    let agent = v.let_in_agent("Agent", Some(home())).person.0;
    let first = carried(&mut v, Some(attacher), agent, 1);
    v.tick_after(LEASE_MS as u64 * 3 / 4);
    for verb in BOUND {
        let frame = call(&verb, &first);
        let refusal = refused(v.call(Some(other.key), verb, frame, home()));
        assert_eq!(refusal.word, words::NOT_ATTACHED);
    }
    // `other` does not hold `seatattach.power.detach`, so detaching another person's attachment
    // holds for that act power and neither detaches nor renews the lease when denied.
    let detach_frame = call(&verbs::DETACH, &first);
    let detach_answer = v.call(Some(other.key), verbs::DETACH, detach_frame, home());
    v.deny_held_power(detach_answer, &verbs::DETACH);
    v.tick_after(LEASE_MS as u64 / 2);
    let wake: Id = first.wakes[0].wake;
    let gone = hand(
        &mut v,
        &SeatRun {
            landed: 1,
            left: Some(Vec::new()),
            ..first
        },
    );
    assert_eq!(
        gone.end,
        SeatEnd::Failed {
            word: words::SEAT_GONE
        }
    );
    assert_eq!(gone.undone, [wake]);

    // an answered "alive" renews it, and the result ends it
    let second = carried(&mut v, None, agent, 2);
    let again = SeatRun {
        landed: 1,
        left: Some(Vec::new()),
        ..second.clone()
    };
    v.tick_after(LEASE_MS as u64 * 3 / 4);
    v.owner_frame(verbs::ALIVE, call(&verbs::ALIVE, &second), home());
    v.tick_after(LEASE_MS as u64 / 2);
    assert!(matches!(hand(&mut v, &again).end, SeatEnd::Parked { .. }));
    v.owner_frame(verbs::RESULT, call(&verbs::RESULT, &second), home());
    assert_eq!(hand(&mut v, &again).end, SeatEnd::Ended);

    // the Owner detaches what another attached, and the attacher their own
    for (n, by) in [(3, None), (4, Some(attacher.key))] {
        let run = carried(&mut v, Some(attacher), agent, n).id;
        let left: Detached = v.done_by(by, verbs::DETACH, &AgentArgs { agent }, home());
        assert_eq!(left.ended, Some(run));
    }
}

//! The person who attached a harness for an agent reads and answers in that agent's place only as the Owner, or
//! where he opened the verb to them (`seatattach.owner_open.*`); the same for a detach of another's attachment.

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
use std::cell::OnceCell;
use std::rc::Rc;

/// The agent, attached anew to a harness by `by`, its try handed over with one wake.
fn carried(v: &mut Vault, by: Option<LetIn>, agent: Id, n: u32) -> SeatRun {
    let detach = v.owner_answer(verbs::DETACH, &AgentArgs { agent }, home());
    if !matches!(detach, core_gate::types::CallAnswer::Done { .. }) {
        assert_eq!(refused(detach).word, words::NOT_ATTACHED);
    }
    hand(v, &again(&the_try(agent, u64::from(n) - 1, vec![])));
    let harness = "a coding tool".to_string();
    let args = AttachArgs { agent, harness };
    let _: Attached = v.done_by(by.map(|p| p.key), verbs::ATTACH, &args, home());
    let handed = the_try(agent, n.into(), vec![wake(&format!("wake {n}"), agent)]);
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

#[test]
fn owner_key_attachment() {
    let agent = Rc::new(OnceCell::new());
    let peer = dispatch();
    let mut law = Openings::of(declaration(), body())
        .beside(peer.declaration.clone(), peer)
        .ordinary(&[verbs::ATTACH, powers::READ, powers::WORK], home());
    for verb in BOUND.into_iter().chain([verbs::DETACH]) {
        let agent = agent.clone();
        law = law.verb_for(verb.clone(), words::NOT_ATTACHED, move |v, n, who| {
            let agent = *agent.get_or_init(|| v.let_in_agent("Agent", Some(home())).person.0);
            let by = if verb == verbs::DETACH { None } else { who };
            call(&verb, &carried(v, by, agent, n))
        });
    }
    law.hold();
}

/// The four openings are the attacher's: with all of them another person is still nobody to the seat, and what
/// they were refused did not keep the try alive.
#[test]
fn an_opening_binds_the_attacher_alone_and_a_refused_call_renews_no_lease() {
    let mut v = dispatch().installed();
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
    let gone = hand(&mut v, &again(&first));
    assert_eq!(gone.end, SeatEnd::Failed { word: words::SEAT_GONE });
    assert_eq!(gone.undone, [first.wakes[0].wake]);

    let second = carried(&mut v, None, agent, 2);
    let again = again(&second);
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

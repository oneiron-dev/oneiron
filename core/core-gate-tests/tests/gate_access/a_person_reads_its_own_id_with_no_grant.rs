//! Core `people.read_own` answers every live proved person (human or agent) with their own id
//! with no Grant asked — directly at any place (also with no place named) and from their own
//! program — while machines, packs, unbound keys, and every other read keep today's rules.

use crate::laboratory::*;
use core_decls::grant::{Holder, powers};
use core_gate::core_body::part_b::people::{PUT_OUT, PutOutArgs, READ, READ_INVITATIONS, READ_OWN};
use core_gate::core_body::part_b::words::ACTOR_NOT_A_PERSON;
use core_gate::open::vault_place;
use core_grant::words::MISSING_POWER;
use core_people::acts::PutOutHow;
use core_people::words::KEY_NOT_BOUND;
use core_people::{PersonId, PersonKind};

#[test]
fn a_live_person_reads_only_their_own_id_without_a_read_grant() {
    let mut lab = Lab::rooted();
    let ada = lab.let_in("Ada", &[]);
    let bea = lab.let_in("Bea", &[]);
    let pip = lab.let_in_agent("Pip", &[]);
    let echo = lab.let_in_unnamed_agent("Echo", &[]);
    let (_, studio) = lab.start_project("Studio", None);

    for who in [&ada, &pip] {
        for place in [world("atelier"), studio] {
            let (out, receipt) = done(lab.call_at(who, READ_OWN, &(), place));
            assert_eq!(decode::<PersonId>(&out), who.person);
            assert_eq!(receipt.place, place);
            assert!(receipt.under.is_empty());
        }
        lab.give_at(who.holder(), &[powers::WORK], vault_place());
    }
    for who in [&ada, &bea, &pip, &echo] {
        let (out, receipt) = done(lab.call(who, READ_OWN, &()));
        assert_eq!(decode::<PersonId>(&out), who.person);
        assert!(receipt.under.is_empty());
    }
    for who in [&ada, &pip] {
        for verb in [READ, READ_INVITATIONS] {
            assert_eq!(refused(lab.call(who, verb, &())).word, MISSING_POWER);
        }
    }
    let on_behalf = lab.call_for(&ada, bea.holder(), READ_OWN, &());
    assert_eq!(refused(on_behalf).word, MISSING_POWER);
}

#[test]
fn a_machine_key_is_refused_as_no_person_with_the_words_of_today() {
    let mut lab = Lab::rooted();
    let call_as_machine = |lab: &mut Lab| {
        let mut req = lab.request_at(READ_OWN, &(), vault_place());
        let t = lab.next();
        req.presented = lab.gate.present_machine_key(req.call, t).unwrap();
        lab.gate.call(req, t)
    };

    // Without memory.read, the machine key is refused grant.missing_power as today.
    assert_eq!(refused(call_as_machine(&mut lab)).word, MISSING_POWER);

    // Even with memory.read granted to the machine, the body refuses it as no person.
    lab.give(Holder::machine(lab.machine().0), &[powers::READ]);
    assert_eq!(refused(call_as_machine(&mut lab)).word, ACTOR_NOT_A_PERSON);
}

#[test]
fn a_key_that_speaks_for_nobody_is_refused_as_today() {
    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();

    let stranger = Device::new(PersonId(id("nobody")));
    let (pending, _) = lab.invite("Pending", PersonKind::Human);
    let invitee = Device::new(pending.person);
    let departed = lab.let_in("Departed", &[]);
    let out = PutOutArgs {
        person: departed.person,
        how: PutOutHow::Remove,
    };
    lab.owner(PUT_OUT, &out);
    for who in [&stranger, &invitee, &departed] {
        assert_eq!(refused(lab.call(who, READ_OWN, &())).word, KEY_NOT_BOUND);
    }
}

#[test]
fn a_person_reads_its_own_id_from_its_own_program_and_not_through_a_pack() {
    let mut lab = Lab::with_packs(vec![script(), probe()]);
    let ada = lab.let_in("Ada", &[RUN, ORDINARY, RELAY]);
    let pip = lab.let_in_agent("Pip", &[RUN, ORDINARY, RELAY]);
    let read_own_step = lab.step(&READ_OWN, &());
    let read_all_step = lab.step(&READ, &());

    let steps = vec![read_own_step.clone(), read_all_step];
    let own = vec![read_own_step];
    for who in [&ada, &pip] {
        // From the person's own program (`call_as_caller`): answers own id with no memory.read,
        // while `people.read` still asks its Grant.
        let via_program: Replies = lab.read(who, RUN, &steps);
        assert_eq!(
            via_program,
            vec![Ok(Some(encode(&who.person))), Err(MISSING_POWER)]
        );

        // Through a pack (`call_verb`): never bypasses Grants (L1).
        let via_ordinary: Replies = lab.read(who, ORDINARY, &own);
        assert_eq!(via_ordinary, vec![Err(MISSING_POWER)]);
        assert_eq!(
            lab.through_a_pack(who, READ_OWN, &()),
            Inner::Refused(MISSING_POWER)
        );
    }
}

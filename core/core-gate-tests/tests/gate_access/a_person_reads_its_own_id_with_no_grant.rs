//! Core `people.read_own` answers every live proved person (human or agent) with their own id
//! with no Grant asked — directly at any place (also with no place named) and from their own
//! program — while machines, packs, unbound keys, and every other read keep today's rules.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::{Holder, powers};
use core_gate::core_body::part_b::people::{PUT_OUT, PutOutArgs, READ, READ_INVITATIONS, READ_OWN};
use core_gate::core_body::part_b::words::ACTOR_NOT_A_PERSON;
use core_gate::open::vault_place;
use core_grant::words::MISSING_POWER;
use core_people::acts::PutOutHow;
use core_people::words::KEY_NOT_BOUND;
use core_people::{PersonId, PersonKind};
use laboratory::*;

#[test]
fn a_human_let_in_with_no_read_reads_its_own_id_with_no_place_named() {
    let mut lab = Lab::rooted();
    let ada = lab.let_in("Ada", &[]);
    lab.give_at(ada.holder(), &[powers::WORK], vault_place());
    let bea = lab.let_in("Bea", &[]);

    for who in [&ada, &bea] {
        let (out, receipt) = done(lab.call(who, READ_OWN, &()));
        assert_eq!(decode::<PersonId>(&out), who.person);
        assert!(
            receipt.under.is_empty(),
            "people.read_own stands on the person alone"
        );
    }

    // L2: calling for another holder never stands on Basis::Itself or returns another's id.
    assert_eq!(
        refused(lab.call_for(&ada, bea.holder(), READ_OWN, &())).word,
        MISSING_POWER
    );
}

#[test]
fn an_agent_let_in_with_no_read_reads_its_own_id_with_no_place_named() {
    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[]);
    lab.give_at(pip.holder(), &[powers::WORK], vault_place());
    let echo = lab.let_in_unnamed_agent("Echo", &[]);

    for who in [&pip, &echo] {
        let (out, receipt) = done(lab.call(who, READ_OWN, &()));
        assert_eq!(decode::<PersonId>(&out), who.person);
        assert!(
            receipt.under.is_empty(),
            "people.read_own stands on the agent alone"
        );
    }
}

#[test]
fn a_person_with_no_read_reads_its_own_id_at_a_named_place() {
    let mut lab = Lab::rooted();
    let ada = lab.let_in("Ada", &[]);
    let pip = lab.let_in_agent("Pip", &[]);
    let atelier = world("atelier");
    let (_, studio) = lab.start_project("Studio", None);

    for place in [atelier, studio] {
        for who in [&ada, &pip] {
            let (out, receipt) = done(lab.call_at(who, READ_OWN, &(), place));
            assert_eq!(decode::<PersonId>(&out), who.person);
            assert_eq!(receipt.place, place);
            assert!(receipt.under.is_empty());
        }
    }
}

#[test]
fn a_machine_key_is_refused_as_no_person_with_the_words_of_today() {
    let mut lab = Lab::rooted();
    let call_as_machine = |lab: &mut Lab| {
        let frame = lab.frame(&READ_OWN, encode(&()), vault_place());
        let mut req = lab.request(READ_OWN, frame, vault_place());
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

    // A fresh key bound to nobody in the vault.
    let stranger = Device::new(PersonId(id("nobody")));
    assert_eq!(
        refused(lab.call(&stranger, READ_OWN, &())).word,
        KEY_NOT_BOUND
    );

    // An invitee who has not accepted yet still speaks for nobody who is in.
    let (invited, _) = lab.invite("Pending", PersonKind::Human);
    let invitee = Device::new(invited.person);
    assert_eq!(
        refused(lab.call(&invitee, READ_OWN, &())).word,
        KEY_NOT_BOUND
    );

    // A person put out of the vault is no longer a live person.
    let departed = lab.let_in("Departed", &[]);
    lab.owner(
        PUT_OUT,
        &PutOutArgs {
            person: departed.person,
            how: PutOutHow::Remove,
        },
    );
    assert_eq!(
        refused(lab.call(&departed, READ_OWN, &())).word,
        KEY_NOT_BOUND
    );
}

#[test]
fn people_read_still_asks_its_grant() {
    let mut lab = Lab::rooted();
    let ada = lab.let_in("Ada", &[]);
    lab.give_at(ada.holder(), &[powers::WORK], vault_place());
    let pip = lab.let_in_agent("Pip", &[]);
    lab.give_at(pip.holder(), &[powers::WORK], vault_place());

    for who in [&ada, &pip] {
        assert_eq!(
            decode::<PersonId>(&done(lab.call(who, READ_OWN, &())).0),
            who.person
        );
        assert_eq!(refused(lab.call(who, READ, &())).word, MISSING_POWER);
        assert_eq!(
            refused(lab.call(who, READ_INVITATIONS, &())).word,
            MISSING_POWER
        );
    }
}

#[test]
fn a_person_reads_its_own_id_from_its_own_program_and_not_through_a_pack() {
    let mut lab = Lab::with_packs(vec![script(), probe()]);
    let ada = lab.let_in("Ada", &[RUN, ORDINARY, RELAY]);
    let pip = lab.let_in_agent("Pip", &[RUN, ORDINARY, RELAY]);
    let read_own_step = lab.step(&READ_OWN, &());
    let read_all_step = lab.step(&READ, &());

    for who in [&ada, &pip] {
        // From the person's own program (`call_as_caller`): answers own id with no memory.read,
        // while `people.read` still asks its Grant.
        let steps = vec![read_own_step.clone(), read_all_step.clone()];
        let via_program: Replies = decode(&done(lab.call(who, RUN, &steps)).0);
        assert_eq!(
            via_program,
            vec![Ok(Some(encode(&who.person))), Err(MISSING_POWER)]
        );

        // Through a pack (`call_verb`): never bypasses Grants (L1).
        let via_ordinary: Replies =
            decode(&done(lab.call(who, ORDINARY, &vec![read_own_step.clone()])).0);
        assert_eq!(via_ordinary, vec![Err(MISSING_POWER)]);
        assert_eq!(
            lab.through_a_pack(who, READ_OWN, &()),
            Inner::Refused(MISSING_POWER)
        );
    }
}

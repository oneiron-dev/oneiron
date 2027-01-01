//! An agent may be bound as the companion of one person: who binds, changes and unbinds it, what the history keeps of
//! it, and the three places that read it: the ladder of a held act, `people.rename` and `people.read`.

use crate::laboratory::SHELF_WRITE as FILE;
use crate::laboratory::*;
use core_checkin::{Reply, RungKind};
use core_decls::grant::{powers, roles};
use core_gate::CallAnswer;
use core_gate::core_body::part_b::checkin::ANSWER;
use core_gate::core_body::part_b::people::{
    ACCEPT, BIND_COMPANION, BindCompanionArgs, LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs,
    READ, RENAME, RenameArgs, UNBIND_COMPANION, UnbindCompanionArgs, WhoIsIn,
};
use core_grant::words::MISSING_POWER;
use core_people::acts::{KIND_COMPANION_BOUND, KIND_COMPANION_UNBOUND, PutOutHow};
use core_people::words::{
    COMPANION_OF_ITSELF, MAY_NOT_BIND_COMPANION, NOT_AN_AGENT, NOT_BOUND, PERSON_NOT_IN,
    PERSON_UNKNOWN,
};
use core_people::{PersonId, PersonKind};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_vault::{Verdict, log};

fn bind<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    agent: PersonId,
    behind: PersonId,
) -> CallAnswer {
    lab.call(who, BIND_COMPANION, &BindCompanionArgs { agent, behind })
}

fn unbind<'a>(lab: &mut Lab, who: impl Into<Option<&'a Device>>, agent: PersonId) -> CallAnswer {
    lab.call(who, UNBIND_COMPANION, &UnbindCompanionArgs { agent })
}

/// The person behind an agent, as the Owner reads it.
fn behind(lab: &mut Lab, agent: PersonId) -> Option<PersonId> {
    lab.people().companion_of(&agent)
}

// ---- who binds, changes and unbinds ----

#[test]
fn the_person_who_brought_an_agent_binds_reads_changes_and_unbinds_it() {
    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();
    let mika = lab.let_in("Mika", &[powers::INVITE, ACCEPT, powers::READ]);
    let vera = lab.let_in("Vera", &[]);
    let pip = lab.bring(&mika, PersonKind::Agent, "Pip");
    let nobody = behind(&mut lab, pip);
    assert_eq!(nobody, None, "who brought an agent is not yet behind it");

    let bound = done(bind(&mut lab, &mika, pip, mika.person)).1;
    assert!(bound.under.is_empty(), "it stands on the person alone");
    let seen: WhoIsIn = lab.read(&mika, READ, &());
    assert_eq!(seen.companion_of(&pip), Some(mika.person));

    // With no power she binds it to herself alone, and only when she acts for herself.
    let to_vera = refused(bind(&mut lab, &mika, pip, vera.person));
    assert_eq!(to_vera.word, MAY_NOT_BIND_COMPANION);
    let to_mika = BindCompanionArgs {
        agent: pip,
        behind: mika.person,
    };
    let for_vera = lab.call_for(&mika, vera.holder(), BIND_COMPANION, &to_mika);
    assert_eq!(refused(for_vera).word, MAY_NOT_BIND_COMPANION);

    // The Owner put Vera behind it: Mika changes that, for she still is who brought it.
    done(bind(&mut lab, OWNER, pip, vera.person));
    done(bind(&mut lab, &mika, pip, mika.person));
    assert_eq!(behind(&mut lab, pip), Some(mika.person));

    let unbound = done(unbind(&mut lab, &mika, pip)).1;
    assert!(unbound.under.is_empty());
    assert_eq!(behind(&mut lab, pip), None);
}

#[test]
fn an_owner_binds_changes_and_unbinds_any_pair() {
    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();
    let [mika, vera] = ["Mika", "Vera"].map(|name| lab.let_in(name, &[]).person);
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[]).person);
    let owners = [lab.owner_grant().0];
    // The person behind is a human or an agent.
    for person in [mika, vera, echo] {
        let receipt = done(bind(&mut lab, OWNER, pip, person)).1;
        assert_eq!(receipt.under, owners);
        assert_eq!(behind(&mut lab, pip), Some(person));
    }
    assert_eq!(done(unbind(&mut lab, OWNER, pip)).1.under, owners);
    assert_eq!(behind(&mut lab, pip), None);

    let how = PutOutHow::Remove;
    lab.owner(PUT_OUT, &PutOutArgs { person: vera, how });
    let never_here = PersonId(id("never here"));
    for (agent, person, word) in [
        (mika, lab.owner, NOT_AN_AGENT),
        (pip, pip, COMPANION_OF_ITSELF),
        (never_here, mika, PERSON_UNKNOWN),
        (pip, never_here, PERSON_UNKNOWN),
        (pip, vera, PERSON_NOT_IN),
    ] {
        assert_eq!(refused(bind(&mut lab, OWNER, agent, person)).word, word);
    }
    assert_eq!(refused(unbind(&mut lab, OWNER, pip)).word, NOT_BOUND);
}

#[test]
fn a_member_given_the_power_by_a_grant_binds_changes_and_unbinds() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]).person;
    let nora = lab.let_in("Nora", &[]);
    let pip = lab.let_in_agent("Pip", &[]).person;
    // Each verb's power is its own name.
    let [binds, unbinds] =
        [BIND_COMPANION, UNBIND_COMPANION].map(|power| lab.give(nora.holder(), &[power]));
    for person in [nora.person, mika] {
        let receipt = done(bind(&mut lab, &nora, pip, person)).1;
        assert_eq!(receipt.under, [binds.0]);
        assert_eq!(behind(&mut lab, pip), Some(person));
    }
    lab.take_back(binds);
    let no_more = refused(bind(&mut lab, &nora, pip, nora.person));
    assert_eq!(no_more.word, MAY_NOT_BIND_COMPANION);
    assert_eq!(done(unbind(&mut lab, &nora, pip)).1.under, [unbinds.0]);
    assert_eq!(behind(&mut lab, pip), None);
}

#[test]
fn the_agent_unbinds_itself() {
    let mut lab = Lab::rooted();
    let owner = lab.owner;
    let pip = lab.let_in_agent("Pip", &[]);
    done(bind(&mut lab, OWNER, pip.person, owner));
    let receipt = done(unbind(&mut lab, &pip, pip.person)).1;
    assert!(receipt.under.is_empty(), "it stands on the agent alone");
    assert_eq!(behind(&mut lab, pip.person), None);
    let again = refused(unbind(&mut lab, &pip, pip.person));
    assert_eq!(again.word, NOT_BOUND);
    // It leaves who is behind it, and chooses nobody.
    let chosen = refused(bind(&mut lab, &pip, pip.person, owner));
    assert_eq!(chosen.word, MAY_NOT_BIND_COMPANION);
}

#[test]
fn an_unrelated_member_cannot_bind_unbind_or_rename_even_with_asks_enabled() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]).person;
    let otto = lab.let_in("Otto", &[]);
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[]).person);
    done(bind(&mut lab, OWNER, pip, mika));
    lab.asks_first(otto.person, true);
    let before = lab.footprint();
    let names = lab.people().labels;
    for answer in [
        bind(&mut lab, &otto, echo, otto.person),
        bind(&mut lab, &otto, pip, otto.person),
        unbind(&mut lab, &otto, pip),
    ] {
        assert_eq!(refused(answer).word, MAY_NOT_BIND_COMPANION);
    }
    for agent in [pip, echo] {
        let denied = lab.rename(&otto, agent, "Hijacked");
        assert_eq!(refused(denied).word, MISSING_POWER);
    }
    assert_eq!(lab.people().labels, names);
    assert_eq!(lab.footprint(), before, "nobody is asked, nothing signed");

    // An act he signs by no verb, handed over by another machine, meets the same rule in the fold.
    let bound = BindCompanionArgs {
        agent: echo,
        behind: otto.person,
    };
    let act = lab.sign(&otto, KIND_COMPANION_BOUND, encode(&bound), None);
    let for_nothing = Verdict::CountsForNothing(MAY_NOT_BIND_COMPANION);
    assert_eq!(lab.receive(act), for_nothing);
    assert_eq!(lab.people().companion_of, [(pip, mika)]);
}

#[test]
fn every_bind_and_unbind_stays_in_the_history_with_who_and_when() {
    let mut lab = Lab::rooted();
    let (owner, mika) = (lab.owner, lab.let_in("Mika", &[]).person);
    let nora = lab.let_in("Nora", &[BIND_COMPANION]);
    let pip = lab.let_in_agent("Pip", &[]);
    let agent = pip.person;
    // Who did it, which agent, whom it is bound to from then on, and when.
    let mut made = Vec::new();
    done(bind(&mut lab, OWNER, agent, mika));
    made.push((owner, agent, Some(mika), Moment(lab.clock)));
    done(bind(&mut lab, &nora, agent, nora.person));
    made.push((nora.person, agent, Some(nora.person), Moment(lab.clock)));
    done(unbind(&mut lab, &pip, agent));
    made.push((agent, agent, None, Moment(lab.clock)));

    let lab = lab.reopen();
    let mut kept = Vec::new();
    for act in log::acts(&lab.rows()) {
        let (agent, behind) = if act.body.kind == KIND_COMPANION_BOUND {
            let bound: BindCompanionArgs = act.read().unwrap();
            (bound.agent, Some(bound.behind))
        } else if act.body.kind == KIND_COMPANION_UNBOUND {
            let unbound: UnbindCompanionArgs = act.read().unwrap();
            (unbound.agent, None)
        } else {
            continue;
        };
        let who = lab.gate.folded.people.person_of_key(&act.body.signer);
        kept.push((who.unwrap(), agent, behind, act.body.at));
    }
    kept.sort_by_key(|(_, _, _, at)| *at);
    assert_eq!(kept, made);
}

// ---- the three places that read it ----

#[test]
fn people_read_hands_the_person_behind_an_agent_and_the_agents_bound_to_a_person() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]).person;
    let vera = lab.let_in("Vera", &[powers::READ]);
    let agents = ["Pip", "Echo", "Lone"].map(|name| lab.let_in_agent(name, &[]).person);
    let [pip, echo, _] = agents;
    let mut peer = lab.pair();
    for agent in [pip, echo] {
        done(bind(&mut lab, OWNER, agent, mika));
    }
    let seen: WhoIsIn = lab.read(&vera, READ, &());
    let each = agents.map(|agent| seen.companion_of(&agent));
    assert_eq!(each, [Some(mika), Some(mika), None]);
    let mut both = vec![pip, echo];
    both.sort();
    assert_eq!(seen.companions_of(&mika), both);
    assert!(seen.companions_of(&vera.person).is_empty());

    // Another machine of the vault folds the same acts and answers the same.
    lab.exchange(&mut peer);
    let there = call_on(&mut peer, &vera, READ, &(), lab.clock + 1);
    assert_eq!(done_as::<WhoIsIn>(there), seen);
}

/// A vault where the agent Pip asks first for [`FILE`], whose power Mika and Nori hold too, and either may answer.
#[test]
fn binding_moves_the_person_from_the_holders_to_the_grantor_rung() {
    use RungKind::{Grantor, Holders, Owners};

    for bound in [false, true] {
        let mut lab = Lab::with_shelf(Rooting::Rooted);
        let pip = lab.let_in_agent("Pip", &[FILE]);
        let [mika, nori] = ["Mika", "Nori"].map(|name| lab.let_in(name, &[FILE, ANSWER]));
        lab.asks_first(pip.person, true);
        let owner = (Owners, vec![lab.owner]);
        let expected = if bound {
            done(bind(&mut lab, OWNER, pip.person, mika.person));
            vec![
                (Grantor, vec![mika.person]),
                (Holders, vec![nori.person]),
                owner,
            ]
        } else {
            let mut both = vec![mika.person, nori.person];
            both.sort();
            vec![(Holders, both), owner]
        };
        let (waits, _) = held(lab.call(&pip, FILE, &("draft", "hello")));
        lab.assert_ladder(waits, &expected);
        done(lab.answer(&mika, waits, Reply::ApproveOnce));
        assert!(lab.tick_ok().receipts.iter().any(|made| made.verb == FILE));
        assert_eq!(lab.shelf_note("draft").as_deref(), Some("hello"));
    }
}

#[test]
fn a_companions_rename_and_face_authority_end_when_unbound() {
    use core_gate::core_body::part_b::people::{
        Face, FaceSeen, SET_OWN_FACE, SetFaceArgs, WhoIsInForm,
    };

    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]);
    let pip = lab.let_in_agent("Pip", &[]);
    done(bind(&mut lab, OWNER, pip.person, mika.person));
    let by_companion = done(lab.rename(&mika, pip.person, "Scout")).1;
    assert!(by_companion.under.is_empty());
    let scout = (pip.person, "Scout".to_string());
    assert!(lab.people().labels.contains(&scout));

    let args = RenameArgs {
        person: pip.person,
        label: "Ranger".into(),
    };
    let carried = lab.call_for(&mika, pip.holder(), RENAME, &args);
    assert_eq!(refused(carried).word, MISSING_POWER);

    lab.people_move_without_an_ask();
    let reader = lab.give(mika.holder(), &[powers::READ]);
    let vera = lab.let_in("Vera", &[powers::READ, SET_OWN_FACE]);
    lab.give_role(vera.holder(), roles::ADMIN);
    let face = |person, number: Option<u32>| SetFaceArgs {
        person: Some(person),
        face: number.map(Face::Number),
    };
    let set = lab.call(&mika, SET_OWN_FACE, &face(pip.person, Some(11)));
    assert!(done(set).1.under.is_empty());
    let faces = |lab: &mut Lab| lab.read::<_, WhoIsIn>(&vera, READ, &()).faces;
    assert_eq!(faces(&mut lab), [(pip.person, 11)]);
    let form: WhoIsInForm = lab.read(&vera, READ, &());
    assert_eq!(form.faces, [(pip.person, FaceSeen::Number(11))]);
    for person in [pip.person, mika.person] {
        let denied = lab.call(&vera, SET_OWN_FACE, &face(person, Some(99)));
        assert_eq!(refused(denied).word, MISSING_POWER);
        assert_eq!(faces(&mut lab), [(pip.person, 11)]);
    }

    for change in [face(mika.person, Some(5)), face(pip.person, None)] {
        let receipt = done(lab.call(OWNER, SET_OWN_FACE, &change)).1;
        assert_eq!(receipt.under, [lab.owner_grant().0]);
    }
    assert_eq!(faces(&mut lab), [(mika.person, 5)]);

    done(unbind(&mut lab, OWNER, pip.person));
    let no_face = lab.call(&mika, SET_OWN_FACE, &face(pip.person, Some(12)));
    assert_eq!(refused(no_face).word, MISSING_POWER);
    assert_eq!(faces(&mut lab), [(mika.person, 5)]);
    lab.take_back(reader);
    let after = refused(lab.rename(&mika, pip.person, "Ranger"));
    assert_eq!(after.word, MISSING_POWER);
    assert!(lab.people().labels.contains(&scout));
}

fn waiting(lab: &Lab) -> [usize; 3] {
    let [asks, holds, _] = lab.footprint();
    let jobs = lab.rows().scan(&core_schedule::TABLE_DUE, b"");
    [asks, holds, jobs.len()]
}

#[test]
fn an_agent_whose_person_behind_is_put_out_reads_as_bound_to_nobody() {
    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();
    let mika = lab.let_in("Mika", &[]).person;
    let nora = lab.let_in("Nora", &[UNBIND_COMPANION]);
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[]).person);
    for agent in [pip, echo] {
        done(bind(&mut lab, OWNER, agent, mika));
    }
    lab.rest();
    let (before, heard) = (waiting(&lab), log::heads(&lab.rows()));
    let out = PutOutArgs {
        person: mika,
        how: PutOutHow::Remove,
    };
    done(lab.call(OWNER, PUT_OUT, &out));
    let seen = lab.people();
    assert_eq!([pip, echo].map(|a| seen.companion_of(&a)), [None, None]);
    assert!(seen.companions_of(&mika).is_empty());
    assert_eq!(refused(unbind(&mut lab, OWNER, pip)).word, NOT_BOUND);
    lab.rest();
    assert_eq!(waiting(&lab), before, "no ask, held act or job waits on it");

    // Nora unbinds Echo on a machine that had not heard of it: her act counts, and Mika, let back in, is behind Pip
    // alone.
    let unbound = encode(&UnbindCompanionArgs { agent: echo });
    let act = lab.sign(&nora, KIND_COMPANION_UNBOUND, unbound, Some(heard));
    assert_eq!(lab.receive(act), Verdict::Counted);
    let back = LetBackInArgs {
        person: mika,
        role: roles::MEMBER,
    };
    lab.owner(LET_BACK_IN, &back);
    assert_eq!(lab.people().companion_of, [(pip, mika)]);
}

#[test]
fn a_vault_of_todays_format_opens_with_nobody_bound_and_answers_as_before() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[powers::READ]);
    let pip = lab.let_in_agent("Pip", &[]).person;
    let before: WhoIsIn = lab.read(&mika, READ, &());
    let mut lab = lab.reopen();
    let after: WhoIsIn = lab.read(&mika, READ, &());
    assert!(after.companion_of.is_empty());
    assert_eq!(after, before);
    // An answer kept from before the field reads as this one.
    let mut old = serde_json::to_value(&after).unwrap();
    old.as_object_mut().unwrap().remove("companion_of");
    assert_eq!(serde_json::from_value::<WhoIsIn>(old).unwrap(), after);
    // The name of an agent bound to nobody is refused to a member by the word of before.
    let refusal = refused(lab.rename(&mika, pip, "Mine"));
    assert_eq!(refusal.word, MISSING_POWER);
}

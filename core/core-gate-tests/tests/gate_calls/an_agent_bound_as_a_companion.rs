//! An agent may be bound as the companion of one person: who binds, changes and unbinds it, what the history keeps of
//! it, and the three places that read it: the ladder of a held act, `people.rename` and `people.read`.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::{Reply, RungKind, read_ask};
use core_decls::grant::{powers, roles};
use core_gate::call::read_held;
use core_gate::core_body::part_b::checkin::ANSWER;
use core_gate::core_body::part_b::people::{
    ACCEPT, BIND_COMPANION, BindCompanionArgs, LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs,
    READ, RENAME, RenameArgs, UNBIND_COMPANION, UnbindCompanionArgs, WhoIsIn,
};
use core_gate::{CallAnswer, HeldId};
use core_grant::words::MISSING_POWER;
use core_people::PersonId;
use core_people::acts::{KIND_COMPANION_BOUND, KIND_COMPANION_UNBOUND, PutOutHow};
use core_people::words::{
    COMPANION_OF_ITSELF, MAY_NOT_BIND_COMPANION, NOT_AN_AGENT, NOT_BOUND, PERSON_NOT_IN,
    PERSON_UNKNOWN,
};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_vault::{Verdict, log};
use laboratory::*;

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

fn rename<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    person: PersonId,
    label: &str,
) -> CallAnswer {
    let label = label.into();
    lab.call(who, RENAME, &RenameArgs { person, label })
}

fn who_is_in(lab: &mut Lab) -> WhoIsIn {
    lab.read(OWNER, READ, &())
}

/// The person behind an agent, as the Owner reads it.
fn behind(lab: &mut Lab, agent: PersonId) -> Option<PersonId> {
    who_is_in(lab).companion_of(&agent)
}

// ---- who binds, changes and unbinds ----

#[test]
fn the_person_who_brought_an_agent_binds_reads_changes_and_unbinds_it() {
    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();
    let mika = lab.let_in("Mika", &[powers::INVITE, ACCEPT, powers::READ]);
    let vera = lab.let_in("Vera", &[]);
    let pip = lab.bring_agent(&mika, "Pip");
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
fn a_member_who_is_none_of_them_is_refused_by_the_word() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]).person;
    let otto = lab.let_in("Otto", &[]);
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[]).person);
    done(bind(&mut lab, OWNER, pip, mika));
    lab.asks_first(otto.person, true);
    let before = lab.footprint();
    for answer in [
        bind(&mut lab, &otto, echo, otto.person),
        bind(&mut lab, &otto, pip, otto.person),
        unbind(&mut lab, &otto, pip),
    ] {
        assert_eq!(refused(answer).word, MAY_NOT_BIND_COMPANION);
    }
    assert_eq!(lab.footprint(), before, "nobody is asked, nothing signed");

    // An act he signs by no verb, handed over by another machine, meets the same rule in the fold.
    let bound = BindCompanionArgs {
        agent: echo,
        behind: otto.person,
    };
    let act = lab.sign(&otto, KIND_COMPANION_BOUND, encode(&bound), None);
    let for_nothing = Verdict::CountsForNothing(MAY_NOT_BIND_COMPANION);
    assert_eq!(lab.receive(act), for_nothing);
    assert_eq!(who_is_in(&mut lab).companion_of, [(pip, mika)]);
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
    assert_eq!(decode::<WhoIsIn>(&done(there).0), seen);
}

const DESK: Name = Name::new("desk");
/// A pack's plain write.
const FILE: Name = Name::new("desk.file");

/// A vault where the agent Pip asks first for [`FILE`], whose power Mika and Nori hold too, and either may answer.
fn desk() -> (Lab, [Device; 3]) {
    let mut d = declared(DESK, &[]);
    d.verbs = vec![writes(&DESK, &FILE)];
    let mut lab = Lab::with_packs(vec![pack_of(d, |_| Ok(says(&())))]);
    let pip = lab.let_in_agent("Pip", &[FILE]);
    let [mika, nori] = ["Mika", "Nori"].map(|name| lab.let_in(name, &[FILE, ANSWER]));
    lab.asks_first(pip.person, true);
    (lab, [pip, mika, nori])
}

/// Whom the ask of a held act goes to, rung by rung.
fn rungs(lab: &Lab, waits: &HeldId) -> Vec<(RungKind, Vec<PersonId>)> {
    let rows = lab.rows();
    let (act, _) = read_held(&rows, waits).unwrap();
    let (ask, _) = read_ask(&rows, act.ask).unwrap();
    let each = ask.rungs.into_iter();
    each.map(|rung| (rung.kind, rung.people)).collect()
}

#[test]
fn a_bound_agents_held_act_asks_the_person_behind_it_on_the_grantor_rung() {
    let (mut lab, [pip, mika, nori]) = desk();
    done(bind(&mut lab, OWNER, pip.person, mika.person));
    let (waits, _) = held(lab.call(&pip, FILE, &()));
    let asked = [
        (RungKind::Grantor, vec![mika.person]),
        (RungKind::Holders, vec![nori.person]),
        (RungKind::Owners, vec![lab.owner]),
    ];
    assert_eq!(rungs(&lab, &waits), asked);
    // Her yes is the one the act waited for.
    done(lab.answer(&mika, waits, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(report.receipts.iter().any(|made| made.verb == FILE));
}

#[test]
fn an_agent_bound_to_nobody_meets_the_ladder_of_today() {
    let (mut lab, [pip, mika, nori]) = desk();
    let (waits, _) = held(lab.call(&pip, FILE, &()));
    let mut holders = vec![mika.person, nori.person];
    holders.sort();
    let asked = [
        (RungKind::Holders, holders),
        (RungKind::Owners, vec![lab.owner]),
    ];
    assert_eq!(rungs(&lab, &waits), asked);
}

#[test]
fn the_person_behind_renames_their_agent() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]);
    let pip = lab.let_in_agent("Pip", &[]);
    done(bind(&mut lab, OWNER, pip.person, mika.person));
    let receipt = done(rename(&mut lab, &mika, pip.person, "Scout")).1;
    assert!(receipt.under.is_empty(), "it stands on the person alone");
    let scout = (pip.person, "Scout".to_string());
    assert!(who_is_in(&mut lab).labels.contains(&scout));

    // Only while she acts for herself, and only as long as she is behind it.
    let args = RenameArgs {
        person: pip.person,
        label: "Ranger".into(),
    };
    let carried = lab.call_for(&mika, pip.holder(), RENAME, &args);
    assert_eq!(refused(carried).word, MISSING_POWER);
    done(unbind(&mut lab, OWNER, pip.person));
    let after = refused(rename(&mut lab, &mika, pip.person, "Ranger"));
    assert_eq!(after.word, MISSING_POWER);
    assert!(who_is_in(&mut lab).labels.contains(&scout));
}

#[test]
fn a_member_not_behind_it_and_holding_no_power_may_not_rename_the_agent() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]).person;
    let otto = lab.let_in("Otto", &[]);
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[]).person);
    done(bind(&mut lab, OWNER, pip, mika));
    lab.asks_first(otto.person, true);
    let (before, names) = (lab.footprint(), who_is_in(&mut lab).labels);
    // Mika is behind Pip and nobody is behind Echo: Otto is told the same of both.
    let bound = refused(rename(&mut lab, &otto, pip, "Hijacked"));
    assert_eq!(bound.word, MISSING_POWER);
    let unbound = refused(rename(&mut lab, &otto, echo, "Hijacked"));
    assert_eq!(unbound.word, MISSING_POWER);
    assert_eq!(lab.footprint(), before, "nobody is asked");
    assert_eq!(who_is_in(&mut lab).labels, names);
}

// ---- a person put out, and a vault of before ----

/// How many asks, held acts and armed jobs the vault keeps.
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
    let seen = who_is_in(&mut lab);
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
    assert_eq!(who_is_in(&mut lab).companion_of, [(pip, mika)]);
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
    let refusal = refused(rename(&mut lab, &mika, pip, "Mine"));
    assert_eq!(refusal.word, MISSING_POWER);
}

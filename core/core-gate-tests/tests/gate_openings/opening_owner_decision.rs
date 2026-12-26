//! Who may say yes to an opening, and with what proof: an Owner of the moment with a key of his, or on a hosted vault
//! his fresh sign-in until he has one; never the person who asks nor who acts for them; once.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::words::*;
use core_decls::grant::Reach;
use core_decls::setting::Value;
use core_gate::open::vault_place;
use core_gate_read::opening::OpeningChoice::{ApproveAlways, ApproveOnce, Deny};
use core_people::PersonKind;
use core_people::acts::PutOutHow;
use core_rows::store::{Batch, Draft, RowKey};
use core_run::{SpawnParent, TABLE_SPAWN};
use laboratory::*;

const RISKY_BY_SIGN_IN: Name = Name::new("people.sign_in_changes_risky_settings");

/// The first ask to an Owner that is told who else was shown the same: the answer that comes first settles it.
#[test]
fn opening_owner_decision() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let agent = lab.let_in_agent("Eve", &[WRITE]);
    let bea = lab.second_owner("Bea");
    lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    let [hers] = lab.openings_asked(&bea).try_into().unwrap();
    let mut forever = lab.answer_to(&asked, ApproveOnce);
    let call = lab.offered(&asked, ApproveOnce, forever.proof);
    forever.reply = core_checkin::Reply::StopAsking;
    refused(lab.answer_by(OWNER, &asked, &forever, call));

    done(lab.choose(OWNER, &asked, Deny));
    let settled = lab.footprint();
    done(lab.choose(OWNER, &asked, Deny));
    let late = refused(lab.choose(&bea, &hers, ApproveAlways));
    assert_eq!(late.word, ALREADY_SETTLED);
    assert_eq!(lab.footprint(), settled);
    assert_eq!(lab.gate.folded.grant.standing_of(&agent.holder()).len(), 1);
}

/// Until the Owner of a hosted vault has a key, his sign-in decides, and only while it is fresh; from then on his key.
#[test]
fn a_hosted_owner_decides_by_a_fresh_sign_in_and_then_by_his_key() {
    const TWO_HOURS: u64 = 7_200_000;
    let mut lab = Lab::hosted_with_door();
    let agent = lab.let_in_agent("Eve", &[WRITE]);
    lab.later(TWO_HOURS);
    lab.asks_opening(&agent, &WRITE, None);
    let asked = lab.asked(&WRITE);
    for choice in [ApproveAlways, Deny] {
        refused(lab.choose(OWNER, &asked, choice));
    }
    lab.open_sudo();
    // A sign-in is no key, however fresh.
    let mut by_key = lab.answer_to(&asked, ApproveAlways);
    by_key.proof = core_checkin::ProofKind::HolderKey;
    let call = lab.offered(&asked, ApproveAlways, by_key.proof);
    refused(lab.answer_by(OWNER, &asked, &by_key, call));
    done(lab.choose(OWNER, &asked, ApproveAlways));
    lab.tick();
    done(lab.call(&agent, WRITE, &"one"));

    // The Owner may let every sign-in of his decide.
    lab.set(RISKY_BY_SIGN_IN, Value::Bool(true));
    lab.later(TWO_HOURS);
    let bo = lab.let_in_agent("Bo", &[WRITE]);
    lab.asks_opening(&bo, &WRITE, None);
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, Deny));
    lab.tick();

    let device = lab.first_owner_key();
    lab.asks_opening(&bo, &SECOND, None);
    let [asked] = lab.openings_asked(&device).try_into().unwrap();
    refused(lab.choose(OWNER, &asked, Deny));
    done(lab.choose(&device, &asked, Deny));
}

/// An agent who is an Owner opens nothing for good by itself: who is affected is asked.
#[test]
fn an_agent_owner_widens_nothing_alone() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let eve = lab.let_in_agent("Eve", &[WRITE]);
    let robin = lab.let_in_agent("Robin", &[]);
    let robin = lab.owner_device(&robin);
    let kind = lab.gate.folded.people.kind(&robin.person);
    assert_eq!(kind, Some(PersonKind::Agent));
    lab.asks_opening(&eve, &WRITE, Some("one"));
    let [asked] = lab.openings_asked(&robin).try_into().unwrap();
    held(lab.choose(&robin, &asked, ApproveAlways));
    done(lab.choose(&robin, &asked, ApproveOnce));
}

/// Whoever descends from the person who asks does not answer for them, an Owner or not.
#[test]
fn a_fork_of_the_asker_does_not_answer() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let eve = lab.let_in_agent("Eve", &[WRITE]);
    let fork = lab.let_in_agent("Eve's fork", &[]);
    let fork = lab.owner_device(&fork);
    let spawned = SpawnParent {
        agent: fork.person.0,
        parent: eve.person.0,
        work: core_run::WorkId(id("spawn")),
    };
    let key = RowKey::by_id(TABLE_SPAWN, fork.person.0);
    let row = Draft::in_form(key, TABLE_SPAWN, vault_place(), &spawned).unwrap();
    lab.plant(Batch::new().put(row));
    lab.asks_opening(&eve, &WRITE, Some("one"));
    assert!(lab.openings_asked(&fork).is_empty());
    let mut asked = lab.asked(&WRITE);
    asked.owner = fork.person;
    assert_eq!(refused(lab.choose(&fork, &asked, Deny)).word, OWN_ASK);
}

#[test]
fn nothing_is_opened_for_a_person_who_was_put_out() {
    use core_gate::core_body::part_b::people::{PUT_OUT, PutOutArgs};
    let mut lab = Lab::with_door(Rooting::Rooted);
    let eve = lab.let_in_agent("Eve", &[WRITE]);
    lab.asks_opening(&eve, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    assert_eq!(asked.reach, Reach::Vault);
    let how = PutOutHow::Remove;
    let person = eve.person;
    lab.owner(PUT_OUT, &PutOutArgs { person, how });
    refused(lab.choose(OWNER, &asked, ApproveAlways));
    assert!(lab.gate.folded.grant.standing_of(&eve.holder()).is_empty());
}

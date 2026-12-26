//! `people.let_back_in` by a person the Owner opened it to: the one who went out is in again with their own key, in
//! the role the caller may give and no Grant of before; and the fold judges the signed act by what its signer knew.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::{EndChoice, GrantKind, powers, roles};
use core_gate::core_body::part_b::grant::{GIVE, MAKE_OWNER};
use core_gate::core_body::part_b::people::*;
use core_gate::open::vault_place;
use core_grant::words::GIVER_LACKS_POWER;
use core_people::acts::*;
use core_people::words::NOT_AN_OWNER_KEY;
use core_people::{PersonId, PersonKind};
use core_rows::scope::Moment;
use core_vault::{Verdict, log};
use laboratory::*;

fn put_out(lab: &mut Lab, person: PersonId) {
    lab.owner(
        PUT_OUT,
        &PutOutArgs {
            person,
            how: PutOutHow::Remove,
        },
    );
}

fn is_in(lab: &Lab, who: &Device) -> bool {
    lab.gate.folded.people.is_in(&who.person)
}

/// Mina, who holds a member's role with the powers to let people back in, and Tessa, who was put out.
fn two(lab: &mut Lab) -> (Device, Device) {
    lab.people_move_without_an_ask();
    let mina = lab.let_in("Mina", &[MAKE_OWNER, powers::ASSIGN_ROLE]);
    let mut member = grant_of(mina.holder(), &[]);
    member.role = Some(roles::MEMBER);
    lab.owner(GIVE, &member);
    let tessa = lab.let_in("Tessa", &[powers::READ]);
    put_out(lab, tessa.person);
    (mina, tessa)
}

#[test]
fn owner_key_readmit() {
    let mut lab = Lab::rooted();
    let (mina, tessa) = two(&mut lab);
    let as_a = |role| LetBackInArgs {
        person: tessa.person,
        role,
    };
    let back = encode(&LetBackIn {
        person: tessa.person,
    });
    lab.open_to(&mina, &LET_BACK_IN);

    // no role beyond the caller's own, and none that they may not assign: the person stays out
    let nora = lab.let_in("Nora", &[MAKE_OWNER, powers::READ]);
    lab.open_to(&nora, &LET_BACK_IN);
    for (who, role) in [(&mina, roles::ADMIN), (&nora, roles::GUEST)] {
        assert_eq!(
            refused(lab.call(who, LET_BACK_IN, &as_a(role))).word,
            GIVER_LACKS_POWER
        );
    }
    assert!(!is_in(&lab, &tessa));
    done(lab.call(&mina, LET_BACK_IN, &as_a(roles::MEMBER)));
    let standing = lab.gate.folded.grant.standing_of(&tessa.holder());
    assert_eq!(standing.len(), 1, "the Grants of before stay ended");
    assert_eq!(
        (&standing[0].role, &standing[0].kind),
        (&Some(roles::MEMBER), &GrantKind::Ordinary)
    );
    assert_eq!(lab.read::<_, PersonId>(&tessa, READ_OWN, &()), tessa.person);
    for person in [tessa.person, PersonId(id("never here"))] {
        let role = roles::MEMBER;
        refused(lab.call(&mina, LET_BACK_IN, &LetBackInArgs { person, role }));
    }

    // the signed act counts when the opening stood in what its signer knew, and it opens this kind alone
    put_out(&mut lab, tessa.person);
    let lark = lab.let_in("Lark", &[MAKE_OWNER]);
    let before = log::heads(&lab.rows());
    lab.open_to(&lark, &LET_BACK_IN);
    let not_yours = Verdict::CountsForNothing(NOT_AN_OWNER_KEY);
    let early = lab.sign(&lark, KIND_PERSON_LET_BACK_IN, back.clone(), Some(before));
    assert_eq!(lab.receive(early), not_yours);
    lab.make_owner(&nora);
    let owner = PutOut {
        person: nora.person,
        how: PutOutHow::Remove,
    };
    let act = lab.sign(&lark, KIND_PERSON_PUT_OUT, encode(&owner), None);
    assert_eq!(lab.receive(act), not_yours);
    let act = lab.sign(&lark, KIND_PERSON_LET_BACK_IN, back, None);
    assert_eq!(lab.receive(act), Verdict::Counted);
    assert!(is_in(&lab.reopen(), &tessa));
}

/// The role that comes back ends when the Grant it is given from does.
#[test]
fn a_role_given_back_ends_with_its_givers() {
    let mut lab = Lab::rooted();
    let (_, tessa) = two(&mut lab);
    let veda = lab.let_in("Veda", &[]);
    let end = EndChoice::At(Moment(lab.clock + 50_000));
    let mut ending = grant_of(veda.holder(), &[MAKE_OWNER, powers::ASSIGN_ROLE]);
    (ending.role, ending.kind) = (Some(roles::MEMBER), GrantKind::OrdinaryEnding { end });
    lab.owner(GIVE, &ending);
    lab.open_to(&veda, &LET_BACK_IN);
    let args = LetBackInArgs {
        person: tessa.person,
        role: roles::MEMBER,
    };
    done(lab.call(&veda, LET_BACK_IN, &args));
    let given = lab.gate.folded.grant.standing_of(&tessa.holder());
    assert_eq!(given[0].kind, ending.kind);
}

#[test]
fn opening_signal_readmit() {
    for mut lab in [Lab::rooted(), Lab::unrooted()] {
        let (mina, tessa) = two(&mut lab);
        let calls = [tessa.person, PersonId(id("never here"))].map(|person| LetBackInArgs {
            person,
            role: roles::MEMBER,
        });
        lab.is_refused_before_it_waits(&LET_BACK_IN, &MAKE_OWNER, vault_place(), &calls);
        lab.give_role(mina.holder(), core_decls::grant::roles::MEMBER);
        lab.open_to_all(&LET_BACK_IN, true);
        done(lab.call(&mina, LET_BACK_IN, &calls[0]));
        let lab = lab.reopen();
        assert!(is_in(&lab, &tessa));
        assert_eq!(
            lab.gate.folded.people.kind(&tessa.person),
            Some(PersonKind::Human)
        );
    }
}

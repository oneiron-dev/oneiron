//! A face belongs to the proved person: they alone set it, without any Grant, and it goes where their row goes.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::{powers, roles};
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::people::{
    LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs, READ, SET_OWN_FACE, SetOwnFaceArgs, WhoIsIn,
};
use core_people::PersonId;
use core_people::acts::PutOutHow;
use core_rows::memory::TABLE_ENTITY;
use core_rows::store::RowKey;
use laboratory::*;

fn faces(lab: &mut Lab, reader: &Device) -> Vec<(PersonId, u32)> {
    lab.read::<_, WhoIsIn>(reader, READ, &()).faces
}

fn set(lab: &mut Lab, who: &Device, face: Option<u32>) {
    let (_, receipt) = done(lab.call(who, SET_OWN_FACE, &SetOwnFaceArgs { face }));
    assert!(receipt.under.is_empty(), "it stands on the person alone");
}

#[test]
fn people_set_own_face() {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    let pip = lab.let_in_agent("Pip", &[]);
    for (who, face) in [(&mika, 7), (&mika, 42), (&pip, 0)] {
        set(&mut lab, who, Some(face));
        assert_eq!(faces(&mut lab, &vera), [(who.person, face)]);
        if face != 7 {
            set(&mut lab, who, None);
            assert!(faces(&mut lab, &vera).is_empty());
        }
    }
    // The face goes with the person's own row.
    set(&mut lab, &pip, Some(3));
    lab.owner(memory::ERASE, &RowKey::by_id(TABLE_ENTITY, pip.person.0));
    assert!(faces(&mut lab, &vera).is_empty());

    set(&mut lab, &mika, Some(19));
    let mikas = [(mika.person, 19)];
    let mut peer = lab.pair();
    lab.exchange(&mut peer);
    let on_peer = call_on(&mut peer, &vera, READ, &(), lab.clock + 1);
    assert_eq!(decode::<WhoIsIn>(&done(on_peer).0).faces, mikas);

    let clear = SetOwnFaceArgs { face: None };
    for who in [Some(&vera), OWNER] {
        let refusal = refused(lab.call_for(who, mika.holder(), SET_OWN_FACE, &clear));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    }
    assert_eq!(faces(&mut lab, &vera), mikas);

    let put_out = PutOutArgs {
        person: mika.person,
        how: PutOutHow::Remove,
    };
    lab.owner(PUT_OUT, &put_out);
    assert!(faces(&mut lab, &vera).is_empty());
    let refusal = refused(lab.call(&mika, SET_OWN_FACE, &clear));
    assert_eq!(refusal.word, core_people::words::KEY_NOT_BOUND);
    let back = LetBackInArgs {
        person: mika.person,
        role: roles::MEMBER,
    };
    lab.owner(LET_BACK_IN, &back);
    assert_eq!(faces(&mut lab, &vera), mikas);
}

#[test]
fn face_authority_follows_rename_rule_for_companion_owner_and_non_owners() {
    use core_decls::grant::{GrantKind, Reach};
    use core_gate::core_body::part_b::grant::GIVE;
    use core_gate::core_body::part_b::people::{
        BIND_COMPANION, BindCompanionArgs, Face, FaceSeen, SetFaceArgs, UNBIND_COMPANION,
        UnbindCompanionArgs, WhoIsInForm,
    };
    use core_grant::fold::Give;

    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();
    let mika = lab.let_in("Mika", &[powers::READ]);
    let vera = lab.let_in("Vera", &[powers::READ, SET_OWN_FACE]);
    let pip = lab.let_in_agent("Pip", &[]);
    // Even an Admin with an explicit `people.set_own_face` Grant cannot set another's face.
    let admin = Give::new(
        vera.holder(),
        Some(roles::ADMIN),
        [].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    lab.owner(GIVE, &admin);

    // Bind Pip as Mika's companion.
    done(lab.call(
        OWNER,
        BIND_COMPANION,
        &BindCompanionArgs {
            agent: pip.person,
            behind: mika.person,
        },
    ));

    // Mika (behind Pip) sets Pip's face standing on herself alone, and clears it.
    let set_pip = |face: Option<Face>| SetFaceArgs {
        person: Some(pip.person),
        face,
    };
    let (_, by_behind) = done(lab.call(&mika, SET_OWN_FACE, &set_pip(Some(Face::Number(11)))));
    assert!(by_behind.under.is_empty());
    assert_eq!(faces(&mut lab, &vera), [(pip.person, 11)]);
    assert_eq!(
        lab.read::<_, WhoIsInForm>(&vera, READ, &()).faces,
        [(pip.person, FaceSeen::Number(11))]
    );

    // Vera (neither behind Pip nor an Owner) is refused with the rename's word.
    let r = refused(lab.call(&vera, SET_OWN_FACE, &set_pip(Some(Face::Number(99)))));
    assert_eq!(r.word, core_grant::words::MISSING_POWER);
    let r_mika = refused(lab.call(
        &vera,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: Some(mika.person),
            face: Some(Face::Number(99)),
        },
    ));
    assert_eq!(r_mika.word, core_grant::words::MISSING_POWER);

    // Owner acting directly sets another person's face under the Owner Grant, and clears Pip's.
    let (_, by_owner) = done(lab.call(
        OWNER,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: Some(mika.person),
            face: Some(Face::Number(5)),
        },
    ));
    assert_eq!(by_owner.under, [lab.owner_grant().0]);
    let (_, cleared) = done(lab.call(OWNER, SET_OWN_FACE, &set_pip(None)));
    assert_eq!(cleared.under, [lab.owner_grant().0]);
    assert_eq!(faces(&mut lab, &vera), [(mika.person, 5)]);

    // Once Pip is unbound, Mika can no longer set Pip's face.
    done(lab.call(
        OWNER,
        UNBIND_COMPANION,
        &UnbindCompanionArgs { agent: pip.person },
    ));
    let after_unbind = refused(lab.call(&mika, SET_OWN_FACE, &set_pip(Some(Face::Number(12)))));
    assert_eq!(after_unbind.word, core_grant::words::MISSING_POWER);
}

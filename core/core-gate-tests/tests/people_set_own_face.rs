//! A face belongs to the proved person: they alone set it, without any Grant, and it goes where their row goes.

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

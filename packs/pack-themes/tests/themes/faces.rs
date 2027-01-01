use crate::gate::{elsewhere, home, id, register, take_off, vault, wear, worn};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Place};
use pack_themes::{forms::*, kinds, verbs::*, words};
use proofs_host::{Vault, refused};

fn picture(name: &str, version: u64, place: Option<Place>) -> Face {
    Face::File(FileFace {
        file: id(name),
        version,
        place,
    })
}

fn add(v: &mut Vault, theme: Id, who: Option<Id>, face: Face, label: &str) -> Id {
    let args = AvatarAddArgs {
        theme,
        who,
        face: Some(face),
        label: Some(label.into()),
    };
    v.owner::<_, AvatarAddOutput>(AVATAR_ADD, &args, home())
        .avatar
}

fn pick(v: &mut Vault, theme: Id, who: Id, avatar: Id, at: Place) {
    let args = AvatarPickArgs { theme, who, avatar };
    let out: AvatarPickOutput = v.owner(AVATAR_PICK, &args, at);
    assert_eq!((out.theme, out.who, out.avatar), (theme, who, avatar));
}

fn picks(v: &mut Vault) -> Vec<Id> {
    v.rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::PICK)
        .map(|(_, row)| row.field_in_form("avatar").unwrap())
        .collect()
}

#[test]
fn picture_places_persist_and_removing_a_pick_restores_the_first_avatar() {
    let mut v = vault();
    let who = id("Alice");
    let theme = register(&mut v, "House", &[("canvas", "#0b1020")], None);
    wear(&mut v, PLACE_WEAR, theme);
    let project = Place {
        project: Axis::One(id("artifact")),
        ..home()
    };
    let mut add_face = |face, label: &str| add(&mut v, theme, Some(who), face, label);
    let index = add_face(Face::Index(2), "starter");
    let cat = add_face(picture("cat", 1, None), "night cat");
    let owl = add_face(picture("owl", 3, None), "  moss owl  ");
    let explicit = add_face(picture("map", 2, Some(project)), "map");

    let read: ReadOutput = v.owner(READ, &ThemeRefArgs { theme }, home());
    assert_eq!(read.theme.theme, theme);
    assert_eq!(read.avatars[2].label, "moss owl");
    let faces: Vec<_> = read
        .avatars
        .into_iter()
        .map(|av| (av.avatar, av.face))
        .collect();
    assert_eq!(
        faces,
        [
            (index, Face::Index(2)),
            (cat, picture("cat", 1, Some(home()))),
            (owl, picture("owl", 3, Some(home()))),
            (explicit, picture("map", 2, Some(project))),
        ]
    );
    let first = worn(&mut v).faces;
    assert_eq!(
        first,
        [WornFace {
            who,
            theme,
            avatar: index,
            face: Face::Index(2)
        }]
    );
    for (avatar, face) in [faces[3].clone(), faces[1].clone(), faces[2].clone()] {
        pick(&mut v, theme, who, avatar, home());
        let selected = [WornFace {
            who,
            theme,
            avatar,
            face,
        }];
        assert_eq!(worn(&mut v).faces, selected);
        v.reopen();
        assert_eq!(worn(&mut v).faces, selected);
    }
    assert_eq!(picks(&mut v), [owl]);
    let remove = AvatarRemoveArgs { avatar: owl };
    let removed: AvatarRemoveOutput = v.owner(AVATAR_REMOVE, &remove, home());
    assert!(removed.removed);
    assert!(picks(&mut v).is_empty());
    assert_eq!(worn(&mut v).faces, first);
    let read: ReadOutput = v.owner(READ, &ThemeRefArgs { theme }, home());
    assert_eq!(read.avatars.len(), 3);
    assert!(read.avatars.iter().all(|av| av.avatar != owl));
}

#[test]
fn higher_layers_override_per_member_and_spares_follow_the_pick_place() {
    let mut v = vault();
    let alice = id("Alice");
    let bob = id("Bob");
    let house = register(&mut v, "House", &[], None);
    wear(&mut v, PLACE_WEAR, house);
    let spare = add(&mut v, house, None, picture("lantern", 1, None), "lantern");
    let before = worn(&mut v);
    assert!(before.faces.is_empty());
    assert_eq!(
        before.spares,
        [WornSpare {
            theme: house,
            avatar: spare,
            face: picture("lantern", 1, Some(home()))
        }]
    );
    pick(&mut v, house, bob, spare, home());
    let picked = worn(&mut v);
    assert_eq!(picked.faces.len(), 1);
    assert_eq!((picked.faces[0].who, picked.faces[0].avatar), (bob, spare));

    let mut assigned = |theme, who, index| add(&mut v, theme, Some(who), Face::Index(index), "");
    let stock = assigned(stock_theme_id(), alice, 0);
    let a = assigned(house, alice, 1);
    let b = assigned(house, bob, 2);
    let stock_args = ThemeRefArgs {
        theme: stock_theme_id(),
    };
    let read: ReadOutput = v.owner(READ, &stock_args, home());
    assert_eq!(read.avatars.len(), 1);
    assert_eq!(read.avatars[0].avatar, stock);

    let cabin = register(&mut v, "Cabin", &[], None);
    let personal = add(&mut v, cabin, Some(alice), Face::Index(5), "");
    wear(&mut v, WEAR, cabin);
    let child = Place {
        project: Axis::One(id("child")),
        ..home()
    };
    pick(&mut v, house, bob, b, child);
    let check = |v: &mut Vault, at, alice_theme, alice_avatar, bob_avatar| {
        let view: WornOutput = v.owner(WORN, &EmptyArgs {}, at);
        assert_eq!(view.faces.len(), 2);
        let selected = |who| {
            let face = view.faces.iter().find(|f| f.who == who).unwrap();
            (face.theme, face.avatar)
        };
        assert_eq!(selected(alice), (alice_theme, alice_avatar));
        assert_eq!(selected(bob), (house, bob_avatar));
    };
    check(&mut v, home(), cabin, personal, spare);
    check(&mut v, child, cabin, personal, b);
    assert!(take_off(&mut v, TAKE_OFF, cabin));
    check(&mut v, child, house, a, b);
}

#[test]
fn avatar_ownership_visibility_and_withdrawal_are_enforced() {
    let mut v = vault();
    let carol = v.let_in("Carol", Some(elsewhere()));
    let alice = id("Alice");
    let a = register(&mut v, "A", &[], None);
    let b = register(&mut v, "B", &[], None);
    let mut args = AvatarAddArgs {
        theme: a,
        who: Some(alice),
        face: None,
        label: None,
    };
    assert_eq!(
        refused(v.owner_answer(AVATAR_ADD, &args, home())).word,
        words::BAD_FACE
    );
    let avatar = add(&mut v, a, Some(alice), Face::Index(1), "Alice");
    for (theme, who) in [(b, alice), (a, id("Bob"))] {
        let pick = AvatarPickArgs { theme, who, avatar };
        let err = refused(v.owner_answer(AVATAR_PICK, &pick, home()));
        assert_eq!(err.word, words::AVATAR_MISMATCH);
    }
    let remove = AvatarRemoveArgs { avatar };
    let err = refused(v.call_as(&carol.key, AVATAR_REMOVE, &remove, elsewhere()));
    assert_eq!(err.word, words::NO_SUCH_AVATAR);
    let _: WithdrawOutput = v.owner(WITHDRAW, &ThemeRefArgs { theme: a }, home());
    args.face = Some(Face::Index(3));
    let pick = AvatarPickArgs {
        theme: a,
        who: alice,
        avatar,
    };
    for answer in [
        v.owner_answer(AVATAR_ADD, &args, home()),
        v.owner_answer(AVATAR_PICK, &pick, home()),
    ] {
        assert_eq!(refused(answer).word, words::THEME_WITHDRAWN);
    }
}

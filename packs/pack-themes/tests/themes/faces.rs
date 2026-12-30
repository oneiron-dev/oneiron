//! Multi-avatar theme faces, picture file faces with `place` populated on reads,
//! spare faces (`who: None`), avatar picks, layer precedence, and removal cleanup.

use crate::gate::{call_as, elsewhere, home, register, vault};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use pack_themes::forms::{
    AvatarAddArgs, AvatarAddOutput, AvatarPickArgs, AvatarPickOutput, AvatarRemoveArgs,
    AvatarRemoveOutput, EmptyArgs, Face, FileFace, ReadOutput, TakeOffArgs, TakeOffOutput,
    ThemeRefArgs, WearOutput, WithdrawOutput, WornOutput, stock_theme_id,
};
use pack_themes::{kinds, verbs, words};
use proofs_host::refused;

fn id(tag: &[u8]) -> Id {
    Id::of(Purpose::new("themes.faces.tests"), &[tag])
}

#[test]
fn multi_avatar_add_read_pick_and_remove_cleans_up_dangling_picks() {
    let mut vault = vault();
    let alice = id(b"alice");
    let house = register(&mut vault, "House", &[("canvas", "#0b1020")], None, home());
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: house }, home());

    let pic_cat = id(b"file-cat");
    let pic_owl = id(b"file-owl");

    // Add three avatars for Alice: one numeric index and two picture files (without `place` in args).
    let av_idx: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(alice),
            face: Some(Face::Index(2)),
            label: Some("starter".to_string()),
        },
        home(),
    );
    let av_cat: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(alice),
            face: Some(Face::File(FileFace {
                file: pic_cat,
                version: 1,
                place: None,
            })),
            label: Some("night cat".to_string()),
        },
        home(),
    );
    let av_owl: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(alice),
            face: Some(Face::File(FileFace {
                file: pic_owl,
                version: 3,
                place: None,
            })),
            label: Some("moss owl".to_string()),
        },
        home(),
    );

    // `themes.read` returns all three in order and populates `place: Some(home())` on file faces.
    let read: ReadOutput = vault.owner(verbs::READ, &ThemeRefArgs { theme: house }, home());
    assert_eq!(read.theme.theme, house);
    assert_eq!(read.avatars.len(), 3);
    assert_eq!(read.avatars[0].avatar, av_idx.avatar);
    assert_eq!(read.avatars[0].face, Face::Index(2));
    assert_eq!(read.avatars[1].avatar, av_cat.avatar);
    assert_eq!(
        read.avatars[1].face,
        Face::File(FileFace {
            file: pic_cat,
            version: 1,
            place: Some(home()),
        })
    );
    assert_eq!(read.avatars[2].avatar, av_owl.avatar);
    assert_eq!(
        read.avatars[2].face,
        Face::File(FileFace {
            file: pic_owl,
            version: 3,
            place: Some(home()),
        })
    );

    // Before any pick, `themes.worn` picks the first avatar added for Alice.
    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn.faces.len(), 1);
    assert_eq!(worn.faces[0].who, alice);
    assert_eq!(worn.faces[0].avatar, av_idx.avatar);
    assert_eq!(worn.faces[0].theme, house);

    // Pick owl -> `themes.worn` switches Alice's active face to owl (with `place` populated).
    let picked: AvatarPickOutput = vault.owner(
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: house,
            who: alice,
            avatar: av_owl.avatar,
        },
        home(),
    );
    assert_eq!(picked.avatar, av_owl.avatar);

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn.faces[0].avatar, av_owl.avatar);
    assert_eq!(
        worn.faces[0].face,
        Face::File(FileFace {
            file: pic_owl,
            version: 3,
            place: Some(home()),
        })
    );

    // Reopen preserves pick and avatars.
    vault.reopen();
    let worn_after_reopen: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_after_reopen.faces[0].avatar, av_owl.avatar);

    // Confirm the stored `themes.pick` row pointing to `av_owl` exists before removal.
    let picks_before: Vec<Id> = vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::PICK)
        .map(|(_, row)| {
            row.field_in_form::<Id>("avatar")
                .expect("stored pick holds avatar id")
        })
        .collect();
    assert_eq!(picks_before, vec![av_owl.avatar]);

    // Removing the currently picked avatar deletes its pick and falls back to the first remaining avatar.
    let removed: AvatarRemoveOutput = vault.owner(
        verbs::AVATAR_REMOVE,
        &AvatarRemoveArgs {
            avatar: av_owl.avatar,
        },
        home(),
    );
    assert!(removed.removed);

    // Confirm the `themes.pick` row pointing to `av_owl` was deleted from storage.
    let picks_after: Vec<_> = vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::PICK)
        .collect();
    assert!(
        picks_after.is_empty(),
        "removing a picked avatar must delete its themes.pick row from storage"
    );

    let worn_fallback: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_fallback.faces.len(), 1);
    assert_eq!(worn_fallback.faces[0].avatar, av_idx.avatar);
    let read_after: ReadOutput = vault.owner(verbs::READ, &ThemeRefArgs { theme: house }, home());
    assert_eq!(read_after.avatars.len(), 2);
}

#[test]
fn spares_surface_in_worn_and_can_be_picked_by_a_member() {
    let mut vault = vault();
    let bob = id(b"bob");
    let house = register(&mut vault, "House", &[], None, home());
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: house }, home());

    let spare_file = id(b"spare-lantern");
    let spare: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: None,
            face: Some(Face::File(FileFace {
                file: spare_file,
                version: 1,
                place: None,
            })),
            label: Some("lantern".to_string()),
        },
        home(),
    );

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert!(worn.faces.is_empty());
    assert_eq!(worn.spares.len(), 1);
    assert_eq!(worn.spares[0].avatar, spare.avatar);
    assert_eq!(worn.spares[0].theme, house);
    assert_eq!(
        worn.spares[0].face,
        Face::File(FileFace {
            file: spare_file,
            version: 1,
            place: Some(home()),
        })
    );

    // Bob picks the spare as his face in House.
    let _: AvatarPickOutput = vault.owner(
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: house,
            who: bob,
            avatar: spare.avatar,
        },
        home(),
    );
    let worn_picked: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_picked.faces.len(), 1);
    assert_eq!(worn_picked.faces[0].who, bob);
    assert_eq!(worn_picked.faces[0].avatar, spare.avatar);
}

#[test]
fn top_worn_layer_wins_for_member_faces_and_falls_through_when_absent() {
    let mut vault = vault();
    let alice = id(b"alice");
    let bob = id(b"bob");

    // Stock theme gets an avatar for Alice.
    let av_stock_alice: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: stock_theme_id(),
            who: Some(alice),
            face: Some(Face::Index(0)),
            label: Some("stock alice".to_string()),
        },
        home(),
    );
    let stock_read: ReadOutput = vault.owner(
        verbs::READ,
        &ThemeRefArgs {
            theme: stock_theme_id(),
        },
        home(),
    );
    assert_eq!(stock_read.avatars.len(), 1);
    assert_eq!(stock_read.avatars[0].avatar, av_stock_alice.avatar);

    // Place theme "House" gives avatars for both Alice and Bob.
    let house = register(&mut vault, "House", &[("canvas", "#101820")], None, home());
    let av_house_alice: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(alice),
            face: Some(Face::Index(1)),
            label: Some("house alice".to_string()),
        },
        home(),
    );
    let av_house_bob: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(bob),
            face: Some(Face::Index(2)),
            label: Some("house bob".to_string()),
        },
        home(),
    );
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: house }, home());

    // Personal theme "Cabin" gives an avatar for Alice ONLY.
    let cabin = register(&mut vault, "Cabin", &[("accent", "#e07a5f")], None, home());
    let av_cabin_alice: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: cabin,
            who: Some(alice),
            face: Some(Face::Index(5)),
            label: Some("cabin alice".to_string()),
        },
        home(),
    );
    let _: WearOutput = vault.owner(verbs::WEAR, &ThemeRefArgs { theme: cabin }, home());

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    let alice_face = worn
        .faces
        .iter()
        .find(|f| f.who == alice)
        .expect("alice face");
    let bob_face = worn.faces.iter().find(|f| f.who == bob).expect("bob face");
    assert_eq!(
        alice_face.avatar, av_cabin_alice.avatar,
        "Cabin (top) wins for Alice"
    );
    assert_eq!(alice_face.theme, cabin);
    assert_eq!(
        bob_face.avatar, av_house_bob.avatar,
        "Bob falls through to House"
    );
    assert_eq!(bob_face.theme, house);

    // Taking off Cabin falls Alice back to House.
    let _: TakeOffOutput =
        vault.owner(verbs::TAKE_OFF, &TakeOffArgs { theme: Some(cabin) }, home());
    let worn2: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    let alice_face2 = worn2
        .faces
        .iter()
        .find(|f| f.who == alice)
        .expect("alice face");
    assert_eq!(alice_face2.avatar, av_house_alice.avatar);
    assert_eq!(alice_face2.theme, house);
}

#[test]
fn avatar_refusals_and_cross_place_avatar_isolation() {
    let mut vault = vault();
    let alice = id(b"alice");
    let bob = id(b"bob");
    let carol = vault.let_in("Carol", Some(elsewhere()));

    let theme_a = register(&mut vault, "Theme A", &[], None, home());
    let theme_b = register(&mut vault, "Theme B", &[], None, home());

    // Missing face (`null`) is refused with `themes.bad_face`.
    let bad_face = refused(vault.owner_answer(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: theme_a,
            who: Some(alice),
            face: None,
            label: None,
        },
        home(),
    ));
    assert_eq!(bad_face.word, words::BAD_FACE);

    let av_alice: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: theme_a,
            who: Some(alice),
            face: Some(Face::Index(1)),
            label: Some("alice".to_string()),
        },
        home(),
    );

    // Picking Alice's avatar under Theme B is refused (`themes.avatar_mismatch`).
    let wrong_theme = refused(vault.owner_answer(
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: theme_b,
            who: alice,
            avatar: av_alice.avatar,
        },
        home(),
    ));
    assert_eq!(wrong_theme.word, words::AVATAR_MISMATCH);

    // Picking Alice's personal avatar for Bob is refused (`themes.avatar_mismatch`).
    let wrong_person = refused(vault.owner_answer(
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: theme_a,
            who: bob,
            avatar: av_alice.avatar,
        },
        home(),
    ));
    assert_eq!(wrong_person.word, words::AVATAR_MISMATCH);

    // Carol at `elsewhere` cannot remove `home`'s avatar.
    let cross_remove = refused(call_as(
        &mut vault,
        Some(carol.key),
        verbs::AVATAR_REMOVE,
        &AvatarRemoveArgs {
            avatar: av_alice.avatar,
        },
        elsewhere(),
    ));
    assert_eq!(cross_remove.word, words::NO_SUCH_AVATAR);

    // Withdrawn theme refuses `themes.avatar.add` and `themes.avatar.pick`.
    let _: WithdrawOutput = vault.owner(verbs::WITHDRAW, &ThemeRefArgs { theme: theme_b }, home());
    let wd_add = refused(vault.owner_answer(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: theme_b,
            who: Some(alice),
            face: Some(Face::Index(3)),
            label: None,
        },
        home(),
    ));
    assert_eq!(wd_add.word, words::THEME_WITHDRAWN);
}

#[test]
fn file_face_preserves_explicit_place_distinct_from_avatar_place() {
    let mut vault = vault();
    let alice = id(b"alice");
    let house = register(&mut vault, "House", &[("canvas", "#0b1020")], None, home());
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: house }, home());

    let artifact_place = Place {
        project: Axis::One(id(b"artifact-project")),
        ..home()
    };
    assert_ne!(artifact_place, home());

    let pic_a = id(b"file-explicit-place");
    let pic_b = id(b"file-default-place");

    let av_explicit: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(alice),
            face: Some(Face::File(FileFace {
                file: pic_a,
                version: 2,
                place: Some(artifact_place),
            })),
            label: Some("explicit place".to_string()),
        },
        home(),
    );
    let av_default: AvatarAddOutput = vault.owner(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: house,
            who: Some(alice),
            face: Some(Face::File(FileFace {
                file: pic_b,
                version: 1,
                place: None,
            })),
            label: Some("default place".to_string()),
        },
        home(),
    );

    let expected_explicit = Face::File(FileFace {
        file: pic_a,
        version: 2,
        place: Some(artifact_place),
    });
    let expected_default = Face::File(FileFace {
        file: pic_b,
        version: 1,
        place: Some(home()),
    });

    let read: ReadOutput = vault.owner(verbs::READ, &ThemeRefArgs { theme: house }, home());
    assert_eq!(read.avatars.len(), 2);
    assert_eq!(read.avatars[0].avatar, av_explicit.avatar);
    assert_eq!(read.avatars[0].face, expected_explicit);
    assert_eq!(read.avatars[1].avatar, av_default.avatar);
    assert_eq!(read.avatars[1].face, expected_default);

    let _: AvatarPickOutput = vault.owner(
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: house,
            who: alice,
            avatar: av_explicit.avatar,
        },
        home(),
    );
    let worn_explicit: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_explicit.faces.len(), 1);
    assert_eq!(worn_explicit.faces[0].avatar, av_explicit.avatar);
    assert_eq!(worn_explicit.faces[0].face, expected_explicit);

    vault.reopen();
    let worn_explicit_after_reopen: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_explicit_after_reopen.faces.len(), 1);
    assert_eq!(
        worn_explicit_after_reopen.faces[0].avatar,
        av_explicit.avatar
    );
    assert_eq!(worn_explicit_after_reopen.faces[0].face, expected_explicit);

    let _: AvatarPickOutput = vault.owner(
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: house,
            who: alice,
            avatar: av_default.avatar,
        },
        home(),
    );
    let worn_default: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_default.faces.len(), 1);
    assert_eq!(worn_default.faces[0].avatar, av_default.avatar);
    assert_eq!(worn_default.faces[0].face, expected_default);
}

//! The core reads a person's picture face and a pack's file check (`CoreCalls::artifact_file_place`)
//! purely from what a file-keeping pack declares in `Declaration::file_kinds`, never by spelling
//! any pack's name. With no file pack installed, number faces still work and picture faces are
//! refused by a word.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{pack_holder, powers};
use core_gate::core_body::part_b::people::{
    Face, FaceSeen, READ, SET_OWN_FACE, SetFaceArgs, WhoIsIn, WhoIsInForm,
};
use core_gate::open::vault_place;
use core_rows::scope::Place;
use laboratory::*;

#[test]
fn a_vault_with_no_file_pack_installed_sets_and_reads_number_faces_and_refuses_a_picture_face_by_a_word()
 {
    let mut lab = Lab::rooted();
    let mika = lab.let_in("Mika", &[powers::READ]);
    let vera = lab.let_in("Vera", &[powers::READ]);

    // Bare number face works as today: set, read in both WhoIsInForm and legacy WhoIsIn.
    done(lab.call(
        &mika,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::Number(7)),
        },
    ));
    assert_eq!(
        lab.read::<_, WhoIsInForm>(&vera, READ, &()).faces,
        vec![(mika.person, FaceSeen::Number(7))]
    );
    assert_eq!(
        lab.read::<_, WhoIsIn>(&vera, READ, &()).faces,
        vec![(mika.person, 7)]
    );

    // Picture face with no file pack installed is refused by a word and leaves the number face intact.
    let refusal = refused(lab.call(
        &mika,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File {
                file: id("no-file-pack-picture"),
                version: 1,
            }),
        },
    ));
    assert_eq!(refusal.word, core_memory::words::NO_SUCH_ROW);
    assert_eq!(
        lab.read::<_, WhoIsInForm>(&vera, READ, &()).faces,
        vec![(mika.person, FaceSeen::Number(7))]
    );

    // Clearing and replacing a number face continues to work.
    done(lab.call(
        &mika,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: None,
        },
    ));
    assert!(
        lab.read::<_, WhoIsInForm>(&vera, READ, &())
            .faces
            .is_empty()
    );
    done(lab.call(
        &mika,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::Number(19)),
        },
    ));
    assert_eq!(
        lab.read::<_, WhoIsInForm>(&vera, READ, &()).faces,
        vec![(mika.person, FaceSeen::Number(19))]
    );
}

#[test]
fn a_picture_face_and_file_place_probe_follow_the_file_packs_declaration_without_naming_artifacts()
{
    let cabinet = FilePack::cabinet();
    let gallery = Name::new("gallery");
    let check_file = Name::new("gallery.check_file");
    let mut lab = Lab::with_packs(vec![
        cabinet.build(),
        file_probe_pack(gallery.clone(), check_file.clone()),
    ]);
    // Give `gallery` Sight and the custom file pack's declared read verb.
    lab.give(
        pack_holder(&gallery),
        &[powers::READ, cabinet.read_verb.clone()],
    );

    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            cabinet.read_verb.clone(),
            cabinet.upload_verb.clone(),
            cabinet.archive_verb.clone(),
            check_file.clone(),
        ],
    );
    let bob = lab.let_in("Bob", &[powers::READ, check_file.clone()]);

    // Alice uploads a picture through `cabinet` (custom pack, kind, table, fields, and read verb).
    let (out, _) = done(lab.call(
        &alice,
        cabinet.upload_verb.clone(),
        &b"\x89PNG\r\n\x1a\ncustom-cabinet-face".to_vec(),
    ));
    let file: Id = decode(&out);
    let place = vault_place();

    // Bob has Sight (`memory.read`) at the file's place, but NOT `cabinet.look`:
    // refused identically to a missing file (no probe oracle), and `artifact_file_place` returns None.
    let no_power = refused(lab.call(
        &bob,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File { file, version: 1 }),
        },
    ));
    let missing = refused(lab.call(
        &bob,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File {
                file: id("nonexistent-cabinet-file"),
                version: 1,
            }),
        },
    ));
    assert_eq!(no_power.word, core_memory::words::NO_SUCH_ROW);
    assert_eq!(no_power.word, missing.word);
    assert_eq!(
        lab.read::<_, Option<Place>>(&bob, check_file.clone(), &(file, 1u64)),
        None
    );

    // Alice holds `cabinet.look`: sets the picture face, sees it in `people.read`, and `gallery`
    // probes its place via `CoreCalls::artifact_file_place`.
    done(lab.call(
        &alice,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File { file, version: 1 }),
        },
    ));
    done(lab.call(
        &bob,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::Number(4)),
        },
    ));

    let alice_sees = lab.read::<_, WhoIsInForm>(&alice, READ, &()).faces;
    assert!(alice_sees.contains(&(
        alice.person,
        FaceSeen::File {
            file,
            version: 1,
            place,
        },
    )));
    assert!(alice_sees.contains(&(bob.person, FaceSeen::Number(4))));
    assert_eq!(
        lab.read::<_, Option<Place>>(&alice, check_file.clone(), &(file, 1u64)),
        Some(place)
    );

    // Bob (without `cabinet.look`) sees his own number face, not Alice's picture face.
    assert_eq!(
        lab.read::<_, WhoIsInForm>(&bob, READ, &()).faces,
        vec![(bob.person, FaceSeen::Number(4))]
    );

    // Retiring the version (the pack's declared `archived_field = "retired"`) omits the picture
    // face on `people.read`, refuses re-setting it, and makes `artifact_file_place` return None.
    done(lab.call(&alice, cabinet.archive_verb.clone(), &(file, 1u64)));
    assert_eq!(
        lab.read::<_, WhoIsInForm>(&alice, READ, &()).faces,
        vec![(bob.person, FaceSeen::Number(4))]
    );
    let retired_set = refused(lab.call(
        &alice,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File { file, version: 1 }),
        },
    ));
    assert_eq!(retired_set.word, core_memory::words::NO_SUCH_ROW);
    assert_eq!(
        lab.read::<_, Option<Place>>(&alice, check_file, &(file, 1u64)),
        None
    );
}

#[test]
fn a_pack_without_file_kinds_or_not_installed_does_not_open_picture_faces() {
    // Even a pack literally named `artifacts` with `artifacts.file`/`artifacts.version`/`artifacts.read`
    // opens NO picture face when it omits `Declaration::file_kinds`.
    let undeclared = FilePack {
        pack: Name::new("artifacts"),
        file_kind: Name::new("artifacts.file"),
        version_kind: Name::new("artifacts.version"),
        version_table: Name::new("artifacts.version"),
        read_verb: Name::new("artifacts.read"),
        upload_verb: Name::new("artifacts.upload"),
        archive_verb: Name::new("artifacts.archive"),
        declared: false,
    };
    let gallery = Name::new("gallery");
    let check_file = Name::new("gallery.check_file");
    let mut lab = Lab::with_packs(vec![
        undeclared.build(),
        file_probe_pack(gallery.clone(), check_file.clone()),
    ]);
    lab.give(
        pack_holder(&gallery),
        &[powers::READ, undeclared.read_verb.clone()],
    );
    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            undeclared.read_verb.clone(),
            undeclared.upload_verb.clone(),
            check_file.clone(),
        ],
    );
    let (out, _) = done(lab.call(
        &alice,
        undeclared.upload_verb.clone(),
        &b"not-declared-as-file-kind".to_vec(),
    ));
    let file: Id = decode(&out);

    let refusal = refused(lab.call(
        &alice,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File { file, version: 1 }),
        },
    ));
    assert_eq!(refusal.word, core_memory::words::NO_SUCH_ROW);
    assert_eq!(
        lab.read::<_, Option<Place>>(&alice, check_file, &(file, 1u64)),
        None
    );

    // A pack that DOES declare `file_kinds`, linked into the build but NOT installed in the vault,
    // also refuses picture faces while keeping number faces working.
    let cabinet = FilePack::cabinet();
    let mut bare = Lab::bare(Rooting::Rooted, vec![cabinet.build()]);
    for class in [
        core_checkin::classes::REVERSIBLE_WORK,
        core_checkin::classes::WIDEN_OTHERS_GRANT,
    ] {
        bare.mode(
            core_checkin::Whom::Everyone,
            core_checkin::Subject::Class(class),
            core_checkin::Mode::NeverAsk,
        );
    }
    let member = bare.let_in("Member", &[powers::READ]);
    done(bare.call(
        &member,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::Number(12)),
        },
    ));
    assert_eq!(
        bare.read::<_, WhoIsInForm>(&member, READ, &()).faces,
        vec![(member.person, FaceSeen::Number(12))]
    );
    let not_installed = refused(bare.call(
        &member,
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File {
                file: id("uninstalled-pack-file"),
                version: 1,
            }),
        },
    ));
    assert_eq!(not_installed.word, core_memory::words::NO_SUCH_ROW);
}

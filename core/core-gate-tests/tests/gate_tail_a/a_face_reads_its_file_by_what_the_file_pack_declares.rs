//! File access follows the installed pack's declaration, including its custom verbs and field names.

use crate::laboratory::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{pack_holder, powers};
use core_gate::CallAnswer;
use core_gate::core_body::part_b::people::{
    Face, FaceSeen, READ, SET_OWN_FACE, SetFaceArgs, WhoIsIn, WhoIsInForm,
};
use core_gate::open::vault_place;
use core_people::PersonId;
use core_rows::scope::Place;

const GALLERY: Name = Name::new("gallery");
const CHECK_FILE: Name = Name::new("gallery.check_file");

impl Lab {
    fn set_face(&mut self, who: &Device, face: Option<Face>) -> CallAnswer {
        self.call(who, SET_OWN_FACE, &SetFaceArgs { person: None, face })
    }

    fn faces(&mut self, who: &Device) -> Vec<(PersonId, FaceSeen)> {
        self.read::<_, WhoIsInForm>(who, READ, &()).faces
    }

    #[track_caller]
    fn reject_picture(&mut self, who: &Device, file: Id) {
        let answer = self.set_face(who, Some(Face::File { file, version: 1 }));
        assert_eq!(refused(answer).word, core_memory::words::NO_SUCH_ROW);
    }

    fn file_place(&mut self, who: &Device, file: Id) -> Option<Place> {
        self.read(who, CHECK_FILE, &(file, 1u64))
    }
}

fn gallery(pack: &FilePack, bytes: &[u8]) -> (Lab, Device, Id) {
    let mut lab = Lab::with_packs(vec![pack.build(), file_probe_pack(GALLERY, CHECK_FILE)]);
    lab.give(
        pack_holder(&GALLERY),
        &[powers::READ, pack.read_verb.clone()],
    );
    let mut powers = vec![
        powers::READ,
        pack.read_verb.clone(),
        pack.upload_verb.clone(),
        CHECK_FILE,
    ];
    if pack.declared {
        powers.push(pack.archive_verb.clone());
    }
    let alice = lab.let_in("Alice", &powers);
    let file = lab.read(&alice, pack.upload_verb.clone(), &bytes);
    (lab, alice, file)
}

#[test]
fn a_vault_with_no_file_pack_installed_sets_and_reads_number_faces_and_refuses_a_picture_face_by_a_word()
 {
    let mut lab = Lab::rooted();
    let [mika, vera] = ["Mika", "Vera"].map(|name| lab.let_in(name, &[powers::READ]));
    done(lab.set_face(&mika, Some(Face::Number(7))));
    let expected = [(mika.person, FaceSeen::Number(7))];
    assert_eq!(lab.faces(&vera), expected);
    assert_eq!(
        lab.read::<_, WhoIsIn>(&vera, READ, &()).faces,
        [(mika.person, 7)]
    );
    lab.reject_picture(&mika, id("no-file-pack-picture"));
    assert_eq!(lab.faces(&vera), expected);
    done(lab.set_face(&mika, None));
    assert!(lab.faces(&vera).is_empty());
    done(lab.set_face(&mika, Some(Face::Number(19))));
    assert_eq!(lab.faces(&vera), [(mika.person, FaceSeen::Number(19))]);
}

#[test]
fn a_picture_face_and_file_place_probe_follow_the_file_packs_declaration_without_naming_artifacts()
{
    let cabinet = FilePack::cabinet();
    let (mut lab, alice, file) = gallery(&cabinet, b"\x89PNG\r\n\x1a\ncustom-cabinet-face");
    let bob = lab.let_in("Bob", &[powers::READ, CHECK_FILE]);
    for hidden in [file, id("nonexistent-cabinet-file")] {
        lab.reject_picture(&bob, hidden);
        assert_eq!(lab.file_place(&bob, hidden), None);
    }

    done(lab.set_face(&alice, Some(Face::File { file, version: 1 })));
    done(lab.set_face(&bob, Some(Face::Number(4))));
    let place = vault_place();
    let number = (bob.person, FaceSeen::Number(4));
    let picture = (
        alice.person,
        FaceSeen::File {
            file,
            version: 1,
            place,
        },
    );
    let both = lab.faces(&alice);
    assert_eq!(both.len(), 2);
    assert!(both.contains(&picture) && both.contains(&number));
    assert_eq!(lab.file_place(&alice, file), Some(place));
    assert_eq!(lab.faces(&bob), [number.clone()]);

    done(lab.call(&alice, cabinet.archive_verb, &(file, 1u64)));
    assert_eq!(lab.faces(&alice), [number]);
    lab.reject_picture(&alice, file);
    assert_eq!(lab.file_place(&alice, file), None);
}

#[test]
fn a_pack_without_file_kinds_or_not_installed_does_not_open_picture_faces() {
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
    let (mut lab, alice, file) = gallery(&undeclared, b"not-declared-as-file-kind");
    lab.reject_picture(&alice, file);
    assert_eq!(lab.file_place(&alice, file), None);

    let mut bare =
        Lab::bare(Rooting::Rooted, vec![FilePack::cabinet().build()]).without_routine_asks();
    let member = bare.let_in("Member", &[powers::READ]);
    done(bare.set_face(&member, Some(Face::Number(12))));
    assert_eq!(bare.faces(&member), [(member.person, FaceSeen::Number(12))]);
    bare.reject_picture(&member, id("uninstalled-pack-file"));
}

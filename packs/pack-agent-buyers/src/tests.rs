//! The declaration's own checks: it validates, its pin is stable, and each skill sits where `skills` looks.

use crate::{PACK, SKILLS, declaration};

#[test]
fn the_declaration_validates_with_no_body_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name, d.body), (PACK, core_pack_api::BodyForm::None));
}

#[test]
fn each_skill_sits_at_its_name_and_names_itself() {
    for (name, bytes) in SKILLS {
        assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'), "{name}");
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        assert!(text.starts_with(&format!("---\nname: {name}\n")), "{name}: the field name is the folder's name");
        assert!(declaration().files.iter().any(|f| f.path == format!("skills/{name}/SKILL.md")), "{name} is declared");
    }
}

/// The files are public: no link, address or path of a machine stands in them.
#[test]
fn no_file_of_the_pack_holds_a_link_an_address_or_a_path() {
    for file in declaration().files {
        let bytes = crate::SKILLS.iter().find(|(n, _)| file.path == format!("skills/{n}/SKILL.md")).map_or(crate::PACK_TEXT, |(_, b)| *b);
        assert_eq!(core_pack_api::ContentHash::of(bytes), file.hash, "{}: the bytes checked are the bytes declared", file.path);
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        for sign in ["://", "www.", "@", "/home/", "/Users/"] {
            assert!(!text.contains(sign), "{} holds {sign:?}", file.path);
        }
    }
}

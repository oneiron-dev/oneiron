//! The declaration's own checks: it validates, each skill sits where the pack `skills` looks, and no file holds a
//! link or an address.

use crate::{PACK, SKILLS, declaration};

#[test]
fn the_declaration_validates_with_no_body() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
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

/// The files are public: no link and no mail address stands in them.
#[test]
fn no_file_of_the_pack_holds_a_link_or_an_address() {
    for file in declaration().files {
        let bytes = crate::SKILLS.iter().find(|(n, _)| file.path == format!("skills/{n}/SKILL.md")).map_or(crate::PACK_TEXT, |(_, b)| *b);
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        for sign in ["://", "www.", "@"] {
            assert!(!text.contains(sign), "{} holds {sign:?}", file.path);
        }
    }
}

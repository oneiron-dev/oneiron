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

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 85d5a9758547f61c92ede123911e7d2f8e128c17550d91e9616445ae0762f734");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

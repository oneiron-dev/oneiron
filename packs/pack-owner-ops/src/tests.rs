//! The pack's files on a bench: they are public, in the owner's voice, and each skill file has a skill file's form.

use crate::{PACK_FILE, skills};

/// Every file is our own words: no link and no address, so no source is credited and no one is named by one.
#[test]
fn no_file_of_the_pack_holds_a_link_or_an_address() {
    let files = std::iter::once((PACK_FILE.0, PACK_FILE.1)).chain(skills::ALL.iter().map(|(_, path, bytes)| (*path, *bytes)));
    for (path, bytes) in files {
        let text = std::str::from_utf8(bytes).expect("UTF-8").to_lowercase();
        for sign in ["http:", "https:", "www.", "@"] {
            assert!(!text.contains(sign), "{path} holds {sign:?}");
        }
    }
}

/// The form of a skill file, checked by this pack's own reading of it (the pack `skills` is the judge, once it is in
/// the workspace): `---`, a `name` that is the folder's and is lower-case letters, digits, `-` and `_`, a
/// description on one line, `---`, then words.
#[test]
fn each_skill_file_opens_with_its_folders_name_and_a_one_line_description_and_has_words() {
    for (name, path, bytes) in skills::ALL {
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        let mut lines = text.lines();
        assert_eq!((lines.next(), path), (Some("---"), format!("skills/{name}/SKILL.md").as_str()), "{path}");
        assert_eq!(lines.next(), Some(format!("name: {name}").as_str()), "{path}: its name is its folder's");
        assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b)), "{path}: the name's letters");
        let description = lines.next().and_then(|line| line.strip_prefix("description: ")).unwrap_or_default();
        assert!(!description.trim().is_empty(), "{path}: a description on one line");
        assert_eq!(lines.next(), Some("---"), "{path}: the fields end after the description");
        assert!(lines.any(|line| !line.trim().is_empty()), "{path}: words follow the fields");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 2a21e5a28d4efc3a5cfadc1e215317fe4a363cf6d86c2c1e1ae435c9c4625a48");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

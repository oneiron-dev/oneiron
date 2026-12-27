//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.15.0 091612d6b7b6c2a690291ece12192640a3c7b261de110d1745a146ee0518f3a4",
    );
}

/// `program.file_read`'s selector check: a plain alias and a path of plain components, and a commit either
/// absent or forty hex digits.
#[test]
fn a_file_read_selector_is_plain_components_and_maybe_forty_hex_digits() {
    use crate::files::FileRead;

    let read = |alias: &str, path: &str, commit: Option<String>| FileRead {
        alias: alias.to_string(),
        path: path.to_string(),
        commit,
    };
    let forty = |ch: char| ch.to_string().repeat(40);
    for valid in [
        read("repo", "src/main.rs", None),
        read("repo", "a", Some(forty('0'))),
        read("repo-1", "a/b-c_d.txt", Some("AbC9".repeat(10))),
    ] {
        assert!(valid.valid(), "{} {}", valid.alias, valid.path);
    }
    let invalid = [
        read("", "a", None),
        read("  ", "a", None),
        read(".", "a", None),
        read("..", "a", None),
        read("a/b", "a", None),
        read("a\\b", "a", None),
        read("a\u{7}b", "a", None),
        read("repo", "", None),
        read("repo", "/a", None),
        read("repo", "a/", None),
        read("repo", "a//b", None),
        read("repo", "./a", None),
        read("repo", "a/../b", None),
        read("repo", "a\\b", None),
        read("repo", "a\u{1}b", None),
        read("repo", "a", Some(String::new())),
        read("repo", "a", Some("0".repeat(39))),
        read("repo", "a", Some("0".repeat(41))),
        read("repo", "a", Some(forty('g'))),
        read("repo", "a", Some(format!("{}-", "0".repeat(39)))),
    ];
    for invalid in invalid {
        assert!(!invalid.valid(), "{} {}", invalid.alias, invalid.path);
    }
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

//! The reader of Rust files: a header above a `proptest!` block or a `mod name;` line, braces inside literals and
//! comments, a function on one line, and a file whose count cannot close (the second reading's HIGH line and its
//! first MED line), and Kani's verdict line of a `should_panic` harness (a LOW line).

use super::{all, id, pins, request};
use crate::adapters;
use crate::body::{ListRead, judge_request};
use crate::forms::StatementList;
use crate::tokens;
use proptest::prelude::*;

fn list_of(files: &[(&str, &str)]) -> StatementList {
    let files: Vec<(String, String)> = files.iter().map(|(p, t)| ((*p).to_owned(), (*t).to_owned())).collect();
    adapters::list(&files, &pins())
}

/// What the filler's judge holds for a person when green's list is `green` and the candidate's `candidate`.
fn judged(green: &StatementList, candidate: &StatementList) -> Vec<String> {
    judge_request(&request(Some(id(9))), all(), |tree, _| ListRead::Read(if tree == id(9) { green.clone() } else { candidate.clone() })).person_sees
}

fn text_changed() -> Vec<String> {
    vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()]
}

const GRANDCHILD: &str = "#[test]\nfn rejects_a_long_frame() {\n    assert!(decode(&[0; 99]).is_err());\n}\n";

/// A `#[path]` edge resolves as rustc reads it: dot steps (`./wire.rs`, `../tests/wire.rs`) meet the tree's key, and
/// a `path` under `cfg_attr` names its file as well as the module's own; deleting any of these `mod` lines changes
/// the named file's digests and is held. A spelling this reader does not resolve (an escape in the string, a macro,
/// a path from the root, a `mod name;` inside an inline module whose `#[path]` moves its folder) leaves the naming
/// file NOT READ, held always: never an equal list.
#[test]
fn a_path_with_dot_steps_or_under_cfg_attr_is_followed_and_one_unresolved_is_not_read() {
    let tree = |lib: &str| list_of(&[("src/lib.rs", lib), ("src/wire.rs", GRANDCHILD), ("tests/wire.rs", GRANDCHILD)]);
    for line in ["#[path = \"./wire.rs\"]\nmod frame;\n", "#[path = \"../tests/wire.rs\"]\nmod frame;\n", "#[cfg_attr(feature = \"wire\", path = \"wire.rs\")]\nmod frame;\n"] {
        let green = tree(line);
        assert!(green.unread_files.is_empty(), "{line:?}");
        assert_eq!(judged(&green, &tree("")), text_changed(), "{line:?} deleted");
    }
    for line in ["#[path = \"w\\x69re.rs\"]\nmod frame;\n", "#[path = concat!(\"wire\", \".rs\")]\nmod frame;\n", "#[path = \"/wire.rs\"]\nmod frame;\n", "#[path = \"tests\"]\nmod moved {\n    mod wire;\n}\n"] {
        let list = tree(line);
        assert_eq!(list.unread_files, ["src/lib.rs"], "{line:?}");
        assert_eq!(judged(&list, &list), vec![tokens::FILE_NOT_READ.to_owned()], "{line:?}: never equal");
    }
}

/// A file brought in by a literal `include!` is an edge as a `mod` line is: the line's text stands above every
/// statement of the included file (its path read from the including file's folder), so deleting the `include!`
/// changes their digests and is held. An `include!` whose argument is no plain literal leaves the including file
/// NOT READ, held always; `include_str!` is no edge.
#[test]
fn an_include_line_deleted_is_held_and_one_unresolved_is_not_read() {
    let tree = |lib: &str| list_of(&[("src/lib.rs", lib), ("src/gen/wire.rs", GRANDCHILD)]);
    for line in ["include!(\"gen/wire.rs\");\n", "mod tests {\n    include!(\"./gen/wire.rs\");\n}\n"] {
        let green = tree(line);
        assert!(green.unread_files.is_empty(), "{line:?}");
        assert_eq!(judged(&green, &tree("")), text_changed(), "{line:?} deleted");
    }
    let unresolved = tree("include!(concat!(env!(\"OUT_DIR\"), \"/wire.rs\"));\n");
    assert_eq!(unresolved.unread_files, ["src/lib.rs"]);
    assert_eq!(judged(&unresolved, &unresolved), vec![tokens::FILE_NOT_READ.to_owned()]);
    let text = tree("const WIRE: &str = include_str!(\"gen/wire.rs\");\n");
    assert!(text.unread_files.is_empty() && judged(&text, &tree("")).is_empty(), "include_str! is no edge");
}

/// A property whose signature runs over several lines, with a brace inside a parameter on a line of its own: the
/// statement runs to the body's closing brace, so a change at the body's end changes its digest (a LOW line).
/// A C raw string (`cr"a\"`, `cr#"{"#`) ends at its own quote: the file reads (a LOW line).
#[test]
fn a_brace_inside_a_multi_line_signature_and_a_c_raw_string_do_not_end_a_statement() {
    let property = |last: &str| format!("proptest! {{\n    #[test]\n    fn bounded(\n        x in {{ 0..3u8 }},\n    ) {{\n        prop_assert!(x < 3);\n        {last}\n    }}\n}}\n");
    let green = list_of(&[("tests/p.rs", &property("check(x);"))]);
    assert_eq!(green.entries.len(), 1);
    assert_eq!(judged(&green, &list_of(&[("tests/p.rs", &property("let _ = x;"))])), text_changed());
    let c_raw = "const A: &CStr = cr\"a\\\";\nconst B: &CStr = cr#\"{\"#;\n#[test]\nfn reads() {}\n";
    let list = list_of(&[("tests/c.rs", c_raw)]);
    assert!(list.unread_files.is_empty(), "{c_raw}");
    assert_eq!(list.entries.len(), 1);
}

/// Lines a test's body may hold: braces inside strings, raw strings, chars and comments, and balanced code.
fn body_line() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "let a = \"}\";",
        "let a = \"{\";",
        "let a = \"\\\"}\";",
        "let a = r#\"}\"#;",
        "let a = r##\"{ \"# }\"##;",
        "let a = '}';",
        "let a = '{';",
        "let a = '\\'';",
        "let a = b'}';",
        "let a = '\\u{7d}';",
        "// }",
        "// {",
        "/* } */",
        "/* /* { */ } */",
        "{ let b = 2; }",
        "let f = |x: &'static str| x;",
        "",
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// For any text put inside a test's body, a change of an assertion after it changes the test's digest, and the
    /// test after it is still its own statement.
    #[test]
    fn a_change_after_any_body_text_changes_the_digest(lines in prop::collection::vec(body_line(), 0..12)) {
        let file = |n: u8| format!("#[test]\nfn holds() {{\n    {}\n    assert_eq!(v, {n});\n}}\n#[test]\nfn next() {{\n    assert!(w);\n}}\n", lines.join("\n    "));
        let (green, candidate) = (list_of(&[("tests/t.rs", &file(1))]), list_of(&[("tests/t.rs", &file(2))]));
        prop_assert!(green.unread_files.is_empty());
        prop_assert_eq!(green.entries.len(), 2);
        prop_assert_ne!(green.entries[0].statement.text_digest, candidate.entries[0].statement.text_digest);
        prop_assert_eq!(green.entries[1].statement.text_digest, candidate.entries[1].statement.text_digest);
    }
}

/// A lock file or a toolchain file is a build input as a `Cargo.toml` is (the fourth reading's MED line on
/// `adapters/mod.rs`): a `Cargo.lock` that moves a library's version under an unchanged manifest, or a
/// `rust-toolchain.toml` that moves the compiler, is held with `cargo_file_changed` while the lists are equal.
#[test]
fn a_lock_file_or_a_toolchain_file_that_differs_from_greens_is_held() {
    let tree = |extra: (&str, &str)| list_of(&[("Cargo.toml", "[package]\nname = \"wire\"\n"), ("tests/t.rs", "#[test]\nfn decodes() {}\n"), extra]);
    for (file, before, after) in [("Cargo.lock", "[[package]]\nname = \"proptest\"\nversion = \"1.4.0\"\n", "[[package]]\nname = \"proptest\"\nversion = \"1.5.0\"\n"), ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.80\"\n", "[toolchain]\nchannel = \"1.81\"\n")] {
        let (green, candidate) = (tree((file, before)), tree((file, after)));
        assert_eq!(candidate.entries, green.entries);
        assert_eq!(judged(&green, &candidate), vec![tokens::CARGO_FILE_CHANGED.to_owned()], "{file}");
    }
}

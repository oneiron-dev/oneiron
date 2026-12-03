//! The reader of Rust files: a header above a `proptest!` block or a `mod name;` line, braces inside literals and
//! comments, a function on one line, and a file whose count cannot close (the second reading's HIGH line and its
//! first MED line), and Kani's verdict line of a `should_panic` harness (a LOW line).

use super::{all, id, pins, request};
use crate::adapters;
use crate::body::{ListRead, judge_request};
use crate::direction::{Difference, differences};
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

const BLOCK: &str = "proptest! {\n    #[test]\n    fn parse_never_panics(b in any::<Vec<u8>>()) {\n        let _ = parse(&b);\n    }\n    #[test]\n    fn encode_round_trips(b in any::<Vec<u8>>()) {\n        assert_eq!(decode(&encode(&b)), b);\n    }\n}\n";

/// An attribute above a `proptest! {` block stands above every property in it: `#[cfg(any())]` there compiles
/// each of them out, so each one's digest changes and the judge holds the candidate for a person.
#[test]
fn an_attribute_above_a_proptest_block_changes_each_propertys_digest_and_is_held() {
    let green = list_of(&[("tests/props.rs", BLOCK)]);
    assert_eq!(green.entries.len(), 2);
    for above in ["#[cfg(any())]\n", "#[cfg(feature = \"never\")]\n", "#[ignore]\n"] {
        let candidate = list_of(&[("tests/props.rs", &format!("{above}{BLOCK}"))]);
        assert_eq!(candidate.entries.len(), 2, "{above}");
        let found = differences(&green, &candidate);
        assert_eq!(found.iter().filter(|f| f.difference == Difference::TextChanged).count(), 2, "{above}: each property");
        assert_eq!(judged(&green, &candidate), text_changed(), "{above}");
    }
}

const CHILD: &str = "#[test]\nfn decodes_one_frame() {\n    assert_eq!(decode(b\"\\x01\"), 1);\n}\nmod inner;\n";
const GRANDCHILD: &str = "#[test]\nfn rejects_a_long_frame() {\n    assert!(decode(&[0; 99]).is_err());\n}\n";

/// The header of `mod name;` (its attributes, the `cfg` of the modules around it) stands above every statement of
/// the file it names, and of the files that file names in turn.
#[test]
fn an_attribute_above_a_mod_line_changes_the_digests_of_the_named_files_statements() {
    let tree = |lib: &str| list_of(&[("src/lib.rs", lib), ("src/frame.rs", CHILD), ("src/frame/inner.rs", GRANDCHILD)]);
    let green = tree("mod frame;\n");
    assert_eq!(green.entries.len(), 2);
    assert!(green.unread_files.is_empty());
    for lib in ["#[cfg(any())]\nmod frame;\n", "#[cfg(feature = \"never\")]\npub mod frame;\n", "#[cfg(any())]\nmod outer {\n    mod frame;\n}\n"] {
        let candidate = tree(lib);
        let changed = differences(&green, &candidate).into_iter().filter(|f| f.difference == Difference::TextChanged).count();
        if lib.contains("outer") {
            // `src/outer/frame.rs` is not in this tree: no line names `src/frame.rs` any more, so its statement and
            // the one below it are no longer reached, and their digests change.
            assert_eq!(changed, 2, "{lib}");
            let moved = list_of(&[("src/lib.rs", lib), ("src/outer/frame.rs", CHILD)]);
            let before = list_of(&[("src/lib.rs", "mod outer {\n    mod frame;\n}\n"), ("src/outer/frame.rs", CHILD)]);
            assert_eq!(judged(&before, &moved), text_changed(), "the cfg of the inline module around the line");
        } else {
            assert_eq!(changed, 2, "{lib}: the named file's statement and the one its own `mod inner;` names");
            assert_eq!(judged(&green, &candidate), text_changed(), "{lib}");
        }
    }
}

/// A `mod name;` line with NO header is part of what the named file's statements hang on (the third reading's HIGH
/// line): deleting it, at the crate's root or one level down, changes their digests and a person is asked; moving
/// it within its file asks nobody.
#[test]
fn deleting_a_mod_line_without_a_header_is_held_and_moving_it_is_not() {
    let tree = |lib: &str, frame: &str| list_of(&[("src/lib.rs", lib), ("src/frame.rs", frame), ("src/frame/inner.rs", GRANDCHILD)]);
    let green = tree("pub fn start() {}\nmod frame;\n", CHILD);
    assert_eq!(green.entries.len(), 2);
    let deleted = tree("pub fn start() {}\n", CHILD);
    assert_eq!(differences(&green, &deleted).iter().filter(|f| f.difference == Difference::TextChanged).count(), 2);
    assert_eq!(judged(&green, &deleted), text_changed(), "the root's line deleted");
    let child_without = CHILD.replace("mod inner;\n", "");
    let second = tree("pub fn start() {}\nmod frame;\n", &child_without);
    let found = differences(&green, &second);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].file.as_str(), &found[0].difference), ("src/frame/inner.rs", &Difference::TextChanged));
    assert_eq!(judged(&green, &second), text_changed(), "two levels: the line inside the named file deleted");
    assert!(judged(&green, &tree("mod frame;\npub fn start() {}\n", CHILD)).is_empty(), "the root's line moved");
    assert!(judged(&green, &tree("pub fn start() {}\nmod frame;\n", &format!("mod inner;\n{child_without}"))).is_empty(), "moved one level down");
}

/// The twins of a deleted `mod` line: a `#[path]` line deleted, a `mod name { .. }` block turned into a `mod name;`
/// line (its own statements are removed), and a `mod name;` line turned into an empty block that leaves the file
/// in the tree, no longer reached.
#[test]
fn a_path_mod_line_deleted_and_a_block_swapped_for_a_line_are_held() {
    let tree = |lib: &str| list_of(&[("src/lib.rs", lib), ("src/wire.rs", GRANDCHILD)]);
    let green = tree("#[path = \"wire.rs\"]\nmod frame;\n");
    assert_eq!(green.entries.len(), 1);
    assert_eq!(judged(&green, &tree("")), text_changed(), "the `#[path]` line deleted");
    let block = "mod wire {\n    #[test]\n    fn short_frame() {}\n}\n";
    let removed_and_changed = vec![tokens::STATEMENT_REMOVED.to_owned(), tokens::STATEMENT_TEXT_CHANGED.to_owned()];
    assert_eq!(judged(&tree(block), &tree("mod wire;\n")), removed_and_changed, "a block turned into a line");
    assert_eq!(judged(&tree("mod wire;\n"), &tree("mod wire {}\n")), text_changed(), "a line turned into an empty block");
}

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

/// A Cargo file that differs from green's is held with `cargo_file_changed` whatever the Setting lists (the third
/// reading's first MED line): four ways a `Cargo.toml` turns tests off, and a `.cargo/config.toml` that thins every
/// property, each with lists that are otherwise equal. Byte-for-byte equal Cargo files hold nothing, and a first
/// adoption holds nothing for them.
#[test]
fn a_cargo_file_that_differs_from_greens_is_held_whatever_the_setting() {
    const MANIFEST: &str = "[package]\nname = \"wire\"\n";
    let tree = |manifest: &str, config: Option<&str>| {
        let mut files = vec![("Cargo.toml", manifest), ("tests/t.rs", "#[test]\nfn decodes() {}\n")];
        files.extend(config.map(|c| (".cargo/config.toml", c)));
        list_of(&files)
    };
    let green = tree(MANIFEST, None);
    let held = vec![tokens::CARGO_FILE_CHANGED.to_owned()];
    let manifests = ["\n[lib]\ntest = false\n", "autotests = false\n", "\n[[test]]\nname = \"t\"\ntest = false\n", "\n[[test]]\nname = \"t\"\nrequired-features = [\"never\"]\n"];
    let candidates = manifests.map(|m| tree(&format!("{MANIFEST}{m}"), None)).into_iter().chain([tree(MANIFEST, Some("[env]\nPROPTEST_CASES = \"1\"\n"))]);
    for candidate in candidates {
        assert_eq!(candidate.entries, green.entries);
        assert_eq!(judged(&green, &candidate), held);
        let narrowed = judge_request(&request(Some(id(9))), Vec::new(), |tree, _| ListRead::Read(if tree == id(9) { green.clone() } else { candidate.clone() }));
        assert_eq!(narrowed.person_sees, held, "whatever the Setting lists");
    }
    assert!(judged(&green, &tree(MANIFEST, None)).is_empty(), "the same bytes");
    let adopted = judge_request(&request(None), all(), |_, _| ListRead::Read(tree(MANIFEST, Some("[env]\n"))));
    assert!(adopted.person_sees.is_empty(), "a first adoption");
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

/// Braces inside strings (raw ones with hashes too), char literals, line comments and nested block comments are not
/// counted: the statement ends at its own closing brace, so an assertion after them is inside its digest.
#[test]
fn braces_inside_literals_and_comments_do_not_end_a_statement() {
    let body = |n: u8| {
        format!(
            "#[test]\nfn closes_late() {{\n    let a = \"}}\";\n    let b = '}}';\n    let c = '{{';\n    // }}\n    /* /* }} */ }} */\n    let d = r##\"}} \"# }}\"##;\n    let e = b'}}';\n    let f = '\\'';\n    assert_eq!(a.len(), {n});\n}}\n#[test]\nfn after() {{\n    assert!(true);\n}}\n"
        )
    };
    let (green, candidate) = (list_of(&[("tests/t.rs", &body(1))]), list_of(&[("tests/t.rs", &body(2))]));
    let names: Vec<&str> = green.entries.iter().map(|e| e.statement.symbol.as_str()).collect();
    assert_eq!(names, ["closes_late", "after"]);
    assert!(green.unread_files.is_empty());
    assert_eq!(judged(&green, &candidate), text_changed());
}

/// A function on one line is a statement, and it does not swallow the next one; the last statement of a file is
/// never dropped.
#[test]
fn a_function_on_one_line_is_a_statement_and_the_last_one_stands() {
    let text = "#[test]\nfn empty() {}\n#[test] fn inline() { assert!(ok()); }\n#[test]\nfn last() {\n    assert!(true);\n}";
    let list = list_of(&[("tests/t.rs", text)]);
    let names: Vec<&str> = list.entries.iter().map(|e| e.statement.symbol.as_str()).collect();
    assert_eq!(names, ["empty", "inline", "last"]);
    let changed = list_of(&[("tests/t.rs", &text.replace("assert!(ok())", "assert!(true)"))]);
    assert_eq!(judged(&list, &changed), text_changed());
}

/// A file whose count cannot close (it ends inside a statement, a string or a comment) is NOT READ: no statements,
/// the list names the file, and the judge holds it for a person even against the very same list and whatever the
/// Setting lists: never "equal lists".
#[test]
fn a_file_whose_count_cannot_close_is_not_read_and_is_held() {
    let open_ends = [
        "#[test]\nfn never_closes() {\n    assert!(true);\n",
        "#[test]\nfn t() {\n    let s = \"never ends;\n}\n",
        "#[test]\nfn t() {\n    assert!(true);\n}\n/* never ends\n",
        "#[test]\nfn t() {\n    let s = r#\"never \"ends;\n}\n",
        "}\n#[test]\nfn t() {\n}\n",
    ];
    let fine = list_of(&[("tests/t.rs", "#[test]\nfn t() {\n    assert!(true);\n}\n")]);
    for text in open_ends {
        let list = list_of(&[("tests/t.rs", text), ("tests/u.rs", "#[test]\nfn u() {}\n")]);
        assert_eq!(list.unread_files, ["tests/t.rs"], "{text:?}");
        assert_eq!(list.entries.iter().map(|e| e.statement.symbol.as_str()).collect::<Vec<_>>(), ["u"], "{text:?}: the other file reads");
        assert_eq!(judged(&list, &list), vec![tokens::FILE_NOT_READ.to_owned()], "{text:?}: never equal");
        let narrowed = judge_request(&request(Some(id(9))), Vec::new(), |_, _| ListRead::Read(list.clone()));
        assert_eq!(narrowed.person_sees, vec![tokens::FILE_NOT_READ.to_owned()], "held whatever the Setting lists");
        assert!(judged(&fine, &list).ends_with(&[tokens::FILE_NOT_READ.to_owned()]), "last in its list");
    }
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

/// A `#[kani::should_panic]` harness prints its verdict line with a parenthesis: a failure is `violated`, the
/// expected panic is `holds`, and a success with a suffix nobody knows is no verdict, never `holds`.
#[test]
fn kanis_verdict_line_with_a_parenthesis_is_read_by_its_start() {
    use crate::forms::Verdict;
    let run = "Checking harness a::expects_a_panic...\nVERIFICATION:- FAILED (encountered no panics, but at least one was expected)\nChecking harness a::panics...\nVERIFICATION:- SUCCESSFUL (encountered one or more panics as expected)\nChecking harness a::unknown...\nVERIFICATION:- SUCCESSFUL (a suffix nobody knows)\n";
    let verdicts: Vec<Verdict> = adapters::kani::read(run).into_iter().map(|r| r.verdict).collect();
    assert_eq!(verdicts, [Verdict::Violated, Verdict::Holds, Verdict::NoVerdict]);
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

/// A file an adapter would read that is over the size ceiling, or past the count ceiling, is NOT READ and named in
/// the list (the fourth reading's MED line on `adapters/mod.rs`, line 79): an extra test file past the ceiling on
/// both sides no longer drops out of both lists unseen; the judge holds it as a file it could not read.
#[test]
fn a_file_over_a_ceiling_is_not_read_and_named_never_dropped() {
    let files = |names: &[(&str, &str)]| names.iter().map(|(p, t)| ((*p).to_owned(), (*t).to_owned())).collect::<Vec<_>>();
    let tree = files(&[("tests/a.rs", "#[test]\nfn one() {}\n"), ("tests/b.rs", "#[test]\nfn two() {}\n"), ("README.md", "no statement")]);
    let counted = adapters::list_within(&tree, &pins(), 1, 1 << 20);
    assert_eq!((counted.entries.len(), counted.unread_files.clone()), (1, vec!["tests/b.rs".to_owned()]), "past the count: named");
    let sized = adapters::list_within(&tree, &pins(), 8, 16);
    assert_eq!(sized.unread_files, ["tests/a.rs", "tests/b.rs"], "over the size: named; a file no adapter reads is not");
    assert_eq!(judged(&sized, &sized), vec![tokens::FILE_NOT_READ.to_owned()], "never equal over a file nobody read");
}

/// What a file is handed by the lines that name it is one digest, not the texts of every ancestor (the fourth
/// reading's MED line on `adapters/mod.rs`, line 105): a file named twice by `#[path]` at each of 24 levels is
/// handed 64 hex digits, where the texts doubled at each level before; a header changed at the top still changes
/// the digest of the statement at the bottom.
#[test]
fn a_file_named_twice_at_every_level_is_handed_one_digest_and_a_header_above_still_counts() {
    const LEVELS: usize = 24;
    let level = |i: usize, cfg: &str| {
        let text = if i == LEVELS { "#[test]\nfn deepest() {}\n".to_owned() } else { format!("{cfg}#[path = \"f{n}.rs\"]\nmod a;\n#[path = \"f{n}.rs\"]\nmod b;\n", n = i + 1) };
        (format!("src/f{i}.rs"), text)
    };
    let tree = |cfg: &str| (0..=LEVELS).map(|i| level(i, if i == 0 { cfg } else { "" })).collect::<Vec<_>>();
    let mut handed = std::collections::BTreeMap::new();
    for _ in 0..=LEVELS {
        let reads: Vec<_> = tree("").iter().map(|(p, t)| adapters::rust_items::list(p, t, handed.get(p).map_or("", |s: &String| s.as_str()))).collect();
        handed = adapters::hand_down(reads.iter());
    }
    assert!(handed.values().all(|text| text.len() <= 80), "one digest each: {:?}", handed.values().map(String::len).max());
    let (plain, under_cfg) = (list_of(&tree("").iter().map(|(p, t)| (p.as_str(), t.as_str())).collect::<Vec<_>>()), list_of(&tree("#[cfg(feature = \"slow\")]\n").iter().map(|(p, t)| (p.as_str(), t.as_str())).collect::<Vec<_>>()));
    assert_eq!(plain.entries.len(), 1, "{:?}", plain.unread_files);
    assert_ne!(plain.entries[0].statement.text_digest, under_cfg.entries[0].statement.text_digest, "a header 24 levels up still counts");
}

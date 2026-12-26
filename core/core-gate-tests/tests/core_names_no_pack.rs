//! A file under `core/` spells no pack's name in a text. The order check (`tools/check_order.py`) reads the names of
//! crates, so it sees no pack that a rule of the core names by a text (`pack == "talk"`).
//!
//! What still stands is in `core_names_no_pack.tsv` beside this file, each text with its reason, and that list only
//! shrinks: a text that is not in it fails here, and so does a line whose text is gone from its file.
//!
//! A pack's name is what its crate says of itself, `const PACK: Name = Name::new("..")` anywhere under `packs/*/src`.
//! A crate that makes its names otherwise (the wire packs of pack-model-wire) is not seen, nor is a name put together
//! out of parts.

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The list: the file, the text and the reason, a tab between them.
const LIST: &str = include_str!("core_names_no_pack.tsv");
/// In place of a text: every such text of the file.
const ANY: &str = "*";
const SAID: &str = "const PACK: Name = Name::new(\"";
/// The feature that opens the Gate to core-gate-tests. No shipped build has it on (tools/lint_boundaries.py, rule j).
const OPENED: &str = "opened_for_its_tests";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The Rust files under `dir`, but for the folders of tests.
fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a folder of the workspace reads") {
        let path = entry.expect("an entry of a folder reads").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "tests") {
                rust_files(&path, found);
            }
        } else if path.extension().is_some_and(|end| end == "rs") {
            found.push(path);
        }
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|why| panic!("{}: {why}", path.display()))
}

/// Names declared under `packs/*/src` before the Wave 0 split. Keep the whole set so moving
/// packs to the hub cannot remove a name from the guard. The live walk adds new names.
const WAVE_0_PACK_NAMES: &[&str] = &[
    "ads",
    "affect",
    "agent-buyers",
    "agentdef",
    "agentvoice",
    "app",
    "artifacts",
    "asr",
    "attribution",
    "board",
    "booking",
    "browser",
    "budget",
    "buildcache",
    "calendar",
    "care",
    "channels",
    "clipboard",
    "coach",
    "code",
    "codemode",
    "commitments",
    "compliance",
    "consolidate",
    "correction",
    "critic",
    "crm",
    "delivery",
    "discovery",
    "dispatch",
    "documents",
    "dreamer",
    "egress",
    "esign",
    "experiment",
    "extract",
    "fed",
    "feedback",
    "fold",
    "git",
    "google",
    "gpu",
    "heal",
    "health",
    "hubs",
    "identity",
    "import",
    "judge",
    "keepsake",
    "lane",
    "lens",
    "lensadopt",
    "library",
    "linear",
    "linkedin",
    "linux-scope",
    "local",
    "loop",
    "mail",
    "meetings",
    "model",
    "nativemail",
    "notes",
    "offer",
    "owner-ops",
    "persona",
    "phone",
    "plan",
    "program",
    "queue",
    "recall",
    "release",
    "rented.gce",
    "rented.nebius",
    "rented.runpod",
    "resolve",
    "room",
    "sandbox",
    "savedquery",
    "seal",
    "search-visibility",
    "seatattach",
    "seatendpoint",
    "share",
    "skills",
    "slate",
    "speaker",
    "standq",
    "storage",
    "summary",
    "tag",
    "talk",
    "tasks",
    "tasktype",
    "themes",
    "timers",
    "tools",
    "train",
    "trust",
    "verification",
    "views",
    "voice",
    "volume",
    "web",
    "workspace",
];

fn packs() -> BTreeSet<String> {
    let mut files = Vec::new();
    rust_files(&root().join("packs"), &mut files);
    let mut names = BTreeSet::new();
    names.extend(WAVE_0_PACK_NAMES.iter().copied().map(str::to_owned));
    for path in files {
        let code = read(&path);
        let after = code.split(SAID).skip(1);
        names.extend(after.filter_map(|rest| rest.split('"').next().map(str::to_string)));
    }
    names
}

/// True for an attribute that keeps its item out of a shipped build, and for a condition of its `cfg` that holds in
/// tests alone. One this does not know (`unix`, a `not(..)`, another feature) may hold in a shipped build too.
fn is_of_tests(attribute: &TokenStream) -> bool {
    let tokens: Vec<TokenTree> = attribute.clone().into_iter().collect();
    match &tokens[..] {
        [TokenTree::Ident(name)] => name == "test",
        [
            TokenTree::Ident(name),
            TokenTree::Punct(_),
            TokenTree::Literal(value),
        ] => name == "feature" && between_quotes(&value.to_string()) == Some(OPENED),
        [TokenTree::Ident(name), TokenTree::Group(group)] => {
            let inner: Vec<TokenTree> = group.stream().into_iter().collect();
            let mut conditions = inner
                .split(|token| matches!(token, TokenTree::Punct(mark) if mark.as_char() == ','))
                .filter(|condition| !condition.is_empty())
                .map(|condition| is_of_tests(&condition.iter().cloned().collect()));
            match name.to_string().as_str() {
                "cfg" | "all" => conditions.any(|of_tests| of_tests),
                "any" => conditions.all(|of_tests| of_tests),
                _ => false,
            }
        }
        _ => false,
    }
}

/// What a text or a byte text holds between its quotes. Escapes stay as they are written: no pack's name holds one.
fn between_quotes(literal: &str) -> Option<&str> {
    let (first, last) = (literal.find('"')?, literal.rfind('"')?);
    (first < last).then(|| &literal[first + 1..last])
}

/// A token as a word: a group is its brackets, a literal a quote.
fn word(token: &TokenTree) -> String {
    match token {
        TokenTree::Group(group) => match group.delimiter() {
            Delimiter::Brace => "{}".to_string(),
            Delimiter::Bracket => "[]".to_string(),
            _ => "()".to_string(),
        },
        TokenTree::Literal(_) => "\"".to_string(),
        name_or_mark => name_or_mark.to_string(),
    }
}

/// How many of `words` their first piece takes: an item, a statement, a field, a variant, a parameter or an arm, with
/// its attributes. An item ends with its body or a `;`, whatever `,` stands in its generics. A `const` or a `let` ends
/// only with a `;`, as its value may hold a block. The rest ends as [`member`] says.
fn length(words: &[&str]) -> usize {
    let past = |ends: &[&str]| {
        let end = words.iter().position(|word| ends.contains(word));
        end.map_or(words.len(), |at| at + 1)
    };
    match words {
        ["#", "!", "[]", ..] => 3,
        ["#", "[]", rest @ ..] | ["pub", "()", rest @ ..] | ["extern", "\"", rest @ ..] => {
            2 + length(rest)
        }
        ["'", _, ":", rest @ ..] => 3 + length(rest),
        ["let" | "static" | "type" | "use", ..]
        | ["const", _, ":", ..]
        | ["extern", "crate", ..] => past(&[";"]),
        ["pub" | "const" | "async" | "unsafe" | "extern", rest @ ..] => 1 + length(rest),
        // No function: the type `fn(A, B)`.
        ["fn", "()", ..] => member(words),
        [
            "fn" | "struct" | "enum" | "trait" | "impl" | "mod" | "macro_rules",
            ..,
        ] => past(&[";", "{}"]),
        _ => member(words),
    }
}

/// [`length`] of a piece that is no item. It ends with its `,` or its `;`, or with braces that nothing goes on behind:
/// a block, an `if` with its `else`, the body of an arm, a macro. Where this cannot tell (the `,` of a type's
/// `Map<A, B>`), a piece ends too soon and not too late, so that no text behind it is missed.
fn member(words: &[&str]) -> usize {
    let block = matches!(
        words,
        ["{}" | "if" | "match" | "for" | "while" | "loop", ..]
    );
    // In `x::<A, B>()` and `|a, b| ..` a `,` ends nothing. Behind a value a `<` compares and a `|` joins.
    let (mut angles, mut bars) = (0, false);
    for (at, word) in words.iter().enumerate() {
        let before = if at == 0 { "" } else { words[at - 1] };
        let next = &words[at + 1..];
        let opens = matches!(before, "" | ":" | "=" | "&" | "mut" | "move" | "return");
        let goes_on = match next {
            [".", ".", ..] => false,
            ["else" | "in" | "=" | "?" | ".", ..] => true,
            // Behind a pattern or a value in braces. Behind a block they begin the next piece.
            ["if" | "|" | ":", ..] => !block && before != "!",
            _ => false,
        };
        match *word {
            ">" if before == "=" => return at + 1 + length(next),
            "<" if opens || angles > 0 => angles += 1,
            ">" if angles > 0 && before != "-" => angles -= 1,
            "|" if opens || bars => bars = !bars,
            "," | "{}" | "#" if angles > 0 || bars => {}
            "," | ";" => return at + 1,
            "#" if at > 0 => return at,
            "{}" if !goes_on => return at + 1,
            _ => {}
        }
    }
    words.len()
}

/// The texts of `code`, those inside its macros too, and the modules it names for tests alone (`#[cfg(test)] mod x;`),
/// whose files are read apart. A comment holds none, and a piece for tests alone is passed over.
fn texts(code: TokenStream, found: &mut Vec<String>, of_tests: &mut Vec<String>) {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    let words: Vec<String> = tokens.iter().map(word).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let inside = |at: usize| match &tokens[at] {
        TokenTree::Group(group) => group.stream(),
        _ => TokenStream::new(),
    };
    let (mut at, mut alone, mut shipped) = (0, Vec::new(), Vec::new());
    while at < tokens.len() {
        let piece = at..at + length(&words[at..]);
        at = piece.end;
        if words[piece.clone()] == ["#", "!", "[]"] && is_of_tests(&inside(at - 1)) {
            return;
        }
        let mut attributes = piece
            .clone()
            .step_by(2)
            .take_while(|&at| words[at..].starts_with(&["#", "[]"]));
        let for_tests = attributes.any(|at| is_of_tests(&inside(at + 1)));
        if let [.., "mod", module, ";"] = words[piece.clone()] {
            let named = if for_tests { &mut alone } else { &mut shipped };
            named.push(module);
        }
        if for_tests {
            continue;
        }
        for at in piece {
            let is_doc = matches!(words[..at], [.., "#"] | [.., "#", "!"])
                && inside(at).to_string().starts_with("doc");
            match &tokens[at] {
                TokenTree::Group(group) if !is_doc => texts(group.stream(), found, of_tests),
                TokenTree::Literal(literal) => {
                    found.extend(between_quotes(&literal.to_string()).map(str::to_string));
                }
                _ => {}
            }
        }
    }
    // The Gate names some modules twice, opened for its tests and shut: a shipped build has those too.
    alone.retain(|module| !shipped.contains(module));
    of_tests.extend(alone.into_iter().map(str::to_string));
}

fn names_a_pack(text: &str, packs: &BTreeSet<String>) -> bool {
    let of = |pack: &String| {
        text.strip_prefix(pack.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    !text.contains(char::is_whitespace) && packs.iter().any(of)
}

/// Every text of the core's own code that names one of `packs`, with its file.
fn spelled(packs: &BTreeSet<String>) -> BTreeSet<(String, String)> {
    let root = root();
    let mut files = Vec::new();
    rust_files(&root.join("core"), &mut files);
    let (mut read_in, mut modules) = (Vec::new(), BTreeSet::new());
    for path in files {
        let code: TokenStream = read(&path)
            .parse()
            .unwrap_or_else(|why| panic!("{} does not read as Rust: {why}", path.display()));
        let (mut found, mut of_tests) = (Vec::new(), Vec::new());
        texts(code, &mut found, &mut of_tests);
        let own = path.with_extension("");
        let folder = match own.file_name().and_then(|name| name.to_str()) {
            Some("lib" | "main" | "mod") => {
                own.parent().expect("a file has a folder").to_path_buf()
            }
            _ => own.clone(),
        };
        modules.extend(of_tests.into_iter().map(|module| folder.join(module)));
        read_in.push((path, own, found));
    }
    let for_tests = |own: &Path| {
        let name = own
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let name = name.unwrap_or_default();
        name == "tests"
            || name.starts_with("tests_")
            || name.ends_with("_tests")
            || own.starts_with(root.join("core/core-gate-tests"))
            || modules.iter().any(|module| own.starts_with(module))
    };
    let mut out = BTreeSet::new();
    for (path, own, found) in read_in {
        if for_tests(&own) {
            continue;
        }
        let file = path.strip_prefix(&root).expect("a file of the core");
        let file = file.to_string_lossy().into_owned();
        let named = found.into_iter().filter(|text| names_a_pack(text, packs));
        out.extend(named.map(|text| (file.clone(), text)));
    }
    out
}

/// The list, by file and text.
fn listed() -> BTreeMap<(&'static str, &'static str), &'static str> {
    let mut list = BTreeMap::new();
    for line in LIST.lines().filter(|line| !line.starts_with('#')) {
        let parts: Vec<&str> = line.split('\t').collect();
        let [file, text, why] = parts[..] else {
            panic!("a line holds a file, a text and a reason: {line}");
        };
        assert!(!why.trim().is_empty(), "a text stands for a reason: {line}");
        let twice = list.insert((file, text), why);
        assert!(twice.is_none(), "one text of a file has one line: {line}");
    }
    list
}

#[test]
fn the_names_behind_listed_texts_survive_the_move_to_the_hub() {
    for name in ["plan", "tools", "booking", "phone", "queue"] {
        assert!(WAVE_0_PACK_NAMES.contains(&name), "missing {name}");
    }
}

#[test]
fn the_core_names_no_pack() {
    let packs = packs();
    assert!(packs.contains("talk") && packs.contains("rented.gce"));
    let (spelled, listed) = (spelled(&packs), listed());
    let new: Vec<_> = spelled
        .iter()
        .filter(|(file, text)| {
            !listed.contains_key(&(file.as_str(), text.as_str()))
                && !listed.contains_key(&(file.as_str(), ANY))
        })
        .collect();
    let gone: Vec<_> = listed
        .keys()
        .filter(|(file, text)| {
            !spelled
                .iter()
                .any(|(f, t)| f == file && (*text == ANY || t == text))
        })
        .collect();
    assert!(
        new.is_empty(),
        "the core names a pack here. What it must know of a pack, the pack declares: {new:#?}"
    );
    assert!(
        gone.is_empty(),
        "these texts are gone, so their lines go from core_names_no_pack.tsv too: {gone:#?}"
    );
}

#[test]
fn a_name_is_found_in_a_macro_and_not_in_a_comment_or_a_test() {
    let code = r##"
        /// "talk"
        fn rule(pack: &str) -> bool { matches!(pack, "talk" | "tools.x") || pack == r#"gpu"# }
        #[serde(rename = "notes")]
        const TALKING: (&str, &[u8], char) = ("talking to talk", b"model.offer", '"');
        #[cfg(test)]
        mod one { const X: &str = "skills"; }
        #[cfg(test)]
        #[allow(unused)]
        mod two;
        const LAST: &str = "tasks";
    "##;
    let names = ["talk", "tools", "gpu", "notes", "model", "skills", "tasks"];
    let packs: BTreeSet<String> = names.map(str::to_string).into();
    let (mut found, mut of_tests) = (Vec::new(), Vec::new());
    texts(code.parse().unwrap(), &mut found, &mut of_tests);
    found.retain(|text| names_a_pack(text, &packs));
    let seen = ["talk", "tools.x", "gpu", "notes", "model.offer", "tasks"];
    assert_eq!(
        (found, of_tests),
        (seen.map(str::to_string).to_vec(), vec!["two".to_string()])
    );
}

/// The names of the packs `probe` and `talk` in `code`, and the modules it names for tests alone.
fn seen(code: &str) -> (Vec<String>, Vec<String>) {
    let packs: BTreeSet<String> = ["probe", "talk"].map(str::to_string).into();
    let (mut found, mut of_tests) = (Vec::new(), Vec::new());
    texts(code.parse().unwrap(), &mut found, &mut of_tests);
    found.retain(|text| names_a_pack(text, &packs));
    (found, of_tests)
}

#[test]
fn what_stands_behind_a_piece_for_tests_alone_is_read() {
    for code in [
        // An arm, the fields of a value, of a struct and of a tuple, a variant, and parameters.
        r#"match pack { #[cfg(test)] "probe" => 0, "talk" => 1, _ => 2 }"#,
        r#"Rule { #[cfg(any(test, feature = "opened_for_its_tests"))] probe: None, pack: "talk" }"#,
        r#"struct A { #[cfg(test)] #[name = "probe"] a: Map<A, B>, #[name = "talk"] b: B }"#,
        r#"struct A(#[cfg(test)] #[name = "probe"] fn(A, B) -> A, #[name = "talk"] B);"#,
        r#"enum A { #[cfg(test)] #[name = "probe"] B { b: B }, #[name = "talk"] C }"#,
        r#"fn a(#[cfg(test)] #[name = "probe"] a: A) -> &str { "talk" }"#,
        r#"fn a<A, #[cfg(test)] B>(a: A) -> &str { "talk" }"#,
        r#"rule(|a, #[cfg(test)] b| "talk")"#,
        // Arms with a `,`, a `<` or braces of their own, and one that no `,` ends.
        r#"match a { #[cfg(test)] A { a, b } | B { a, b } => "probe", _ => "talk" }"#,
        r#"match a { #[cfg(test)] a if a < 1 => "probe", a if a > 1 => "talk", _ => "" }"#,
        r#"match a { #[cfg(test)] A => |a, b| of::<A, B>("probe"), B => "talk" }"#,
        r#"match a { #[cfg(test)] A => if b { "probe" } else { "probe" } B => "talk" }"#,
        // A value that holds blocks, and a macro that ends with its braces.
        r#"#[cfg(test)] const A: &str = if B { "probe" } else { "probe" }; rule("talk")"#,
        r#"#[cfg(test)] rule! { "probe" } const P: &str = "talk";"#,
    ] {
        assert_eq!(seen(code).0, ["talk"], "{code}");
    }
}

#[test]
fn a_comma_in_the_head_of_an_item_for_tests_does_not_end_it() {
    let code = r#"#[cfg(test)] fn helper<A, B>() where A: Copy, B: Copy { let _ = "talk"; }"#;
    assert!(seen(code).0.is_empty());
}

#[test]
fn a_condition_that_a_shipped_build_can_meet_is_not_of_tests() {
    let found = |condition: &str| seen(&format!("#[cfg({condition})] const P: &str = \"talk\";")).0;
    for shipped in [
        "any(test, unix)",
        "not(test)",
        "all(unix, any(test, windows))",
    ] {
        assert_eq!(found(shipped), ["talk"], "{shipped}");
    }
    let opened = "feature = \"opened_for_its_tests\"";
    for of_tests in [
        "test",
        opened,
        "all(unix, test)",
        &format!("any(all(unix, test), {opened})"),
    ] {
        assert!(found(of_tests).is_empty(), "{of_tests}");
    }
}

#[test]
fn a_module_that_a_shipped_build_names_too_is_not_of_tests() {
    let code = r#"
        #[cfg(feature = "opened_for_its_tests")]
        pub mod nested;
        #[cfg(not(feature = "opened_for_its_tests"))]
        pub(crate) mod nested;
        #[cfg(any(test, unix))]
        mod one;
        #[cfg(test)]
        mod two;
    "#;
    assert_eq!(seen(code).1, ["two"]);
}

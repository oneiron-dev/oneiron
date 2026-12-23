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

fn packs() -> BTreeSet<String> {
    let mut files = Vec::new();
    rust_files(&root().join("packs"), &mut files);
    let mut names = BTreeSet::new();
    for path in files {
        let code = read(&path);
        let after = code.split(SAID).skip(1);
        names.extend(after.filter_map(|rest| rest.split('"').next().map(str::to_string)));
    }
    names
}

/// True for an attribute that keeps its item out of a shipped build.
fn is_of_tests(attribute: &TokenStream) -> bool {
    let mut text = attribute.to_string();
    text.retain(|c| !c.is_whitespace());
    ["cfg(test", "cfg(any(test", "cfg(all(test"]
        .iter()
        .any(|start| text.starts_with(start))
}

/// What a text or a byte text holds between its quotes. Escapes stay as they are written: no pack's name holds one.
fn between_quotes(literal: &str) -> Option<&str> {
    let (first, last) = (literal.find('"')?, literal.rfind('"')?);
    (first < last).then(|| &literal[first + 1..last])
}

/// The texts of `code`, those inside its macros too, and the modules it names for tests alone (`#[cfg(test)] mod x;`),
/// whose files are read apart. A comment holds none, and an item for tests alone is passed over.
fn texts(code: TokenStream, found: &mut Vec<String>, of_tests: &mut Vec<String>) {
    let mut tokens = code.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Punct(mark) if mark.as_char() == '#' => {
                let whole_file = tokens
                    .next_if(|next| matches!(next, TokenTree::Punct(p) if p.as_char() == '!'))
                    .is_some();
                let bracket = tokens.next_if(
                    |next| matches!(next, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket),
                );
                let Some(TokenTree::Group(attribute)) = bracket else {
                    continue;
                };
                let attribute = attribute.stream();
                if !is_of_tests(&attribute) {
                    if !attribute.to_string().starts_with("doc") {
                        texts(attribute, found, of_tests);
                    }
                    continue;
                }
                if whole_file {
                    return;
                }
                // The item ends with its body or with a `;`.
                let (mut before, mut last) = (String::new(), String::new());
                for next in tokens.by_ref() {
                    match next {
                        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => break,
                        TokenTree::Punct(p) if p.as_char() == ';' => {
                            if before == "mod" {
                                of_tests.push(last);
                            }
                            break;
                        }
                        other => before = std::mem::replace(&mut last, other.to_string()),
                    }
                }
            }
            TokenTree::Group(group) => texts(group.stream(), found, of_tests),
            TokenTree::Literal(literal) => {
                found.extend(between_quotes(&literal.to_string()).map(str::to_string));
            }
            _ => {}
        }
    }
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
            Some("lib" | "main" | "mod") => own.parent().expect("a file has a folder").to_path_buf(),
            _ => own.clone(),
        };
        modules.extend(of_tests.into_iter().map(|module| folder.join(module)));
        read_in.push((path, own, found));
    }
    let for_tests = |own: &Path| {
        let name = own.file_name().map(|name| name.to_string_lossy().into_owned());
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
        .filter(|(file, text)| !spelled.iter().any(|(f, t)| f == file && (*text == ANY || t == text)))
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
    assert_eq!((found, of_tests), (seen.map(str::to_string).to_vec(), vec!["two".to_string()]));
}

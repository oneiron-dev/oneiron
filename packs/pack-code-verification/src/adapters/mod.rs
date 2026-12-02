//! The adapters' `list`: the statements a tree already holds, each at its rung, read from the files as they are
//! (the design, part 3.1: "the adapters detect what is already there"). One module per tool
//! (`// CHOICE[FV-one-crate]`: one crate, one module per tool; `// CHOICE[FV-first-adapters]`: plain Rust tests,
//! proptest, cargo-fuzz and Kani first). The program `oneiron-verify-adapter` that runs them inside a checker's
//! image (`list`, `run`, `replay`) is not built: it runs only under `sandbox-runner` (G23).
//!
//! The reading is line by line, one pass, with a count of braces outside strings (raw ones too), char literals
//! and comments (nested block comments too). A file whose count cannot close (it ends inside a statement, a string,
//! a comment or an attribute) is NOT READ: it lists nothing and the list names it (`unread_files`), so two lists are
//! never "equal" over a file nobody read, and the judge holds it for a person.

pub mod cargo_fuzz;
pub mod kani;
pub mod libtest;
pub mod proptest;
pub mod rows;
pub(crate) mod rust_items;

use crate::forms::{ListedEntry, StatementList, StatementRef};
use core_pack_api::base::fingerprint::{Id, Purpose};
use std::collections::BTreeMap;

/// The purpose of a statement's text digest: the core's one hash over the text as the file holds it.
pub const PURPOSE_STATEMENT_TEXT: Purpose = Purpose::new("verification.statement_text");

/// Ceilings in code on what a tree hands the reader.
pub const FILES_AT_MOST: usize = 1 << 20;
pub const FILE_BYTES_AT_MOST: usize = 64 << 20;

/// The purpose of a Cargo file's digest in a list (`StatementList::cargo_files`).
pub const PURPOSE_CARGO_FILE: Purpose = Purpose::new("verification.cargo_file");

/// True for a file that tells Cargo which tests to build and how: a `Cargo.toml` or a `Cargo.lock` anywhere in the
/// tree (a lock file moves the versions of the libraries a property runs on, a test framework's own default count
/// of cases among them), a `rust-toolchain` file (the compiler the tests are built with), a file under a `.cargo/`
/// folder. No adapter reads it; the list carries its digest.
pub fn is_cargo_file(path: &str) -> bool {
    matches!(path.rsplit('/').next(), Some("Cargo.toml" | "Cargo.lock" | "rust-toolchain" | "rust-toolchain.toml")) || path.starts_with(".cargo/") || path.contains("/.cargo/")
}

/// The digest of a statement's text.
pub fn text_digest(text: &str) -> [u8; 32] {
    *Id::of(PURPOSE_STATEMENT_TEXT, &[text.as_bytes()]).as_bytes()
}

/// A statement one adapter found, before the list is put together.
pub(crate) fn entry(file: &str, line: usize, symbol: &str, text: &str, rung: crate::forms::Rung) -> ListedEntry {
    let statement = StatementRef { file: file.to_owned(), line: u32::try_from(line + 1).unwrap_or(u32::MAX), symbol: symbol.to_owned(), text_digest: text_digest(text) };
    ListedEntry { statement, rung, bound: None, samples: None, assumptions: Vec::new(), checker_pin: String::new() }
}

/// True when an adapter of this build reads the file's statements (Rust today: plain tests, proptest, cargo-fuzz,
/// Kani). Lean, Verus, fast-check, Hypothesis and Bend come as one module each.
pub fn reads(path: &str) -> bool {
    path.ends_with(".rs")
}

/// The pin of each tool's checker as the repository's plan names it (tool, version, image digest): the adapter
/// writes it on every entry it lists, so a candidate that moves a pin shows it in its list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolPins {
    /// The Rust toolchain that runs plain tests and proptest.
    pub rust: String,
    pub cargo_fuzz: String,
    pub kani: String,
}

/// How many times the headers of `mod name;` lines are handed down: deeper module trees, or a `#[path]` loop, leave
/// the files still changing at the end unread.
pub const MODULE_DEPTH_AT_MOST: usize = 64;

/// The purpose of the one digest a file is handed by the `mod name;` and `include!` lines that name it.
pub const PURPOSE_HANDED_DOWN: Purpose = Purpose::new("verification.handed_down");

/// The statement list of a tree: every file of a tool's own form, read by each adapter. A file an adapter would
/// read (or a Cargo file) that is over the size ceiling, or past the count ceiling, is NOT READ: the list names it
/// in `unread_files`, so it never drops out of both lists unseen. Sorted by file and line.
/// The header of a `mod name;` line (its attributes, the `cfg` around it) stands above every statement of the file
/// it names, as an attribute above a function does: the files are read again until what they hand down is steady.
pub fn list(files: &[(String, String)], pins: &ToolPins) -> StatementList {
    list_within(files, pins, FILES_AT_MOST, FILE_BYTES_AT_MOST)
}

pub(crate) fn list_within(files: &[(String, String)], pins: &ToolPins, files_at_most: usize, file_bytes_at_most: usize) -> StatementList {
    let mut entries = Vec::new();
    let mut unread_files = Vec::new();
    let mut cargo_files = Vec::new();
    let mut rust: Vec<(&str, &str)> = Vec::new();
    for (n, (path, text)) in files.iter().enumerate() {
        let read_here = reads(path) || is_cargo_file(path);
        if read_here && (n >= files_at_most || text.len() > file_bytes_at_most) {
            unread_files.push(path.clone());
            continue;
        }
        if is_cargo_file(path) {
            cargo_files.push((path.clone(), *Id::of(PURPOSE_CARGO_FILE, &[text.as_bytes()]).as_bytes()));
            continue;
        }
        if !reads(path) {
            continue;
        }
        if cargo_fuzz::is_fuzz_target_path(path) {
            entries.extend(cargo_fuzz::list(path, text));
        } else {
            rust.push((path, text));
        }
    }
    let mut inherited: BTreeMap<String, String> = BTreeMap::new();
    let mut listed: BTreeMap<&str, (String, Option<rust_items::FileListing>)> = BTreeMap::new();
    let mut steady = false;
    for _ in 0..MODULE_DEPTH_AT_MOST {
        for (path, text) in &rust {
            let given = inherited.get(*path).cloned().unwrap_or_default();
            if listed.get(path).is_none_or(|(had, _)| *had != given) {
                let read = rust_items::list(path, text, &given);
                listed.insert(path, (given, read));
            }
        }
        let handed = hand_down(listed.values().map(|(_, read)| read));
        steady = handed == inherited;
        inherited = handed;
        if steady {
            break;
        }
    }
    for (path, (given, read)) in listed {
        match read {
            Some(r) if steady || inherited.get(path).cloned().unwrap_or_default() == given => entries.extend(r.entries),
            _ => unread_files.push(path.to_owned()),
        }
    }
    for e in &mut entries {
        let pin = if cargo_fuzz::is_fuzz_target_path(&e.statement.file) {
            &pins.cargo_fuzz
        } else if e.rung == crate::forms::Rung::Specification {
            &pins.kani
        } else {
            &pins.rust
        };
        e.checker_pin.clone_from(pin);
    }
    entries.sort_by(|a, b| (&a.statement.file, a.statement.line).cmp(&(&b.statement.file, b.statement.line)));
    cargo_files.sort();
    StatementList { entries: fold_twins(entries), unread_files, cargo_files }
}

/// What the naming lines hand each file: ONE digest of their texts in the files' order, never the texts. Each
/// text already holds its own file's digest, so a header changed anywhere above still changes every digest below,
/// and a file named twice at each of 64 levels holds 64 hex digits, not the doubled texts of every ancestor.
pub(crate) fn hand_down<'a>(reads: impl Iterator<Item = &'a Option<rust_items::FileListing>>) -> BTreeMap<String, String> {
    let mut handed: BTreeMap<String, String> = BTreeMap::new();
    for read in reads {
        for (named, text) in read.iter().flat_map(|r| &r.named) {
            named.iter().for_each(|f| handed.entry(f.clone()).or_default().push_str(text));
        }
    }
    handed.into_iter().map(|(file, texts)| (file, Id::of(PURPOSE_HANDED_DOWN, &[texts.as_bytes()]).to_hex() + "\n")).collect()
}

/// Two functions of one path in one file (two `cfg` arms of one test) are ONE statement: the list never holds an
/// identity twice. Its text is both texts in the file's order, and it stands at the weaker of each measure.
fn fold_twins(entries: Vec<ListedEntry>) -> Vec<ListedEntry> {
    let mut folded: Vec<ListedEntry> = Vec::new();
    let mut at: std::collections::BTreeMap<(String, String), usize> = std::collections::BTreeMap::new();
    for e in entries {
        match at.get(&(e.statement.file.clone(), e.statement.symbol.clone())) {
            None => {
                at.insert((e.statement.file.clone(), e.statement.symbol.clone()), folded.len());
                folded.push(e);
            }
            Some(&i) => {
                let first = &mut folded[i];
                first.statement.text_digest = *Id::of(PURPOSE_STATEMENT_TEXT, &[&first.statement.text_digest, &e.statement.text_digest]).as_bytes();
                first.rung = first.rung.min(e.rung);
                first.bound = first.bound.zip(e.bound).map(|(a, b)| a.min(b));
                first.samples = first.samples.zip(e.samples).map(|(a, b)| a.min(b));
                first.assumptions.extend(e.assumptions);
                first.assumptions.sort();
                first.assumptions.dedup();
            }
        }
    }
    folded
}

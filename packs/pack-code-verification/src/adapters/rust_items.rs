//! One pass over a Rust file: a test function (rung 1), a function inside `proptest! { }` (rung 2, the proptest
//! module) and a `#[kani::proof]` harness (rung 3, the Kani module).
//!
//! A statement's IDENTITY is its whole path inside the file: the modules it stands in and its name
//! (`tests::roundtrip`), never the bare name; two functions of one name in two modules are two statements.
//! A statement's TEXT is everything that changes what it proves: the attributes above it (`#[ignore]`,
//! `#[should_panic]`, the prover's own attributes and bounds), the `cfg` attributes of the modules and of the file it
//! stands in, the inner attributes of its `proptest!` block, and its body. A candidate that adds one changes the
//! statement's text.

use super::{entry, kani, proptest};
use crate::forms::{ListedEntry, Rung};

/// The name of the function a line declares, if it declares one (`fn name(`, `pub fn name<..>(`).
pub(super) fn fn_name(line: &str) -> Option<&str> {
    name_after(line, "fn ")
}

/// The name after a keyword that stands at the line's start or after white space (`fn `, `mod `).
fn name_after<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let at = line.find(keyword)?;
    if at > 0 && !line.as_bytes()[at - 1].is_ascii_whitespace() {
        return None;
    }
    let rest = &line[at + keyword.len()..];
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
    Some(&rest[..end]).filter(|n| !n.is_empty())
}

/// True for an attribute that makes a function a test of the runner: `#[test]`, and an attribute whose path ends in
/// `test` (`#[tokio::test]`, `#[tokio::test(flavor = ..)]`, `#[rstest]`). `#[cfg(test)]` is none.
fn is_test_attribute(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("#[") else { return false };
    let path = rest.split(['(', ']']).next().unwrap_or("").trim();
    path.ends_with("test")
}

fn count(line: &str, open: &[u8], close: &[u8]) -> i64 {
    line.bytes().fold(0i64, |d, b| if open.contains(&b) { d + 1 } else if close.contains(&b) { d - 1 } else { d })
}

fn braces(line: &str) -> i64 {
    count(line, b"{", b"}")
}

/// A statement being read: its entry, the depth it opened at, whether its body opened, its text.
struct Open {
    entry: ListedEntry,
    depth: i64,
    opened: bool,
    text: String,
    kani: bool,
}

/// What stands above the next item: its attribute lines (with the comments and blank lines between them), the rung
/// and the prover's bounds they state.
#[derive(Default)]
struct Header {
    text: String,
    /// Brackets of an attribute still open: the lines that follow continue it.
    attribute_open: i64,
    rung: Option<Rung>,
    bound: Option<u64>,
    stubs: Vec<String>,
}

/// A module or a `proptest!` block open around the line: the depth it opened at, its name (none for a block), and
/// the part of its header that changes what the statements inside prove.
struct Scope {
    depth: i64,
    name: Option<String>,
    proves: String,
    /// A `proptest!` block's case count.
    cases: Option<u64>,
}

fn push_line(text: &mut String, raw: &str) {
    text.push_str(raw);
    text.push('\n');
}

pub(super) fn list(path: &str, text: &str) -> Vec<ListedEntry> {
    let mut found = Vec::new();
    let mut depth: i64 = 0;
    // The file's own inner attributes that hold a `cfg`: they stand above every statement of the file.
    let mut file_proves = String::new();
    let mut scopes: Vec<Scope> = Vec::new();
    let mut header = Header::default();
    let mut open: Option<Open> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if open.is_none() {
            if header.attribute_open > 0 {
                push_line(&mut header.text, raw);
                header.attribute_open += count(line, b"[(", b"])");
            } else if line.starts_with("#![") {
                // An inner attribute: of the `proptest!` block (its configuration), of the module or of the file.
                match scopes.last_mut() {
                    Some(s) if s.name.is_none() || line.contains("cfg") => push_line(&mut s.proves, raw),
                    None if line.contains("cfg") => push_line(&mut file_proves, raw),
                    _ => {}
                }
            } else if line.starts_with("#[") {
                push_line(&mut header.text, raw);
                header.attribute_open = count(line, b"[(", b"])").max(0);
                if is_test_attribute(line) {
                    header.rung.get_or_insert(Rung::Test);
                } else if line.starts_with("#[kani::proof") {
                    header.rung = Some(Rung::Specification);
                } else if let Some(b) = kani::unwind_bound(line) {
                    header.bound = Some(b);
                } else if let Some(s) = kani::stub(line) {
                    header.stubs.push(s);
                }
            } else if let Some(name) = fn_name(line) {
                // Inside `proptest! { }` every function is a property, its own `#[test]` attribute included.
                let head = std::mem::take(&mut header);
                let in_block = scopes.last().filter(|s| s.name.is_none());
                let rung = if in_block.is_some() { Some(Rung::Property) } else { head.rung };
                if let Some(rung) = rung {
                    let modules = scopes.iter().filter_map(|s| s.name.as_deref());
                    let symbol = modules.chain([name]).collect::<Vec<_>>().join("::");
                    let mut e = entry(path, n, &symbol, "", rung);
                    let kani = rung == Rung::Specification;
                    if kani {
                        e.bound = head.bound;
                        e.assumptions = head.stubs;
                    } else if rung == Rung::Property {
                        e.samples = Some(in_block.and_then(|b| b.cases).unwrap_or(proptest::DEFAULT_CASES));
                    }
                    let mut text = file_proves.clone();
                    scopes.iter().for_each(|s| text.push_str(&s.proves));
                    text.push_str(&head.text);
                    open = Some(Open { entry: e, depth, opened: false, text, kani });
                }
            } else if let Some(name) = name_after(line, "mod ").filter(|_| line.contains('{')) {
                let head = std::mem::take(&mut header);
                let proves = if head.text.contains("cfg") { head.text + raw + "\n" } else { String::new() };
                scopes.push(Scope { depth, name: Some(name.to_owned()), proves, cases: None });
            } else if line.starts_with("proptest!") && line.contains('{') {
                header = Header::default();
                scopes.push(Scope { depth, name: None, proves: String::new(), cases: None });
            } else if line.is_empty() || line.starts_with("//") {
                if !header.text.is_empty() {
                    push_line(&mut header.text, raw);
                }
            } else {
                // Any other item or line: what stood above it was its own.
                header = Header::default();
            }
            if let (Some(b), Some(c)) = (scopes.last_mut().filter(|s| s.name.is_none()), proptest::cases(line)) {
                b.cases = Some(c);
            }
        }
        if let Some(o) = open.as_mut() {
            push_line(&mut o.text, raw);
            if o.kani {
                o.entry.assumptions.extend(kani::assumptions(line));
            }
        }
        depth += braces(line);
        if let Some(o) = open.as_mut() {
            o.opened |= depth > o.depth;
            if o.opened && depth <= o.depth {
                let mut done = open.take().expect("open");
                done.entry.statement.text_digest = super::text_digest(&done.text);
                done.entry.assumptions.sort();
                done.entry.assumptions.dedup();
                found.push(done.entry);
            }
        }
        // A scope ends where the depth comes back to the one it opened at.
        while scopes.last().is_some_and(|s| depth <= s.depth) {
            scopes.pop();
        }
    }
    found
}

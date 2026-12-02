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
/// `test` (`#[tokio::test]`, `#[tokio::test(flavor = ..)]`, `#[rstest]`, `#[test_case(..)]`). `#[cfg(test)]` is none.
fn is_test_attribute(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("#[") else { return false };
    let path = rest.split(['(', ']']).next().unwrap_or("").trim();
    path.ends_with("test") || path.ends_with("test_case")
}

fn count(line: &str, open: &[u8], close: &[u8]) -> i64 {
    line.bytes().fold(0i64, |d, b| if open.contains(&b) { d + 1 } else if close.contains(&b) { d - 1 } else { d })
}

/// A literal or a comment left open at a line's end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Literal {
    Text,
    /// A raw string, with the count of its hashes.
    Raw(usize),
}

/// What the scanner carries from one line to the next: an open string (plain or raw) and the depth of nested block
/// comments. Nobody brings a grammar crate (the chief's ruling, GRAMMARS): this is the whole lexer the brace count
/// needs.
#[derive(Default)]
struct Lexer {
    literal: Option<Literal>,
    comment_depth: u32,
}

impl Lexer {
    /// The line with the text of every string, char literal and comment put out as blanks: what stays is code. A
    /// brace, a `fn` or an attribute inside a literal or a comment is then never read.
    fn code(&mut self, line: &str) -> String {
        let c: Vec<char> = line.chars().collect();
        let mut out = String::with_capacity(line.len());
        let mut i = 0;
        let blank = |out: &mut String, n: usize| out.extend(std::iter::repeat_n(' ', n));
        while i < c.len() {
            let at = |k: usize| c.get(i + k).copied();
            if self.comment_depth > 0 {
                if at(0) == Some('/') && at(1) == Some('*') {
                    self.comment_depth += 1;
                    (i, out) = (i + 2, out + "  ");
                } else if at(0) == Some('*') && at(1) == Some('/') {
                    self.comment_depth -= 1;
                    (i, out) = (i + 2, out + "  ");
                } else {
                    (i, out) = (i + 1, out + " ");
                }
                continue;
            }
            match self.literal {
                Some(Literal::Text) => {
                    let n = if at(0) == Some('\\') { 2 } else { 1 };
                    if at(0) == Some('"') {
                        self.literal = None;
                    }
                    blank(&mut out, n.min(c.len() - i));
                    i += n;
                    continue;
                }
                Some(Literal::Raw(hashes)) => {
                    if at(0) == Some('"') && (1..=hashes).all(|k| at(k) == Some('#')) {
                        self.literal = None;
                        blank(&mut out, 1 + hashes);
                        i += 1 + hashes;
                    } else {
                        blank(&mut out, 1);
                        i += 1;
                    }
                    continue;
                }
                None => {}
            }
            let word_before = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
            match (at(0), at(1)) {
                (Some('/'), Some('/')) => {
                    blank(&mut out, c.len() - i);
                    break;
                }
                (Some('/'), Some('*')) => {
                    self.comment_depth = 1;
                    (i, out) = (i + 2, out + "  ");
                }
                (Some('"'), _) => {
                    self.literal = Some(Literal::Text);
                    (i, out) = (i + 1, out + " ");
                }
                // `r"`, `r#"`, `br##"`, `cr"`: a raw string; the `b` or `c` before it is a word character and so is
                // never read.
                (Some('r'), Some('"' | '#')) if !word_before || (i == 1 || !c[i - 2].is_alphanumeric()) && matches!(c[i - 1], 'b' | 'c') => {
                    let hashes = c[i + 1..].iter().take_while(|h| **h == '#').count();
                    if c.get(i + 1 + hashes) == Some(&'"') {
                        self.literal = Some(Literal::Raw(hashes));
                        blank(&mut out, 2 + hashes);
                        i += 2 + hashes;
                    } else {
                        (i, out) = (i + 1, out + "r");
                    }
                }
                // A char literal (`'{'`, `'\''`, `'\u{7b}'`); a lifetime (`'a`, `'static`) is code.
                (Some('\''), Some('\\')) => {
                    let close = c[i + 3.min(c.len() - i)..].iter().position(|q| *q == '\'').map_or(c.len(), |p| i + 3 + p + 1);
                    blank(&mut out, close.min(c.len()) - i);
                    i = close;
                }
                (Some('\''), Some(_)) if at(2) == Some('\'') => {
                    blank(&mut out, 3);
                    i += 3;
                }
                (Some(ch), _) => {
                    out.push(ch);
                    i += 1;
                }
                (None, _) => break,
            }
        }
        out
    }

    /// True when the file ended inside a string or a comment.
    fn left_open(&self) -> bool {
        self.literal.is_some() || self.comment_depth > 0
    }
}

/// The depth after a line of code.
fn depth_after(depth: i64, code: &str) -> i64 {
    code.bytes().fold(depth, |d, b| match b {
        b'{' => d + 1,
        b'}' => d - 1,
        _ => d,
    })
}

/// True when the line opens the statement's body: a `{` outside the signature's parentheses. A brace inside a
/// parameter (`x in { 0..3 },` on a line of its own) opens none. `parens` carries the count from line to line.
fn body_opens(parens: &mut i64, code: &str) -> bool {
    for b in code.bytes() {
        match b {
            b'(' => *parens += 1,
            b')' => *parens -= 1,
            b'{' if *parens <= 0 => return true,
            _ => {}
        }
    }
    false
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() { b.to_owned() } else { format!("{a}/{b}") }
}

/// A path as the file system reads it: its `.` steps dropped, each `..` taking back the step before it (the tree's
/// key). `None`: it climbs above the tree's root.
fn normalised(path: &str) -> Option<String> {
    let mut steps: Vec<&str> = Vec::new();
    for step in path.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                steps.pop()?;
            }
            step => steps.push(step),
        }
    }
    Some(steps.join("/"))
}

/// A plain string literal of a relative path at the start of `s` (`"wire.rs"`), and what follows it. `None`: any
/// other spelling (a macro, a raw string, an escape, a path from the root): this reader resolves none of them.
fn relative_path_literal(s: &str) -> Option<(&str, &str)> {
    let (literal, rest) = s.strip_prefix('"')?.split_once('"')?;
    (!literal.contains('\\') && !literal.starts_with('/')).then_some((literal, rest))
}

/// The `path` attributes of a `mod` line's header: `#[path = "x.rs"]`, and under `cfg_attr(.., path = "x.rs")`; true
/// when one stands outright (the module's own file is then no candidate). `None`: a `path` this reader does not
/// resolve.
fn path_attributes(header_raw: &str) -> Option<(Vec<String>, bool)> {
    let (mut found, mut outright) = (Vec::new(), false);
    let mut rest = header_raw;
    while let Some(at) = rest.find("path") {
        let (before, after) = (rest[..at].trim_end(), rest[at + 4..].trim_start());
        rest = &rest[at + 4..];
        let Some(value) = after.strip_prefix('=') else { continue };
        if before.ends_with("#[") || before.ends_with('(') || before.ends_with(',') {
            found.push(relative_path_literal(value.trim_start())?.0.to_owned());
            outright |= before.ends_with("#[");
        }
    }
    Some((found, outright))
}

/// The files a `mod name;` line may name, from the file it stands in and the inline modules around it: both the
/// crate-root and the module-file layouts, so the header covers more files, never fewer. `#[path = ".."]` names the
/// file outright; under `cfg_attr` it names one more. Each is resolved to the tree's key (`./`, `../`). `None`: a
/// `path` this reader does not resolve: the naming file is then not read, never an equal list.
fn files_named(path: &str, inline: &[&str], name: &str, header_raw: &str) -> Option<Vec<String>> {
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".rs");
    let (attribute_paths, outright) = path_attributes(header_raw)?;
    let mut out = Vec::new();
    for base in [dir.to_owned(), join(dir, stem)] {
        let base = inline.iter().fold(base, |b, m| join(&b, m));
        out.extend(attribute_paths.iter().map(|p| join(&base, p)));
        if !outright {
            out.extend([join(&base, &format!("{name}.rs")), join(&base, &format!("{name}/mod.rs"))]);
        }
    }
    out.extend(attribute_paths.iter().map(|p| join(dir, p)));
    // A path that climbs above the tree's root names no file of it.
    let mut out: Vec<String> = out.iter().filter_map(|f| normalised(f)).collect();
    // A file never names itself (rustc refuses a circular module): the crate-root layout read from `src/a.rs`
    // would name `src/a.rs` for `mod a;`, and that file would never be steady.
    out.retain(|f| f != path);
    out.sort();
    out.dedup();
    Some(out)
}

/// The files the `include!` calls of a line name, read from the folder of the file they stand in, as rustc reads
/// them (`include_str!` is no edge). `None`: one whose argument is no plain literal on its line (a `concat!`, an
/// `env!`, an escape): not resolved.
fn included(path: &str, raw: &str, code: &str) -> Option<Vec<String>> {
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("include!").map(|a| a + from) {
        from = at + "include!".len();
        if code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        // The lexer keeps one character of code for each of the line: the argument is read from the raw line.
        let arg = raw.char_indices().nth(code[..from].chars().count()).map_or("", |(i, _)| &raw[i..]);
        let (literal, rest) = relative_path_literal(arg.trim_start().strip_prefix('(')?.trim_start())?;
        rest.trim_start().strip_prefix(')')?;
        out.extend(normalised(&join(dir, literal)));
    }
    Some(out)
}

/// A statement being read: its entry, the depth it opened at, the parentheses of its signature still open, whether
/// its body opened, its text.
struct Open {
    entry: ListedEntry,
    depth: i64,
    parens: i64,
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
    /// An inline module whose header holds a `path` attribute: it moves the folder of the `mod name;` lines inside
    /// it, which this reader does not follow (they leave the file not read).
    moved: bool,
}

fn push_line(text: &mut String, raw: &str) {
    text.push_str(raw);
    text.push('\n');
}

/// What one file lists, and what its `mod name;` lines hand to the files they name.
pub(super) struct FileListing {
    pub(super) entries: Vec<ListedEntry>,
    /// For each `mod name;` line: the files it may name, and the text that then stands above every statement of
    /// them (what the naming file was handed, the `cfg` of the modules around the line, the header, the line itself).
    pub(super) named: Vec<(Vec<String>, String)>,
}

/// The end of the attribute the code starts with (after its closing bracket), or `None` when it goes on.
fn attribute_end(code: &str) -> Option<usize> {
    let mut d = 0i64;
    for (i, b) in code.bytes().enumerate() {
        d += match b {
            b'[' | b'(' => 1,
            b']' | b')' => -1,
            _ => 0,
        };
        if d == 0 && b == b']' {
            return Some(i + 1);
        }
    }
    None
}

/// The statements of one file. `inherited` is the text the `mod name;` lines naming this file hand it.
/// `None`: the file does not read: it ends inside a statement, a string, a comment or an attribute, a brace closes
/// what never opened, or a `#[path]` or an `include!` names a file this reader does not resolve. It then lists
/// nothing, and the list says the file was not read: never "equal".
pub(super) fn list(path: &str, text: &str, inherited: &str) -> Option<FileListing> {
    let mut found = Vec::new();
    let mut named = Vec::new();
    let mut depth: i64 = 0;
    let mut lexer = Lexer::default();
    // The text the naming `mod` lines hand down and the file's own inner attributes that hold a `cfg`: they stand
    // above every statement of the file.
    let mut file_proves = inherited.to_owned();
    let mut scopes: Vec<Scope> = Vec::new();
    let mut header = Header::default();
    let mut open: Option<Open> = None;
    let finish = |mut done: Open, found: &mut Vec<ListedEntry>| {
        done.entry.statement.text_digest = super::text_digest(&done.text);
        done.entry.assumptions.sort();
        done.entry.assumptions.dedup();
        found.push(done.entry);
    };
    for (n, raw) in text.lines().enumerate() {
        let code = lexer.code(raw);
        let mut line = code.trim();
        // A literal `include!` is an edge as a `mod name;` line is: the line and what stands around it stand above
        // every statement of the file it names, so deleting it changes their digests.
        let files = included(path, raw, &code)?;
        if !files.is_empty() {
            let mut text = file_proves.clone();
            scopes.iter().for_each(|s| text.push_str(&s.proves));
            named.push((files, text + raw.trim() + "\n"));
        }
        if open.is_none() {
            let mut attribute_here = false;
            if header.attribute_open > 0 {
                push_line(&mut header.text, raw);
                header.attribute_open += count(line, b"[(", b"])");
                attribute_here = true;
                line = "";
            }
            // Outer attributes, each read whole; what follows them on the line (`#[test] fn x() {`) is read on.
            while header.attribute_open == 0 && line.starts_with("#[") {
                if !attribute_here {
                    push_line(&mut header.text, raw);
                    attribute_here = true;
                }
                if is_test_attribute(line) {
                    header.rung.get_or_insert(Rung::Test);
                } else if line.starts_with("#[kani::proof") {
                    header.rung = Some(Rung::Specification);
                } else if let Some(b) = kani::unwind_bound(line) {
                    header.bound = Some(b);
                } else if let Some(s) = kani::stub(line) {
                    header.stubs.push(s);
                }
                match attribute_end(line) {
                    Some(end) => line = line[end..].trim(),
                    None => {
                        header.attribute_open = count(line, b"[(", b"])").max(1);
                        line = "";
                    }
                }
            }
            if attribute_here && line.is_empty() {
                // The line was attributes only.
            } else if line.starts_with("#![") {
                // An inner attribute: of the `proptest!` block (its configuration), of the module or of the file.
                match scopes.last_mut() {
                    Some(s) if s.name.is_none() || line.contains("cfg") => push_line(&mut s.proves, raw),
                    None if line.contains("cfg") => push_line(&mut file_proves, raw),
                    _ => {}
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
                    open = Some(Open { entry: e, depth, parens: 0, opened: false, text, kani });
                }
            } else if let Some(name) = name_after(line, "mod ") {
                let head = std::mem::take(&mut header);
                if line.contains('{') {
                    let moved = path_attributes(&head.text).is_none_or(|(paths, _)| !paths.is_empty());
                    let proves = if head.text.contains("cfg") { head.text + raw + "\n" } else { String::new() };
                    scopes.push(Scope { depth, name: Some(name.to_owned()), proves, cases: None, moved });
                } else if scopes.iter().any(|s| s.moved) {
                    return None;
                } else {
                    // `mod name;`: the line itself, its header and what stands around it stand above every
                    // statement of the file it names, with or without a header: a candidate that deletes the line
                    // (or any line of the chain from the crate's root) changes their digests.
                    let mut text = file_proves.clone();
                    scopes.iter().for_each(|s| text.push_str(&s.proves));
                    let inline: Vec<&str> = scopes.iter().filter_map(|s| s.name.as_deref()).collect();
                    let files = files_named(path, &inline, name, &head.text)?;
                    named.push((files, text + &head.text + raw.trim() + "\n"));
                }
            } else if line.starts_with("proptest!") && line.contains('{') {
                // Every attribute above the block stands above each property in it.
                let head = std::mem::take(&mut header);
                scopes.push(Scope { depth, name: None, proves: head.text + raw + "\n", cases: None, moved: false });
            } else if line.is_empty() {
                // A blank line or a comment.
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
                o.entry.assumptions.extend(kani::assumptions(&code));
            }
        }
        depth = depth_after(depth, &code);
        if depth < 0 {
            return None;
        }
        if let Some(o) = open.as_mut() {
            o.opened = o.opened || body_opens(&mut o.parens, &code);
            if o.opened && depth <= o.depth {
                finish(open.take().expect("open"), &mut found);
            }
        }
        // A scope ends where the depth comes back to the one it opened at.
        while scopes.last().is_some_and(|s| depth <= s.depth) {
            scopes.pop();
        }
    }
    if lexer.left_open() || depth != 0 || header.attribute_open > 0 {
        return None;
    }
    // A statement whose body never opened (a declaration with no body) still stands: it is flushed, never dropped.
    if let Some(o) = open.take() {
        finish(o, &mut found);
    }
    Some(FileListing { entries: found, named })
}

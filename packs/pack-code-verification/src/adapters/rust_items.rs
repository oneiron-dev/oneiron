//! One pass over a Rust file: a `#[test]` function (rung 1), a function inside `proptest! { }` (rung 2, the
//! proptest module) and a `#[kani::proof]` harness (rung 3, the Kani module).

use super::{entry, kani, proptest};
use crate::forms::{ListedEntry, Rung};

/// The name of the function a line declares, if it declares one (`fn name(`, `pub fn name<..>(`).
pub(super) fn fn_name(line: &str) -> Option<&str> {
    let at = line.find("fn ")?;
    if at > 0 && !line.as_bytes()[at - 1].is_ascii_whitespace() {
        return None;
    }
    let rest = &line[at + 3..];
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
    Some(&rest[..end]).filter(|n| !n.is_empty())
}

fn braces(line: &str) -> i64 {
    line.bytes().fold(0i64, |d, b| match b {
        b'{' => d + 1,
        b'}' => d - 1,
        _ => d,
    })
}

/// A statement being read: its entry, the depth it opened at, whether its body opened, its text.
struct Open {
    entry: ListedEntry,
    depth: i64,
    opened: bool,
    text: String,
    kani: bool,
}

pub(super) fn list(path: &str, text: &str) -> Vec<ListedEntry> {
    let mut found = Vec::new();
    let (mut depth, mut pending): (i64, Option<Rung>) = (0, None);
    let mut proptest_at: Option<(i64, Option<u64>)> = None;
    let mut bound: Option<u64> = None;
    let mut stubs: Vec<String> = Vec::new();
    let mut open: Option<Open> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if open.is_none() {
            if line.starts_with("#[test]") {
                pending = Some(Rung::Test);
            } else if line.starts_with("#[kani::proof") {
                pending = Some(Rung::Specification);
            } else if let Some(b) = kani::unwind_bound(line) {
                bound = Some(b);
            } else if let Some(s) = kani::stub(line) {
                stubs.push(s);
            } else if line.starts_with("proptest!") {
                proptest_at = Some((depth, None));
            }
            if let (Some((_, cases)), Some(c)) = (proptest_at.as_mut(), proptest::cases(line)) {
                *cases = Some(c);
            }
            let in_proptest = proptest_at.is_some_and(|(at, _)| depth > at);
            if let Some(name) = fn_name(line) {
                // Inside `proptest! { }` every function is a property, its own `#[test]` attribute included.
                let rung = if in_proptest { pending.take().map_or(Some(Rung::Property), |_| Some(Rung::Property)) } else { pending.take() };
                if let Some(rung) = rung {
                    let mut e = entry(path, n, name, "", rung);
                    let kani = rung == Rung::Specification;
                    if kani {
                        e.bound = bound.take();
                        e.assumptions = std::mem::take(&mut stubs);
                    } else if rung == Rung::Property {
                        e.samples = Some(proptest_at.and_then(|(_, c)| c).unwrap_or(proptest::DEFAULT_CASES));
                    }
                    open = Some(Open { entry: e, depth, opened: false, text: String::new(), kani });
                }
            }
        }
        if let Some(o) = open.as_mut() {
            o.text.push_str(raw);
            o.text.push('\n');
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
        if proptest_at.is_some_and(|(at, _)| depth <= at) && !line.starts_with("proptest!") {
            proptest_at = None;
        }
    }
    found
}

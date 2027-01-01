//! The check of a lens file: is its tree of the closed set, what does it read, what may its controls resolve to.
//! Pure: a file and the bounds in, the checked tree and its fingerprints out.

use crate::forms::{AtomCount, Checked, LensFile, ReadDecl, ReadRole};
use crate::wire::atom::{GENERATED_LENS_ATOM_KINDS, GeneratedUiResultSetSelectAll, LensText};
use crate::wire::bounds::{LensLimits, WireBounds, check_wire_bounds};
use crate::wire::generated_ui::{GeneratedLens, LensBehaviorFingerprint, LensVersionStamp};
use crate::wire::validate::validate_lens_token;
use crate::wire::wire_ids::{LensHandleName, LensHandleRole};
use crate::{PURPOSE_FINGERPRINT, keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A file that passed: its decoded tree, what it reads and what it holds.
pub(crate) struct CheckedFile {
    pub lens: GeneratedLens,
    /// The core's fingerprint over what the version DOES: the reads, the handles its atoms point at and the actions
    /// its controls may resolve to. Its layout and its words are not in it.
    pub fingerprint: Id,
    reads: Vec<ReadDecl>,
    referenced: Vec<String>,
    atoms: Vec<AtomCount>,
}

impl CheckedFile {
    /// What `lens.check` answers. The fingerprint of the structure is worked out here alone: a drawing does not
    /// need it.
    pub(crate) fn answer(self) -> Result<Checked, Refusal> {
        let behavior = LensBehaviorFingerprint::from_golden_renders([("lens", &self.lens)]).map_err(|why| refused(why.to_string()))?;
        Ok(Checked {
            fingerprint: self.fingerprint,
            structure: Id::of(PURPOSE_FINGERPRINT, &[b"structure", &behavior.canonical_bytes()]),
            reads: self.reads,
            referenced: self.referenced,
            atoms: self.atoms,
            kit_version: self.lens.kit_version(),
            apps_contract_version: self.lens.apps_contract_version(),
            current_kit_version: LensVersionStamp::current().kit_version(),
            current_apps_contract_version: LensVersionStamp::current().apps_contract_version(),
        })
    }
}

/// What marks an address, a script or a network call in a leaf. Compared without regard to case.
// CHOICE[addresses]: the closed set has no atom that fetches; a leaf's TEXT could still carry an address a host would
// follow or a script a careless host would run. The guard reads every string of the tree for these marks.
/// Anywhere in a string: a scheme with an authority, markup that loads or runs, a call that fetches or evaluates.
const MARKS_ANYWHERE: &[&str] = &["://", "<script", "<iframe", "fetch(", "xmlhttprequest", "import(", "eval("];
/// At the start of a word, whatever follows: a scheme with no authority, and an address written without its scheme.
/// ("metadata: 3" is plain text; "data:text/html" is not.)
const MARKS_AT_A_WORD: &[&str] = &["javascript:", "vbscript:", "data:", "mailto:", "//", "www."];
/// What ends a word, beside white space.
const WORD_ENDS: &str = "\"'(<[{=,;>)]";
/// A word shaped as any scheme with what it names behind it (`file:/path`, `tel:5550100`, `http:/host`).
const MARK_SCHEME: &str = "a scheme and what it names";
/// A word shaped as a host with a path or a port and no scheme (`host.example/path`, `10.0.0.1:8080`).
const MARK_HOST_AND_PATH: &str = "a host and a path or a port";
/// The most bytes of a refused word that a refusal repeats.
const WORD_SHOWN_BYTES: usize = 40;

/// The start of a text, cut at `bytes` on a character's boundary.
pub(crate) fn cut(text: &str, bytes: usize) -> &str {
    let mut end = text.len().min(bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The mark of an address, a script or a network call that a text holds, if it holds one, and the word that holds
/// it, as the guard read it.
fn address_mark(text: &str) -> Option<(&'static str, String)> {
    // Fast path: every mark in `MARKS_ANYWHERE`, `MARKS_AT_A_WORD`, `word_mark`, and
    // `mark_across_a_break` requires at least one of `:/\<( .` OR `xmlhttprequest` (>= 14 bytes with `x`/`X`).
    let bytes = text.as_bytes();
    let has_trigger = bytes
        .iter()
        .any(|&b| matches!(b, b':' | b'/' | b'\\' | b'<' | b'(' | b'.'));
    if !has_trigger && (bytes.len() < 14 || !bytes.iter().any(|&b| b == b'x' || b == b'X')) {
        return None;
    }
    // As a host reads it: a backslash is a slash (`http:\\host\x` is `http://host/x`), and a character below
    // U+0020 that is no white space is not there (a parser of addresses drops it; white space still ends a word).
    let mut lower = String::with_capacity(text.len());
    for c in text.chars() {
        if c >= ' ' || c.is_whitespace() {
            lower.push(if c == '\\' {
                '/'
            } else {
                c.to_ascii_lowercase()
            });
        }
    }
    let anywhere = lower.split(char::is_whitespace).find_map(|word| MARKS_ANYWHERE.iter().find(|mark| word.contains(**mark)).map(|mark| (*mark, word)));
    let at_a_word = || lower.split(|c: char| c.is_whitespace() || WORD_ENDS.contains(c)).find_map(|word| word_mark(word).map(|mark| (mark, word)));
    anywhere.or_else(at_a_word).map(shown).or_else(|| mark_across_a_break(&lower))
}

/// The mark a word starts with, or the form it is shaped as.
fn word_mark(word: &str) -> Option<&'static str> {
    if let Some(mark) = MARKS_AT_A_WORD.iter().find(|mark| word.starts_with(*mark)) {
        return Some(mark);
    }
    let bytes = word.as_bytes();
    let of_a_name = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    // Any scheme, `[a-z][a-z0-9+.-]*:`, with one character or more behind it. ("to: ann" ends its word at the colon.)
    // A double colon names no address (`std::fmt`, `a::b::c`): it passes.
    let scheme = |at: &usize| bytes.get(*at + 1).is_some_and(|next| *next != b':') && bytes[0].is_ascii_lowercase() && bytes[..*at].iter().all(|byte| of_a_name(*byte) || b"+.-".contains(byte));
    if word.find(':').filter(scheme).is_some() {
        return Some(MARK_SCHEME);
    }
    // A host, then a slash or a port (a colon and a digit): labels of letters, digits and `-` joined by dots, the
    // last of two letters or more; or four labels of digits; or `localhost`.
    let host = &word[..(0..bytes.len()).find(|at| bytes[*at] == b'/' || (bytes[*at] == b':' && bytes.get(*at + 1).is_some_and(u8::is_ascii_digit)))?];
    let labels: Vec<&str> = host.split('.').collect();
    let all = |of: fn(u8) -> bool| labels.iter().all(|label| !label.is_empty() && label.bytes().all(of));
    let named = labels.len() >= 2 && all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-') && labels.last().is_some_and(|last| last.len() >= 2 && last.bytes().all(|byte| byte.is_ascii_lowercase()));
    let numbered = labels.len() == 4 && all(|byte| byte.is_ascii_digit());
    (named || numbered || host == "localhost").then_some(MARK_HOST_AND_PATH)
}

/// A mark and the word that holds it, as a refusal repeats them.
fn shown((mark, word): (&'static str, &str)) -> (&'static str, String) {
    (mark, cut(word, WORD_SHOWN_BYTES).to_string())
}

/// What ends a word for a reader and is not there for a parser of addresses, wherever it stands.
const BREAKS: [char; 3] = ['\t', '\n', '\r'];

/// The words of a text and where each starts in it.
fn words_at<'a>(text: &'a str, ends: impl Fn(char) -> bool + 'a) -> impl Iterator<Item = (usize, &'a str)> {
    text.split(ends).map(move |word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// The second reading, as a parser of addresses reads the text: a tab, a line feed and a carriage return are not
/// there (`javascript<TAB>:alert(1)` is `javascript:alert(1)`). A mark of the two lists is refused here only where
/// it stands ACROSS such a character: two plain lines whose words only meet ("Summary:", then "revenue") are no
/// mark, and a mark that stands whole on one side of a break is the first reading's. The word it names is the
/// word without its breaks.
fn mark_across_a_break(lower: &str) -> Option<(&'static str, String)> {
    if !lower.contains(BREAKS) {
        return None;
    }
    let mut joined = String::with_capacity(lower.len());
    let mut breaks: Vec<usize> = Vec::new();
    for c in lower.chars() {
        match BREAKS.contains(&c) {
            true => breaks.push(joined.len()),
            false => joined.push(c),
        }
    }
    // `breaks` is in order: the first break behind a mark's start is found by halving, whatever the text's length.
    let across = |from: usize, mark: &str| breaks.get(breaks.partition_point(|at| *at <= from)).is_some_and(|at| *at < from + mark.len());
    let anywhere = words_at(&joined, char::is_whitespace).find_map(|(at, word)| MARKS_ANYWHERE.iter().find(|mark| word.match_indices(**mark).any(|(from, _)| across(at + from, mark))).map(|mark| (*mark, word)));
    let at_a_word = || words_at(&joined, |c: char| c.is_whitespace() || WORD_ENDS.contains(c)).find_map(|(at, word)| MARKS_AT_A_WORD.iter().find(|mark| word.starts_with(**mark) && across(at, mark)).map(|mark| (*mark, word)));
    anywhere.or_else(at_a_word).map(shown)
}


/// The most bytes of an unknown atom's name that a refusal repeats.
const NAME_SHOWN_BYTES: usize = 64;

fn refused(why: impl Into<String>) -> Refusal {
    Refusal::new(words::TREE_REFUSED, why)
}

/// A token of the file itself (the view of its slot, the handle of a read, the command of an action): the wire's
/// grammar, then the bound in force, held by the same walk that holds every token of the tree.
fn token(what: &str, value: &str, bounds: &WireBounds) -> Result<(), Refusal> {
    validate_lens_token(what, value).map_err(|why| refused(why.to_string()))?;
    let as_the_wire_holds_it = LensHandleName::new(value).map_err(|why| refused(why.to_string()))?;
    check_wire_bounds(&as_the_wire_holds_it, bounds).map_err(|why| Refusal::new(words::OVER_BOUND, format!("{what}: {why}")))
}

fn role_of(role: LensHandleRole) -> ReadRole {
    match role {
        LensHandleRole::ClaimSet => ReadRole::ClaimSet,
        LensHandleRole::EntitySet => ReadRole::EntitySet,
        LensHandleRole::Timeline => ReadRole::Timeline,
        LensHandleRole::QueryResult => ReadRole::QueryResult,
        LensHandleRole::ActionTarget => ReadRole::ActionTarget,
    }
}

/// Every node of the tree's JSON, from the root: a walk with a stack of its own, so a deep tree uses no call stack.
fn each_node(tree: &Value, mut visit: impl FnMut(&Value) -> Result<(), Refusal>) -> Result<(), Refusal> {
    let mut stack: Vec<&Value> = tree.get("root").into_iter().collect();
    while let Some(node) = stack.pop() {
        visit(node)?;
        stack.extend(node.get("children").and_then(Value::as_array).into_iter().flatten());
    }
    Ok(())
}

/// An atom that is not of the closed set does not decode; this names it first, with the pack's own word.
fn unknown_atom(tree: &Value) -> Result<(), Refusal> {
    each_node(tree, |node| match node.get("atom").and_then(|atom| atom.get("kind")).and_then(Value::as_str) {
        Some(kind) if !GENERATED_LENS_ATOM_KINDS.contains(&kind) => {
            let shown = cut(kind, NAME_SHOWN_BYTES);
            Err(Refusal::new(words::UNKNOWN_ATOM, format!("the atom `{shown}` is not of the closed set of atoms")))
        }
        _ => Ok(()),
    })
}

/// Exact lowercase prefix of a standalone semantic theme token leaf (`token:<role>`).
const THEME_TOKEN_PREFIX: &str = "token:";
/// Maximum byte length of `<role>` in a standalone `token:<role>` leaf.
const THEME_TOKEN_ROLE_MAX_BYTES: usize = 64;

/// Whether `text` is an exact, standalone, well-formed theme token leaf (`token:<role>`).
fn is_theme_token(text: &str) -> bool {
    let Some(role) = text.strip_prefix(THEME_TOKEN_PREFIX) else {
        return false;
    };
    let bytes = role.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= THEME_TOKEN_ROLE_MAX_BYTES
        && bytes[0].is_ascii_alphanumeric()
        && !role.contains("..")
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// No string of the tree holds an address, a script or a network call.
pub(crate) fn address_in_leaf(tree: &Value) -> Result<(), Refusal> {
    let mut stack = vec![tree];
    while let Some(value) = stack.pop() {
        match value {
            Value::String(text) => {
                if is_theme_token(text) {
                    continue;
                }
                let marked = address_mark(text).or_else(|| {
                    text.starts_with(THEME_TOKEN_PREFIX)
                        .then(|| (MARK_SCHEME, cut(text, WORD_SHOWN_BYTES).to_string()))
                });
                if let Some((mark, word)) = marked {
                    return Err(Refusal::new(words::ADDRESS_IN_LEAF, format!("a leaf of the tree holds `{mark}` in the word `{word}`: an address, a script or a network call is refused while the Setting {} is on", keys::REFUSE_ADDRESSES_IN_LEAVES)));
                }
            }
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => stack.extend(fields.values()),
            _ => {}
        }
    }
    Ok(())
}

/// A text block's literal of any length is carried whole, as spans framed in order at the bound in force (the old
/// wire's fix 11257: never refused for its length). The decode frames at a fixed bound, since it cannot be handed
/// the Setting; this frames at the Setting's value first, wherever a text block sits (a tree, a render, a segment).
pub(crate) fn reframe_literals(json: &mut Value, text_max: usize) -> Result<(), Refusal> {
    if text_max == usize::MAX {
        return Ok(());
    }
    let mut stack = vec![json];
    while let Some(value) = stack.pop() {
        match value {
            Value::Object(fields) => {
                if fields.get("kind").and_then(Value::as_str) == Some("text_block")
                    && let Some(Value::Array(spans)) =
                        fields.get_mut("props").and_then(|props| props.get_mut("spans"))
                {
                    let long = |span: &Value| {
                        span.get("type").and_then(Value::as_str) == Some("literal")
                            && span
                                .get("value")
                                .and_then(Value::as_str)
                                .is_some_and(|text| text.len() > text_max)
                    };
                    if spans.iter().any(long) {
                        let mut reframed = Vec::with_capacity(spans.len());
                        for span in std::mem::take(spans) {
                            if let Some(text) =
                                span.get("value").and_then(Value::as_str).filter(|_| long(&span))
                            {
                                let frames = LensText::try_frames(text, text_max).map_err(|why| {
                                    Refusal::new(words::OVER_BOUND, why.to_string())
                                })?;
                                reframed.extend(frames.iter().map(|frame| {
                                    serde_json::json!({
                                        "type": "literal",
                                        "value": frame.as_str()
                                    })
                                }));
                            } else {
                                reframed.push(span);
                            }
                        }
                        *spans = reframed;
                    }
                }
                stack.extend(fields.values_mut());
            }
            Value::Array(items) => stack.extend(items.iter_mut()),
            _ => {}
        }
    }
    Ok(())
}

/// Checks a file: its tree decodes as the closed set and is within the bounds, every handle an atom binds is a read
/// the file names in the same role, and every command of a control is an action the file names.
pub(crate) fn check(
    file: &LensFile,
    policy: impl Into<LensLimits>,
    refuse_addresses: bool,
) -> Result<CheckedFile, Refusal> {
    let limits = policy.into();
    let bounds = &limits.wire;
    let bytes = file.tree.len() + file.intent.len() + file.reads.iter().map(|read| read.args.len()).sum::<usize>() + file.actions.iter().map(|action| action.input.len()).sum::<usize>();
    limits.file(bytes, file.reads.len() + file.actions.len())?;
    let mut json: Value = serde_json::from_str(&file.tree).map_err(|why| refused(format!("the tree is not JSON: {why}")))?;
    unknown_atom(&json)?;
    if refuse_addresses {
        address_in_leaf(&json)?;
    }
    reframe_literals(&mut json, bounds.text_max)?;
    let lens: GeneratedLens =
        serde_json::from_value(json).map_err(|why| refused(why.to_string()))?;
    check_decoded(file, lens, &limits)
}

/// Zero-allocation byte counter for validating serialized tree size against `lens.file_bytes_max`.
struct CountWriter(usize);

impl std::io::Write for CountWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len());
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Checks a programmatically constructed lens (such as the default view) without JSON
/// round-tripping through `serde_json::to_string` -> `Value` -> `GeneratedLens`.
pub(crate) fn check_built(
    file: &LensFile,
    lens: GeneratedLens,
    policy: impl Into<LensLimits>,
) -> Result<CheckedFile, Refusal> {
    let limits = policy.into();
    let mut counter = CountWriter(0);
    serde_json::to_writer(&mut counter, &lens)
        .map_err(|why| refused(format!("the tree does not encode: {why}")))?;
    let bytes = counter.0
        + file.intent.len()
        + file.reads.iter().map(|read| read.args.len()).sum::<usize>()
        + file
            .actions
            .iter()
            .map(|action| action.input.len())
            .sum::<usize>();
    limits.file(bytes, file.reads.len() + file.actions.len())?;
    check_decoded(file, lens, &limits)
}

fn check_decoded(
    file: &LensFile,
    lens: GeneratedLens,
    limits: &LensLimits,
) -> Result<CheckedFile, Refusal> {
    let bounds = &limits.wire;
    limits
        .check(&lens)
        .map_err(|why| Refusal::new(words::OVER_BOUND, why.to_string()))?;
    token("the view of a slot", &file.slot.view, bounds)?;

    let mut declared: BTreeMap<&str, ReadRole> = BTreeMap::new();
    for read in &file.reads {
        token("the handle of a read", &read.handle, bounds)?;
        if declared.insert(&read.handle, read.role).is_some() {
            return Err(refused(format!("the read {} is named twice", read.handle)));
        }
    }
    let mut commands: BTreeSet<&str> = BTreeSet::new();
    for action in &file.actions {
        token("the command of an action", &action.command, bounds)?;
        if !commands.insert(&action.command) {
            return Err(refused(format!("the action {} is named twice", action.command)));
        }
    }

    let mut referenced: BTreeSet<String> = BTreeSet::new();
    let mut atoms: BTreeMap<&'static str, u32> = BTreeMap::new();
    let mut stack = vec![lens.root()];
    while let Some(node) = stack.pop() {
        *atoms.entry(node.atom.primitive().as_str()).or_default() += 1;
        for binding in &node.bindings {
            match declared.get(binding.name.as_str()) {
                Some(role) if *role == role_of(binding.role) => {}
                Some(_) => return Err(refused(format!("the atom {} binds {} in another role than the file's read", node.id.as_str(), binding.name.as_str()))),
                None => return Err(refused(format!("the atom {} binds {}, and the file names no such read", node.id.as_str(), binding.name.as_str()))),
            }
        }
        let bar = node.atom.result_set_payload().into_iter().flat_map(|set| set.action_bar.iter().map(|id| id.as_str()));
        for command in node.atom.action().map(|action| action.command.as_str()).into_iter().chain(bar) {
            if !commands.contains(command) {
                return Err(refused(format!("the atom {} triggers {command}, and the file names no such action", node.id.as_str())));
            }
        }
        if let Some(set) = node.atom.result_set_payload() {
            referenced.extend(set.rows.iter().map(|row| row.target_handle.as_str().to_string()));
            if let GeneratedUiResultSetSelectAll::WithinFilter { predicate_handle } = &set.select_all {
                referenced.insert(predicate_handle.as_str().to_string());
            }
        }
        stack.extend(&node.children);
    }

    let mut reads = file.reads.clone();
    reads.sort();
    let referenced: Vec<String> = referenced.into_iter().collect();
    // What a control resolves to is part of what a version does: two versions that bind a command to another verb or
    // another input never have one fingerprint. Sorted: the order a file names its actions in is no difference.
    let mut actions = file.actions.clone();
    actions.sort();
    let fingerprint = Id::of(PURPOSE_FINGERPRINT, &[b"reads", &plain(&reads), &plain(&referenced), b"actions", &plain(&actions)]);
    let atoms = atoms.into_iter().map(|(primitive, count)| AtomCount { primitive: primitive.to_string(), count }).collect();
    Ok(CheckedFile { lens, fingerprint, reads, referenced, atoms })
}

/// The postcard bytes of plain data.
fn plain<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

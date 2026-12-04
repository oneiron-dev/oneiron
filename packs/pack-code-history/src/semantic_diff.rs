// PORTED FROM crates/oneiron/src/code_symbol/semantic_diff.rs @ fc850abbb26
//! Content-addressed semantic changes. Text output is only a rendering of this list.

//!
//! Brought as it was but for three things: the error type; the content hash, which is the core's plain
//! file hash in place of the old SHA-256 (one place for each mechanism); and the line of a unit's start,
//! read from one line index instead of counting the newlines before it again for every unit.

use crate::code_refusal::CodeRefusal;
use crate::line_index::LineIndex;
use crate::repository_path::check_repository_path;
use core_pack_api::base::fingerprint::file_hash;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, CodeRefusal>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeContentVersion {
    pub content_hash: [u8; 32],
    pub text: String,
    pub start_line: u32,
    pub end_line: u32,
    /// The byte ranges of the source the text was cut from, in source order:
    /// one for a definition, one per block for an impl joined from several
    /// places (FIX 9720). Blame reads these, never whole lines.
    pub byte_spans: Vec<(usize, usize)>,
}

/// The unit holding the root's unnamed source (imports, attributes, macro
/// calls). It spans the whole file, so it is never an embedding range.
pub const FILE_RESIDUAL_UNIT: &str = "file-residual";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSemanticChange {
    pub path: String,
    /// Qualified syntax identity; non-Rust sources use the file as the unit.
    pub symbol: String,
    pub before: Option<CodeContentVersion>,
    pub after: Option<CodeContentVersion>,
}

/// Compare definitions by identity and content, not by where their lines moved.
/// A rename is a removal and an addition, never an inferred provenance transfer.
pub fn semantic_code_diff(path: &str, old: &str, new: &str) -> Result<Vec<CodeSemanticChange>> {
    check_repository_path(path)?;
    Ok(changed_units(path, &units(path, old)?, &units(path, new)?))
}

/// [`semantic_code_diff`] with each side one whole-file unit, whatever the
/// language (FIX 8967): for a projection of a file (a sealed placeholder or
/// a masked copy), which is no source a syntax parser may judge.
pub fn whole_file_code_diff(path: &str, old: &str, new: &str) -> Result<Vec<CodeSemanticChange>> {
    check_repository_path(path)?;
    Ok(changed_units(path, &file_units(old)?, &file_units(new)?))
}

/// The units whose content differs between two sides, by identity.
fn changed_units(path: &str, before: &Units, after: &Units) -> Vec<CodeSemanticChange> {
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let left = before.get(key);
            let right = after.get(key);
            if left.map(|v| &v.0) == right.map(|v| &v.0) {
                return None;
            }
            Some(CodeSemanticChange {
                path: path.to_owned(),
                symbol: key.clone(),
                before: left.map(|v| v.1.clone()),
                after: right.map(|v| v.1.clone()),
            })
        })
        .collect()
}

/// Render only the supplied semantic changes. No independent text differ runs.
pub fn render_code_semantic_diff(changes: &[CodeSemanticChange]) -> String {
    let mut out = String::new();
    for change in changes {
        out.push_str(&format!("@@ {}::{} @@\n", change.path, change.symbol));
        for (prefix, version) in [("-", &change.before), ("+", &change.after)] {
            if let Some(version) = version {
                out.push_str(&format!(
                    "{prefix} hash:{}\n",
                    core_pack_api::base::hex::encode(&version.content_hash)
                ));
                for line in version.text.split_inclusive('\n') {
                    out.push_str(prefix);
                    out.push_str(line);
                    if !line.ends_with('\n') {
                        out.push_str("\n\\ No newline at end of unit\n");
                    }
                }
            }
        }
    }
    out
}

pub fn code_text_diff(path: &str, old: &str, new: &str) -> Result<String> {
    Ok(render_code_semantic_diff(&semantic_code_diff(
        path, old, new,
    )?))
}

/// The unit's exact Unicode scalar spans in `text`, one per byte span its version was cut from: a definition
/// that shares a line with a sibling, or an impl joined from several places, is blamed for its own text only
/// (FIX 9720). Ported from `crates/oneiron/src/code_symbol/document_view.rs` lines 161 to 177.
pub fn unit_char_spans(text: &str, version: &CodeContentVersion) -> Vec<(usize, usize)> {
    let (mut byte, mut chars) = (0, 0);
    let mut spans = Vec::with_capacity(version.byte_spans.len());
    for &(start, end) in &version.byte_spans {
        // Spans are in source order and were cut from this very text.
        chars += text.get(byte..start).map_or(0, |gap| gap.chars().count());
        let first = chars;
        chars += text.get(start..end).map_or(0, |unit| unit.chars().count());
        spans.push((first, chars));
        byte = byte.max(end);
    }
    spans
}

type Units = BTreeMap<String, ([u8; 32], CodeContentVersion)>;

/// `source` as one unit, `file`: a non-Rust source's, or any projection's.
fn file_units(source: &str) -> Result<Units> {
    let mut units = Units::new();
    if !source.is_empty() {
        insert(
            &mut units,
            "file".into(),
            source,
            source,
            (1, source.lines().count().max(1) as u32),
            vec![(0, source.len())],
        )?;
    }
    Ok(units)
}

fn units(path: &str, source: &str) -> Result<Units> {
    if !path.ends_with(".rs") {
        return file_units(source);
    }
    let mut units = Units::new();
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|_| invalid())?;
    let tree = parser.parse(source, None).ok_or_else(invalid)?;
    if tree.root_node().has_error() {
        return Err(invalid());
    }
    let mut implementations = BTreeMap::new();
    let lines = LineIndex::new(source);
    collect(
        tree.root_node(),
        source,
        &lines,
        &mut units,
        &mut implementations,
    )?;
    for (key, mut blocks) in implementations {
        // Block order is not an identity. Keep all headers/attributes, with
        // method bodies removed from comparison and retained in child units.
        blocks.sort_by(|a, b| a.own.cmp(&b.own).then_with(|| a.text.cmp(&b.text)));
        let own = blocks
            .iter()
            .map(|b| b.own.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let text = blocks
            .iter()
            .map(|b| b.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let start = blocks.iter().map(|b| b.start).min().ok_or_else(invalid)?;
        let end = blocks.iter().map(|b| b.end).max().ok_or_else(invalid)?;
        let mut spans: Vec<_> = blocks.iter().map(|b| b.span).collect();
        spans.sort_unstable();
        insert(&mut units, key, &text, &own, (start, end), spans)?;
    }
    Ok(units)
}

struct ImplBlock {
    own: String,
    text: String,
    start: u32,
    end: u32,
    span: (usize, usize),
}

fn invalid() -> CodeRefusal {
    CodeRefusal::InvalidSource("ambiguous or invalid semantic source")
}

fn insert(
    units: &mut Units,
    key: String,
    text: &str,
    own: &str,
    (start_line, end_line): (u32, u32),
    byte_spans: Vec<(usize, usize)>,
) -> Result<()> {
    let value = (
        file_hash(own.as_bytes()),
        CodeContentVersion {
            content_hash: file_hash(text.as_bytes()),
            text: text.to_owned(),
            start_line,
            end_line,
            byte_spans,
        },
    );
    if units.insert(key, value).is_some() {
        return Err(invalid());
    }
    Ok(())
}

fn identity(node: tree_sitter::Node<'_>, source: &str) -> Option<String> {
    if matches!(node.kind(), "attribute_item" | "inner_attribute_item") {
        return None;
    }
    // A macro_rules definition is a unit of its own, as embedding selection
    // reads it, not a part of the file residual (FIX 9719).
    if node.kind().ends_with("_item")
        || matches!(node.kind(), "function_signature_item" | "macro_definition")
    {
        let name = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("type"));
        let name = name.map_or(node.kind(), |n| &source[n.byte_range()]);
        let trait_name = node
            .child_by_field_name("trait")
            .map(|n| &source[n.byte_range()]);
        let mut key = match trait_name {
            Some(trait_name) => format!("{}:{} for {}", node.kind(), trait_name, name),
            None => format!("{}:{}", node.kind(), name),
        };
        // Source capture sees every configuration, not just this host's build.
        // Conditional siblings have distinct identities even when they name the
        // same method. Conditions on an impl/module also qualify its children.
        let mut conditions = Vec::new();
        let mut previous = node.prev_named_sibling();
        while let Some(attribute) = previous {
            match attribute.kind() {
                "line_comment" | "block_comment" => {}
                "attribute_item" => {
                    if let Some(name) = attribute.named_child(0).and_then(|n| n.named_child(0))
                        && matches!(&source[name.byte_range()], "cfg" | "cfg_attr")
                    {
                        conditions.push(&source[attribute.byte_range()]);
                    }
                }
                _ => break,
            }
            previous = attribute.prev_named_sibling();
        }
        conditions.sort_unstable();
        for condition in conditions {
            key.push_str(condition);
        }
        return Some(key);
    }
    None
}

// Remove child definitions from the parent's comparison bytes. Changing a
// method does not also report its unchanged impl header as a second change.
//
// The walk is an explicit post-order frame stack, never native recursion:
// how deeply a source nests decides how many frames are held, not how deep
// the caller's thread stack goes. Output and unit order match the
// recursive walk exactly.
fn collect(
    node: tree_sitter::Node<'_>,
    source: &str,
    lines: &LineIndex,
    units: &mut Units,
    implementations: &mut BTreeMap<String, Vec<ImplBlock>>,
) -> Result<String> {
    let Some(root) = open_frame(node, source, "") else {
        return Ok(String::new());
    };
    let mut stack = vec![root];
    loop {
        let Some(frame) = stack.last_mut() else {
            return Err(invalid());
        };
        if let Some(&child) = frame.children.get(frame.next) {
            frame.next += 1;
            let gap = &source[frame.end..child.start_byte()];
            if frame.node.kind() != "source_file" || !gap.trim().is_empty() {
                frame.own.push_str(gap);
            }
            match open_frame(child, source, &frame.child_scope) {
                Some(opened) => stack.push(opened),
                None => frame.end = child.end_byte(),
            }
            continue;
        }
        let Some(done) = stack.pop() else {
            return Err(invalid());
        };
        let done_end = done.node.end_byte();
        let residual = close_frame(done, source, lines, units, implementations)?;
        match stack.last_mut() {
            Some(parent) => {
                parent.own.push_str(&residual);
                parent.end = done_end;
            }
            None => return Ok(residual),
        }
    }
}

/// One node of the `collect` walk whose children are still being folded
/// into its own comparison bytes.
struct CollectFrame<'tree> {
    node: tree_sitter::Node<'tree>,
    name: Option<String>,
    key: Option<String>,
    /// The scope this node's children are qualified by.
    child_scope: String,
    own: String,
    end: usize,
    children: Vec<tree_sitter::Node<'tree>>,
    next: usize,
}

/// `None` is a comment or attribute that belongs to the next definition:
/// it contributes no residual bytes and its children are not walked.
fn open_frame<'tree>(
    node: tree_sitter::Node<'tree>,
    source: &str,
    scope: &str,
) -> Option<CollectFrame<'tree>> {
    if matches!(
        node.kind(),
        "line_comment" | "block_comment" | "attribute_item" | "inner_attribute_item"
    ) {
        let mut next = node.next_named_sibling();
        while let Some(sibling) = next {
            if identity(sibling, source).is_some() {
                return None;
            }
            if !matches!(
                sibling.kind(),
                "line_comment" | "block_comment" | "attribute_item" | "inner_attribute_item"
            ) {
                break;
            }
            next = sibling.next_named_sibling();
        }
    }
    let name = identity(node, source);
    let key = name.as_ref().map(|n| {
        if scope.is_empty() {
            n.clone()
        } else {
            format!("{scope}::{n}")
        }
    });
    let child_scope = key.clone().unwrap_or_else(|| scope.to_owned());
    let mut cursor = node.walk();
    let children = node.children(&mut cursor).collect();
    Some(CollectFrame {
        node,
        name,
        key,
        child_scope,
        own: String::new(),
        end: node.start_byte(),
        children,
        next: 0,
    })
}

/// Every child is folded in: add the tail, file the unit and hand back the
/// residual the parent keeps in its own bytes.
fn close_frame(
    frame: CollectFrame<'_>,
    source: &str,
    lines: &LineIndex,
    units: &mut Units,
    implementations: &mut BTreeMap<String, Vec<ImplBlock>>,
) -> Result<String> {
    let CollectFrame {
        node,
        name,
        key,
        mut own,
        end,
        ..
    } = frame;
    let tail = &source[end..node.end_byte()];
    if node.kind() != "source_file" || !tail.trim().is_empty() {
        own.push_str(tail);
    }
    if let (Some(key), Some(name)) = (key, name) {
        let start = crate::rust_symbols::doc_context_start_byte(node, source);
        let comparison = format!("{}{}", &source[start..node.start_byte()], own);
        let start_line = lines.newlines_before(start) as u32 + 1;
        if node.kind() == "impl_item" {
            implementations.entry(key).or_default().push(ImplBlock {
                own: comparison,
                text: source[start..node.end_byte()].to_owned(),
                start: start_line,
                end: node.end_position().row as u32 + 1,
                span: (start, node.end_byte()),
            });
        } else {
            insert(
                units,
                key,
                &source[start..node.end_byte()],
                &comparison,
                (start_line, node.end_position().row as u32 + 1),
                vec![(start, node.end_byte())],
            )?;
        }
        // Conditional identity is already retained by the definition's unit.
        // Do not make condition ordering change its parent's residual bytes.
        let residual_name = name.split("#[").next().unwrap_or(&name);
        Ok(format!("<{residual_name}>"))
    } else {
        if node.kind() == "source_file" && !own.trim().is_empty() {
            // The root residual contains imports, attributes and other source
            // facts that must not disappear merely because they lack a name.
            let residual = own.trim();
            insert(
                units,
                FILE_RESIDUAL_UNIT.into(),
                source,
                residual,
                (1, source.lines().count().max(1) as u32),
                vec![(0, source.len())],
            )?;
        }
        Ok(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(changes: &[CodeSemanticChange]) -> Vec<&str> {
        changes.iter().map(|c| c.symbol.as_str()).collect()
    }

    #[test]
    fn a_changed_method_is_one_change_and_its_impl_header_is_not() {
        let old = "struct S;\nimpl S {\n    fn m(&self) -> u8 { 1 }\n    fn n(&self) {}\n}\n";
        let new = "struct S;\nimpl S {\n    fn m(&self) -> u8 { 2 }\n    fn n(&self) {}\n}\n";
        let changes = semantic_code_diff("src/s.rs", old, new).unwrap();
        assert_eq!(symbols(&changes), vec!["impl_item:S::function_item:m"]);
        let after = changes[0].after.as_ref().unwrap();
        assert_eq!((after.start_line, after.end_line), (3, 3));
        assert_eq!(after.content_hash, file_hash(after.text.as_bytes()));
    }

    /// A rename is a removal and an addition, never a moved provenance.
    #[test]
    fn a_rename_is_a_removal_and_an_addition() {
        let changes = semantic_code_diff("a.rs", "fn old() {}\n", "fn new() {}\n").unwrap();
        // The residual names its definitions (`<function_item:old>`), so it changes as well.
        assert_eq!(symbols(&changes), vec![FILE_RESIDUAL_UNIT, "function_item:new", "function_item:old"]);
        assert!(changes[1].before.is_none() && changes[1].after.is_some());
        assert!(changes[2].before.is_some() && changes[2].after.is_none());
    }

    /// FIX 9720: an impl written in several blocks is one unit whose byte spans are each block's, in order.
    #[test]
    fn an_impl_in_several_blocks_is_one_unit_with_each_blocks_span() {
        let new = "struct S;\nimpl S { fn a() {} }\nfn between() {}\nimpl S { fn b() {} }\n";
        let changes = semantic_code_diff("a.rs", "", new).unwrap();
        let unit = changes.iter().find(|c| c.symbol == "impl_item:S").unwrap();
        let spans = &unit.after.as_ref().unwrap().byte_spans;
        assert_eq!(spans.len(), 2);
        assert_eq!(&new[spans[0].0..spans[0].1], "impl S { fn a() {} }");
        assert_eq!(&new[spans[1].0..spans[1].1], "impl S { fn b() {} }");
        // Moving the blocks apart does not change the unit: block order is no identity.
        let swapped = "struct S;\nimpl S { fn b() {} }\nfn between() {}\nimpl S { fn a() {} }\n";
        let moved = semantic_code_diff("a.rs", new, swapped).unwrap();
        assert!(!symbols(&moved).contains(&"impl_item:S"), "{:?}", symbols(&moved));
    }

    /// FIX 9719: a macro_rules definition is a unit of its own, not part of the file residual.
    #[test]
    fn a_macro_definition_is_its_own_unit() {
        let changes = semantic_code_diff("a.rs", "macro_rules! m { () => {} }\n", "macro_rules! m { () => { 1 } }\n").unwrap();
        assert_eq!(symbols(&changes), vec!["macro_definition:m"]);
    }

    /// FIX 8967: a projection of a file (a placeholder, a masked copy) is diffed as one whole-file unit,
    /// whatever its language; no parser judges it.
    #[test]
    fn a_projection_is_one_whole_file_unit() {
        let changes = whole_file_code_diff("a.rs", "<sealed>", "fn a() {}\n").unwrap();
        assert_eq!(symbols(&changes), vec!["file"]);
        assert_eq!(changes[0].after.as_ref().unwrap().byte_spans, vec![(0, 10)]);
        assert!(whole_file_code_diff("a.rs", "x", "x").unwrap().is_empty());
        // A text that is no Rust is refused by the syntax diff, not guessed at.
        assert_eq!(semantic_code_diff("a.rs", "", "fn ( {"), Err(invalid()));
    }

    #[test]
    fn conditional_siblings_are_distinct_units_and_imports_are_the_residual() {
        let old = "use a::b;\n#[cfg(unix)]\nfn f() { 1; }\n#[cfg(windows)]\nfn f() { 2; }\n";
        let new = "use a::c;\n#[cfg(unix)]\nfn f() { 1; }\n#[cfg(windows)]\nfn f() { 3; }\n";
        let changes = semantic_code_diff("a.rs", old, new).unwrap();
        assert_eq!(symbols(&changes), vec![FILE_RESIDUAL_UNIT, "function_item:f#[cfg(windows)]"]);
        // Without the conditions the two are one identity twice: ambiguous, refused.
        assert_eq!(semantic_code_diff("a.rs", "", "fn f() {}\nfn f() {}\n"), Err(invalid()));
    }

    #[test]
    fn a_source_that_is_not_rust_is_one_file_unit_and_the_path_is_checked() {
        let changes = semantic_code_diff("notes.txt", "a\n", "b\n").unwrap();
        assert_eq!(symbols(&changes), vec!["file"]);
        assert!(semantic_code_diff("/abs.rs", "", "").is_err());
    }

    /// FIX 9720: an impl joined from two blocks is blamed for the characters of its two blocks only, counted
    /// in characters, not bytes.
    #[test]
    fn a_unit_is_blamed_for_its_own_characters_only() {
        let new = "struct É;\nimpl É { fn a() {} }\nfn between() {}\nimpl É { fn b() {} }\n";
        let changes = semantic_code_diff("a.rs", "", new).unwrap();
        let unit = changes.iter().find(|c| c.symbol == "impl_item:É").unwrap();
        let spans = unit_char_spans(new, unit.after.as_ref().unwrap());
        let chars: Vec<char> = new.chars().collect();
        let texts: Vec<String> = spans.iter().map(|(s, e)| chars[*s..*e].iter().collect()).collect();
        assert_eq!(texts, ["impl É { fn a() {} }", "impl É { fn b() {} }"]);
    }

    #[test]
    fn the_rendering_is_only_the_list() {
        let changes = semantic_code_diff("a.rs", "fn a() {}", "fn a() { 1 }").unwrap();
        let text = render_code_semantic_diff(&changes);
        let hash = core_pack_api::base::hex::encode(&file_hash(b"fn a() {}"));
        assert!(text.starts_with(&format!("@@ a.rs::function_item:a @@\n- hash:{hash}\n-fn a() {{}}\n\\ No newline at end of unit\n")), "{text}");
        assert!(text.contains("+fn a() { 1 }\n"));
        assert_eq!(code_text_diff("a.rs", "fn a() {}", "fn a() { 1 }").unwrap(), text);
    }
}

// PORTED FROM crates/oneiron/src/code_symbol/rust_source.rs @ fc850abbb26
//! Rust definitions, the names each one mentions and the pairs the derived graph is made of, read from one
//! source text with the tree-sitter Rust grammar. Ids, edges, chunks and their hashes are the spine's: this
//! module hands back plain spans, names and index pairs. Every walk keeps an explicit stack, so how deeply a
//! source nests never becomes native stack depth.

use std::collections::HashMap;
use std::ops::Range;

use crate::code_refusal::CodeRefusal;
use crate::line_index::LineIndex;
use crate::repository_path::{SYMBOL_NAME_MAX_BYTES, check_repository_path, check_text_field};

/// The source kind a Rust symbol's session names (`rust:<repository identity>`).
pub const RUST_SOURCE_KIND: &str = "rust";
/// The weight of a Mentions edge: a definition names another in its body.
pub const MENTIONS_EDGE_WEIGHT: f32 = 0.6;
/// The weight of an Attached edge between two definitions next to each other in one file.
pub const ADJACENT_EDGE_WEIGHT: f32 = 0.2;

/// One Rust definition of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustDefinition {
    pub name: String,
    /// `function`, `struct`, `enum`, `trait`, `module`, `const`, `static`, `type`, `macro` or `impl`.
    pub kind: &'static str,
    /// How many definitions of the same name and kind the walk of this file met before (FIX 7809).
    pub ordinal: u32,
    /// From the first comment or attribute that belongs to it to its end: the text of its unit.
    pub text_range: Range<usize>,
    /// The definition's own node.
    pub node_range: Range<usize>,
    /// Its name (or for an impl its type); the node itself when it has neither.
    pub name_range: Range<usize>,
    /// 1-based lines of `text_range`'s start and of the node's last row.
    pub start_line: u32,
    pub end_line: u32,
    /// The names it refers to inside its node, each once, in the order of the walk; its own name is not one.
    pub mentions: Vec<String>,
}

/// Whether `path` is read with the Rust grammar.
pub fn is_rust_source_path(path: &str) -> bool {
    path.ends_with(".rs")
}

/// Every definition of `source`, in the walk's pre-order, with what each one mentions.
///
/// # Errors
/// A path [`check_repository_path`] refuses, a source the grammar does not parse, a definition name that
/// [`check_text_field`] refuses (longer than [`SYMBOL_NAME_MAX_BYTES`], untrimmed, with a control character),
/// more definitions or lines than `u32` counts.
pub fn parse_rust_definitions(path: &str, source: &str) -> Result<Vec<RustDefinition>, CodeRefusal> {
    check_repository_path(path)?;
    let tree = parse_rust_source(source)?;
    let lines = LineIndex::new(source);
    let mut definitions = Vec::new();
    let mut ordinals = HashMap::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if let Some((name, kind)) = rust_definition_identity(node, source)? {
            check_text_field(&name, SYMBOL_NAME_MAX_BYTES, "symbol name")?;
            if u32::try_from(definitions.len()).is_err() {
                return Err(CodeRefusal::InvalidSource("tree-sitter chunk index exceeds u32"));
            }
            let ordinal = next_ordinal(&mut ordinals, &name, kind);
            let (text_range, start_line, end_line) = definition_text_and_lines(node, source, &lines)?;
            let name_range = rust_definition_name_range(node).unwrap_or(node.byte_range());
            let mentions = mentioned_names(node, name_range.clone(), source)?;
            definitions.push(RustDefinition {
                name,
                kind,
                ordinal,
                text_range,
                node_range: node.byte_range(),
                name_range,
                start_line,
                end_line,
                mentions,
            });
        }
        push_children(node, &mut stack);
    }
    Ok(definitions)
}

/// The definitions of `source` that hold a changed line no inner definition covers: the definitions an edit
/// changed, for the index to embed again. `changed_lines` are 0-based, end-exclusive line ranges. Every
/// definition still counts toward the ordinals, changed or not, as [`parse_rust_definitions`] counts them.
/// They are ordered by start line, end line, name, kind, then text offset.
///
/// # Errors
/// As [`parse_rust_definitions`].
pub fn changed_rust_definitions(
    path: &str,
    source: &str,
    changed_lines: &[Range<usize>],
) -> Result<Vec<RustDefinition>, CodeRefusal> {
    check_repository_path(path)?;
    let tree = parse_rust_source(source)?;
    let lines = LineIndex::new(source);
    let mut changed = Vec::new();
    let mut ordinals = HashMap::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if let Some((name, kind)) = rust_definition_identity(node, source)? {
            let ordinal = next_ordinal(&mut ordinals, &name, kind);
            let (text_range, start_line, end_line) = definition_text_and_lines(node, source, &lines)?;
            if definition_has_uncovered_changed_lines(node, source, &lines, start_line, end_line, changed_lines)? {
                let name_range = rust_definition_name_range(node).unwrap_or(node.byte_range());
                let mentions = mentioned_names(node, name_range.clone(), source)?;
                changed.push(RustDefinition {
                    name,
                    kind,
                    ordinal,
                    text_range,
                    node_range: node.byte_range(),
                    name_range,
                    start_line,
                    end_line,
                    mentions,
                });
            }
        }
        push_children(node, &mut stack);
    }
    changed.sort_by(|left, right| {
        (left.start_line, left.end_line, &left.name, left.kind, left.text_range.start).cmp(&(
            right.start_line,
            right.end_line,
            &right.name,
            right.kind,
            right.text_range.start,
        ))
    });
    Ok(changed)
}

/// The definitions of a whole source set, by name, for the Mentions pairs: a definition mentions every
/// OTHER definition of a name it names. The pairs are asked one source at a time ([`Self::mention_targets`]),
/// so a caller writes them a batch at a time and never holds the whole same-name product (FIX 5955).
pub struct DefinitionsByName<'a> {
    by_name: HashMap<&'a str, Vec<usize>>,
}

impl<'a> DefinitionsByName<'a> {
    /// `names` are the definitions' names in their global order (files by path, each in walk order).
    pub fn new(names: impl IntoIterator<Item = &'a str>) -> DefinitionsByName<'a> {
        let mut by_name = HashMap::<&'a str, Vec<usize>>::new();
        for (index, name) in names.into_iter().enumerate() {
            by_name.entry(name).or_default().push(index);
        }
        DefinitionsByName { by_name }
    }

    /// The global indexes of the definitions the definition at `source` mentions, by the names in
    /// `mentions` (each name once, as [`RustDefinition::mentions`] holds them), in that order; never `source`.
    pub fn mention_targets<'s>(
        &'s self,
        source: usize,
        mentions: &'s [String],
    ) -> impl Iterator<Item = usize> + 's {
        mentions
            .iter()
            .filter_map(|name| self.by_name.get(name.as_str()))
            .flat_map(|targets| targets.iter().copied())
            .filter(move |target| *target != source)
    }
}

/// The Attached pairs of one file's definitions: each with its neighbour in the order of start line, end
/// line, name and kind, both ways (`(a, b)` then `(b, a)`). Indexes are into `definitions`.
pub fn adjacent_definition_pairs(definitions: &[RustDefinition]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..definitions.len()).collect();
    order.sort_by(|left, right| {
        let (l, r) = (&definitions[*left], &definitions[*right]);
        (l.start_line, l.end_line, &l.name, l.kind).cmp(&(r.start_line, r.end_line, &r.name, r.kind))
    });
    order.windows(2).flat_map(|pair| [(pair[0], pair[1]), (pair[1], pair[0])]).collect()
}

/// Where a definition's unit starts: before the comments and attributes right above it, as long as no more
/// than one blank line stands between them.
pub fn doc_context_start_byte(node: tree_sitter::Node<'_>, source: &str) -> usize {
    let mut start_byte = node.start_byte();
    let mut previous = node.prev_named_sibling();
    while let Some(candidate) = previous {
        if !is_rust_doc_context_node(candidate.kind()) {
            break;
        }
        let between = source.get(candidate.end_byte()..start_byte).unwrap_or_default();
        if between.lines().filter(|line| line.trim().is_empty()).count() > 1 {
            break;
        }
        start_byte = candidate.start_byte();
        previous = candidate.prev_named_sibling();
    }
    start_byte
}

/// The tree of `source` under the Rust grammar.
///
/// # Errors
/// The grammar refused by the parser, or no tree.
pub fn parse_rust_source(source: &str) -> Result<tree_sitter::Tree, CodeRefusal> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|_| CodeRefusal::InvalidSource("tree-sitter Rust language rejected"))?;
    parser.parse(source, None).ok_or(CodeRefusal::InvalidSource("tree-sitter Rust parse failed"))
}

/// Pushes `node`'s children so its first child pops first: the same pre-order a recursive walk visits.
fn push_children<'tree>(node: tree_sitter::Node<'tree>, stack: &mut Vec<tree_sitter::Node<'tree>>) {
    let first = stack.len();
    let mut cursor = node.walk();
    stack.extend(node.children(&mut cursor));
    stack[first..].reverse();
}

/// The ordinal the next definition named `name` of `kind` in one file takes (FIX 7809).
fn next_ordinal(seen: &mut HashMap<(String, &'static str), u32>, name: &str, kind: &'static str) -> u32 {
    let count = seen.entry((name.to_owned(), kind)).or_insert(0);
    let ordinal = *count;
    *count = count.saturating_add(1);
    ordinal
}

fn definition_text_and_lines(
    node: tree_sitter::Node<'_>,
    source: &str,
    lines: &LineIndex,
) -> Result<(Range<usize>, u32, u32), CodeRefusal> {
    let start_byte = doc_context_start_byte(node, source);
    if source.get(start_byte..node.end_byte()).is_none() {
        return Err(CodeRefusal::InvalidSource("tree-sitter definition byte range is invalid"));
    }
    let start_line = lines.line_number(start_byte).ok_or(CodeRefusal::InvalidSource("line number exceeds u32"))?;
    let end_line = tree_sitter_line_number(node.end_position().row)?;
    Ok((start_byte..node.end_byte(), start_line, end_line))
}

fn rust_definition_identity(
    node: tree_sitter::Node<'_>,
    source: &str,
) -> Result<Option<(String, &'static str)>, CodeRefusal> {
    if let Some(kind) = rust_definition_kind(node.kind())
        && let Some(name_node) = node.child_by_field_name("name")
    {
        return Ok(Some((node_text(name_node, source)?.to_owned(), kind)));
    }
    if node.kind() != "impl_item" {
        return Ok(None);
    }
    let field = |field: &str| -> Result<Option<String>, CodeRefusal> {
        node.child_by_field_name(field).map(|child| node_text(child, source).map(|t| t.trim().to_owned())).transpose()
    };
    let name = match (field("trait")?, field("type")?) {
        (Some(trait_text), Some(type_text)) if !trait_text.is_empty() && !type_text.is_empty() => {
            format!("impl {trait_text} for {type_text}")
        }
        (_, Some(type_text)) if !type_text.is_empty() => format!("impl {type_text}"),
        _ => format!("impl@{}:{}", node.start_position().row + 1, node.end_position().row + 1),
    };
    Ok(Some((name, "impl")))
}

fn rust_definition_name_range(node: tree_sitter::Node<'_>) -> Option<Range<usize>> {
    node.child_by_field_name("name").or_else(|| node.child_by_field_name("type")).map(|n| n.byte_range())
}

fn is_rust_doc_context_node(kind: &str) -> bool {
    matches!(kind, "line_comment" | "block_comment" | "attribute_item" | "inner_attribute_item")
}

fn rust_definition_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "function_item" => Some("function"),
        "struct_item" => Some("struct"),
        "enum_item" => Some("enum"),
        "trait_item" => Some("trait"),
        "mod_item" => Some("module"),
        "const_item" => Some("const"),
        "static_item" => Some("static"),
        "type_item" => Some("type"),
        "macro_definition" => Some("macro"),
        _ => None,
    }
}

/// A definition's 0-based, end-exclusive line range, from its unit's start.
fn rust_definition_line_range(
    source: &str,
    lines: &LineIndex,
    node: tree_sitter::Node<'_>,
) -> Result<Range<usize>, CodeRefusal> {
    let start_line = lines.newlines_before(doc_context_start_byte(node, source));
    let end_line = usize::try_from(tree_sitter_line_number(node.end_position().row)?)
        .map_err(|_| CodeRefusal::InvalidSource("line number exceeds usize"))?;
    Ok(start_line..end_line)
}

fn definition_has_uncovered_changed_lines(
    node: tree_sitter::Node<'_>,
    source: &str,
    lines: &LineIndex,
    start_line: u32,
    end_line: u32,
    changed_ranges: &[Range<usize>],
) -> Result<bool, CodeRefusal> {
    let start = usize::try_from(start_line.saturating_sub(1)).unwrap_or(usize::MAX);
    let end = usize::try_from(end_line).unwrap_or(usize::MAX);
    let mut uncovered: Vec<Range<usize>> = changed_ranges
        .iter()
        .filter_map(|changed| {
            let (range_start, range_end) = (changed.start.max(start), changed.end.min(end));
            (range_start < range_end).then_some(range_start..range_end)
        })
        .collect();
    if uncovered.is_empty() {
        return Ok(false);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        // A definition is subtracted whole and not descended into; the walk ends as soon as nothing is
        // left uncovered.
        let mut stack = vec![child];
        while let Some(inner) = stack.pop() {
            if rust_definition_identity(inner, source)?.is_some() {
                subtract_line_range(&mut uncovered, rust_definition_line_range(source, lines, inner)?);
            } else {
                push_children(inner, &mut stack);
            }
            if uncovered.is_empty() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// `ranges` less `covered`.
pub fn subtract_line_range(ranges: &mut Vec<Range<usize>>, covered: Range<usize>) {
    let mut remaining = Vec::with_capacity(ranges.len());
    for range in ranges.drain(..) {
        if covered.end <= range.start || covered.start >= range.end {
            remaining.push(range);
            continue;
        }
        if range.start < covered.start {
            remaining.push(range.start..covered.start);
        }
        if covered.end < range.end {
            remaining.push(covered.end..range.end);
        }
    }
    *ranges = remaining;
}

/// The identifiers inside `node`, each once in walk order, but not the node at exactly `skip` (its name).
fn mentioned_names(
    node: tree_sitter::Node<'_>,
    skip: Range<usize>,
    source: &str,
) -> Result<Vec<String>, CodeRefusal> {
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        let range = node.byte_range();
        if range == skip {
            continue;
        }
        if node.child_count() == 0 && is_reference_identifier_kind(node.kind()) {
            let text = source
                .get(range)
                .ok_or(CodeRefusal::InvalidSource("tree-sitter identifier byte range is invalid"))?;
            if !text.is_empty() && seen.insert(text) {
                names.push(text.to_owned());
            }
            continue;
        }
        push_children(node, &mut stack);
    }
    Ok(names)
}

fn is_reference_identifier_kind(kind: &str) -> bool {
    matches!(kind, "identifier" | "type_identifier" | "field_identifier")
}

fn tree_sitter_line_number(row: usize) -> Result<u32, CodeRefusal> {
    u32::try_from(row + 1).map_err(|_| CodeRefusal::InvalidSource("tree-sitter row exceeds u32"))
}

fn node_text<'a>(node: tree_sitter::Node<'_>, source: &'a str) -> Result<&'a str, CodeRefusal> {
    source.get(node.byte_range()).ok_or(CodeRefusal::InvalidSource("tree-sitter node byte range is invalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(definitions: &[RustDefinition]) -> Vec<(&str, &str, u32)> {
        definitions.iter().map(|d| (d.name.as_str(), d.kind, d.ordinal)).collect()
    }

    #[test]
    fn definitions_come_in_walk_order_with_their_comments_and_lines() {
        let source = "use std::fmt;\n\n/// Doc of a.\n#[inline]\nfn a() { b(); }\n\n\n// far away\n\nstruct S;\nimpl S { fn m(&self) {} }\nimpl fmt::Display for S { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) } }\nmacro_rules! mac { () => {} }\nmod inner { const C: u8 = 1; }\nfn b() {}\n";
        let definitions = parse_rust_definitions("src/lib.rs", source).unwrap();
        assert_eq!(
            names(&definitions),
            vec![
                ("a", "function", 0),
                ("S", "struct", 0),
                ("impl S", "impl", 0),
                ("m", "function", 0),
                ("impl fmt::Display for S", "impl", 0),
                ("fmt", "function", 0),
                ("mac", "macro", 0),
                ("inner", "module", 0),
                ("C", "const", 0),
                ("b", "function", 0),
            ]
        );
        let a = &definitions[0];
        assert!(source[a.text_range.clone()].starts_with("/// Doc of a.\n#[inline]\nfn a()"));
        assert_eq!((a.start_line, a.end_line), (3, 5));
        // Two blank lines between a comment and a definition: the comment is not its context.
        let s = &definitions[1];
        assert!(source[s.text_range.clone()].starts_with("struct S;"));
        assert_eq!(s.start_line, 10);
        assert_eq!(&source[a.name_range.clone()], "a");
        assert_eq!(&source[definitions[2].name_range.clone()], "S");
    }

    /// FIX 7809: the n-th definition of one name and kind in a file has ordinal n; another kind counts apart.
    #[test]
    fn same_name_definitions_take_ordinals_in_walk_order() {
        let source = "#[cfg(unix)]\nfn a() {}\n#[cfg(windows)]\nfn a() {}\nstruct a;\nmod m { fn a() {} }\n";
        let definitions = parse_rust_definitions("a.rs", source).unwrap();
        assert_eq!(
            names(&definitions),
            vec![("a", "function", 0), ("a", "function", 1), ("a", "struct", 0), ("m", "module", 0), ("a", "function", 2)]
        );
    }

    #[test]
    fn a_definition_mentions_each_other_name_once_and_never_its_own() {
        let source = "fn caller() { callee(); callee(); let x: Thing = Thing; caller(); }\nfn callee() {}\nstruct Thing;\n";
        let definitions = parse_rust_definitions("a.rs", source).unwrap();
        assert_eq!(definitions[0].mentions, vec!["callee", "x", "Thing", "caller"]);
        // `caller` named inside its own body is a mention by name; only the name node is skipped. The pairs
        // below never pair a definition with itself.
        let index = DefinitionsByName::new(definitions.iter().map(|d| d.name.as_str()));
        let targets: Vec<usize> = index.mention_targets(0, &definitions[0].mentions).collect();
        assert_eq!(targets, vec![1, 2]);
    }

    /// FIX 5955: the Mentions pairs of a whole source set are asked one source at a time, across files.
    #[test]
    fn mention_targets_reach_across_files_and_every_same_name_definition() {
        let one = parse_rust_definitions("a.rs", "fn f() { g(); }\n").unwrap();
        let two = parse_rust_definitions("b.rs", "fn g() {}\nmod x { fn g() {} }\n").unwrap();
        let all: Vec<&RustDefinition> = one.iter().chain(two.iter()).collect();
        let index = DefinitionsByName::new(all.iter().map(|d| d.name.as_str()));
        let targets: Vec<usize> = index.mention_targets(0, &all[0].mentions).collect();
        assert_eq!(targets, vec![1, 3]);
    }

    #[test]
    fn neighbours_in_one_file_are_paired_both_ways_in_line_order() {
        let definitions = parse_rust_definitions("a.rs", "fn z() {}\nfn y() {}\nfn x() {}\n").unwrap();
        assert_eq!(adjacent_definition_pairs(&definitions), vec![(0, 1), (1, 0), (1, 2), (2, 1)]);
        assert!(adjacent_definition_pairs(&definitions[..1]).is_empty());
    }

    /// FIX 9719: an edit selects only the definitions whose own lines changed; lines an inner definition
    /// covers belong to it, not to the impl around it; unchanged definitions still count toward ordinals.
    #[test]
    fn an_edit_selects_the_innermost_changed_definitions() {
        let source = "fn a() {}\nfn a() {}\nimpl S {\n    fn m() { 1; }\n}\n";
        let in_method = changed_rust_definitions("a.rs", source, std::slice::from_ref(&(3..4))).unwrap();
        assert_eq!(names(&in_method), vec![("m", "function", 0)]);
        let in_header = changed_rust_definitions("a.rs", source, std::slice::from_ref(&(2..3))).unwrap();
        assert_eq!(names(&in_header), vec![("impl S", "impl", 0)]);
        let second_a = changed_rust_definitions("a.rs", source, std::slice::from_ref(&(1..2))).unwrap();
        assert_eq!(names(&second_a), vec![("a", "function", 1)]);
        assert!(changed_rust_definitions("a.rs", source, &[]).unwrap().is_empty());
    }

    #[test]
    fn a_name_over_its_bound_and_a_bad_path_are_refused() {
        let long = format!("fn {}() {{}}\n", "n".repeat(SYMBOL_NAME_MAX_BYTES + 1));
        assert_eq!(parse_rust_definitions("a.rs", &long), Err(CodeRefusal::InvalidSource("symbol name")));
        let at_bound = format!("fn {}() {{}}\n", "n".repeat(SYMBOL_NAME_MAX_BYTES));
        assert_eq!(parse_rust_definitions("a.rs", &at_bound).unwrap().len(), 1);
        assert!(parse_rust_definitions("../a.rs", "fn a() {}").is_err());
    }

    /// The walks keep their own stack: a deeply nested source is read without native recursion.
    #[test]
    fn deep_nesting_is_walked_without_recursion() {
        let depth = 5_000;
        let source = format!("fn deep() {{ {}{} }}\nfn after() {{}}\n", "{".repeat(depth), "}".repeat(depth));
        let definitions = parse_rust_definitions("a.rs", &source).unwrap();
        assert_eq!(names(&definitions), vec![("deep", "function", 0), ("after", "function", 0)]);
    }

    #[test]
    fn subtracting_a_covered_range_splits_and_drops() {
        let mut ranges = vec![0..10, 20..30];
        subtract_line_range(&mut ranges, 5..25);
        assert_eq!(ranges, vec![0..5, 25..30]);
        subtract_line_range(&mut ranges, 0..30);
        assert!(ranges.is_empty());
    }
}

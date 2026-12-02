// PORTED FROM crates/oneiron/src/code_symbol/cjs_source.rs @ fc850abbb26
//! CommonJS sources read with the full grammar (oxc): their declarations and the lexical relations between
//! them (a read of a binding, a call of it, a `require` of another captured file). oxc's binding ids tell
//! shadowed names, parameters and scopes apart; a call names the lexical callee, not a run. Ids, edges and
//! their weights are the spine's: this module gives symbols and index pairs.

use std::collections::HashMap;
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::Expression};
use oxc_parser::Parser;
use oxc_semantic::{NodeId, Semantic, SemanticBuilder, SymbolId};
use oxc_span::{GetSpan, SourceType, Span};

use crate::code_refusal::CodeRefusal;
use crate::line_index::LineIndex;
use crate::repository_path::check_repository_path;

/// The source kind a CommonJS symbol's session names (`cjs:<repository identity>`).
pub const CJS_SOURCE_KIND: &str = "cjs";
/// The name of the symbol that stands for a whole file; it is always symbol 0 of a [`CjsFile`].
pub const CJS_MODULE_SYMBOL_NAME: &str = "<module>";

/// One declaration of a CommonJS file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CjsSymbol {
    pub name: String,
    /// `module`, `function`, `class` or `variable`.
    pub kind: &'static str,
    /// How many symbols of the same name and kind the file declared before.
    pub ordinal: u32,
    /// Equal declarations on one line differ by their bytes: an id made from a symbol must take them in.
    pub byte_range: Range<usize>,
    pub start_line: u32,
    pub end_line: u32,
}

/// A lexical relation from one symbol to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CjsRelationKind {
    Calls,
    Refs,
    Imports,
}

/// What one CommonJS file declares and relates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CjsFile {
    pub path: String,
    /// Symbol 0 is the module itself.
    pub symbols: Vec<CjsSymbol>,
    /// `(owner, kind, target)`, indexes into `symbols`: the owner is the nearest enclosing declared function
    /// or class, or the module.
    pub relations: Vec<(usize, CjsRelationKind, usize)>,
    /// `(owner, path)`: a `require` of a relative path by the owner, resolved against this file's folder.
    pub requires: Vec<(usize, String)>,
}

/// Whether `path` is read as CommonJS.
pub fn is_cjs_source_path(path: &str) -> bool {
    path.ends_with(".cjs")
}

/// The symbols and relations of the CommonJS source `source` at `path`. `Ok(None)` for a source the grammar
/// or its semantic check does not accept: invalid JavaScript never turns an importable repository into a
/// refusal; its bytes stay in the snapshot.
///
/// # Errors
/// A path [`check_repository_path`] refuses; a span or line past `u32`.
pub fn parse_cjs_file(path: &str, source: &str) -> Result<Option<CjsFile>, CodeRefusal> {
    check_repository_path(path)?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::cjs()).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return Ok(None);
    }
    let built = SemanticBuilder::new().with_build_nodes(true).with_check_syntax_error(true).build(&parsed.program);
    if !built.diagnostics.is_empty() {
        return Ok(None);
    }
    let semantic = built.semantic;
    let lines = LineIndex::new(source);
    let mut file = CjsFile { path: path.to_owned(), symbols: Vec::new(), relations: Vec::new(), requires: Vec::new() };
    push_symbol(&mut file, source, &lines, CJS_MODULE_SYMBOL_NAME, "module", parsed.program.span, 0)?;
    let module = 0;
    let mut targets = Vec::<(SymbolId, usize)>::new();
    let mut owners = HashMap::<NodeId, usize>::new();
    let mut ordinals = HashMap::<(String, &'static str), u32>::new();
    for symbol in semantic.scoping().symbol_ids() {
        let flags = semantic.scoping().symbol_flags(symbol);
        let kind = if flags.is_function() {
            "function"
        } else if flags.is_class() {
            "class"
        } else if flags.is_variable() || flags.is_catch_variable() {
            "variable"
        } else {
            continue;
        };
        let declaration = semantic.symbol_declaration(symbol);
        let name = semantic.scoping().symbol_name(symbol);
        let ordinal = ordinals.entry((name.to_owned(), kind)).or_default();
        let index = push_symbol(&mut file, source, &lines, name, kind, declaration.span(), *ordinal)?;
        *ordinal = ordinal.saturating_add(1);
        targets.push((symbol, index));
        match declaration.kind() {
            AstKind::Function(_) | AstKind::Class(_) => {
                owners.insert(declaration.id(), index);
            }
            AstKind::VariableDeclarator(variable) => {
                if matches!(&variable.id, oxc_ast::ast::BindingPattern::BindingIdentifier(binding)
                    if binding.symbol_id.get() == Some(symbol))
                    && let Some(initializer) = &variable.init
                {
                    match initializer.get_inner_expression() {
                        Expression::FunctionExpression(function) => {
                            owners.insert(function.node_id.get(), index);
                        }
                        Expression::ArrowFunctionExpression(function) => {
                            owners.insert(function.node_id.get(), index);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    for &(symbol, target) in &targets {
        for reference in semantic.symbol_references(symbol) {
            if !reference.is_read() {
                continue;
            }
            let node = reference.node_id();
            if dynamic_scope(&semantic, node) {
                continue;
            }
            let owner = reference_owner(&semantic, &owners, node, module);
            let span = semantic.reference_span(reference);
            let is_call = semantic.nodes().ancestor_kinds(node).any(|ancestor| match ancestor {
                AstKind::CallExpression(call) => call.callee.get_inner_expression().span() == span,
                AstKind::NewExpression(call) => call.callee.get_inner_expression().span() == span,
                _ => false,
            });
            let kind = if is_call { CjsRelationKind::Calls } else { CjsRelationKind::Refs };
            file.relations.push((owner, kind, target));
        }
    }
    let require_reassigned =
        semantic.scoping().root_unresolved_references().get("require").is_some_and(|references| {
            references.iter().any(|&reference| semantic.scoping().get_reference(reference).is_write())
        });
    for node in semantic.nodes().iter() {
        let AstKind::CallExpression(call) = node.kind() else {
            continue;
        };
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            continue;
        };
        if require_reassigned
            || dynamic_scope(&semantic, node.id())
            || callee.name.as_str() != "require"
            || !semantic.is_reference_to_global_variable(callee)
            || call.arguments.len() != 1
        {
            continue;
        }
        let oxc_ast::ast::Argument::StringLiteral(specifier) = &call.arguments[0] else {
            continue;
        };
        if let Some(required) = relative_module_path(path, specifier.value.as_str()) {
            file.requires.push((reference_owner(&semantic, &owners, node.id(), module), required));
        }
    }
    Ok(Some(file))
}

/// The Imports pairs of a set of files: `((file, owner), file)` for every `require` that names another
/// captured file exactly. Never an outside package or a guessed export: an extensionless request uses Node's
/// own search, not an invented `.cjs` ending. A file that requires itself relates nothing.
pub fn import_pairs(files: &[CjsFile]) -> Vec<((usize, usize), usize)> {
    let by_path: HashMap<&str, usize> = files.iter().enumerate().map(|(index, file)| (file.path.as_str(), index)).collect();
    let mut pairs = Vec::new();
    for (index, file) in files.iter().enumerate() {
        for (owner, required) in &file.requires {
            if let Some(&target) = by_path.get(required.as_str())
                && (target, 0) != (index, *owner)
            {
                pairs.push(((index, *owner), target));
            }
        }
    }
    pairs
}

/// The repository path `specifier` (`./x` or `../x`) names from the file at `source`; `None` for any other
/// specifier, an empty part, or a climb above the repository.
pub fn relative_module_path(source: &str, specifier: &str) -> Option<String> {
    if !(specifier.starts_with("./") || specifier.starts_with("../")) {
        return None;
    }
    let mut parts = source.split('/').collect::<Vec<_>>();
    parts.pop();
    for part in specifier.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            "" => return None,
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn push_symbol(
    file: &mut CjsFile,
    source: &str,
    lines: &LineIndex,
    name: &str,
    kind: &'static str,
    span: Span,
    ordinal: u32,
) -> Result<usize, CodeRefusal> {
    let invalid = CodeRefusal::InvalidSource("CJS source span exceeds manifest bounds");
    let range = span.start as usize..span.end as usize;
    source.get(range.clone()).ok_or(invalid)?;
    let start_line = lines.line_number(range.start).ok_or(invalid)?;
    let end_line = lines.line_number(range.end).ok_or(invalid)?;
    file.symbols.push(CjsSymbol { name: name.to_owned(), kind, ordinal, byte_range: range, start_line, end_line });
    Ok(file.symbols.len() - 1)
}

fn dynamic_scope(semantic: &Semantic<'_>, node: NodeId) -> bool {
    semantic.nodes().ancestor_kinds(node).any(|ancestor| matches!(ancestor, AstKind::WithStatement(_)))
}

fn reference_owner(semantic: &Semantic<'_>, owners: &HashMap<NodeId, usize>, node: NodeId, module: usize) -> usize {
    semantic.nodes().ancestor_ids(node).find_map(|parent| owners.get(&parent).copied()).unwrap_or(module)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol_index(file: &CjsFile, name: &str) -> usize {
        file.symbols.iter().position(|s| s.name == name).unwrap()
    }

    #[test]
    fn declarations_calls_reads_and_owners() {
        let source = "const helper = function () { return 1; };\nfunction main() {\n  helper();\n  return value;\n}\nclass Box {}\nconst value = new Box();\n";
        let file = parse_cjs_file("lib/a.cjs", source).unwrap().unwrap();
        assert_eq!((file.symbols[0].name.as_str(), file.symbols[0].kind), (CJS_MODULE_SYMBOL_NAME, "module"));
        let (helper, main, boxed, value) =
            (symbol_index(&file, "helper"), symbol_index(&file, "main"), symbol_index(&file, "Box"), symbol_index(&file, "value"));
        assert_eq!(file.symbols[main].kind, "function");
        assert_eq!(file.symbols[boxed].kind, "class");
        assert_eq!(file.symbols[value].kind, "variable");
        assert_eq!((file.symbols[main].start_line, file.symbols[main].end_line), (2, 5));
        // `main` calls `helper` and reads `value`; the module (no enclosing declaration) constructs `Box`.
        assert!(file.relations.contains(&(main, CjsRelationKind::Calls, helper)));
        assert!(file.relations.contains(&(main, CjsRelationKind::Refs, value)));
        assert!(file.relations.contains(&(0, CjsRelationKind::Calls, boxed)));
    }

    /// Bindings, not names: a shadowing parameter is its own symbol, and a read inside `with` relates nothing.
    #[test]
    fn a_shadowed_name_and_a_dynamic_scope_relate_by_binding_only() {
        let source = "function f() {}\nfunction g(f) { f(); }\nfunction h(o) { with (o) { f(); } }\n";
        let file = parse_cjs_file("a.cjs", source).unwrap().unwrap();
        let outer_f = file.symbols.iter().position(|s| s.name == "f" && s.kind == "function").unwrap();
        let g = symbol_index(&file, "g");
        let h = symbol_index(&file, "h");
        assert!(!file.relations.iter().any(|(owner, _, target)| *owner == g && *target == outer_f));
        assert!(!file.relations.iter().any(|(owner, _, _)| *owner == h));
        // The function `f` and the parameter `f` are of two kinds: each is the first of its kind.
        let ordinals: Vec<(&str, u32)> = file.symbols.iter().filter(|s| s.name == "f").map(|s| (s.kind, s.ordinal)).collect();
        assert_eq!(ordinals, vec![("function", 0), ("variable", 0)]);
        let same_kind = parse_cjs_file("b.cjs", "var x = 1;\nfunction k() { var x = 2; }\n").unwrap().unwrap();
        let xs: Vec<u32> = same_kind.symbols.iter().filter(|s| s.name == "x").map(|s| s.ordinal).collect();
        assert_eq!(xs, vec![0, 1]);
    }

    #[test]
    fn requires_resolve_to_captured_files_only() {
        let a = parse_cjs_file("src/a.cjs", "const b = require('./b.cjs');\nconst fs = require('fs');\nconst c = require('../c.cjs');\nfunction run() { require('./b.cjs'); }\n").unwrap().unwrap();
        let b = parse_cjs_file("src/b.cjs", "module.exports = 1;\n").unwrap().unwrap();
        let c = parse_cjs_file("c.cjs", "require('./c.cjs');\n").unwrap().unwrap();
        assert_eq!(a.requires.len(), 3, "the outside package is no request");
        let run = symbol_index(&a, "run");
        let files = [a, b, c];
        let pairs = import_pairs(&files);
        assert_eq!(pairs, vec![((0, 0), 1), ((0, 0), 2), ((0, run), 1)]);
    }

    #[test]
    fn a_reassigned_require_or_invalid_javascript_relates_nothing() {
        let file = parse_cjs_file("a.cjs", "require = function () {};\nrequire('./b.cjs');\n").unwrap().unwrap();
        assert!(file.requires.is_empty());
        assert_eq!(parse_cjs_file("a.cjs", "function ( {").unwrap(), None);
        assert!(parse_cjs_file("/a.cjs", "1;").is_err());
    }

    #[test]
    fn a_relative_specifier_resolves_inside_the_repository() {
        assert_eq!(relative_module_path("a/b/c.cjs", "./d.cjs").as_deref(), Some("a/b/d.cjs"));
        assert_eq!(relative_module_path("a/b/c.cjs", "../d.cjs").as_deref(), Some("a/d.cjs"));
        assert_eq!(relative_module_path("c.cjs", "../d.cjs"), None);
        assert_eq!(relative_module_path("a/c.cjs", "pkg"), None);
        assert_eq!(relative_module_path("a/c.cjs", ".//d"), None);
    }
}

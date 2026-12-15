// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/script_policy.rs @ fc850abbb26
//! The screen of a foreign pack's Python script before it may run: a closed profile over the grammar's tree, not
//! over the spelling of tokens. Only analysed statements and resolved calls clear; unsupported syntax, a tree the
//! parser had to repair, a callable bound again and every dynamic flow refuse. This is an install rule, not the
//! fence the program runs behind (that is the runner's).

use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Parser};

/// The deepest the walk goes into the tree.
pub const MAX_DEPTH: usize = 32;
/// The longest script screened, in bytes: the old guest's program budget.
pub const MAX_SCRIPT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Binding {
    Data,
    LocalFunction,
    Library(&'static str),
    LibraryCall(&'static str, String),
}

struct Analyzer<'a> {
    source: &'a [u8],
    bindings: BTreeMap<String, Binding>,
    remaining: usize,
    allowed_calls: &'a BTreeSet<String>,
    module_bindings: &'a BTreeSet<String>,
    function_nesting: usize,
    guest: bool,
}

/// Screens the script at `path` with `source` against the calls a pack's grant allows (`print`, `len`,
/// `math.sqrt`, ...). `Ok` clears it; `Err` holds the reason it does not.
pub fn screen_script(path: &str, source: &str, allowed_calls: &BTreeSet<String>) -> Result<(), String> {
    analyze(path, source, allowed_calls, false)
}

/// Only a fenced program has verb proxies and the typed Held exception.
pub(crate) fn screen_program(
    path: &str,
    source: &str,
    imports: &BTreeSet<String>,
) -> Result<(), String> {
    analyze(path, source, imports, true)
}

fn analyze(
    path: &str,
    source: &str,
    allowed_calls: &BTreeSet<String>,
    guest: bool,
) -> Result<(), String> {
    if !path.ends_with(".py") {
        return Err("unsupported script format for sandbox screening".into());
    }
    if source.len() > MAX_SCRIPT_BYTES {
        return Err("Python AST profile bound exceeded".into());
    }
    // Before the parse: the screen reads the bytes as UTF-8 Python; a declaration that makes the interpreter read
    // them otherwise, or names another interpreter, would run what the screen never parsed.
    if let Some(line) = coding_declaration(source) {
        return Err(format!("a coding declaration on line {line} makes the interpreter read other text than the screen parses (PEP 263)"));
    }
    if other_interpreter(source) {
        return Err("the first line names an interpreter that is not Python's".into());
    }
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_python::LANGUAGE.into()).map_err(|_| "Python parser grammar unavailable")?;
    let tree = parser.parse(source, None).ok_or("Python parsing interrupted")?;
    if tree.root_node().has_error() {
        return Err("unverifiable script syntax".into());
    }
    let module_bindings = collect_module_bindings(source.as_bytes(), tree.root_node())?;
    let mut analyzer = Analyzer {
        source: source.as_bytes(),
        bindings: BTreeMap::new(),
        // The walk charges each node at most once, so the tree's own node count bounds it.
        remaining: tree.root_node().descendant_count(),
        allowed_calls,
        module_bindings: &module_bindings,
        function_nesting: 0,
        guest,
    };
    analyzer.statement(tree.root_node(), 0)
}

/// The line (1 or 2) of a PEP 263 coding declaration, in any spelling: a `#` on the line and, after it, `coding`
/// followed by `:` or `=`, in any case. The first two lines are taken twice, once ending at `\n` alone and once at
/// `\r\n`, `\n` or a lone `\r` (universal newlines), so a reader of either kind finds no declaration this misses; a
/// UTF-8 byte order mark is skipped. Wider than the interpreter's own pattern, never narrower.
pub fn coding_declaration(source: &str) -> Option<usize> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let declares = |line: &str| {
        let lower = line.to_ascii_lowercase();
        lower.find('#').is_some_and(|hash| lower[hash..].match_indices("coding").any(|(at, _)| matches!(lower.as_bytes().get(hash + at + 6), Some(b':' | b'='))))
    };
    let universal = source.replace("\r\n", "\n");
    let by_newline = source.split('\n').take(2).position(declares);
    let by_any_end = universal.split(['\n', '\r']).take(2).position(declares);
    by_newline.into_iter().chain(by_any_end).min().map(|index| index + 1)
}

/// A first line `#!...` that does not name Python: the body is another language's, whatever parses.
fn other_interpreter(source: &str) -> bool {
    let first = source.strip_prefix('\u{feff}').unwrap_or(source).split(['\n', '\r']).next().unwrap_or_default();
    first.starts_with("#!") && !first.to_ascii_lowercase().contains("python")
}

fn text<'s>(source: &'s [u8], node: Node<'_>) -> Result<&'s str, String> {
    std::str::from_utf8(&source[node.byte_range()]).map_err(|_| "Python source is not UTF-8".into())
}

/// A binding's name: an identifier of ASCII letters, digits and `_`. The grammar takes Unicode names; this profile
/// takes ASCII alone, so no name changes under NFKC (an ASCII name is its own NFKC form).
fn name(source: &[u8], node: Node<'_>) -> Result<String, String> {
    if node.kind() != "identifier" {
        return Err(format!("unsupported Python binding name {}", node.kind()));
    }
    let raw = text(source, node)?;
    if !raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("unverifiable script syntax".into());
    }
    Ok(raw.to_owned())
}

fn child<'t>(node: Node<'t>, field: &str) -> Result<Node<'t>, String> {
    node.child_by_field_name(field).ok_or_else(|| format!("unsupported Python {} {field}", node.kind()))
}

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn field_children<'t>(node: Node<'t>, field: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(field, &mut cursor).collect()
}

fn safe_module(name: &str) -> Option<&'static str> {
    match name {
        "math" => Some("math"),
        "json" => Some("json"),
        _ => None,
    }
}

fn supported_function(module: &str, name: &str) -> bool {
    match module {
        "math" => matches!(name, "sqrt" | "floor" | "ceil" | "sin" | "cos" | "isfinite" | "log"),
        "json" => matches!(name, "loads" | "dumps"),
        _ => false,
    }
}

/// An import's module name and the name it binds: one part, no dots.
fn import_name(source: &[u8], node: Node<'_>) -> Result<(String, String), String> {
    let (target, alias) = if node.kind() == "aliased_import" {
        (child(node, "name")?, Some(child(node, "alias")?))
    } else {
        (node, None)
    };
    if target.kind() != "dotted_name" {
        return Err("unsupported Python import syntax".into());
    }
    let parts = named(target);
    if parts.len() != 1 {
        return Err("call outside the sandbox: dotted import".into());
    }
    let imported = name(source, parts[0])?;
    let bound = alias.map(|node| name(source, node)).transpose()?.unwrap_or_else(|| imported.clone());
    Ok((imported, bound))
}

/// Every name the module binds at its top. A function body looks a global up when it is called, not when it is
/// defined: a module binding of `print` or `len` anywhere makes a builtin inside a function unverifiable.
fn collect_module_bindings(source: &[u8], module: Node<'_>) -> Result<BTreeSet<String>, String> {
    let mut bindings = BTreeSet::new();
    for statement in named(module) {
        match statement.kind() {
            "import_statement" | "import_from_statement" => {
                for entry in field_children(statement, "name") {
                    bindings.insert(import_name(source, entry)?.1);
                }
            }
            "function_definition" => {
                bindings.insert(name(source, child(statement, "name")?)?);
            }
            "expression_statement" => {
                for expression in named(statement) {
                    if expression.kind() == "assignment" {
                        bindings.insert(name(source, child(expression, "left")?)?);
                    }
                }
            }
            _ => {} // unsupported statements refuse in the full walk
        }
    }
    Ok(bindings)
}

impl Analyzer<'_> {
    fn charge(&mut self, node: Node<'_>, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH || self.remaining == 0 {
            return Err("Python AST profile bound exceeded".into());
        }
        self.remaining -= 1;
        if node.has_error() || node.is_missing() {
            return Err("unverifiable script syntax".into());
        }
        Ok(())
    }

    fn allowed_function(&self, module: &str, function: &str) -> bool {
        supported_function(module, function) && self.allowed_calls.contains(&format!("{module}.{function}"))
    }

    fn imports(&mut self, node: Node<'_>) -> Result<(), String> {
        match node.kind() {
            "import_statement" => {
                let entries = field_children(node, "name");
                if entries.is_empty() {
                    return Err("unsupported Python import syntax".into());
                }
                for entry in entries {
                    let (imported, bound) = import_name(self.source, entry)?;
                    let module = safe_module(&imported).ok_or("call outside the sandbox: import")?;
                    self.bindings.insert(bound, Binding::Library(module));
                }
            }
            "import_from_statement" => {
                let origin = child(node, "module_name")?;
                if origin.kind() != "dotted_name" {
                    return Err("unsupported Python relative import".into());
                }
                let parts = named(origin);
                if parts.len() != 1 {
                    return Err("call outside the sandbox: dotted import".into());
                }
                let module = safe_module(&name(self.source, parts[0])?).ok_or("call outside the sandbox: import")?;
                let entries = field_children(node, "name");
                if entries.is_empty() {
                    return Err("unsupported Python wildcard import".into());
                }
                for entry in entries {
                    let (imported, bound) = import_name(self.source, entry)?;
                    if !supported_function(module, &imported) {
                        return Err("call outside the sandbox: import".into());
                    }
                    self.bindings.insert(bound, Binding::LibraryCall(module, imported));
                }
            }
            _ => return Err("unsupported Python import syntax".into()),
        }
        Ok(())
    }

    fn statement(&mut self, node: Node<'_>, depth: usize) -> Result<(), String> {
        self.charge(node, depth)?;
        match node.kind() {
            "module" | "block" => {
                for statement in named(node) {
                    self.statement(statement, depth + 1)?;
                }
            }
            "comment" | "pass_statement" => {}
            "import_statement" | "import_from_statement" => self.imports(node)?,
            "expression_statement" => {
                let children = named(node);
                if children.len() != 1 {
                    return Err("unsupported Python expression statement".into());
                }
                if children[0].kind() == "assignment" {
                    self.assignment(children[0], depth + 1)?;
                } else {
                    self.expression(children[0], depth + 1)?;
                }
            }
            "return_statement" => {
                for expression in named(node) {
                    self.expression(expression, depth + 1)?;
                }
            }
            "try_statement" if self.guest => self.catch_held(node, depth + 1)?,
            "function_definition" => self.function(node, depth + 1)?,
            _ => return Err(format!("unsupported Python statement {}", node.kind())),
        }
        Ok(())
    }

    // No general exception handlers or conditional bindings. Both branches are screened,
    // including a handler the guest might never enter.
    fn catch_held(&mut self, node: Node<'_>, depth: usize) -> Result<(), String> {
        let invalid = "expected try and except Held";
        let parts = named(node);
        let [body, handler] = parts.as_slice() else { return Err(invalid.into()) };
        if handler.kind() != "except_clause" || self.bindings.contains_key("Held")
            || self.module_bindings.contains("Held")
        {
            return Err(invalid.into());
        }
        let clause = named(*handler);
        let [kind, caught] = clause.as_slice() else { return Err(invalid.into()) };
        if kind.kind() != "identifier" || name(self.source, *kind)? != "Held" {
            return Err(invalid.into());
        }
        self.branch(*body, depth)?;
        self.branch(*caught, depth)
    }

    fn branch(&mut self, block: Node<'_>, depth: usize) -> Result<(), String> {
        for statement in named(block) {
            match statement.kind() {
                "pass_statement" | "comment" | "return_statement" => {}
                "expression_statement" if !named(statement).iter().any(|n| n.kind() == "assignment") => {}
                _ => return Err("unsupported binding in Held handler".into()),
            }
            self.statement(statement, depth + 1)?;
        }
        Ok(())
    }

    fn function(&mut self, node: Node<'_>, depth: usize) -> Result<(), String> {
        // A nested definition closes over its enclosing function's bindings: late capture cannot be proved here.
        if self.function_nesting != 0 {
            return Err("unsupported Python nested function".into());
        }
        let function = name(self.source, child(node, "name")?)?;
        if matches!(function.as_str(), "eval" | "exec" | "open" | "__import__") {
            return Err("call outside the sandbox".into());
        }
        let mut cursor = node.walk();
        let is_async = node.children(&mut cursor).any(|part| part.kind() == "async");
        if node.child_by_field_name("return_type").is_some() || node.child_by_field_name("type_parameters").is_some() || is_async {
            return Err("unsupported Python function signature".into());
        }
        let parameters = child(node, "parameters")?;
        let body = child(node, "body")?;
        // A body is checked on its own bindings: a captured or rebound global would make a checked call stale.
        let mut local = Analyzer {
            source: self.source,
            bindings: BTreeMap::new(),
            remaining: self.remaining,
            allowed_calls: self.allowed_calls,
            module_bindings: self.module_bindings,
            function_nesting: self.function_nesting + 1,
            guest: self.guest,
        };
        for parameter in named(parameters) {
            local.bindings.insert(name(self.source, parameter)?, Binding::Data);
        }
        local.statement(body, depth + 1)?;
        self.remaining = local.remaining;
        self.bindings.insert(function, Binding::LocalFunction);
        Ok(())
    }

    fn assignment(&mut self, node: Node<'_>, depth: usize) -> Result<(), String> {
        self.charge(node, depth)?;
        // An annotation can run an expression in Python: outside this profile, whatever the right side.
        if node.child_by_field_name("type").is_some() {
            return Err("unsupported Python annotation".into());
        }
        let bound = name(self.source, child(node, "left")?)?;
        // An imported module or callable cannot be laundered through a local alias: the name becomes data.
        self.expression(child(node, "right")?, depth + 1)?;
        self.bindings.insert(bound, Binding::Data);
        Ok(())
    }

    // Resolve only a literal, declared dotted name with an unbound root. No alias,
    // private attribute or computed receiver can become an import.
    fn guest_import(&self, mut target: Node<'_>) -> Result<bool, String> {
        if !self.guest || !self.allowed_calls.contains(text(self.source, target)?) {
            return Ok(false);
        }
        while target.kind() == "attribute" {
            if name(self.source, child(target, "attribute")?)?.starts_with('_') {
                return Ok(false);
            }
            target = child(target, "object")?;
        }
        let root = name(self.source, target)?;
        Ok(root != "Held" && !self.bindings.contains_key(&root) && !self.module_bindings.contains(&root))
    }

    /// Whether the callee `node` resolves: a local function, a library call the grant allows, or `print` and `len`
    /// where the grant allows them and the module never binds their name.
    fn check_call_target(&self, node: Node<'_>) -> Result<(), String> {
        match node.kind() {
            "identifier" => {
                let called = name(self.source, node)?;
                match self.bindings.get(&called) {
                    Some(Binding::LocalFunction) => Ok(()),
                    Some(Binding::LibraryCall(module, function)) if self.allowed_function(module, function) => Ok(()),
                    Some(Binding::LibraryCall(..)) => Err("call outside the sandbox: policy denies library call".into()),
                    Some(Binding::Data | Binding::Library(_)) => Err("unsupported Python callable flow".into()),
                    None if self.module_bindings.contains(&called) => Err("call outside the sandbox: shadowed builtin".into()),
                    None if matches!(called.as_str(), "print" | "len") && self.allowed_calls.contains(&called) => Ok(()),
                    None => Err("call outside the sandbox".into()),
                }
            }
            "attribute" if self.guest_import(node)? => Ok(()),
            "attribute" => {
                let object = child(node, "object")?;
                if object.kind() != "identifier" {
                    return Err("call outside the sandbox".into());
                }
                let module = name(self.source, object)?;
                let attribute = name(self.source, child(node, "attribute")?)?;
                match self.bindings.get(&module) {
                    Some(Binding::Library(module)) if self.allowed_function(module, &attribute) => Ok(()),
                    _ => Err("call outside the sandbox".into()),
                }
            }
            _ => Err("unsupported Python call target".into()),
        }
    }

    fn expression(&mut self, node: Node<'_>, depth: usize) -> Result<(), String> {
        self.charge(node, depth)?;
        match node.kind() {
            "identifier" => {
                let read = name(self.source, node)?;
                if matches!(
                    read.as_str(),
                    "eval" | "exec" | "open" | "__import__" | "compile" | "getattr" | "setattr" | "globals" | "locals"
                ) {
                    return Err("call outside the sandbox".into());
                }
                if self.bindings.get(&read) != Some(&Binding::Data) {
                    return Err("unsupported Python callable binding".into());
                }
            }
            "integer" | "float" | "true" | "false" | "none" => {}
            "string" => {
                if named(node).iter().any(|part| !matches!(part.kind(), "string_start" | "string_content" | "string_end")) {
                    return Err("unverifiable script syntax".into());
                }
            }
            "call" => {
                self.check_call_target(child(node, "function")?)?;
                let arguments = child(node, "arguments")?;
                if arguments.kind() != "argument_list" {
                    return Err("unsupported Python argument list".into());
                }
                for argument in named(arguments) {
                    self.expression(argument, depth + 1)?;
                }
            }
            "list" | "tuple" | "expression_list" => {
                for item in named(node) {
                    self.expression(item, depth + 1)?;
                }
            }
            "dictionary" => {
                for pair in named(node) {
                    if pair.kind() != "pair" {
                        return Err("unsupported Python dictionary entry".into());
                    }
                    self.expression(child(pair, "key")?, depth + 1)?;
                    self.expression(child(pair, "value")?, depth + 1)?;
                }
            }
            "parenthesized_expression" => {
                let inner = named(node);
                if inner.len() != 1 {
                    return Err("unsupported Python parentheses".into());
                }
                self.expression(inner[0], depth + 1)?;
            }
            "binary_operator" => {
                self.expression(child(node, "left")?, depth + 1)?;
                self.expression(child(node, "right")?, depth + 1)?;
                if !["+", "-", "*", "/"].contains(&text(self.source, child(node, "operator")?)?) {
                    return Err("unsupported Python operator".into());
                }
            }
            _ => return Err(format!("unsupported Python expression {}", node.kind())),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(calls: &[&str]) -> BTreeSet<String> {
        calls.iter().map(|call| (*call).to_owned()).collect()
    }

    fn screen(source: &str, calls: &[&str]) -> Result<(), String> {
        screen_script("adapter.py", source, &allowed(calls))
    }

    /// Ruling 1 of the third mend: a coding declaration on line 1 or 2 is refused before the parse, in any spelling
    /// and after any line ending, and a cookie hiding `exec` behind `unicode_escape` never reaches the tree.
    #[test]
    fn a_coding_declaration_in_any_spelling_refuses_before_the_parse() {
        for source in [
            "# -*- coding: unicode_escape -*-\n# x\\nexec(1)\n",
            "#!/usr/bin/env python3\n# vim: set fileencoding=utf-8 :\nprint(1)\n",
            "\u{feff}#CODING=latin-1\n",
            "print(1)\r# Coding: utf-7\r",
            "print(1)\r\n  \x0c# encoding:utf-8\r\n",
            "print(1)\rprint(2)\n# coding: latin-1\n",
        ] {
            assert!(coding_declaration(source).is_some(), "{source:?}");
            assert!(screen(source, &["print"]).unwrap_err().contains("coding declaration"), "{source:?}");
        }
        assert_eq!(coding_declaration("print(1)\nprint(2)\n# coding: latin-1\n"), None, "the third line is no declaration");
        assert_eq!(screen("# a coder's note\nprint(1)\n", &["print"]), Ok(()));
    }

    /// Ruling 1 of the third mend: a body whose first line names another interpreter is refused under the Python name.
    #[test]
    fn a_first_line_naming_another_interpreter_refuses() {
        assert!(screen("#!/usr/bin/env node\n# x\n", &[]).unwrap_err().contains("not Python"));
        assert_eq!(screen("#!/usr/bin/env python3\n# x\n", &[]), Ok(()));
    }

    proptest::proptest! {
        /// Any spelling: whatever the case of `coding` and whatever stands around it in the comment, a declaration on
        /// line 1 or 2 refuses.
        #[test]
        fn a_coding_declaration_refuses_in_every_case_and_place(upper in proptest::collection::vec(proptest::bool::ANY, 6), before in "[ a-z-*]{0,8}", sep in "[:=]", second in proptest::bool::ANY) {
            let word: String = "coding".chars().zip(&upper).map(|(c, up)| if *up { c.to_ascii_uppercase() } else { c }).collect();
            let line = format!("#{before}{word}{sep} latin-1");
            let source = if second { format!("print(1)\n{line}\n") } else { format!("{line}\nprint(1)\n") };
            proptest::prop_assert!(screen(&source, &["print"]).is_err());
        }
    }

    #[test]
    fn analysed_statements_and_resolved_calls_clear() {
        let script = "import math\nfrom json import dumps as d\n# note\nx = math.sqrt(4) + 1\ndef f(a, b):\n    return len([a, b])\nprint(d({'k': f(x, 2)}))\n";
        assert_eq!(screen(script, &["math.sqrt", "json.dumps", "len", "print"]), Ok(()));
    }

    #[test]
    fn only_a_python_script_is_screened() {
        assert_eq!(screen_script("adapter.js", "x = 1", &allowed(&[])), Err("unsupported script format for sandbox screening".into()));
    }

    #[test]
    fn a_tree_the_parser_repaired_refuses() {
        assert_eq!(screen("x = (", &[]), Err("unverifiable script syntax".into()));
    }

    #[test]
    fn a_call_the_grant_does_not_allow_refuses() {
        assert_eq!(screen("import math\nmath.sqrt(4)\n", &[]), Err("call outside the sandbox".into()));
        assert_eq!(screen("from math import sqrt\nsqrt(4)\n", &[]), Err("call outside the sandbox: policy denies library call".into()));
        assert_eq!(screen("print(1)\n", &[]), Err("call outside the sandbox".into()));
        assert_eq!(screen("import os\n", &["os.system"]), Err("call outside the sandbox: import".into()));
        assert_eq!(screen("import os.path\n", &[]), Err("call outside the sandbox: dotted import".into()));
        assert_eq!(screen("from math import pi\n", &[]), Err("call outside the sandbox: import".into()));
    }

    #[test]
    fn dynamic_flows_refuse() {
        // A module or a callable is not laundered through a local alias.
        assert_eq!(screen("import math\ns = math\n", &["math.sqrt"]), Err("unsupported Python callable binding".into()));
        assert_eq!(screen("import math\ns = math.sqrt\n", &["math.sqrt"]), Err("unsupported Python expression attribute".into()));
        assert_eq!(screen("x = 1\nx(2)\n", &[]), Err("unsupported Python callable flow".into()));
        assert_eq!(screen("y = eval\n", &[]), Err("call outside the sandbox".into()));
        assert_eq!(screen("def eval():\n    return 1\n", &[]), Err("call outside the sandbox".into()));
        assert_eq!(screen("x = getattr\n", &[]), Err("call outside the sandbox".into()));
        assert!(screen("x = (1).real\n", &[]).is_err());
    }

    #[test]
    fn a_builtin_shadowed_anywhere_in_the_module_refuses_inside_a_function() {
        let script = "def f():\n    return print(1)\nprint = 2\n";
        assert_eq!(screen(script, &["print"]), Err("call outside the sandbox: shadowed builtin".into()));
    }

    #[test]
    fn nested_async_typed_and_annotated_forms_refuse() {
        assert_eq!(screen("def f():\n    def g():\n        return 1\n", &[]), Err("unsupported Python nested function".into()));
        assert_eq!(screen("async def f():\n    return 1\n", &[]), Err("unsupported Python function signature".into()));
        assert_eq!(screen("def f() -> int:\n    return 1\n", &[]), Err("unsupported Python function signature".into()));
        assert_eq!(screen("x: int = 1\n", &[]), Err("unsupported Python annotation".into()));
    }

    #[test]
    fn a_function_body_reads_its_own_bindings_only() {
        // A module's data is not a function's binding: reading it inside a body refuses.
        assert_eq!(screen("x = 1\ndef f():\n    return x\n", &[]), Err("unsupported Python callable binding".into()));
        assert_eq!(screen("def f(a):\n    return a\nf(1)\n", &[]), Ok(()));
    }

    #[test]
    fn a_non_ascii_name_refuses() {
        assert_eq!(screen("é = 1\n", &[]), Err("unverifiable script syntax".into()));
        assert_eq!(screen("ﬁ = 1\n", &[]), Err("unverifiable script syntax".into()));
    }

    #[test]
    fn other_operators_and_statements_refuse() {
        assert_eq!(screen("x = 1 ** 2\n", &[]), Err("unsupported Python operator".into()));
        assert!(screen("while True:\n    pass\n", &[]).unwrap_err().starts_with("unsupported Python statement"));
        assert!(screen("x = [i for i in []]\n", &[]).unwrap_err().starts_with("unsupported Python expression"));
    }

    #[test]
    fn the_walk_stops_at_its_depth() {
        let deep = format!("x = {}1{}\n", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
        assert_eq!(screen(&deep, &[]), Err("Python AST profile bound exceeded".into()));
        let shallow = format!("x = {}1{}\n", "(".repeat(4), ")".repeat(4));
        assert_eq!(screen(&shallow, &[]), Ok(()));
        let long = format!("x = 1\n{}", "#".repeat(MAX_SCRIPT_BYTES));
        assert_eq!(screen(&long, &[]), Err("Python AST profile bound exceeded".into()));
    }
}

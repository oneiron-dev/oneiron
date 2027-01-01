//! Keep JS and TypeScript recursion catchable inside QuickJS. With Emscripten,
//! recursion can exhaust the component's linear C stack before Wasmtime's own
//! stack bound. Insert depth checks without adding lines to the source map.

use oxc_semantic::{AstNodes, NodeId};
use oxc_span::{GetSpan, Span};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

const STACK_DEPTH_DECL: &str = concat!(
    "let __stackDepth=0;const __MAX_STACK_DEPTH=256;",
    "const __sdCall=f=>{if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return f();}finally{__stackDepth--;}};",
);
const STACK_CHECK_ENTER: &str = concat!(
    "if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{",
);
const STACK_CHECK_EXIT: &str = "}finally{__stackDepth--;}";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Block,
    AfterDirective,
    Arrow,
    Call,
    Close,
}

struct Insertion {
    offset: usize,
    edge: Edge,
    partner: usize,
    seq: usize,
    text: Cow<'static, str>,
}

impl Insertion {
    fn parts(&self) -> [&str; 3] {
        match self.edge {
            Edge::Block => ["", STACK_CHECK_ENTER, &self.text],
            Edge::AfterDirective => [";", STACK_CHECK_ENTER, &self.text],
            Edge::Arrow => ["{", STACK_CHECK_ENTER, &self.text],
            Edge::Call | Edge::Close => ["", "", &self.text],
        }
    }
}

#[derive(Default)]
struct GuardPlan {
    inserts: Vec<Insertion>,
    directive_end: Option<usize>,
    use_strict: bool,
}

impl GuardPlan {
    fn wrap(
        &mut self,
        span: Span,
        edge: Edge,
        open: impl Into<Cow<'static, str>>,
        close: impl Into<Cow<'static, str>>,
    ) {
        if span.start >= span.end {
            return;
        }
        let seq = self.inserts.len();
        let start = span.start as usize;
        let end = span.end as usize;
        self.inserts.push(Insertion {
            offset: start,
            edge,
            partner: end,
            seq,
            text: open.into(),
        });
        self.inserts.push(Insertion {
            offset: end,
            edge: Edge::Close,
            partner: start,
            seq,
            text: close.into(),
        });
    }

    // Async bodies release depth on suspension. Function declarations need a
    // function scope of their own so wrapping in try doesn't make them block-local.
    fn block(&mut self, span: Span, edge: Edge, is_async: bool, shadowed: Option<Vec<&str>>) {
        let Some(names) = shadowed else {
            self.wrap(span, edge, "", STACK_CHECK_EXIT);
            return;
        };
        if names.is_empty() {
            let open = if is_async {
                "return (async ()=>{"
            } else {
                "return (()=>{"
            };
            self.wrap(span, edge, open, "})();}finally{__stackDepth--;}");
        } else {
            let names = names.join(",");
            let prefix = if is_async { "async " } else { "" };
            self.wrap(
                span,
                edge,
                format!("return ({prefix}({names})=>{{"),
                format!("}})({names});{STACK_CHECK_EXIT}"),
            );
        }
    }

    fn expression(&mut self, span: Span, arrow: Option<bool>) {
        match arrow {
            Some(true) => self.wrap(
                span,
                Edge::Arrow,
                "return (async ()=>(",
                "))();}finally{__stackDepth--;}}",
            ),
            Some(false) => self.wrap(
                span,
                Edge::Arrow,
                "return (",
                ");}finally{__stackDepth--;}}",
            ),
            None => self.wrap(span, Edge::Call, "__sdCall(()=>(", "))"),
        }
    }
}

fn block_range(bytes: &[u8], span: Span, after: Option<u32>) -> Option<(Span, Edge)> {
    if span.end < span.start + 2
        || bytes.get(span.start as usize) != Some(&b'{')
        || bytes.get(span.end as usize - 1) != Some(&b'}')
    {
        return None;
    }
    let start = after.unwrap_or(span.start + 1);
    let edge = if after.is_some()
        && !(start > span.start && bytes.get(start as usize - 1) == Some(&b';'))
    {
        Edge::AfterDirective
    } else {
        Edge::Block
    };
    (start < span.end - 1).then(|| (Span::new(start, span.end - 1), edge))
}

fn enclosing_function_scope(nodes: &AstNodes<'_>, node_id: NodeId) -> Option<NodeId> {
    for anc_id in nodes.ancestor_ids(node_id) {
        let kind = nodes.kind(anc_id);
        if kind.as_function().is_some() || kind.as_arrow_function_expression().is_some() {
            return Some(anc_id);
        }
        if kind.as_static_block().is_some() || kind.as_program().is_some() {
            return None;
        }
    }
    None
}

fn top_level_fn_owner(nodes: &AstNodes<'_>, node_id: NodeId) -> Option<NodeId> {
    for anc_id in nodes.ancestor_ids(node_id) {
        let anc = nodes.kind(anc_id);
        if anc.as_labeled_statement().is_some() {
            continue;
        }
        if anc.as_function_body().is_some() {
            let owner_id = nodes.parent_id(anc_id);
            let owner = nodes.kind(owner_id);
            if owner.as_function().is_some() || owner.as_arrow_function_expression().is_some() {
                return Some(owner_id);
            }
        }
        return None;
    }
    None
}

fn is_param_assignment_pattern(nodes: &AstNodes<'_>, node_id: NodeId) -> bool {
    for anc_id in nodes.ancestor_ids(node_id) {
        let kind = nodes.kind(anc_id);
        if kind.as_formal_parameter().is_some() || kind.as_formal_parameter_rest().is_some() {
            return true;
        }
        if kind.as_variable_declarator().is_some()
            || kind.as_catch_parameter().is_some()
            || kind.as_function().is_some()
            || kind.as_arrow_function_expression().is_some()
            || kind.as_function_body().is_some()
            || kind.as_program().is_some()
        {
            return false;
        }
    }
    false
}

struct BodyAnalysis<'a> {
    top_level_fn_decls: HashSet<NodeId>,
    body_vars: HashMap<NodeId, HashSet<&'a str>>,
}

fn analyze_function_bodies<'a>(nodes: &AstNodes<'a>) -> BodyAnalysis<'a> {
    let mut top_level_fn_decls = HashSet::new();
    let mut body_vars: HashMap<NodeId, HashSet<&'a str>> = HashMap::new();

    for node in nodes.iter() {
        let kind = node.kind();
        if let Some(decl) = kind.as_variable_declaration()
            && decl.kind.is_var()
            && let Some(owner_id) = enclosing_function_scope(nodes, node.id())
        {
            let entry = body_vars.entry(owner_id).or_default();
            for ident in decl
                .declarations
                .iter()
                .flat_map(|d| d.id.get_binding_identifiers())
            {
                entry.insert(ident.name.as_str());
            }
        } else if let Some(func) = kind.as_function()
            && func.is_function_declaration()
        {
            if let Some(id) = &func.id
                && let Some(owner_id) = enclosing_function_scope(nodes, node.id())
            {
                body_vars
                    .entry(owner_id)
                    .or_default()
                    .insert(id.name.as_str());
            }
            if let Some(owner_id) = top_level_fn_owner(nodes, node.id()) {
                top_level_fn_decls.insert(owner_id);
            }
        }
    }

    BodyAnalysis {
        top_level_fn_decls,
        body_vars,
    }
}

fn collect_shadowed<'a>(
    param_names: impl IntoIterator<Item = &'a str>,
    body_vars: Option<&HashSet<&'a str>>,
    has_own_arguments: bool,
) -> Vec<&'a str> {
    let Some(vars) = body_vars else {
        return Vec::new();
    };
    let mut shadowed = Vec::new();
    let mut seen = HashSet::new();
    for name in param_names {
        if vars.contains(name) && seen.insert(name) {
            shadowed.push(name);
        }
    }
    if has_own_arguments && vars.contains("arguments") && seen.insert("arguments") {
        shadowed.push("arguments");
    }
    shadowed
}

fn collect_guards(plan: &mut GuardPlan, js: &str, nodes: &AstNodes<'_>) {
    let analysis = analyze_function_bodies(nodes);
    for node in nodes.iter() {
        let kind = node.kind();
        let arrow = kind.as_arrow_function_expression();
        let block = if let Some(f) = kind.as_function().filter(|f| !f.generator) {
            f.body.as_deref().map(|body| (body, &f.params, f.r#async))
        } else {
            arrow.and_then(|f| {
                f.body
                    .as_function_body()
                    .map(|body| (body, &f.params, f.r#async))
            })
        };
        if let Some((body, params, is_async)) = block {
            let after = body.directives.last().map(|d| d.span.end);
            if !body.statements.is_empty()
                && let Some((span, edge)) = block_range(js.as_bytes(), body.span, after)
            {
                let scope = is_async || analysis.top_level_fn_decls.contains(&node.id());
                let shadowed = scope.then(|| {
                    let names = params
                        .iter_bindings()
                        .flat_map(|pat| pat.get_binding_identifiers())
                        .map(|id| id.name.as_str());
                    collect_shadowed(names, analysis.body_vars.get(&node.id()), arrow.is_none())
                });
                plan.block(span, edge, is_async, shadowed);
            }
            continue;
        }
        let expression = if let Some(f) = arrow {
            f.get_expression()
        } else if let Some(param) = kind.as_formal_parameter() {
            param.initializer.as_deref()
        } else if let Some(assign) = kind.as_assignment_pattern()
            && is_param_assignment_pattern(nodes, node.id())
        {
            Some(&assign.right)
        } else {
            kind.as_property_definition()
                .and_then(|prop| prop.value.as_ref())
        };
        if let Some(expr) = expression {
            let inner = expr.without_parentheses();
            if !inner.is_literal() && !inner.is_undefined() {
                plan.expression(expr.span(), arrow.map(|f| f.r#async));
            }
        }
    }
}

fn recursion_guards(js: &str) -> GuardPlan {
    use oxc_allocator::Allocator;
    use oxc_parser::{ParseOptions, Parser};
    use oxc_semantic::SemanticBuilder;
    use oxc_span::SourceType;

    let has_callable =
        js.contains("=>") || js.contains("class") || (js.contains('(') && js.contains('{'));
    if !has_callable && !js.contains("use strict") {
        return GuardPlan::default();
    }
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, js, SourceType::mjs())
        .with_options(ParseOptions {
            allow_return_outside_function: true,
            ..ParseOptions::default()
        })
        .parse();
    if parsed.fatal_error || parsed.diagnostics.errors().next().is_some() {
        return GuardPlan::default();
    }
    let mut plan = GuardPlan {
        directive_end: parsed
            .program
            .directives
            .last()
            .map(|d| d.span.end as usize),
        use_strict: parsed.program.has_use_strict_directive(),
        ..GuardPlan::default()
    };
    if has_callable {
        let tree = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program)
            .semantic;
        collect_guards(&mut plan, js, tree.nodes());
    }
    plan
}

pub(super) struct GuardedJs {
    pub(super) code: String,
    pub(super) depth: &'static str,
    directive_end: Option<usize>,
    use_strict: bool,
}

pub(super) fn guard_recursion(js: String) -> GuardedJs {
    let mut plan = recursion_guards(&js);
    if plan.inserts.is_empty() {
        return GuardedJs {
            code: js,
            depth: "",
            directive_end: plan.directive_end,
            use_strict: plan.use_strict,
        };
    }
    // Keep line numbers for the loader's diagnostics and source maps. Sort by
    // byte offset; at identical offsets, closes precede opens (for adjacent
    // spans), inner closes (larger open offset) precede outer closes, and outer
    // opens (larger close offset) precede inner opens.
    plan.inserts.sort_unstable_by_key(|ins| {
        let tie = if ins.edge == Edge::Close {
            usize::MAX - ins.seq
        } else {
            ins.seq
        };
        (
            ins.offset,
            ins.edge != Edge::Close,
            std::cmp::Reverse(ins.partner),
            tie,
        )
    });
    let extra: usize = plan
        .inserts
        .iter()
        .flat_map(Insertion::parts)
        .map(str::len)
        .sum();
    let mut guarded = String::with_capacity(js.len() + extra);
    let mut cursor = 0;
    for ins in plan.inserts {
        guarded.push_str(&js[cursor..ins.offset]);
        guarded.extend(ins.parts());
        cursor = ins.offset;
    }
    guarded.push_str(&js[cursor..]);
    GuardedJs {
        code: guarded,
        depth: STACK_DEPTH_DECL,
        directive_end: plan.directive_end,
        use_strict: plan.use_strict,
    }
}

pub(super) fn wrap_raw_script(guarded: GuardedJs) -> String {
    let body = if guarded.depth.is_empty() {
        guarded.code
    } else if let Some(after) = guarded.directive_end {
        let semi = if after > 0 && guarded.code.as_bytes().get(after - 1) == Some(&b';') {
            ""
        } else {
            ";"
        };
        format!(
            "{}{semi}{}{}",
            &guarded.code[..after],
            guarded.depth,
            &guarded.code[after..],
        )
    } else {
        format!("{}{}", guarded.depth, guarded.code)
    };
    if guarded.use_strict {
        // loader.js prepends `const input = arguments[0];\n` inside `new AsyncFunction(...)`,
        // which would push a top-level `"use strict"` out of the directive prologue unless
        // the script runs as its own async function body.
        format!("return await (async function(){{{body}\n}})(input);")
    } else {
        body
    }
}

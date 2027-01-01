//! A caller's view of `pack.list_verbs`. A visible name is not a Grant: the host must
//! send each call through the Gate as the caller, even if the surface is still in use.

use crate::body::model_view::IdView;
use core_pack_api::base::register::Name;
use core_pack_api::{PlaceFrom, Version};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};

/// The postcard fields of the Gate's `VerbListed`, in wire order. A pack depends on
/// the pack API, not the Gate that produces this answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CatalogVerb {
    pub name: Name,
    pub owner: Name,
    pub input: Name,
    pub output: Name,
    pub writes: bool,
    pub power: Name,
    pub effects: Vec<Name>,
    pub holds_on_silence: bool,
    pub granted: bool,
    pub not_here: Option<NotHereListed>,
    pub opening: Option<(Name, bool)>,
    pub class: Option<Name>,
    pub spends: bool,
    pub place: PlaceFrom,
}

/// Even when all three fields are absent, the enclosing `Some` means no local body.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NotHereListed {
    pub in_force: Option<Version>,
    pub linked: Option<Version>,
    pub waits_on: Option<Name>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerSurface {
    pub paths: Vec<Name>,
    /// Run in a fresh global with a host-supplied `globalThis.__callVerb(name, input)`. The calls of a run that
    /// asked for the model view of ids hand it `"model"` as a third argument.
    pub js_globals: String,
    /// The catalogue names forms but does not describe their shapes, hence `unknown`.
    pub declarations_dts: String,
}

/// A program's own `help(...)`, beside the verbs of its surface: the import [`HELP`], which the run answers from the
/// listing. A namespace or a name of the program's own that is spelled `help` shadows it.
///
/// [`HELP`]: core_pack_api::runner::HELP
pub(crate) const HELP_JS: &str =
    "globalThis.help = async (asked) => globalThis.__callVerb(\"help\", asked);\n";
/// [`HELP_JS`] as the type checker is told of it.
pub(crate) const HELP_DTS: &str = concat!(
    "declare function help(",
    "asked?: string | { path?: string; search?: string }",
    "): Promise<string>;\n"
);

#[derive(Debug, PartialEq, Eq)]
pub enum SurfaceError {
    InvalidCatalogue,
    InvalidIdentifier(String),
    NamespaceCollision(Name),
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCatalogue => f.write_str("invalid pack.list_verbs answer"),
            Self::InvalidIdentifier(s) => write!(f, "invalid identifier in verb path: {s}"),
            Self::NamespaceCollision(name) => write!(f, "{name} is both a verb and a namespace"),
        }
    }
}

impl std::error::Error for SurfaceError {}

pub fn decode_list_verbs(bytes: &[u8]) -> Result<Vec<CatalogVerb>, SurfaceError> {
    crate::forms::read(bytes).ok_or(SurfaceError::InvalidCatalogue)
}

/// The verbs of the listing that read their place from their input (`PlaceFrom::Input`), granted or not: whether the
/// caller may call one is the Gate's to say at the call. A listing that cannot be read names none.
pub(crate) fn placed_by_input(bytes: &[u8]) -> BTreeSet<Name> {
    let listed = decode_list_verbs(bytes).unwrap_or_default().into_iter();
    listed
        .filter(|verb| verb.place == PlaceFrom::Input)
        .map(|verb| verb.name)
        .collect()
}

pub fn build_caller_surface_from_list_verbs(bytes: &[u8]) -> Result<CallerSurface, SurfaceError> {
    build_caller_surface(&decode_list_verbs(bytes)?)
}

fn is_setting_proposal_verb(verb: &CatalogVerb) -> bool {
    verb.owner.as_str() == "core"
        && matches!(
            verb.name.as_str(),
            "setting.set" | "setting.clear" | "setting.set_at_row" | "setting.clear_at_row"
        )
}

/// Decodes `pack.list_verbs` once, returning `(js_globals, declarations_dts, placed_by_input)`.
/// Skips `.d.ts` emission when `want_dts` is false (e.g. `codemode.view` and `codemode.resume`).
pub(crate) fn guest_surface_and_placed(
    bytes: &[u8],
    ids: IdView,
    only: Option<&[Name]>,
    imports: &[Name],
    want_dts: bool,
) -> (String, Option<String>, BTreeSet<Name>) {
    let Ok(mut verbs) = decode_list_verbs(bytes) else {
        return (String::new(), None, BTreeSet::new());
    };
    let placed: BTreeSet<Name> = verbs
        .iter()
        .filter(|verb| verb.place == PlaceFrom::Input)
        .map(|verb| verb.name.clone())
        .collect();
    if let Some(only) = only {
        verbs.retain(|verb| only.contains(&verb.name));
    }
    let built = match surface_with(&verbs, ids, imports, want_dts) {
        Err(SurfaceError::InvalidIdentifier(_)) => {
            // Only the root becomes a binding; the rest are quoted property keys.
            verbs.retain(|verb| {
                identifier(verb.name.first_segment())
                    && verb.name.as_str().split('.').all(member_segment)
            });
            surface_with(&verbs, ids, imports, want_dts)
        }
        result => result,
    };
    match built {
        Ok(s) => (s.js_globals, want_dts.then_some(s.declarations_dts), placed),
        Err(_) => (String::new(), None, placed),
    }
}

pub fn build_caller_surface(verbs: &[CatalogVerb]) -> Result<CallerSurface, SurfaceError> {
    surface_with(verbs, IdView::Whole, &[], true)
}

fn surface_with(
    verbs: &[CatalogVerb],
    ids: IdView,
    imports: &[Name],
    want_dts: bool,
) -> Result<CallerSurface, SurfaceError> {
    let mut paths: Vec<_> = verbs
        .iter()
        .filter(|v| {
            v.not_here.is_none()
                && (v.granted || (is_setting_proposal_verb(v) && imports.contains(&v.name)))
        })
        .map(|v| v.name.clone())
        .collect();
    paths.sort_unstable();
    paths.dedup();

    let mut root = Namespace::new();
    for path in &paths {
        insert(&mut root, path)?;
    }
    let mut js_globals = String::new();
    let mut declarations_dts = String::new();
    emit(
        &root,
        ids,
        &mut js_globals,
        want_dts.then_some(&mut declarations_dts),
    );
    Ok(CallerSurface {
        paths,
        js_globals,
        declarations_dts,
    })
}

type Namespace<'a> = BTreeMap<&'a str, Node<'a>>;

/// Every segment in a verb's dotted path can be a callable verb, a namespace of
/// deeper verbs, or both (`tasks.ask` alongside `tasks.ask.withdraw`). Making both
/// coexist in the type eliminates namespace collisions across overlapping verb paths.
#[derive(Default)]
struct Node<'a> {
    verb: Option<&'a Name>,
    children: Namespace<'a>,
}

// A Name segment that can stand alone as a binding in strict JavaScript.
fn identifier(s: &str) -> bool {
    const RESERVED: &[&str] = &[
        "arguments",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "eval",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "package",
        "private",
        "protected",
        "public",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ];
    !s.starts_with(|c: char| c.is_ascii_digit()) && !s.contains('-') && !RESERVED.contains(&s)
}

fn member_segment(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

fn insert<'a>(space: &mut Namespace<'a>, path: &'a Name) -> Result<(), SurfaceError> {
    let mut parts = path.as_str().split('.');
    let first = parts.next().expect("a Name has at least one segment");
    if !identifier(first) {
        return Err(SurfaceError::InvalidIdentifier(first.into()));
    }
    let mut node = space.entry(first).or_default();
    for part in parts {
        if !member_segment(part) {
            return Err(SurfaceError::InvalidIdentifier(part.into()));
        }
        node = node.children.entry(part).or_default();
    }
    node.verb = Some(path);
    Ok(())
}

fn emit(space: &Namespace<'_>, ids: IdView, js: &mut String, mut dts: Option<&mut String>) {
    let view = ids.argument();
    for (key, node) in space {
        let _ = write!(js, "const {key} = ");
        emit_js_node(node, "", view, js);
        js.push_str(";\n");

        if let Some(d) = dts.as_deref_mut() {
            emit_dts_node(key, node, "", d);
        }
    }
}

fn emit_js_node(node: &Node<'_>, indent: &str, view: &str, js: &mut String) {
    match (node.verb, node.children.is_empty()) {
        (Some(path), true) => {
            let _ = write!(
                js,
                "async (input) => globalThis.__callVerb(\"{path}\", input{view})"
            );
        }
        (None, false) => {
            let next = format!("{indent}  ");
            js.push_str("Object.freeze({ __proto__: null,\n");
            for (key, child) in &node.children {
                // Computed keys also treat __proto__ as an ordinary member.
                let _ = write!(js, "{next}[\"{key}\"]: ");
                emit_js_node(child, &next, view, js);
                js.push_str(",\n");
            }
            let _ = write!(js, "{indent}}})");
        }
        (Some(path), false) => {
            // A verb with sub-verbs beneath its path is emitted as a frozen callable whose
            // child members are defined via defineProperties (so Function.name, Function.length,
            // and __proto__ segments are safe own read-only enumerable properties).
            let next = format!("{indent}  ");
            let _ = write!(
                js,
                "Object.freeze(Object.defineProperties(async (input) => globalThis.__callVerb(\"{path}\", input{view}), {{ __proto__: null,\n"
            );
            for (key, child) in &node.children {
                let _ = write!(js, "{next}[\"{key}\"]: {{ __proto__: null, value: ");
                emit_js_node(child, &next, view, js);
                js.push_str(", enumerable: true },\n");
            }
            let _ = write!(js, "{indent}}}))");
        }
        (None, true) => unreachable!("every inserted node holds a verb or children"),
    }
}

fn emit_dts_node(key: &str, node: &Node<'_>, indent: &str, d: &mut String) {
    let prefix = if indent.is_empty() {
        "declare "
    } else {
        indent
    };
    // A namespace needs binding names. Switch just this subtree to an object type
    // if any child needs a quoted property instead.
    if node.children.keys().any(|child| !identifier(child)) {
        let _ = write!(d, "{prefix}const {key}: ");
        emit_dts_type(node, indent, d);
        d.push_str(";\n");
        return;
    }
    // In TypeScript, a merged function declaration must precede its namespace (TS2434).
    if node.verb.is_some() {
        let _ = writeln!(
            d,
            "{prefix}function {key}(input: unknown): Promise<unknown>;"
        );
    }
    if !node.children.is_empty() {
        let _ = writeln!(d, "{prefix}namespace {key} {{");
        let next = format!("{indent}  ");
        for (child_key, child) in &node.children {
            emit_dts_node(child_key, child, &next, d);
        }
        let _ = writeln!(d, "{indent}}}");
    }
}

fn emit_dts_type(node: &Node<'_>, indent: &str, d: &mut String) {
    if node.children.is_empty() {
        d.push_str("(input: unknown) => Promise<unknown>");
        return;
    }
    let next = format!("{indent}  ");
    d.push_str("{\n");
    if node.verb.is_some() {
        let _ = writeln!(d, "{next}(input: unknown): Promise<unknown>;");
    }
    for (key, child) in &node.children {
        let _ = write!(d, "{next}readonly \"{key}\": ");
        emit_dts_type(child, &next, d);
        d.push_str(";\n");
    }
    let _ = write!(d, "{indent}}}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_gate::core_body::part_a::pack;
    use core_pack_api::runner::GuestStep;
    use proptest::prelude::*;
    use proofs_host::models::encode;

    fn verb(raw: &str, granted: bool, here: bool) -> pack::VerbListed {
        let name = Name::parse(raw).unwrap();
        pack::VerbListed {
            owner: Name::new("notes"),
            input: Name::new("notes.query"),
            output: Name::new("notes.answer"),
            writes: false,
            power: name.clone(),
            name,
            granted,
            effects: vec![],
            holds_on_silence: false,
            not_here: (!here).then_some(pack::NotHereListed {
                in_force: None, linked: None, waits_on: None,
            }),
            opening: None,
            class: None,
            spends: false,
            place: PlaceFrom::Call,
        }
    }

    fn check_surface(mut rows: Vec<pack::VerbListed>) {
        let build = build_caller_surface_from_list_verbs;
        let surface = build(&encode(&rows)).unwrap();
        let paths: BTreeSet<_> = rows.iter().filter(|v| v.granted && v.not_here.is_none())
            .map(|v| v.name.clone()).collect();
        assert!(paths.iter().eq(&surface.paths));
        assert_eq!(surface.js_globals.matches("async ").count(), paths.len());
        let dts = &surface.declarations_dts;
        assert_eq!(dts.matches("function ").count(), paths.len());
        for name in &paths {
            assert!(surface.js_globals.contains(&format!("\"{name}\"")));
            let raw = name.as_str();
            let leaf = raw.rsplit('.').next().unwrap();
            let indent = match raw.matches('.').count() {
                0 => "declare ".to_owned(),
                depth => "  ".repeat(depth),
            };
            let mut declaration = format!("{indent}function {leaf}(input: unknown): Promise<unknown>;\n");
            let branch = format!("{raw}.");
            if paths.iter().any(|n| n.as_str().starts_with(&branch)) {
                declaration.push_str(&format!("{indent}namespace {leaf} {{"));
            }
            assert!(dts.contains(&declaration), "{declaration:?} missing in {dts}");
        }
        rows.reverse();
        assert_eq!(surface, build(&encode(&rows)).unwrap());
    }

    proptest! {
        #[test]
        fn each_available_grant_has_one_call_and_one_declaration(
            rows in prop::collection::vec((0u8..16, any::<bool>(), any::<bool>()), 0..40)
        ) {
            check_surface(rows.into_iter().map(|(i, grant, here)| {
                verb(&format!("notes.pad.v{i}"), grant, here)
            }).collect());
        }

        #[test]
        fn overlapping_verb_and_namespace_paths_all_bind_without_collision(
            rows in prop::collection::vec((
                prop::collection::vec(prop::sample::select(&["a", "b", "c", "name", "length"]), 1..=4),
                any::<bool>(),
            ), 1..30)
        ) {
            check_surface(rows.into_iter().map(|(path, grant)| verb(&path.join("."), grant, true)).collect());
        }
    }

    #[test]
    fn the_answer_must_be_one_complete_list() {
        assert!(decode_list_verbs(&[0]).unwrap().is_empty());
        for bad in [&[][..], &[0, 0]] {
            assert_eq!(decode_list_verbs(bad), Err(SurfaceError::InvalidCatalogue));
        }
    }

    #[test]
    fn reserved_members_and_overlapping_names_survive_an_invalid_root() {
        let names = [
            "memory.delete", "artifacts.export", "lens.export", "loop.try", "loop.try.step-1.2",
            "notes.find", "talk.session.ingest", "talk.session.ingest.keep", "tasks.ask",
            "tasks.ask.withdraw", "tasks.cancel", "tasks.cancel.force",
        ];
        let mut rows = names.map(|name| verb(name, true, true)).to_vec();
        let surface = build_caller_surface_from_list_verbs(&encode(&rows)).unwrap();
        assert_eq!(surface.paths.len(), names.len());
        let program = format!(r#"{}
globalThis.__callVerb = name => name;
const calls = [memory.delete(), artifacts.export(), lens.export(), loop.try(),
               loop.try["step-1"]["2"](), notes.find(), talk.session.ingest(),
               talk.session.ingest.keep(), tasks.ask(), tasks.ask.withdraw(),
               tasks.cancel(), tasks.cancel.force()];
if (!calls.every(call => call instanceof Promise)) throw new Error("not async");
finish((await Promise.all(calls)).join(","));
"#, surface.js_globals);
        let mut guest = proofs_host::javascript::guest(&program);
        assert_eq!(guest.step(None, &mut 0), GuestStep::Done { output: names.join(",").into_bytes() });

        let dts = &surface.declarations_dts;
        let arena = oxc_allocator::Allocator::default();
        let parser = oxc_parser::Parser::new(&arena, dts, oxc_span::SourceType::d_ts());
        assert!(!parser.parse().diagnostics.has_errors(), "{dts}");
        for key in ["delete", "export", "try", "step-1", "2"] {
            assert!(dts.contains(&format!("readonly \"{key}\":")), "{dts}");
            assert!(!dts.contains(&format!("function {key}(")), "{dts}");
        }
        for (pad, leaf) in [("  ", "ask"), ("    ", "ingest")] {
            let signature = format!("{pad}function {leaf}(input: unknown): Promise<unknown>;\n");
            assert!(dts.contains(&format!("{signature}{pad}namespace {leaf} {{")), "{dts}");
        }
        let invalid = ["import.git", "linux-scope.outcome", "2fa.read"];
        for name in invalid {
            let row = verb(name, true, true);
            let first = name.split_once('.').unwrap().0;
            assert_eq!(build_caller_surface_from_list_verbs(&encode(&vec![row.clone()])),
                Err(SurfaceError::InvalidIdentifier(first.into())));
            rows.push(row);
        }
        for ids in [IdView::Whole, IdView::Model] {
            let (js, types, _) = guest_surface_and_placed(&encode(&rows), ids, None, &[], true);
            assert_eq!(types.as_ref(), Some(dts));
            assert!(invalid.iter().all(|name| !js.contains(name)));
            match ids {
                IdView::Whole => assert_eq!(js, surface.js_globals),
                IdView::Model => for name in names {
                    assert!(js.contains(&format!("\"{name}\", input, \"model\"")), "{js}");
                },
            }
        }
    }
}

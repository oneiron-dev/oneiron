//! Prepare a guest program for its in-program fence. Only syntax, not TypeScript
//! type compatibility, is a condition of admission.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::runner::{FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM};
use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions, CodegenReturn};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::{GetSpan, LabeledSpan, SourceType};
use oxc_transformer::{TransformOptions, Transformer};
use serde::{Deserialize, Serialize};

/// Inclusive at both the caller's input and the runner's code boundary.
pub const MAX_PREPARED_BYTES: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgramLanguage {
    Python,
    JavaScript,
    TypeScript,
}

pub fn parse_language(raw: &str) -> Result<ProgramLanguage, PrepareError> {
    match raw {
        "python" => Ok(ProgramLanguage::Python),
        "javascript" => Ok(ProgramLanguage::JavaScript),
        "typescript" => Ok(ProgramLanguage::TypeScript),
        _ => Err(PrepareError::UnsupportedLanguage(raw.to_owned())),
    }
}

impl ProgramLanguage {
    pub fn fence(self) -> Name {
        match self {
            Self::Python => FENCE_IN_PROGRAM,
            Self::JavaScript | Self::TypeScript => FENCE_JS_IN_PROGRAM,
        }
    }
}

/// One-based line and byte column, zero-based byte offset in the original text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourcePosition {
    pub line: u32,
    pub column: u32,
    pub byte_offset: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PrepareError {
    UnsupportedLanguage(String),
    InputTooLarge {
        bytes: usize,
        max: usize,
    },
    OutputTooLarge {
        bytes: usize,
        max: usize,
    },
    SyntaxError {
        message: String,
        position: SourcePosition,
    },
    PythonScreenRefused(String),
    TransformError {
        message: String,
        position: Option<SourcePosition>,
    },
}

impl fmt::Display for PrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedLanguage(raw) => write!(f, "unsupported program language: {raw}"),
            Self::InputTooLarge { bytes, max } | Self::OutputTooLarge { bytes, max } => {
                let stage = if matches!(self, Self::InputTooLarge { .. }) {
                    "source"
                } else {
                    "prepared source"
                };
                write!(
                    f,
                    "{stage} is {bytes} bytes (1 MiB limit: {max}); fetch large data at run time instead of embedding it, then pass a store() or fromBase64() handle"
                )
            }
            Self::PythonScreenRefused(why) => write!(f, "Python screen refused: {why}"),
            Self::SyntaxError { message, position } => {
                write!(
                    f,
                    "syntax error at {}:{}: {message}",
                    position.line, position.column
                )
            }
            Self::TransformError { message, position } => {
                write!(f, "transform error")?;
                if let Some(pos) = position {
                    write!(f, " at {}:{}", pos.line, pos.column)?;
                }
                write!(f, ": {message}")
            }
        }
    }
}

impl std::error::Error for PrepareError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedProgram {
    pub language: ProgramLanguage,
    pub fence: Name,
    pub source: String,
    pub source_map_json: Option<String>,
    // Keep Oxc's ordered segments so lookups need no separate VLQ decoder.
    mappings: Vec<Mapping>,
}

/// Both pairs use the source map's zero-based lines and UTF-16 columns.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mapping {
    generated: (u32, u32),
    original: (u32, u32),
}

impl PreparedProgram {
    /// Find the source map segment covering a one-based line and byte column.
    /// Indentation before the first segment and unmapped lines have no location.
    pub fn map_generated_position(&self, gen_line: u32, gen_col: u32) -> Option<SourcePosition> {
        let line = gen_line.checked_sub(1)?;
        let (_, generated) = line_at(&self.source, line)?;
        let prefix = generated.get(..gen_col.checked_sub(1)? as usize)?;
        let column = prefix.encode_utf16().count() as u32;
        let end = self
            .mappings
            .partition_point(|m| m.generated <= (line, column));
        let segment = self.mappings.get(end.checked_sub(1)?)?;
        if segment.generated.0 != line {
            return None;
        }

        let map: serde_json::Value = serde_json::from_str(self.source_map_json.as_deref()?).ok()?;
        let original = map["sourcesContent"][0].as_str()?;
        let (line, column) = segment.original;
        let (start, text) = line_at(original, line)?;
        let bytes = byte_column(text, column)?;
        Some(SourcePosition {
            line: line + 1,
            column: bytes + 1,
            byte_offset: start as u32 + bytes,
        })
    }
}

fn byte_column(text: &str, mut units: u32) -> Option<u32> {
    let mut bytes = 0;
    for ch in text.chars() {
        if units == 0 {
            break;
        }
        units = units.checked_sub(ch.len_utf16() as u32)?;
        bytes += ch.len_utf8() as u32;
    }
    (units == 0).then_some(bytes)
}

const LINE_ENDS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

// ECMAScript counts CRLF as a single line terminator.
fn line_starts(text: &str) -> impl Iterator<Item = usize> {
    std::iter::once(0).chain(text.match_indices(LINE_ENDS).filter_map(|(at, end)| {
        let next = at + end.len();
        (end != "\r" || !text[next..].starts_with('\n')).then_some(next)
    }))
}

fn line_at(text: &str, line: u32) -> Option<(usize, &str)> {
    let start = line_starts(text).nth(line as usize)?;
    Some((start, text[start..].split(LINE_ENDS).next().unwrap()))
}

fn position(source: &str, byte_offset: u32) -> SourcePosition {
    let (line, start) = line_starts(source)
        .take_while(|&at| at <= byte_offset as usize)
        .enumerate()
        .last()
        .expect("even an empty program starts at byte zero");
    SourcePosition {
        line: line as u32 + 1,
        column: byte_offset - start as u32 + 1,
        byte_offset,
    }
}

fn diagnostic_offset(labels: &[LabeledSpan]) -> Option<u32> {
    labels
        .iter()
        .find(|l| l.primary())
        .or_else(|| labels.last())
        .map(LabeledSpan::offset)
}

pub fn prepare_program(
    language: ProgramLanguage,
    source: &str,
    allowed_python_calls: &BTreeSet<String>,
) -> Result<PreparedProgram, PrepareError> {
    if source.len() > MAX_PREPARED_BYTES {
        return Err(PrepareError::InputTooLarge {
            bytes: source.len(),
            max: MAX_PREPARED_BYTES,
        });
    }
    let (source_type, path) = match language {
        ProgramLanguage::Python => {
            crate::python_screen::screen_script("program.py", source, allowed_python_calls)
                .map_err(PrepareError::PythonScreenRefused)?;
            return Ok(PreparedProgram {
                language,
                fence: language.fence(),
                source: source.to_owned(),
                source_map_json: None,
                mappings: Vec::new(),
            });
        }
        ProgramLanguage::JavaScript => (SourceType::mjs(), Path::new("program.js")),
        ProgramLanguage::TypeScript => (SourceType::ts(), Path::new("program.ts")),
    };
    prepare_js(language, source, source_type, path)
}

const PREPARE_CACHE_LIMIT: usize = 128;
const PURPOSE_PREPARED_JS: Purpose = Purpose::new("codemode.prepared_js");

#[derive(Default)]
struct PreparedCache {
    by_key: BTreeMap<(Id, usize), String>,
    order: VecDeque<(Id, usize)>,
}

fn prepared_cache() -> &'static Mutex<PreparedCache> {
    static CACHE: OnceLock<Mutex<PreparedCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(PreparedCache::default()))
}

/// Prepares JavaScript or TypeScript to runnable JS source, caching successful outputs by the
/// digest of `(language, source)` and skipping source-map construction when unused.
pub(crate) fn prepare_js_source_cached(
    language: ProgramLanguage,
    source: &str,
) -> Result<String, PrepareError> {
    if source.len() > MAX_PREPARED_BYTES {
        return Err(PrepareError::InputTooLarge {
            bytes: source.len(),
            max: MAX_PREPARED_BYTES,
        });
    }
    let (source_type, path) = match language {
        ProgramLanguage::JavaScript => (SourceType::mjs(), Path::new("program.js")),
        ProgramLanguage::TypeScript => (SourceType::ts(), Path::new("program.ts")),
        ProgramLanguage::Python => {
            return Err(PrepareError::UnsupportedLanguage("python".to_owned()));
        }
    };
    let key = (
        Id::of(PURPOSE_PREPARED_JS, &[&[language as u8], source.as_bytes()]),
        source.len(),
    );
    if let Ok(cache) = prepared_cache().lock()
        && let Some(hit) = cache.by_key.get(&key)
    {
        return Ok(hit.clone());
    }
    let compiled = prepare_js_source(source, source_type, path)?;
    if let Ok(mut cache) = prepared_cache().lock()
        && !cache.by_key.contains_key(&key)
    {
        if cache.order.len() >= PREPARE_CACHE_LIMIT
            && let Some(oldest) = cache.order.pop_front()
        {
            cache.by_key.remove(&oldest);
        }
        cache.order.push_back(key);
        cache.by_key.insert(key, compiled.clone());
    }
    Ok(compiled)
}

fn prepare_js_source(
    source: &str,
    source_type: SourceType,
    path: &Path,
) -> Result<String, PrepareError> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    let syntax = |message, labels: &[LabeledSpan]| PrepareError::SyntaxError {
        message,
        position: position(source, diagnostic_offset(labels).unwrap_or(0)),
    };
    let mut errors = parsed.diagnostics.errors();
    let error = if parsed.fatal_error {
        errors.last()
    } else {
        errors.next()
    };
    if let Some(error) = error {
        return Err(syntax(error.to_string(), &error.labels));
    }
    let mut program = parsed.program;
    if source_type.is_typescript() {
        let bound = SemanticBuilder::new().with_enum_eval(true).build(&program);
        let result = Transformer::new(&allocator, path, &TransformOptions::default())
            .build_with_scoping(bound.semantic.into_scoping(), &mut program);
        if let Some(error) = result.diagnostics.errors().next() {
            return Err(PrepareError::TransformError {
                message: error.to_string(),
                position: diagnostic_offset(&error.labels).map(|at| position(source, at)),
            });
        }
        program.body.retain(|stmt| {
            !stmt
                .as_module_declaration()
                .is_some_and(|decl| decl.is_export() && decl.span().is_unspanned())
        });
    }
    let diagnostics = SemanticBuilder::new_compiler().build(&program).diagnostics;
    if let Some(error) = diagnostics.errors().next() {
        return Err(syntax(error.to_string(), &error.labels));
    }
    let generated = Codegen::new().build(&program);
    if generated.code.len() > MAX_PREPARED_BYTES {
        return Err(PrepareError::OutputTooLarge {
            bytes: generated.code.len(),
            max: MAX_PREPARED_BYTES,
        });
    }
    Ok(generated.code)
}

fn prepare_js(
    language: ProgramLanguage,
    source: &str,
    source_type: SourceType,
    path: &Path,
) -> Result<PreparedProgram, PrepareError> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    let syntax = |message, labels: &[LabeledSpan]| PrepareError::SyntaxError {
        message,
        position: position(source, diagnostic_offset(labels).unwrap_or(0)),
    };
    // The fatal diagnostic follows any recovery diagnostics. For `const n: T`
    // in JS, the parser first reports a missing initializer on `n`, then
    // stops at the `:`. Report the location where parsing stopped.
    let mut errors = parsed.diagnostics.errors();
    let error = if parsed.fatal_error {
        errors.last()
    } else {
        errors.next()
    };
    if let Some(error) = error {
        return Err(syntax(error.to_string(), &error.labels));
    }
    let mut program = parsed.program;
    if source_type.is_typescript() {
        let bound = SemanticBuilder::new().with_enum_eval(true).build(&program);
        let result = Transformer::new(&allocator, path, &TransformOptions::default())
            .build_with_scoping(bound.semantic.into_scoping(), &mut program);
        if let Some(error) = result.diagnostics.errors().next() {
            return Err(PrepareError::TransformError {
                message: error.to_string(),
                position: diagnostic_offset(&error.labels).map(|at| position(source, at)),
            });
        }
        // When all imports/exports were type-only, Oxc can add a synthetic
        // `export {}`. The runner executes a function body, not a module.
        program.body.retain(|stmt| {
            !stmt
                .as_module_declaration()
                .is_some_and(|decl| decl.is_export() && decl.span().is_unspanned())
        });
    }
    // Oxc defers some early syntax errors to binding. Check the executable
    // AST, not the TS bindings (which can conflict in type space only).
    let diagnostics = SemanticBuilder::new_compiler().build(&program).diagnostics;
    if let Some(error) = diagnostics.errors().next() {
        return Err(syntax(error.to_string(), &error.labels));
    }
    let options = CodegenOptions {
        source_map_path: Some(path.to_owned()),
        ..Default::default()
    };
    let generated = Codegen::new().with_options(options).build(&program);
    from_codegen(language, generated)
}

fn from_codegen(
    language: ProgramLanguage,
    generated: CodegenReturn<'_>,
) -> Result<PreparedProgram, PrepareError> {
    if generated.code.len() > MAX_PREPARED_BYTES {
        return Err(PrepareError::OutputTooLarge {
            bytes: generated.code.len(),
            max: MAX_PREPARED_BYTES,
        });
    }
    let map = generated
        .map
        .expect("source_map_path enables the source map");
    let mappings = map
        .get_tokens()
        .map(|token| Mapping {
            generated: (token.get_dst_line(), token.get_dst_col()),
            original: (token.get_src_line(), token.get_src_col()),
        })
        .collect();
    Ok(PreparedProgram {
        language,
        fence: language.fence(),
        source: generated.code,
        source_map_json: Some(map.to_json_string()),
        mappings,
    })
}

#[cfg(test)]
mod tests {
    use super::ProgramLanguage::*;
    use super::*;

    #[test]
    fn only_official_languages_select_fences() {
        for (raw, language, fence) in [
            ("python", Python, FENCE_IN_PROGRAM),
            ("javascript", JavaScript, FENCE_JS_IN_PROGRAM),
            ("typescript", TypeScript, FENCE_JS_IN_PROGRAM),
        ] {
            assert_eq!(parse_language(raw), Ok(language));
            assert_eq!(language.fence(), fence);
        }
        for raw in ["py", "js", "ts", "TypeScript", "python ", ""] {
            assert_eq!(
                parse_language(raw),
                Err(PrepareError::UnsupportedLanguage(raw.into()))
            );
        }
    }

    fn syntax_position(language: ProgramLanguage, text: &str) -> SourcePosition {
        match prepare_program(language, text, &BTreeSet::new()) {
            Err(PrepareError::SyntaxError { position, .. }) => position,
            other => panic!("expected a syntax error, got {other:?}"),
        }
    }

    #[test]
    fn type_only_conflicts_do_not_mask_executable_syntax_errors() {
        let types = "type A = number; type A = string; export type { A };\n";
        let text = format!("{types}finish('ok');");
        let js = prepare_program(TypeScript, &text, &BTreeSet::new()).unwrap();
        assert_eq!(js.source.trim(), r#"finish("ok");"#);
        let text = format!("{types}break;");
        assert_eq!(syntax_position(TypeScript, &text).line, 2);
    }

    #[test]
    fn maps_erased_lines_and_utf16_segments_to_original_bytes() {
        let text = concat!(
            "interface Example {\r\n  text: string;\r\n}\r\n",
            "type Choice =\r\n  Example | null;\r\n",
            "  const value: Choice = { text: 'é🦊' };\r\n",
            "  finish('é🦊' + value.text);",
        );
        let js = prepare_program(TypeScript, text, &BTreeSet::new()).unwrap();
        let (index, line) = js
            .source
            .lines()
            .enumerate()
            .find(|(_, s)| s.contains("finish"))
            .unwrap();
        let generated = index as u32 + 1;
        assert!(generated < 7);
        assert_eq!(
            js.map_generated_position(generated, 1),
            Some(SourcePosition {
                line: 7,
                column: 3,
                byte_offset: 122
            })
        );
        let column = line.find("value").unwrap() as u32 + 1;
        assert_eq!(
            js.map_generated_position(generated, column),
            Some(SourcePosition {
                line: 7,
                column: 21,
                byte_offset: 140
            })
        );
        assert_eq!(js.map_generated_position(0, 1), None);
        assert_eq!(js.map_generated_position(1, 0), None);
        assert_eq!(js.map_generated_position(generated + 1, 1), None);
    }

    #[test]
    fn oversize_source_explains_how_to_pass_large_data() {
        let source = " ".repeat(MAX_PREPARED_BYTES + 1);
        let why = prepare_js_source_cached(JavaScript, &source)
            .unwrap_err()
            .to_string();
        assert!(why.contains("1 MiB") && why.contains("store"), "{why}");
    }

    #[test]
    fn expansion_must_fit_the_runner_too() {
        use std::fmt::Write;
        let mut text = String::new();
        for i in 0..10_000 {
            writeln!(text, "enum E{i} {{ A, B, C }}").unwrap();
        }
        assert!(text.len() < MAX_PREPARED_BYTES);
        assert!(matches!(
            prepare_program(TypeScript, &text, &BTreeSet::new()),
            Err(PrepareError::OutputTooLarge { bytes, max: MAX_PREPARED_BYTES })
                if bytes > MAX_PREPARED_BYTES
        ));
    }

    #[test]
    fn python_uses_the_callers_screen_without_changing_the_text() {
        let allowed = BTreeSet::from(["print".into()]);
        let source = "print('hello')\n";
        let py = prepare_program(Python, source, &allowed).unwrap();
        assert_eq!(py.source, source);
        assert_eq!(py.fence, FENCE_IN_PROGRAM);
        assert_eq!(py.source_map_json, None);
        assert_eq!(py.map_generated_position(1, 1), None);
        assert!(matches!(
            prepare_program(Python, source, &BTreeSet::new()),
            Err(PrepareError::PythonScreenRefused(_))
        ));
        for forbidden in ["eval('2 + 2')", "# coding: utf-8\nprint(1)"] {
            let why =
                crate::python_screen::screen_script("program.py", forbidden, &allowed).unwrap_err();
            assert_eq!(
                prepare_program(Python, forbidden, &allowed),
                Err(PrepareError::PythonScreenRefused(why))
            );
        }
    }

    #[test]
    fn cached_js_prepare_matches_prepare_program_and_handles_errors() {
        let js = "const x = JSON.parse(input); finish(String(x.n + 1));";
        let ts = "const add = (a: number, b: number): number => a + b; finish(String(add(2, 3)));";
        for (lang, src) in [(JavaScript, js), (TypeScript, ts)] {
            let full = prepare_program(lang, src, &BTreeSet::new()).unwrap();
            let first = prepare_js_source_cached(lang, src).unwrap();
            let second = prepare_js_source_cached(lang, src).unwrap();
            assert_eq!(first, full.source);
            assert_eq!(second, full.source);
        }
        assert!(matches!(
            prepare_js_source_cached(JavaScript, "const x: number = 1;"),
            Err(PrepareError::SyntaxError { .. })
        ));
        assert!(matches!(
            prepare_js_source_cached(JavaScript, &"a".repeat(MAX_PREPARED_BYTES + 1)),
            Err(PrepareError::InputTooLarge { .. })
        ));
    }
}

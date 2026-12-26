//! Syntax only, in process. No module resolution, file reads or type checker.

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::{GetSpan, LabeledSpan, SourceType};
use oxc_transformer::{TransformOptions, Transformer, TypeScriptOptions};
use std::{fmt, path::Path};

#[derive(Debug, PartialEq, Eq)]
pub struct TsCompileError {
    pub filename: String,
    /// One-based line and byte column in the source.
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for TsCompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.filename, self.line, self.column, self.message
        )
    }
}

impl std::error::Error for TsCompileError {}

/// Compile a TypeScript guest. A .js snippet may already be JavaScript: keep
/// that source verbatim, including line numbers, comments and fuel cost.
pub fn compile_ts_to_js(source: &str, filename: &str) -> Result<String, TsCompileError> {
    let allocator = Allocator::default();
    let path = Path::new(filename);
    let parse_options = ParseOptions {
        allow_return_outside_function: true,
        ..ParseOptions::default()
    };
    if filename.ends_with(".js") && !source.contains("oneiron.call<") {
        let js = Parser::new(&allocator, source, SourceType::mjs())
            .with_options(parse_options)
            .parse();
        if !js.fatal_error && js.diagnostics.errors().next().is_none() {
            return Ok(source.to_owned());
        }
    }
    let diagnostic = |message: String, labels: &[LabeledSpan]| {
        let at = labels
            .iter()
            .find(|label| label.primary())
            .or_else(|| labels.last())
            .map_or(0, |label| label.offset() as usize);
        let before = &source.as_bytes()[..at.min(source.len())];
        TsCompileError {
            filename: filename.to_owned(),
            line: 1 + before.iter().filter(|&&b| b == b'\n').count(),
            column: before.len()
                - before
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map_or(0, |i| i + 1)
                + 1,
            message,
        }
    };
    let parsed = Parser::new(&allocator, source, SourceType::ts())
        .with_options(parse_options)
        .parse();
    if let Some(error) = parsed.diagnostics.errors().next() {
        return Err(diagnostic(error.to_string(), &error.labels));
    }
    let mut program = parsed.program;
    let bound = SemanticBuilder::new().with_enum_eval(true).build(&program);
    let options = TransformOptions {
        typescript: TypeScriptOptions::default(),
        ..TransformOptions::default()
    };
    let transformed = Transformer::new(&allocator, path, &options)
        .build_with_scoping(bound.semantic.into_scoping(), &mut program);
    if let Some(error) = transformed.diagnostics.errors().next() {
        return Err(diagnostic(error.to_string(), &error.labels));
    }
    // After type-only imports the transformer can leave an empty module marker.
    // QuickJS runs an async function body, not a module.
    program.body.retain(|stmt| {
        !stmt
            .as_module_declaration()
            .is_some_and(|decl| decl.is_export() && decl.span().is_unspanned())
    });
    let checked = SemanticBuilder::new_compiler().build(&program);
    if let Some(error) = checked.diagnostics.errors().next() {
        return Err(diagnostic(error.to_string(), &error.labels));
    }
    Ok(Codegen::new().build(&program).code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::runner::GuestStep;

    #[test]
    fn typed_functions_and_enums_produce_executable_javascript() {
        let js = compile_ts_to_js(
            r#"
            interface Item { n: number }
            type Boxed<T> = { value?: T };
            enum Scale { Double = 2 }
            async function get<T>(box: Boxed<T>): Promise<T> { return box.value as T; }
            const item: Item = await get<Item>({ value: { n: 21 } });
            finish(item?.n * Scale.Double);
        "#,
            "typed.ts",
        )
        .unwrap();
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let fence = proofs_host::javascript::fence(fuel);
        let mut guest = fence.load(js.as_bytes(), b"", &mut fuel).unwrap();
        assert!(
            matches!(guest.step(None, &mut fuel), GuestStep::Done { output } if output == b"42")
        );
    }

    #[test]
    fn syntax_errors_refer_to_the_original_source() {
        let error =
            || compile_ts_to_js("type T = number;\nconst bad: T = ;", "broken.ts").unwrap_err();
        let first = error();
        assert_eq!(first, error());
        assert_eq!(first.filename, "broken.ts");
        assert_eq!(first.line, 2);
        assert!(!first.message.is_empty());
    }

    #[test]
    fn compiles_ts_handler_with_top_level_return() {
        let early = compile_ts_to_js(
            r#"
            interface Args { n?: number }
            const args: Args = JSON.parse(input);
            if (args.n === undefined) {
                finish(null);
                return;
            }
            const doubled: number = await Promise.resolve<number>(args.n * 2);
            finish(doubled);
        "#,
            "handler.ts",
        )
        .unwrap();
        assert!(!early.contains("interface Args"));
        assert!(!early.contains(": Args"));
        assert!(!early.contains(": number"));
        assert!(early.contains("return;"));
        assert!(early.contains("await"));

        let with_value = compile_ts_to_js(
            r#"
            const answer: number = await Promise.resolve<number>(42);
            return answer as number;
        "#,
            "handler.ts",
        )
        .unwrap();
        assert!(!with_value.contains(": number"));
        assert!(!with_value.contains("as number"));
        assert!(with_value.contains("return answer;"));

        let snippet = compile_ts_to_js(
            "const n: number = input.length; if (!n) { finish(0); return; } finish(n);",
            "guest.js",
        )
        .unwrap();
        assert!(!snippet.contains(": number"));
        assert!(snippet.contains("return;"));

        assert!(compile_ts_to_js("const bad: number = ; return;", "broken.ts").is_err());
        assert!(
            compile_ts_to_js(
                "const x: number = 1; const x: number = 2; return;",
                "redeclared.ts"
            )
            .is_err()
        );
    }
}

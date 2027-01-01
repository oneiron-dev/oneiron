//! Generate host-home's aggregated test modules here so the `oneiron` build stamp never
//! depends on tests. The macro expands at `tests/all/main.rs`. Its relative `#[path]`
//! attributes preserve each test file's module resolution from `tests/`.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::Path;
use std::{env, fs};

const TESTS: &str = "../../hosts/home/tests";

/// The words of the language that cannot name a module (edition 2024, strict and reserved).
const KEYWORDS: [&str; 51] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

fn main() {
    println!("cargo::rerun-if-changed={TESTS}");
    let package = env::var_os("CARGO_MANIFEST_DIR").expect("cargo names the package's folder");
    let tests = Path::new(&package).join(TESTS);
    let lines = modules_in(&tests);
    let modules = format!(
        "/// Host-home tests that can share one process.\n\
         #[macro_export]\nmacro_rules! modules {{\n    () => {{\n{lines}    }};\n}}\n"
    );
    let out = env::var_os("OUT_DIR").expect("cargo names the build's own folder");
    fs::write(Path::new(&out).join("modules.rs"), modules).expect("the list of modules is written");
}

fn modules_in(tests: &Path) -> String {
    let list =
        fs::read_to_string(tests.join("own_process.txt")).expect("tests/own_process.txt reads");
    let mut lines = String::new();
    let mut own = BTreeSet::new();
    for line in list.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (stem, reason) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if reason.trim().is_empty() || !tests.join(format!("{stem}.rs")).is_file() {
            let fault =
                format!("tests/own_process.txt: `{line}` is no `<stem> <reason>` of a file");
            writeln!(lines, "compile_error!({fault:?});").unwrap();
        }
        own.insert(stem);
    }

    let mut files: Vec<_> = fs::read_dir(tests)
        .expect("the folder tests/ reads")
        .map(|entry| entry.expect("an entry of tests/ reads").path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    files.sort();
    for file in files {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if own.contains(stem) {
            continue;
        }
        if is_module_name(stem) {
            writeln!(lines, "#[path = \"../{stem}.rs\"]\npub mod {stem};").unwrap();
        } else {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let fault = format!(
                "tests/{name} cannot name a module: rename it, or name it in tests/own_process.txt"
            );
            writeln!(lines, "compile_error!({fault:?});").unwrap();
        }
    }
    lines
}

fn is_module_name(stem: &str) -> bool {
    let mut chars = stem.chars();
    let first = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    first
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && stem != "_"
        && !KEYWORDS.contains(&stem)
}

//! The list of the modules of host-home's one test program `all` (`hosts/home/tests/all/main.rs`), made from the
//! folder `hosts/home/tests` at each build: every file `<stem>.rs` there is the module `<stem>`, but for the stems
//! `tests/own_process.txt` names, which keep a process of their own. No list is kept by hand: a file put into the
//! folder is in `all` at its next build with no line to add, and two changes that each add a file touch no line in
//! common.
//!
//! The list is made here, in a package that only host-home's tests depend on, and not by host-home's build script:
//! what that script tells cargo to watch is what the program `oneiron` is built from (`host_built_from`), and a test
//! is not.
//!
//! The list is the macro `modules!`, and `all` expands it at its root, where a `#[path]` is told from the folder of
//! `all/main.rs`: so each module names its file `../<stem>.rs`, at whatever place the tree stands. A `#[path]` file is
//! read as a `mod.rs` is, so what it declares in turn (`mod seat_window_support;`,
//! `#[path = "../src/inference.rs"] mod inference;`) resolves from `tests/`, as in the file's own program. A module is
//! `pub`, as the root of that program is, so that the same items count as used.

use std::path::{Path, PathBuf};
use std::{env, fs};

/// The folder of host-home's test files, from this package's folder.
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
    let (own, mut lines) = own_process(&tests);
    for file in test_files(&tests) {
        let stem = file
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        if !own.iter().any(|own| own == stem) {
            lines.push_str(&module(&file, stem));
        }
    }
    let list = format!(
        "/// Each test file of host-home as the module of its stem, but for those that keep a process of their own.\n\
         #[macro_export]\nmacro_rules! modules {{\n    () => {{\n{lines}    }};\n}}\n"
    );
    let out = env::var_os("OUT_DIR").expect("cargo names the build's own folder");
    fs::write(Path::new(&out).join("modules.rs"), list).expect("the list of modules is written");
}

/// The stems `tests/own_process.txt` names, one `<stem> <reason>` a line (a line that begins with `#` says why the
/// list is there), and a `compile_error!` for each line that names no file of `tests/` or gives no reason.
fn own_process(tests: &Path) -> (Vec<String>, String) {
    let list = fs::read_to_string(tests.join("own_process.txt")).unwrap_or_default();
    let (mut stems, mut faults) = (Vec::new(), String::new());
    for line in list.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (stem, reason) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if reason.trim().is_empty() || !tests.join(format!("{stem}.rs")).is_file() {
            let fault =
                format!("tests/own_process.txt: `{line}` is no `<stem> <reason>` of a file");
            faults.push_str(&format!("compile_error!({fault:?});\n"));
        }
        stems.push(stem.to_string());
    }
    (stems, faults)
}

/// The files `tests/*.rs` in the order of their names: a folder beside them (`all/`, `fixtures/`) is none.
fn test_files(tests: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(tests)
        .expect("the folder tests/ reads")
        .map(|entry| entry.expect("an entry of tests/ reads").path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    files.sort();
    files
}

/// The lines that make `file` the module `stem` of `all`, or a `compile_error!` when `stem` cannot name a module.
fn module(file: &Path, stem: &str) -> String {
    if is_module_name(stem) {
        let path = format!("../{stem}.rs");
        return format!("#[path = {path:?}]\npub mod {stem};\n");
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let fault = format!(
        "tests/{name} cannot name a module: rename it, or name it in tests/own_process.txt"
    );
    format!("compile_error!({fault:?});\n")
}

/// Whether `stem` can name a module: a letter or `_`, then letters, digits and `_`, and no word of the language.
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

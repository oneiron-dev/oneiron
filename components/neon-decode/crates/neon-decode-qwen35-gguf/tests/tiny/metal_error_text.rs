// SPDX-License-Identifier: Apache-2.0
//! Static checks that no error the Metal owner returns can carry a
//! filesystem path. `create_device` errors reach the wire (as
//! `execution.fallback_reason` and refusal details), and the library search
//! paths name the executable's folder and `$NEON_QWEN35_METALLIB`, which can
//! lie under a user's home: they may go to stderr only. These read the
//! source text, so they run on every target, including those that never
//! compile `src/metal.rs` or the bridge.

const OWNER: &str = include_str!("../../src/metal.rs");
const BRIDGE: &str = include_str!("../../../../metal/qwen35_metal.mm");

/// What a path-free error string must not interpolate.
const PATH_SOURCES: [&str; 9] = [
    "searched_paths",
    "LOADED_FROM",
    "current_exe",
    "env::var",
    "OUT_DIR",
    "PathBuf",
    "Path::",
    ".display()",
    "to_string_lossy",
];

/// Byte ranges of every call `opener ... )` in Rust source `text`, from the
/// opener to its matching parenthesis. String literals, char literals and
/// line comments are skipped, so a parenthesis inside them does not count.
fn call_spans(text: &str, opener: &str) -> Vec<(usize, usize)> {
    assert!(opener.ends_with('('));
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for (start, _) in text.match_indices(opener) {
        let mut depth = 1usize;
        let mut i = start + opener.len();
        while depth > 0 {
            assert!(i < bytes.len(), "unclosed call at byte {start}");
            match bytes[i] {
                b'"' => {
                    i += 1;
                    while bytes[i] != b'"' {
                        i += if bytes[i] == b'\\' { 2 } else { 1 };
                    }
                }
                // A char literal 'x' or '\x'; any other quote is a lifetime.
                b'\'' if bytes.get(i + 2) == Some(&b'\'') => i += 2,
                b'\'' if bytes.get(i + 1) == Some(&b'\\') && bytes.get(i + 3) == Some(&b'\'') => i += 3,
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    while bytes[i] != b'\n' {
                        i += 1;
                    }
                }
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        spans.push((start, i));
    }
    spans
}

pub(super) fn no_error_string_interpolates_a_path() {
    let mut seen = 0;
    for opener in ["format!(", "Err(", "ok_or_else(", "map_err("] {
        for (start, end) in call_spans(OWNER, opener) {
            let span = &OWNER[start..end];
            for source in PATH_SOURCES {
                assert!(!span.contains(source), "an error string interpolates {source}: {span}");
            }
            seen += 1;
        }
    }
    // The scanner really found the error strings of metal.rs.
    assert!(seen >= 50, "only {seen} calls found (59 when this test was written)");
}

pub(super) fn searched_paths_reach_only_the_search_and_stderr() {
    let stderr = call_spans(OWNER, "eprintln!(");
    let mut uses = 0;
    for (at, _) in OWNER.match_indices("searched_paths()") {
        let line_start = OWNER[..at].rfind('\n').map_or(0, |n| n + 1);
        let line = OWNER[line_start..].lines().next().unwrap().trim();
        let allowed = line.starts_with("fn searched_paths()")
            || line == "for path in searched_paths() {"
            || stderr.iter().any(|&(start, end)| start < at && at < end);
        assert!(allowed, "searched_paths() used outside the search and stderr: {line}");
        uses += 1;
    }
    assert_eq!(uses, 3, "the definition, the search loop and the stderr report");
}

pub(super) fn the_library_errors_name_no_path() {
    // The two errors of verify_library: what is wrong, the pinned digest,
    // where the library is expected, and that the paths are on stderr.
    assert!(OWNER.contains(
        "\"Metal library qwen35_metal.metallib not found beside the executable or at the path in \\"
    ));
    assert!(OWNER.contains("\"Metal library qwen35_metal.metallib has sha256 {actual}, expected {METALLIB_SHA256} \\"));
    assert_eq!(OWNER.matches("the searched paths are on stderr").count(), 1);
    assert_eq!(OWNER.matches("the path is on stderr").count(), 1);
}

pub(super) fn bridge_uses_no_filesystem_api() {
    for name in [
        "NSURL",
        "fopen",
        "NSFileManager",
        "NSBundle",
        "NSHomeDirectory",
        "getcwd",
        "realpath",
        "newLibraryWithURL",
        "newLibraryWithFile",
        "contentsOfFile",
    ] {
        assert!(!BRIDGE.contains(name), "qwen35_metal.mm uses {name}");
    }
}

pub(super) fn call_spans_skip_literals_and_comments() {
    let text = "a format!(\"x) {}\", f(')', '\\'')) // ) \n format!(\"(\" // (\n , y) z";
    let spans: Vec<&str> = call_spans(text, "format!(").into_iter().map(|(s, e)| &text[s..e]).collect();
    assert_eq!(spans, ["format!(\"x) {}\", f(')', '\\''))", "format!(\"(\" // (\n , y)"]);
}

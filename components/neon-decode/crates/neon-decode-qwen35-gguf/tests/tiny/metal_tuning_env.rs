// SPDX-License-Identifier: Apache-2.0
//! Static checks of the release rule for the seven `NEON_QWEN35_*` tuning
//! and math environment variables: the Metal bridge reads them only inside
//! `#if NEON_QWEN35_ALLOW_TUNING_ENV`, and build.rs defines that macro only
//! for the `metal-tuning-env` feature. These read the source text, so they
//! run on every target, including those that never compile the bridge.

use std::collections::BTreeSet;

const BRIDGE: &str = include_str!("../../../../metal/qwen35_metal.mm");
const BUILD_SCRIPT: &str = include_str!("../../build.rs");
const DEFINE: &str = "-DNEON_QWEN35_ALLOW_TUNING_ENV=1";
const TUNING_NAMES: [&str; 7] = [
    "NEON_QWEN35_GEMM_F32",
    "NEON_QWEN35_MATH_MODE",
    "NEON_QWEN35_METAL_GATHER",
    "NEON_QWEN35_PREFILL_MV",
    "NEON_QWEN35_SCALAR_TILE",
    "NEON_QWEN35_SERIAL_ATTN",
    "NEON_QWEN35_WIDE_D",
];

/// Where a line of the bridge sits relative to `#if NEON_QWEN35_ALLOW_TUNING_ENV`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Branch {
    /// Outside every such conditional.
    Neither,
    /// Inside its `#if` branch: compiled only with the define.
    Tuning,
    /// Inside its `#else` branch: compiled only without the define.
    Release,
}

/// The branch of every line of `text`, tracking nested preprocessor
/// conditionals (`#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`, `#endif`).
fn branches(text: &str) -> Vec<Branch> {
    // Open conditionals: (opened by `#if NEON_QWEN35_ALLOW_TUNING_ENV`, past its `#else`).
    let mut open: Vec<(bool, bool)> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let directive = line.trim_start().strip_prefix('#').map(str::trim_start).unwrap_or("");
        let word = directive.split_whitespace().next().unwrap_or("");
        match word {
            "if" | "ifdef" | "ifndef" => {
                let tuning = directive.split_whitespace().collect::<Vec<_>>() == ["if", "NEON_QWEN35_ALLOW_TUNING_ENV"];
                open.push((tuning, false));
            }
            "elif" | "else" => open.last_mut().expect("#else without #if").1 = true,
            "endif" => {
                open.pop().expect("#endif without #if");
            }
            _ => {}
        }
        let tuning = open.iter().any(|&(tuning, past_else)| tuning && !past_else);
        let release = open.iter().any(|&(tuning, past_else)| tuning && past_else);
        out.push(match (tuning, release) {
            (true, false) => Branch::Tuning,
            (false, true) => Branch::Release,
            (false, false) => Branch::Neither,
            (true, true) => panic!("nested tuning conditionals: {line}"),
        });
    }
    assert!(open.is_empty(), "unbalanced preprocessor conditionals");
    out
}

/// Every `"NEON_QWEN35_...` string literal name in `text`.
fn literal_names(text: &str) -> Vec<&str> {
    text.match_indices("\"NEON_QWEN35_")
        .map(|(at, _)| {
            let rest = &text[at + 1..];
            &rest[..rest.find('"').expect("closed string literal")]
        })
        .collect()
}

pub(super) fn every_environment_read_lies_in_the_tuning_branch() {
    let branches = branches(BRIDGE);
    let mut reads = 0;
    for (line, branch) in BRIDGE.lines().zip(&branches) {
        if line.contains("getenv") || line.contains("\"NEON_QWEN35_") {
            assert_eq!(*branch, Branch::Tuning, "outside #if NEON_QWEN35_ALLOW_TUNING_ENV: {line}");
            reads += 1;
        }
    }
    // The six switch names, the lambda's read and the math-mode read.
    assert_eq!(reads, 8);
    let opened = BRIDGE.lines().filter(|l| l.trim() == "#if NEON_QWEN35_ALLOW_TUNING_ENV").count();
    assert_eq!(opened, 2, "the six switches and the math mode");
}

pub(super) fn exactly_the_seven_names_occur() {
    let names = literal_names(BRIDGE);
    assert_eq!(names.len(), 7, "{names:?}");
    assert_eq!(names.into_iter().collect::<BTreeSet<_>>(), BTreeSet::from(TUNING_NAMES));
}

pub(super) fn release_branch_compiles_in_the_unset_defaults() {
    assert!(
        BRIDGE.contains(
            "#ifndef NEON_QWEN35_ALLOW_TUNING_ENV\n#define NEON_QWEN35_ALLOW_TUNING_ENV 0\n#endif\n"
        ),
        "the macro defaults to 0"
    );
    let release: Vec<&str> = BRIDGE
        .lines()
        .zip(branches(BRIDGE))
        .filter(|&(_, b)| b == Branch::Release)
        .map(|(l, _)| l.trim())
        .collect();
    for line in [
        "d->scalar_tile = false;",
        "d->wide_d = false;",
        "d->metal_gather = false;",
        "d->serial_attention = false;",
        "d->gemm_f32 = false;",
        "d->prefill_mv = false;",
        // What an unset NEON_QWEN35_MATH_MODE selects in the tuning branch.
        "opts.mathMode = MTLMathModeFast;",
        "opts.mathFloatingPointFunctions = MTLMathFloatingPointFunctionsFast;",
    ] {
        assert!(release.contains(&line), "release branch lacks {line}");
    }
    // The bridge reports which branch it was compiled with.
    assert!(BRIDGE.contains("out->tuning_env = NEON_QWEN35_ALLOW_TUNING_ENV ? 1u : 0u;"));
}

pub(super) fn build_script_defines_the_macro_only_for_the_feature() {
    assert_eq!(BUILD_SCRIPT.matches(DEFINE).count(), 1);
    assert_eq!(BUILD_SCRIPT.matches("CARGO_FEATURE_METAL_TUNING_ENV").count(), 1);
    let lines: Vec<&str> = BUILD_SCRIPT.lines().map(str::trim).collect();
    let at = lines.iter().position(|l| l.contains(DEFINE)).unwrap();
    assert_eq!(lines[at], format!("clang.arg(\"{DEFINE}\");"));
    assert_eq!(lines[at - 1], "if env::var_os(\"CARGO_FEATURE_METAL_TUNING_ENV\").is_some() {");
    assert_eq!(lines[at + 1], "}");
}

pub(super) fn tuning_constant_follows_the_feature() {
    assert_eq!(neon_decode_qwen35_gguf::METAL_TUNING_ENV, cfg!(feature = "metal-tuning-env"));
}

pub(super) fn branch_tracking_sees_nesting_and_else() {
    let text = "a\n#if NEON_QWEN35_ALLOW_TUNING_ENV\nb\n#ifdef X\nc\n#endif\n#else\nd\n#endif\ne\n";
    let got: Vec<(&str, Branch)> = text.lines().zip(branches(text)).collect();
    assert_eq!(got[0], ("a", Branch::Neither));
    assert_eq!(got[2], ("b", Branch::Tuning));
    assert_eq!(got[4], ("c", Branch::Tuning));
    assert_eq!(got[7], ("d", Branch::Release));
    assert_eq!(got[9], ("e", Branch::Neither));
    assert_eq!(literal_names("x(\"NEON_QWEN35_A\"); y(\"NEON_QWEN35_B\")"), ["NEON_QWEN35_A", "NEON_QWEN35_B"]);
}

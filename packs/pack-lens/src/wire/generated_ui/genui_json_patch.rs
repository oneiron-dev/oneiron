//! RFC-6902 JSON Patch for the patch stream profile (FIX 7968): the
//! operation type, its all-or-nothing application over RFC-6901 pointers,
//! and the diff that writes one card's refinement as operations.
//!
//! This is transport vocabulary only. The card-local `$state` patch
//! ([`super::GeneratedUiStatePatch`]) keeps its own add/replace/remove rules,
//! and a patched card is decoded and validated again whole, so a patch can
//! never carry what a complete card could not.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/generated_ui/genui_json_patch.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

/// One RFC-6902 operation. Paths and `from` are RFC-6901 JSON Pointers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeneratedUiJsonPatchOperation {
    Add { path: String, value: Value },
    Remove { path: String },
    Replace { path: String, value: Value },
    Move { from: String, path: String },
    Copy { from: String, path: String },
    Test { path: String, value: Value },
}

fn invalid(message: impl Into<String>) -> Error {
        todo!()
    }

/// Applies every operation to `document`, or none: a failing operation
/// leaves `document` as it was.
pub(super) fn apply_json_patch(
    document: &mut Value,
    operations: &[GeneratedUiJsonPatchOperation],
) -> Result<()> {
        todo!()
    }

/// RFC-6902 §4.6 equality: numbers are equal when their values are, an
/// integer and a float included; arrays element by element; objects member
/// by member, in any order. No integer is converted to a float.
fn json_equal(left: &Value, right: &Value) -> bool {
        todo!()
    }

enum Numeric {
    Integer(i128),
    Float(f64),
}

fn numeric(number: &serde_json::Number) -> Option<Numeric> {
        todo!()
    }

fn numbers_equal(left: &serde_json::Number, right: &serde_json::Number) -> bool {
        todo!()
    }

/// One RFC-6901 reference token, escaped.
pub(super) fn pointer_token(token: &str) -> String {
        todo!()
    }

fn tokens(pointer: &str) -> Result<Vec<String>> {
        todo!()
    }

fn array_index(token: &str, len: usize, allow_end: bool) -> Result<usize> {
        todo!()
    }

fn target<'a>(document: &'a Value, pointer: &str) -> Result<&'a Value> {
        todo!()
    }

fn target_mut<'a>(document: &'a mut Value, pointer: &str) -> Result<&'a mut Value> {
        todo!()
    }

/// The parent of `pointer` and its last token; `None` for the whole document.
fn split_last(pointer: &str) -> Result<Option<(String, String)>> {
        todo!()
    }

fn add(document: &mut Value, pointer: &str, value: Value) -> Result<()> {
        todo!()
    }

fn remove(document: &mut Value, pointer: &str) -> Result<Value> {
        todo!()
    }

/// The operations that turn `before` into `after`. The members named in
/// `keyed` are diffed one entry at a time, so a node is addressed by its
/// stable id and a `$state` value by its key; any other member that changed
/// is replaced whole.
pub(super) fn diff_json(
    before: &Value,
    after: &Value,
    keyed: &[&str],
) -> Vec<GeneratedUiJsonPatchOperation> {
        todo!()
    }

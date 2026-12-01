// PORTED FROM crates/oneiron/src/build_cache/reapi.rs and crates/oneiron/src/build_cache.rs (the step's checks) @ fc850abbb26
//! The key of a step in the outside format of REAPI v2 (port of the old `build_cache/reapi.rs` and the step's
//! checks of the old `build_cache.rs`). The key is the SHA-256 digest of a REAPI Action: an outside format, not a
//! fingerprint of the core, and a hash of another sort is never passed off as one.

use crate::forms::{InputValue, ReapiDigest, Step};
use sha2::{Digest, Sha256};

/// Why a step cannot be keyed (each refusal names its rule; the old `BuildCacheError::InvalidAction` and
/// `InvalidOutputPath`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepFault {
    EmptyArgv,
    InputNameEmpty,
    InputNameRepeated(String),
    OutputPathInvalid(String),
    OutputRepeated(String),
}

impl std::fmt::Display for StepFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StepFault::EmptyArgv => f.write_str("empty argv"),
            StepFault::InputNameEmpty => f.write_str("an input with an empty name"),
            StepFault::InputNameRepeated(n) => write!(f, "two inputs named {n:?}"),
            StepFault::OutputPathInvalid(p) => write!(f, "invalid declared output path {p:?}"),
            StepFault::OutputRepeated(p) => write!(f, "duplicate declared output {p:?}"),
        }
    }
}

impl ReapiDigest {
    /// The REAPI Digest of some bytes: their SHA-256 and their exact length.
    pub fn of(bytes: &[u8]) -> ReapiDigest {
        ReapiDigest { hash: Sha256::digest(bytes).into(), size_bytes: bytes.len() as u64 }
    }

    /// The protobuf `Digest`: field 1 the lowercase hex of the hash, field 2 the size (left out when 0).
    fn encode(self) -> Vec<u8> {
        let mut out = Vec::new();
        field(&mut out, 1, hex(&self.hash).as_bytes());
        if self.size_bytes != 0 {
            varint(&mut out, 16);
            varint(&mut out, self.size_bytes);
        }
        out
    }

    /// The lowercase hex of the hash.
    pub fn to_hex(&self) -> String {
        hex(&self.hash)
    }
}

/// A declared output path: `/`-separated, checked without normalising (old `DeclaredOutputPath::parse`): no NUL or
/// backslash, no `:` in the first segment, no empty, `.` or `..` segment (so neither absolute nor trailing `/`).
pub fn output_path_valid(path: &str) -> bool {
    !(path.contains(['\0', '\\']) || path.split('/').next().is_some_and(|s| s.contains(':')) || path.split('/').any(|s| matches!(s, "" | "." | "..")))
}

/// The key of a step: the REAPI Action digest of its Command and its input root.
pub fn key_of(step: &Step) -> Result<ReapiDigest, StepFault> {
    let command = command_bytes(step)?;
    let root = input_root(step)?;
    let mut action = Vec::new();
    field(&mut action, 1, &ReapiDigest::of(&command).encode());
    field(&mut action, 2, &root.encode());
    Ok(ReapiDigest::of(&action))
}

/// The declared outputs, checked, sorted and unique (the old `BuildAction::new`).
pub fn declared_outputs(step: &Step) -> Result<Vec<&str>, StepFault> {
    let mut outputs: Vec<&str> = step.declared_outputs.iter().map(String::as_str).collect();
    if let Some(bad) = outputs.iter().find(|p| !output_path_valid(p)) {
        return Err(StepFault::OutputPathInvalid((*bad).to_owned()));
    }
    outputs.sort_unstable();
    if let Some(pair) = outputs.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(StepFault::OutputRepeated(pair[0].to_owned()));
    }
    Ok(outputs)
}

/// The deterministic REAPI Command: argv in order, env and platform sorted by name (a map), outputs sorted.
pub(crate) fn command_bytes(step: &Step) -> Result<Vec<u8>, StepFault> {
    if step.argv.is_empty() {
        return Err(StepFault::EmptyArgv);
    }
    let mut out = Vec::new();
    for arg in &step.argv {
        field(&mut out, 1, arg.as_bytes());
    }
    for (name, value) in &step.env {
        field(&mut out, 2, &pair(name.as_bytes(), value.as_bytes()));
    }
    let mut platform = Vec::new();
    for (name, value) in &step.platform {
        field(&mut platform, 1, &pair(name.as_bytes(), value.as_bytes()));
    }
    if !platform.is_empty() {
        field(&mut out, 5, &platform);
    }
    for path in declared_outputs(step)? {
        field(&mut out, 7, path.as_bytes());
    }
    Ok(out)
}

/// The input root: a valid REAPI Directory holding ONE FileNode whose digest is that of a descriptor of the named
/// inputs, sorted by name (the old `descriptor_directory_digest`, its repo, fork hash and extra inputs now items of
/// one list). A REAPI Directory a host already has is one more named input, never the root itself.
fn input_root(step: &Step) -> Result<ReapiDigest, StepFault> {
    let mut inputs: Vec<_> = step.inputs.iter().collect();
    inputs.sort_by(|a, b| a.name.cmp(&b.name));
    if inputs.iter().any(|i| i.name.is_empty()) {
        return Err(StepFault::InputNameEmpty);
    }
    if let Some(pair) = inputs.windows(2).find(|pair| pair[0].name == pair[1].name) {
        return Err(StepFault::InputNameRepeated(pair[0].name.clone()));
    }
    let mut descriptor = Vec::new();
    for input in inputs {
        let value = match &input.value {
            InputValue::Commit(row) => pair(row.table.as_str().as_bytes(), &row.key),
            InputValue::Digest(digest) => digest.encode(),
        };
        field(&mut descriptor, 1, &pair(input.name.as_bytes(), &value));
    }
    let mut file = Vec::new();
    field(&mut file, 1, b".oneiron-input-root");
    field(&mut file, 2, &ReapiDigest::of(&descriptor).encode());
    let mut directory = Vec::new();
    field(&mut directory, 1, &file);
    Ok(ReapiDigest::of(&directory))
}

fn pair(first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    field(&mut out, 1, first);
    field(&mut out, 2, second);
    out
}

/// A length-delimited protobuf field.
fn field(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    varint(out, (number << 3) | 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        out.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    out.push(value as u8);
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes.iter().flat_map(|b| [DIGITS[usize::from(b >> 4)] as char, DIGITS[usize::from(b & 15)] as char]).collect()
}

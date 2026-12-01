//! The contract of a repository at one tree: its public names, its schemas and the outputs of its declared
//! commands; and the differences between two trees.
//! Rules over values: no row, no view, no clock and no Setting inside. The files of a tree are handed in by path.
// PURE MODULE B: signatures only; the port stands for the pure parts of the old `store/contract_oracle/`.
#![allow(unused_variables)]

use std::collections::{BTreeMap, BTreeSet};

/// What a repository declares as its contract (a part of its plan of checks).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContractSpec {
    /// Crate name to the path of its root file.
    pub rust_crates: BTreeMap<String, String>,
    /// Module name to the path of its entry file.
    pub js_modules: BTreeMap<String, String>,
    /// Schema name to the path of its file.
    pub schemas: BTreeMap<String, String>,
    /// The names of the command outputs that are contracts.
    pub outputs: BTreeSet<String>,
}

/// What a declared command printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
}

/// The contract at one tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContractSnapshot {
    pub public_names: BTreeSet<String>,
    /// Exported paths whose target the walk could not reach: a record of the gap, never a refusal.
    pub unresolved_exports: BTreeSet<String>,
    /// Schema name to its canonical form (JSON, keys sorted), for the comparison by meaning.
    pub schemas: BTreeMap<String, Vec<u8>>,
    /// Schema name to the exact bytes of its file, for the comparison by bytes.
    pub schema_bytes: BTreeMap<String, Vec<u8>>,
    pub outputs: BTreeMap<String, CommandOutput>,
}

/// One difference between the contract of a baseline and of a candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContractDiff {
    /// `removed_public_name`: a public name of the baseline is not in the candidate.
    RemovedPublicName { name: String },
    /// `changed_schema`: a schema differs by meaning at this JSON pointer.
    SchemaDrift { contract: String, pointer: String },
    /// `changed_command_output`: a declared command's output differs.
    OutputDrift { contract: String },
    /// A schema file differs by bytes alone, first at this offset: reported, and it fails nothing.
    SchemaBytesDrift { contract: String, offset: u64 },
}

/// The public names of one source reader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicNames {
    pub names: BTreeSet<String>,
    pub unresolved: BTreeSet<String>,
}

/// The ceilings of a walk over source files, handed in: a walk past one refuses and says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkBounds {
    pub module_depth: usize,
    pub files: usize,
}

/// The syntactically public names of a Rust crate, inline and external modules and aliases included. Restricted
/// visibility is private. A glob export and a custom module path fail closed. An explicit re-export carries its
/// defining type's members under the exported path.
pub fn rust_public_names(files: &BTreeMap<String, Vec<u8>>, crate_name: &str, root_file: &str, bounds: WalkBounds) -> Result<PublicNames, String> {
    todo!()
}

/// The public names of a JavaScript module from its entry file, ES and CommonJS exports followed through
/// relative requests inside the tree.
pub fn js_public_names(files: &BTreeMap<String, Vec<u8>>, entry_name: &str, entry: &str, bounds: WalkBounds) -> Result<PublicNames, String> {
    todo!()
}

/// The contract at one tree: the public names of every declared crate and module, every declared schema, and the
/// outputs handed in, which must be all and only the declared ones.
pub fn capture(spec: &ContractSpec, files: &BTreeMap<String, Vec<u8>>, outputs: BTreeMap<String, CommandOutput>, bounds: WalkBounds) -> Result<ContractSnapshot, String> {
    todo!()
}

/// Every difference of `candidate` against `baseline`, in a stable order: removed names, then schemas, then outputs.
pub fn compare(baseline: &ContractSnapshot, candidate: &ContractSnapshot) -> Vec<ContractDiff> {
    todo!()
}

/// Whether `diffs` fail the contract check under `fails_on` (the value of `queue.contract.fails_on`). A
/// difference of bytes alone fails nothing.
pub fn fails(diffs: &[ContractDiff], fails_on: &[String]) -> bool {
    todo!()
}

/// The digest of a snapshot (the core's `fingerprint::file_hash` over its canonical bytes).
pub fn snapshot_digest(snapshot: &ContractSnapshot) -> [u8; 32] {
    todo!()
}

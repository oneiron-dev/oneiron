//! The input and output forms of the verbs (postcard inside the core's frame). Callers (`merge-queue`,
//! `code-workspace`) copy these forms; their names in the declaration are [`names`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const STEP: Name = Name::new("buildcache.form.step");
    pub const KEY_OUTPUT: Name = Name::new("buildcache.form.key_output");
    pub const STORE_ARGS: Name = Name::new("buildcache.form.store_args");
    pub const STORE_OUTPUT: Name = Name::new("buildcache.form.store_output");
    pub const LOOKUP_ARGS: Name = Name::new("buildcache.form.lookup_args");
    pub const LOOKUP_OUTPUT: Name = Name::new("buildcache.form.lookup_output");
    pub const REMOVE_ARGS: Name = Name::new("buildcache.form.remove_args");
    pub const REMOVE_OUTPUT: Name = Name::new("buildcache.form.remove_output");
}

/// A REAPI `Digest`: the SHA-256 of some bytes and their exact length. The key of a step is one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReapiDigest {
    pub hash: [u8; 32],
    pub size_bytes: u64,
}

/// What one named input of a step is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InputValue {
    /// The stored row of the commit that names the input files (`code.commit` of the pack `code-history`). It is
    /// the result's source: a reader who may not see it gets no hit, and its erase takes the result.
    // NAMES[code-history]: built against its brief's section 2 (`code.commit`, a Record); no names file yet.
    Commit(RowKey),
    /// Bytes named by their REAPI digest: a blob, a checker's image, a tool's own list of the files it read.
    Digest(ReapiDigest),
    /// A real REAPI Directory a host already has: its digest IS the Action's input root (old
    /// `with_reapi_input_root`), so the key is the Action digest any REAPI tool computes. It stands alone: a step
    /// that names a root and a further input is refused, since the further input would not be in the key.
    Root(ReapiDigest),
}

/// One named input. The key is made from the whole list, sorted by name; two inputs may not share a name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NamedInput {
    pub name: String,
    pub value: InputValue,
}

/// A build step: a native command (no shell, no environment but the allowed one), the tools and platform it ran on
/// (toolchain, OS, CPU, a class of device), the outputs it declares (relative paths), and its named inputs.
/// The argument of `buildcache.key`. `env` and `platform` are lists of (name, value) in any order: the key sorts them
/// by name, and a name handed in twice is refused (old `canonical_map`). On the wire a list of pairs is what a map was.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub platform: Vec<(String, String)>,
    pub declared_outputs: Vec<String>,
    pub inputs: Vec<NamedInput>,
}

/// What `buildcache.key` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyOutput {
    pub key: ReapiDigest,
}

/// One output file a run made, handed in by the caller of `buildcache.store`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// The fence a step ran behind (`sandbox-runner`). `proved` is the storer's word: it is kept and shown, and it
/// opens a result to nobody until the core or the fence's pack proves it (need BCACHE-N4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fence {
    pub name: String,
    pub proved: bool,
}

/// `buildcache.store`, called at the repository's project: the step, what it made, the run and its run tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreArgs {
    pub step: Step,
    pub outputs: Vec<OutputFile>,
    pub exit_code: i32,
    pub log: Vec<u8>,
    /// The run that made the result, and the root of its run tree (ids of the pack `run`).
    pub run: Id,
    pub run_tree: Id,
    pub fence: Fence,
}

/// What `buildcache.store` answers: ids and counts, no content (the Gate keeps a write's answer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreOutput {
    pub key: ReapiDigest,
    pub result: Id,
    pub outputs: u32,
    /// False when this act wrote no row: the same run had handed in the same outputs before and that row stands.
    /// The undo of such a store removes nothing.
    pub written: bool,
}

/// A stretch of bytes: `len` bytes from `from`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: u64,
    pub len: u64,
}

/// A stretch of one output's bytes, to be read with the lookup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputRead {
    pub path: String,
    pub from: u64,
    pub len: u64,
}

/// `buildcache.lookup`, at the place the results were stored: the key, and optionally a stretch of one output's
/// bytes and a stretch of the log. No bytes are opened that the caller did not ask for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupArgs {
    pub key: ReapiDigest,
    /// The caller's run tree: its own word. It is not read and opens no result (need BCACHE-N4: the core proves the
    /// run tree of an act); a result is served to the one whose act stored it, by the row's own stamp.
    pub run_tree: Option<Id>,
    pub read: Option<OutputRead>,
    /// A stretch of the log, when the caller wants one (`ResultSeen::log_bytes` says how long the log is).
    pub log: Option<Stretch>,
}

/// One output of a result: its path, the SHA-256 and length of its bytes, and the large bytes' hash in the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredOutput {
    pub path: String,
    pub sha256: [u8; 32],
    pub size_bytes: u64,
    pub blob: BlobHash,
}

/// A result as a hit shows it. `run` names the run that made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub result: Id,
    pub outputs: Vec<StoredOutput>,
    pub exit_code: i32,
    /// The stretch of the log asked for with `LookupArgs::log`; empty when none was.
    pub log: Vec<u8>,
    pub run: Id,
    pub run_tree: Id,
    pub fence: Fence,
    /// The stretch asked for with `LookupArgs::read`, when one was.
    pub bytes: Option<Vec<u8>>,
    /// The length of the whole log.
    pub log_bytes: u64,
}

/// What `buildcache.lookup` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LookupOutput {
    Hit(ResultSeen),
    Missed,
    /// Two results under this key whose outputs differ: neither is used again by another caller. `results` are
    /// the ids of the results the caller is shown under the key: each storer clears its own with `buildcache.remove`.
    Differs { results: Vec<Id> },
}

/// `buildcache.remove`, at the place of the result: the key and the result's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveArgs {
    pub key: ReapiDigest,
    pub result: Id,
}

/// What `buildcache.remove` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveOutput {
    pub removed: u32,
}

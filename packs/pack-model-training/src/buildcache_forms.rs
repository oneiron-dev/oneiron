//! The forms of the build cache (`buildcache`) a start keys, looks up and stores its build steps with, as that pack's
//! own `forms.rs` writes them: its callers copy them, field for field, and no crate of published forms holds them yet.
//! This pack changes none of them: a form that changes there has to change here as well (`packs/GUIDE.md`, item 15).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The fence a run was kept in, as a check's answer names it, written once in the crate `forms-code-verification`.
pub use forms_code_verification::Fence;

/// A REAPI `Digest`: the SHA-256 of some bytes and their exact length. The key of a step is one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReapiDigest {
    pub hash: [u8; 32],
    pub size_bytes: u64,
}

impl ReapiDigest {
    /// The digest of `bytes`, as the cache makes it: how a file of the program is a named input of a step.
    pub fn of(bytes: &[u8]) -> ReapiDigest {
        ReapiDigest {
            hash: Sha256::digest(bytes).into(),
            size_bytes: bytes.len() as u64,
        }
    }
}

/// What one named input of a step is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InputValue {
    /// The stored row of the commit that names the input files (`code.commit` of the pack `code-history`).
    Commit(RowKey),
    /// Bytes named by their REAPI digest.
    Digest(ReapiDigest),
    /// A real REAPI Directory: its digest is the Action's input root, and it stands alone.
    Root(ReapiDigest),
}

/// One named input. The key is made from the whole list, sorted by name; two inputs may not share a name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NamedInput {
    pub name: String,
    pub value: InputValue,
}

/// A build step: a native command (no shell, no environment but the allowed one), the tools and platform it runs on,
/// the outputs it declares (relative paths), and its named inputs. `env` and `platform` are lists of (name, value)
/// in any order: the key sorts them by name, and a name handed in twice is refused.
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

/// `buildcache.store`: the step, what it made, the run and its run tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreArgs {
    pub step: Step,
    pub outputs: Vec<OutputFile>,
    pub exit_code: i32,
    pub log: Vec<u8>,
    pub run: Id,
    pub run_tree: Id,
    pub fence: Fence,
}

/// What `buildcache.store` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreOutput {
    pub key: ReapiDigest,
    pub result: Id,
    pub outputs: u32,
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

/// `buildcache.lookup`, at the place the results were stored: the key, and optionally a stretch of one output's bytes
/// and a stretch of the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupArgs {
    pub key: ReapiDigest,
    pub run_tree: Option<Id>,
    pub read: Option<OutputRead>,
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

/// A result as a hit shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub result: Id,
    pub outputs: Vec<StoredOutput>,
    pub exit_code: i32,
    pub log: Vec<u8>,
    pub run: Id,
    pub run_tree: Id,
    pub fence: Fence,
    pub bytes: Option<Vec<u8>>,
    pub log_bytes: u64,
}

/// What `buildcache.lookup` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LookupOutput {
    Hit(ResultSeen),
    Missed,
    /// Two results under this key whose outputs differ: neither is used again by another caller.
    Differs {
        results: Vec<Id>,
    },
}

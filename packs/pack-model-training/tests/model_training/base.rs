//! The base's custody (the brief's section 3, "Custody of what comes back"; the lead's ruling BASE-KEEPER): the
//! pack keeps a starting checkpoint file by file, each checked by its length and hash before its bytes are kept,
//! then its manifest; before a dispatch every file the run's base pin names is resolved from that manifest.

use crate::harness::{home};
use pack_model_training::forms::{BaseFileIn, BaseManifest, CheckpointPin, FileKind, FilePin};
use pack_model_training::{verbs};
use proofs_host::{Vault};
use core_pack_api::rows::store::BlobHash;

/// The tests' base: one weight shard and its config, as (kind, name, bytes).
pub(crate) fn base_files() -> Vec<(FileKind, &'static str, &'static [u8])> {
    vec![(FileKind::Weights, "model.safetensors", b"a base model"), (FileKind::Config, "config.json", b"{\"layers\":2}")]
}

pub(crate) const MODEL: &str = "base/small@1";

fn pin_of(name: &str, bytes: &[u8]) -> FilePin {
    FilePin { name: name.into(), bytes: bytes.len() as u64, hash: BlobHash::of(bytes) }
}

/// The base pin a start names: every file of the kept base.
pub(crate) fn base() -> CheckpointPin {
    CheckpointPin { model: MODEL.into(), files: base_files().into_iter().map(|(_, name, bytes)| pin_of(name, bytes)).collect() }
}

/// The Owner keeps the tests' base: each file by its own act, then the manifest. The pin a start names.
pub(crate) fn kept_base(vault: &mut Vault) -> CheckpointPin {
    for (kind, name, bytes) in base_files() {
        let _: FilePin = vault.owner(verbs::BASE_KEEP_FILE, &BaseFileIn { model: MODEL.into(), kind, file: pin_of(name, bytes), bytes: bytes.to_vec() }, home());
    }
    let manifest = BaseManifest { model: MODEL.into(), files: base_files().into_iter().map(|(kind, name, bytes)| (kind, pin_of(name, bytes))).collect() };
    vault.owner(verbs::BASE_KEEP, &manifest, home())
}

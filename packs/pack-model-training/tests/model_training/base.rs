//! The base's custody (the brief's section 3, "Custody of what comes back"; the lead's ruling BASE-KEEPER): the
//! pack keeps a starting checkpoint file by file, each checked by its length and hash before its bytes are kept,
//! then its manifest; before a dispatch every file the run's base pin names is resolved from that manifest.

use crate::gpu::{open_with_gpu, orders, request};
use crate::harness::{home, notes, prepare};
use pack_model_training::forms::{BaseFileIn, BaseManifest, CheckpointPin, FileKind, FilePin, StartArgs};
use pack_model_training::{verbs, words};
use proofs_host::{Vault, refused};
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

#[test]
fn a_base_file_short_past_its_length_or_of_other_bytes_is_refused_and_keeps_nothing() {
    let mut vault = open_with_gpu();
    let pin = pin_of("model.safetensors", b"a base model");
    for bytes in [&b"a base mode"[..], b"a base model!", b"A base model"] {
        let file = BaseFileIn { model: MODEL.into(), kind: FileKind::Weights, file: pin.clone(), bytes: bytes.to_vec() };
        assert_eq!(refused(vault.owner_answer(verbs::BASE_KEEP_FILE, &file, home())).word, words::CUSTODY_FAILED, "{bytes:?}");
    }
    // A weight shard is safetensors (old `custody.rs` `file_name`): another name of that kind is not admitted.
    let file = BaseFileIn { model: MODEL.into(), kind: FileKind::Weights, file: pin_of("weights.bin", b"w"), bytes: b"w".to_vec() };
    assert_eq!(refused(vault.owner_answer(verbs::BASE_KEEP_FILE, &file, home())).word, words::INPUT_UNREADABLE);
    // A manifest of files that were never kept is refused.
    let manifest = BaseManifest { model: MODEL.into(), files: vec![(FileKind::Weights, pin)] };
    assert_eq!(refused(vault.owner_answer(verbs::BASE_KEEP, &manifest, home())).word, words::BASE_NOT_KEPT);
    assert!(vault.tables_holding(b"a base mode").iter().all(|table| !table.starts_with("train.")), "no byte of a refused file is kept");
}

/// The owner's ruling S71 (the take's own 256 MiB ceiling goes): a base file above 256 MiB is staged in parts of at
/// most 64 MiB, one staging call each, bound by the file's own row; its manifest is kept and a start on it runs.
/// The test's file is 256 MiB and one byte, made of a repeated stretch (about 1.5 GiB of working memory at its peak
/// on the builders' machine, as the input travels through the base host whole).
#[test]
fn a_base_file_above_256_mib_is_kept_whole_in_parts_and_a_start_on_it_runs() {
    let mut vault = open_with_gpu();
    let bytes: Vec<u8> = b"a large base".iter().copied().cycle().take((256 << 20) + 1).collect();
    let weights = pin_of("model.safetensors", &bytes);
    let _: FilePin = vault.owner(verbs::BASE_KEEP_FILE, &BaseFileIn { model: MODEL.into(), kind: FileKind::Weights, file: weights.clone(), bytes }, home());
    let config = pin_of("config.json", b"{\"layers\":2}");
    let _: FilePin = vault.owner(verbs::BASE_KEEP_FILE, &BaseFileIn { model: MODEL.into(), kind: FileKind::Config, file: config.clone(), bytes: b"{\"layers\":2}".to_vec() }, home());
    let manifest = BaseManifest { model: MODEL.into(), files: vec![(FileKind::Weights, weights), (FileKind::Config, config)] };
    let kept: CheckpointPin = vault.owner(verbs::BASE_KEEP, &manifest, home());
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let start = StartArgs { run: cut.run, base: kept, recipe: "lora-small".into(), request: request(), writes: crate::gpu::adapter_writes() };
    let started: pack_model_training::forms::RunOutcome = vault.owner(verbs::START, &start, home());
    assert!(matches!(started.state, pack_model_training::forms::RunState::Ordered { .. }), "the large base starts: {:?}", started.state);
}

#[test]
fn a_start_on_a_base_with_no_kept_manifest_or_another_file_set_starts_nothing() {
    let mut vault = open_with_gpu();
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let start = StartArgs { run: cut.run, base: base(), recipe: "lora-small".into(), request: request(), writes: crate::gpu::adapter_writes() };
    assert_eq!(refused(vault.owner_answer(verbs::START, &start, home())).word, words::BASE_NOT_KEPT, "no manifest: nothing starts");
    let kept = kept_base(&mut vault);
    // A pin that leaves out a kept file, or names one of other bytes, is not the kept base.
    let mut short = kept.clone();
    short.files.retain(|f| f.name != "config.json");
    let mut other = kept.clone();
    other.files[0].hash = BlobHash::of(b"other bytes");
    for base in [short, other] {
        assert_eq!(refused(vault.owner_answer(verbs::START, &StartArgs { base, ..start.clone() }, home())).word, words::BASE_NOT_KEPT);
    }
    assert_eq!(orders(&mut vault), 0, "nothing was placed");
    let started: pack_model_training::forms::RunOutcome = vault.owner(verbs::START, &StartArgs { base: kept, ..start }, home());
    assert!(matches!(started.state, pack_model_training::forms::RunState::Ordered { .. }), "the kept base starts: {:?}", started.state);
}

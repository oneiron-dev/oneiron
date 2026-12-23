//! The file of a proposal that names a training run of this vault in place of an upload.
//!
//! The `train` pack's own verb reads the run, so that pack alone says who may see it and what
//! came of it. The two forms of that verb are spelt again here, field by field in its order.

use crate::custody::{MODEL_FILE_NAME, decode_strict, encode_postcard, invalid, unavailable};
use crate::forms::{ProposalArgs, ProposalFile, RunLink};
use crate::leans_on;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct ResultAsk {
    run: Id,
    name: &'static str,
    from: u64,
    len: u64,
}

#[derive(Deserialize)]
struct ResultSeen {
    result: Id,
    training: PartPin,
    foreign_source: bool,
    file: FilePin,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    bytes: Vec<u8>,
}

#[derive(Deserialize)]
struct PartPin {
    hash: BlobHash,
    rows: u32,
    _sources: u32,
}

#[derive(Deserialize)]
struct FilePin {
    name: String,
    bytes: u64,
    hash: BlobHash,
}

/// Puts what the run holds where an upload stands: its file, the hash of the part it trained on
/// and that part's row count. A caller who says any of them beside a run is refused, so no word
/// of theirs passes for the run's.
pub(crate) fn fill(
    core: &dyn CoreCalls,
    run: Id,
    args: &mut ProposalArgs,
) -> Result<RunLink, Refusal> {
    let no_hash = BlobHash([0; 32]);
    let no_file = ProposalFile {
        name: String::new(),
        hash: no_hash,
        size: 0,
        bytes: Vec::new(),
    };
    if args.corpus_hash != no_hash || args.items != 0 || args.file != no_file {
        return Err(invalid(
            "a proposal that names a run sends its corpus hash, items and file empty",
        ));
    }
    // A stretch costs the opening of every part of the file it touches, so the file is read in
    // one, once its length is known.
    let size = result_file(core, run, 0)?.file.bytes;
    let seen = result_file(core, run, size)?;
    args.corpus_hash = seen.training.hash;
    args.items = seen.training.rows.into();
    args.file = ProposalFile {
        name: seen.file.name,
        hash: seen.file.hash,
        size: seen.file.bytes,
        bytes: seen.bytes,
    };
    Ok(RunLink {
        run,
        result_pin: seen.result,
        foreign_source: seen.foreign_source,
    })
}

/// The first `len` bytes of the run's model file, with the run's pins.
fn result_file(core: &dyn CoreCalls, run: Id, len: u64) -> Result<ResultSeen, Refusal> {
    let ask = ResultAsk {
        run,
        name: MODEL_FILE_NAME,
        from: 0,
        len,
    };
    // No place is named: the run is looked for at the proposal's own.
    let input = ActInput {
        args: encode_postcard(&ask),
        ..ActInput::default()
    };
    match core.call_verb(&leans_on::TRAIN_RESULT_FILE, &input.encode()) {
        InnerCall::Done(seen) => {
            decode_strict(&seen).map_err(|_| unavailable("the run's result cannot be read"))
        }
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            Err(unavailable("the run's result is not at hand"))
        }
    }
}

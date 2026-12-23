//! What a run left, on its way home: the same way for the outputs of an order here and for a service's files outside
//! (ported from old `crates/oneiron/src/training_pack/custody.rs` and `custody/stream.rs`). Only the files its recipe
//! declared come home; each is staged in parts while it arrives, so none is held whole, and is kept only when its whole
//! length and hash are its pin's.

use super::{PART_BYTES, refuse};
use crate::formats::{self, KeptFile};
use crate::forms::{FileKind, FilePin};
use crate::{pure, words};
use core_pack_api::CoreCalls;
use core_pack_api::base::fingerprint::FileHasher;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::BlobHash;

/// The most bytes one returned file holds (rule 5: a ceiling, not a policy). It dates from when a file was staged
/// whole; in parts a longer one would take no more memory, and a higher ceiling is the owner's to choose.
const FILE_BYTES_MAX: u64 = 256 << 20;

/// What a run that is over left.
pub(super) enum Left {
    /// The files its recipe declared, each staged and equal to its pin.
    Files(Vec<KeptFile>),
    /// No result: the compute's word.
    GaveUp(Name),
    /// Its order was cancelled at `gpu-jobs`.
    Cancelled,
    /// An end that is not this run's, a report that does not hold, other files than the declared ones, or a file that
    /// is not its pin's: the custody fails, and nothing is kept.
    Unfit,
}

/// Brings home the files a run left (`back`: their pins, as the compute told them), each read with
/// `fetch(file, from, len)` in stretches of at most `stretch` bytes. Which files they are and how long they are is
/// settled before a byte of them is asked for.
pub(super) fn bring_home(
    core: &dyn CoreCalls,
    writes: &[(FileKind, String)],
    back: Vec<FilePin>,
    stretch: u64,
    fetch: impl Fn(&FilePin, u64, u64) -> Result<Vec<u8>, Refusal>,
) -> Result<Left, Refusal> {
    let most = pure::CHECKPOINT_FILES_MAX;
    if back.len() > most {
        let why = format!("a checkpoint pins at most {most} files");
        return refuse(words::TOO_LARGE, why);
    }
    let Some(files) = formats::as_declared(writes, back) else {
        return Ok(Left::Unfit);
    };
    if let Some((_, long)) = files.iter().find(|(_, file)| file.bytes > FILE_BYTES_MAX) {
        let why = format!(
            "{} pins {} bytes: a returned file holds at most FILE_BYTES_MAX = {FILE_BYTES_MAX}",
            long.name, long.bytes
        );
        return refuse(words::TOO_LARGE, why);
    }
    let mut kept = Vec::new();
    for (kind, file) in files {
        let read = |from, len| fetch(&file, from, len);
        let stage = |part: &[u8]| core.stage_blob(part);
        let Some(parts) = in_parts(&file, stretch, PART_BYTES, read, stage)? else {
            return Ok(Left::Unfit);
        };
        kept.push(KeptFile(kind, file, parts));
    }
    Ok(Left::Files(kept))
}

/// One file read with `fetch(from, len)` and staged in parts of `part` bytes as it arrives: the parts' hashes, in
/// order (an empty file is one empty part), or `None` when its bytes are not the pin's. It is asked for up to one byte
/// past its pinned length, so a longer file shows; a stretch is answered whole, and a short one is the file's end (old
/// `custody/stream.rs` lines 49 to 87). What was staged of a file that is not kept no row uses, and it goes with the
/// act.
fn in_parts(
    pin: &FilePin,
    stretch: u64,
    part: usize,
    fetch: impl Fn(u64, u64) -> Result<Vec<u8>, Refusal>,
    stage: impl Fn(&[u8]) -> Result<BlobHash, Refusal>,
) -> Result<Option<Vec<BlobHash>>, Refusal> {
    let (mut whole, mut parts, mut open) = (FileHasher::new(), Vec::new(), Vec::new());
    let mut from = 0;
    while from <= pin.bytes {
        let len = stretch
            .min((part - open.len()) as u64)
            .min(pin.bytes + 1 - from);
        let got = fetch(from, len)?;
        if got.len() as u64 > len {
            let why = format!(
                "a fetch of {} answered {} bytes for a stretch of {len}",
                pin.name,
                got.len()
            );
            return refuse(words::TOO_LARGE, why);
        }
        whole.update(&got);
        open.extend_from_slice(&got);
        from += got.len() as u64;
        if open.len() == part {
            parts.push(stage(&open)?);
            open.clear();
        }
        if (got.len() as u64) < len {
            break;
        }
    }
    if from != pin.bytes || BlobHash(whole.finish()) != pin.hash {
        return Ok(None);
    }
    if !open.is_empty() || parts.is_empty() {
        parts.push(stage(&open)?);
    }
    Ok(Some(parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::collection::vec;
    use proptest::prelude::*;

    proptest! {
        /// The law of a returned file's custody, for any length, stretch and part: the file that comes back is kept as
        /// its bytes in order, cut into whole parts and a last one, and only when it is the pinned file, neither cut
        /// short, nor longer, nor changed.
        #[test]
        fn a_returned_file_is_kept_in_parts_only_as_its_pin_says(
            pinned in vec(any::<u8>(), 0..40),
            (cut, tail) in (0..40usize, vec(any::<u8>(), 0..3)),
            (stretch, part) in (1..9u64, 1..9usize),
        ) {
            let pin = FilePin {
                name: "model.gguf".into(),
                bytes: pinned.len() as u64,
                hash: BlobHash::of(&pinned),
            };
            let parts = match pinned.len() {
                0 => vec![pin.hash],
                _ => pinned.chunks(part).map(BlobHash::of).collect(),
            };
            let another = [&pinned[..cut.min(pinned.len())], &tail[..]].concat();
            for back in [&pinned, &another] {
                let fetch = |from: u64, len: u64| {
                    let left = &back[from as usize..];
                    Ok(left[..left.len().min(len as usize)].to_vec())
                };
                let kept = in_parts(&pin, stretch, part, fetch, |part| Ok(BlobHash::of(part)));
                let expected = (back == &pinned).then(|| parts.clone());
                prop_assert_eq!(kept.expect("no call is refused"), expected);
            }
        }
    }
}

//! `train.result.file`: a stretch of one file a take kept as a run's result, with the pins the run holds of it.

use super::{PART_BYTES, TrainBody, beside_run, done, refuse};
use crate::formats::KeptFile;
use crate::forms::{FilePin, ResultAsk, ResultSeen};
use crate::{kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

impl TrainBody {
    /// For the run's starter and the Owner, at the run's own place alone: `train.read` tells of the run to a call above
    /// that place as well, but no file leaves the place by one.
    pub(super) fn result_file(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        ask: ResultAsk,
    ) -> Result<Answer, Refusal> {
        let (row, run) = self.run_row(cx, view, core, ask.run)?;
        if row.place != cx.place {
            return Err(Self::no_run());
        }
        let Some(result) = run.checkpoint else {
            return refuse(words::WRONG_STATE, "no result of this run was taken");
        };
        let key = beside_run(
            ask.run,
            &[b"result/".as_slice(), ask.name.as_bytes()].concat(),
        );
        let kept = view.get(&key).filter(|row| row.kind == kinds::RESULT);
        let Some((file, parts)) = kept.and_then(|row| pin_and_parts(&row)) else {
            return refuse(
                words::NOT_THIS_RESULT,
                "the run's result holds no file of that name",
            );
        };
        let read = |part: &BlobHash, range| core.read_blob(view, &key, part, range);
        let bytes = across(&parts, PART_BYTES as u64, ask.from, ask.len, read)?;
        let seen = ResultSeen {
            result,
            training: run.training,
            foreign_source: !run.others_joined.is_empty(),
            file,
            bytes,
        };
        done(&seen, Batch::new())
    }
}

/// What a kept file's row holds of it: its pin, and the parts its bytes lie in. A row of before files were kept by kind
/// and in parts holds the pin alone: its bytes are one part, under the pin's hash.
pub(super) fn pin_and_parts(row: &Row) -> Option<(FilePin, Vec<BlobHash>)> {
    if let Ok(KeptFile(_, pin, parts)) = row.read_in_form() {
        return Some((pin, parts));
    }
    let pin: FilePin = row.read_in_form().ok()?;
    let whole = pin.hash;
    Some((pin, vec![whole]))
}

/// The `len` bytes from `from` of a file in parts of `size` bytes, its last part of any length. No part is opened that
/// holds none of them, and what of a stretch lies past the file's end is asked of the last part, whose `read` refuses it.
pub(super) fn across<P>(
    parts: &[P],
    size: u64,
    mut from: u64,
    mut len: u64,
    read: impl Fn(&P, ByteRange) -> Result<Vec<u8>, Refusal>,
) -> Result<Vec<u8>, Refusal> {
    let mut bytes = Vec::new();
    for (n, part) in parts.iter().enumerate() {
        let here = if n + 1 == parts.len() {
            len
        } else {
            len.min(size.saturating_sub(from))
        };
        if here > 0 {
            bytes.extend(read(part, ByteRange { from, len: here })?);
        }
        // What is left of the stretch, from the start of the next part.
        from = from.saturating_sub(size);
        len -= here;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::collection::vec;
    use proptest::prelude::*;

    proptest! {
        /// The law of a stretch, for any length of the file, of a part and of the stretch, the file in parts or in one as
        /// it was kept before: it is the file's own bytes from there on, and past the file's end it is refused.
        #[test]
        fn a_stretch_is_the_files_own_however_the_file_was_kept(
            file in vec(any::<u8>(), 0..40),
            (size, in_one) in (1..9usize, any::<bool>()),
            (from, len) in (0..44usize, 1..44usize),
        ) {
            let mut parts: Vec<&[u8]> = file.chunks(size).collect();
            if in_one || file.is_empty() {
                parts = vec![&file];
            }
            let read = |part: &&[u8], range: ByteRange| {
                let from = range.from as usize;
                let stretch = part.get(from..from + range.len as usize);
                let past = || Refusal::new(words::TOO_LARGE, "past the end of the part");
                stretch.map(<[u8]>::to_vec).ok_or_else(past)
            };
            let told = across(&parts, size as u64, from as u64, len as u64, read).ok();
            prop_assert_eq!(told.as_deref(), file.get(from..from + len));
        }
    }
}

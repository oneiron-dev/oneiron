//! `train.result.file`: a stretch of one file a take kept as a run's result, with the pins the run holds of it.

use super::{PART_BYTES, TrainBody, beside_run, done, refuse};
use crate::formats::KeptFile;
use crate::forms::{FilePin, ResultAsk, ResultSeen, RunRow};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

pub(super) fn result_key(run: Id, name: &str) -> RowKey {
    let mut key = beside_run(run, b"result/");
    key.key.extend_from_slice(name.as_bytes());
    key
}

pub(super) fn result_file_at(
    view: &dyn View,
    run: Id,
    name: &str,
) -> Option<(FilePin, RowKey, Vec<BlobHash>)> {
    let key = result_key(run, name);
    let row = view.get(&key).filter(|row| row.kind == kinds::RESULT)?;
    let (pin, parts) = pin_and_parts(&row)?;
    Some((pin, key, parts))
}

impl TrainBody {
    /// The starter or an authorized reader may see the run from above its
    /// place. Files can leave only through a call at the exact place.
    pub(super) fn run_for_files(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<RunRow, Refusal> {
        let (row, body) = self.run_row(cx, view, core, run)?;
        if row.place != cx.place {
            return Err(Self::no_run());
        }
        Ok(body)
    }

    pub(super) fn result_file(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        ask: ResultAsk,
    ) -> Result<Answer, Refusal> {
        let run = self.run_for_files(cx, view, core, ask.run)?;
        let Some(result) = run.checkpoint else {
            return refuse(words::WRONG_STATE, "no result of this run was taken");
        };
        let Some((file, key, parts)) = result_file_at(view, ask.run, &ask.name) else {
            return refuse(
                words::NOT_THIS_RESULT,
                "the run's result holds no file of that name",
            );
        };
        let bytes = read_parts(
            view,
            core,
            &key,
            &parts,
            ByteRange {
                from: ask.from,
                len: ask.len,
            },
        )?;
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

/// Legacy result rows store a bare pin for a single blob.
pub(super) fn pin_and_parts(row: &Row) -> Option<(FilePin, Vec<BlobHash>)> {
    if let Ok(KeptFile(_, pin, parts)) = row.read_in_form() {
        return Some((pin, parts));
    }
    let pin: FilePin = row.read_in_form().ok()?;
    let whole = pin.hash;
    Some((pin, vec![whole]))
}

pub(super) fn read_parts(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    parts: &[BlobHash],
    range: ByteRange,
) -> Result<Vec<u8>, Refusal> {
    across(
        parts,
        PART_BYTES as u64,
        range.from,
        range.len,
        |part, bytes| core.read_blob(view, key, part, bytes),
    )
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
        if len == 0 {
            break;
        }
        let here = if n + 1 == parts.len() {
            len
        } else {
            len.min(size.saturating_sub(from))
        };
        if here > 0 {
            bytes.extend(read(part, ByteRange { from, len: here })?);
        }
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

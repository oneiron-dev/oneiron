//! Per-try output. Rows carry only marks and wake ids. Only the read verb opens the blobs.

use super::{encode, inbox};
use crate::forms::{ExhaustArgs, ExhaustRow, ExhaustShown, SeatEnded, StreamLeft, StreamMark};
use crate::{kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, ByteRange, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeSet;

pub(super) fn key(attempt: ExhaustArgs) -> RowKey {
    let mut key = attempt.agent.to_stored().to_vec();
    key.extend_from_slice(&attempt.run.to_stored());
    key.extend_from_slice(format!("/{}", attempt.landed).as_bytes());
    RowKey::new(kinds::EXHAUST, key)
}

pub(super) fn record(
    cx: &ActContext,
    core: &dyn CoreCalls,
    attempt: ExhaustArgs,
    ended: &SeatEnded,
) -> Result<Batch, Refusal> {
    if ended.streams.is_empty() && ended.undone.is_empty() {
        return Ok(Batch::new());
    }
    let mut blobs = BTreeSet::new();
    let mut streams = Vec::with_capacity(ended.streams.len());
    for stream in &ended.streams {
        let blob = if stream.bytes.is_empty() {
            None
        } else {
            let hash = core.stage_blob(&stream.bytes)?;
            blobs.insert(hash);
            Some(hash)
        };
        streams.push(StreamMark {
            label: stream.label.clone(),
            blob,
            byte_len: stream.bytes.len() as u64,
            used_a_secret: stream.used_a_secret,
        });
    }
    let row = ExhaustRow {
        attempt,
        streams,
        undone: ended.undone.clone(),
    };
    let key = key(attempt);
    let draft = Draft::in_form(key.clone(), kinds::EXHAUST, cx.place, &row)
        .map_err(|e| Refusal::new(words::UNREADABLE, format!("{e}")))?;
    let batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(draft);
    Ok(blobs
        .into_iter()
        .fold(batch, |b, hash| b.use_blob(key.clone(), hash)))
}

pub(super) fn read(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    attempt: ExhaustArgs,
) -> Result<Answer, Refusal> {
    inbox::may_read(cx, core, attempt.agent)?;
    let key = key(attempt);
    let row = view
        .get(&key)
        .filter(|row| row.place.is_inside(&cx.place))
        .ok_or_else(|| Refusal::new(words::NOT_ALLOWED, "no exhaust shown for this try"))?;
    let row: ExhaustRow = row
        .read_in_form()
        .map_err(|e| Refusal::new(words::UNREADABLE, format!("{e}")))?;
    if row.attempt != attempt {
        return Err(Refusal::new(
            words::UNREADABLE,
            "exhaust does not match this try",
        ));
    }
    let mut streams = Vec::with_capacity(row.streams.len());
    for mark in row.streams {
        let bytes = match mark.blob {
            Some(hash) => core.read_blob(
                view,
                &key,
                &hash,
                ByteRange {
                    from: 0,
                    len: mark.byte_len,
                },
            )?,
            None => Vec::new(),
        };
        streams.push(StreamLeft {
            label: mark.label,
            bytes,
            used_a_secret: mark.used_a_secret,
        });
    }
    Ok(Answer {
        output: encode(&ExhaustShown {
            streams,
            undone: row.undone,
        }),
        ..Answer::default()
    })
}

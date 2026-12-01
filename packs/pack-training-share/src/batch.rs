//! The life of one batch: values in, values out. What an Admin takes out is taken out of the staged batch; no verb
//! adds or rewrites text; a sent batch is not sent again; "sent" is settled only on an answer that proves it.
//! REWRITE of old `crates/oneiron/src/feedback/conversation_training/release.rs` and `release/prepare.rs`
//! (`// CHOICE[share-2]`, `// CHOICE[share-4]`): the old code is the list of cases.

use crate::forms::{BatchRow, BatchState, Reason, Removal, Span};
use crate::{purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// The month a moment past the four-digit calendar reads as, so months still sort as text.
const LAST_MONTH: &str = "9999-12";

/// The UTC calendar month of a moment, as `YYYY-MM` (PORTED FROM old `CT/link.rs`, `training_month`): a batch is
/// one month, and its id is the fingerprint of that month alone.
pub fn month_of(at: Moment) -> String {
    use chrono::Datelike;
    i64::try_from(at.0)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .filter(|at| at.year() <= 9999)
        .map_or_else(|| LAST_MONTH.to_owned(), |at| format!("{:04}-{:02}", at.year(), at.month()))
}

/// The id of the batch of a month.
pub fn batch_id(month: &str) -> Id {
    Id::of(purposes::BATCH, &[month.as_bytes()])
}

/// The batch is in preview, or the act ends in `share.wrong_state`.
fn in_preview(row: &BatchRow) -> Result<(), Name> {
    if row.state == BatchState::InPreview { Ok(()) } else { Err(words::WRONG_STATE) }
}

/// Takes a message (or, with none, the whole source) out of a batch in preview. Taking out what is already out
/// changes nothing.
pub fn take_out(row: &mut BatchRow, source: &[u8], message: Option<&[u8]>) -> Result<(), Name> {
    in_preview(row)?;
    if !row.sources.iter().any(|s| s == source) {
        return Err(words::NOT_IN_BATCH);
    }
    if message.is_none() {
        row.sources.retain(|s| s != source);
    }
    let removal = Removal { source: source.to_vec(), message: message.map(<[u8]>::to_vec), span: None, reason: Reason::TakenOutByAdmin };
    if !row.removals.contains(&removal) {
        row.removals.push(removal);
    }
    Ok(())
}

/// Removes a span of one message's text from a batch in preview. An empty span removes nothing and is refused.
pub fn redact(row: &mut BatchRow, source: &[u8], message: &[u8], span: Span) -> Result<(), Name> {
    in_preview(row)?;
    if !row.sources.iter().any(|s| s == source) {
        return Err(words::NOT_IN_BATCH);
    }
    if span.len == 0 || span.from.checked_add(span.len).is_none() {
        return Err(words::BAD_SPAN);
    }
    let removal = Removal { source: source.to_vec(), message: Some(message.to_vec()), span: Some(span), reason: Reason::RedactedByAdmin };
    if !row.removals.contains(&removal) {
        row.removals.push(removal);
    }
    Ok(())
}

/// Ends a batch in preview: skipped by an Admin, or retired (`share.on` went off, a purge). Its pieces are purged:
/// answers their keys, for the caller's batch to delete.
pub fn end(row: &mut BatchRow, to: BatchState) -> Result<Vec<Vec<u8>>, Name> {
    in_preview(row)?;
    debug_assert!(matches!(to, BatchState::Skipped | BatchState::Retired));
    row.state = to;
    row.held_send = None;
    Ok(std::mem::take(&mut row.pieces))
}

/// Whether the batch may go now: only from preview. A sent, going or uncertain batch makes no second send.
pub fn may_go(row: &BatchRow) -> Result<(), Name> {
    in_preview(row)
}

/// How the outcome of the send settles a going batch: "sent" only on an answer that proves it (a success that names
/// the intake's own id for the batch), never on a caller's word; an outcome nobody confirmed is uncertain and is
/// looked up, never sent again blindly; a failure that did not happen goes back to preview, where it waits for the
/// next go or a skip.
pub fn settle(row: &mut BatchRow, proved_intake_batch: Option<String>, failed: bool) -> Result<(), Name> {
    if !matches!(row.state, BatchState::Going | BatchState::Uncertain) {
        return Err(words::WRONG_STATE);
    }
    row.state = match (proved_intake_batch, failed) {
        (Some(id), _) => {
            row.intake_batch = Some(id);
            BatchState::Sent
        }
        (None, true) => BatchState::InPreview,
        (None, false) => BatchState::Uncertain,
    };
    Ok(())
}

//! The life of one batch: values in, values out. What an Admin takes out is taken out of the staged batch; no verb
//! adds or rewrites text; a sent batch is not sent again; "sent" is settled only on an answer that proves it.
//! REWRITE of old `crates/oneiron/src/feedback/conversation_training/release.rs` and `release/prepare.rs`
//! (`// CHOICE[share-2]`, `// CHOICE[share-4]`): the old code is the list of cases.

use crate::forms::{BatchRow, BatchState, PendingWithdrawal, Reason, Removal, Span, StagedPiece};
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

/// Takes a message (or, with none, the whole source) out of a batch in preview, judged against the staged pieces: a
/// source not in the batch, or a message no staged piece of that source holds, is refused (`share.not_in_batch`).
/// Only the pieces that hold the message leave the batch (the whole source: every piece of it); every other piece
/// stays, under the same held send and deadline. A piece taken out is owed to the purge ([`BatchRow::purge_owed`]):
/// no send takes it. Taking out what is already out changes nothing.
pub fn take_out(row: &mut BatchRow, source: &[u8], message: Option<&[u8]>) -> Result<(), Name> {
    in_preview(row)?;
    if !row.sources.iter().any(|s| s == source) {
        return Err(words::NOT_IN_BATCH);
    }
    if let Some(m) = message {
        if staged_len(row, source, m).is_none() && !row.removals.iter().any(|r| r.source == source && r.message.as_deref() == Some(m)) {
            return Err(words::NOT_IN_BATCH);
        }
    } else {
        row.sources.retain(|s| s != source);
    }
    log(row, Removal { source: source.to_vec(), message: message.map(<[u8]>::to_vec), span: None, reason: Reason::TakenOutByAdmin });
    unstage(row, source, message);
    Ok(())
}

/// Removes a span of one message's text from a batch in preview, judged against the staged message: one no staged
/// piece holds is refused (`share.not_in_batch`), an empty span or one past the end of its text (`share.bad_span`).
/// Only the pieces that hold the message leave the batch, as with [`take_out`].
pub fn redact(row: &mut BatchRow, source: &[u8], message: &[u8], span: Span) -> Result<(), Name> {
    in_preview(row)?;
    let removal = Removal { source: source.to_vec(), message: Some(message.to_vec()), span: Some(span), reason: Reason::RedactedByAdmin };
    if row.removals.contains(&removal) {
        return Ok(());
    }
    let len = staged_len(row, source, message).ok_or(words::NOT_IN_BATCH)?;
    if span.len == 0 || span.from.checked_add(span.len).is_none_or(|end| end > len) {
        return Err(words::BAD_SPAN);
    }
    log(row, removal);
    unstage(row, source, Some(message));
    Ok(())
}

/// The length of a staged message's text, when a staged piece of `source` holds it.
fn staged_len(row: &BatchRow, source: &[u8], message: &[u8]) -> Option<u32> {
    row.pieces.iter().filter(|p| p.source == source).flat_map(|p| &p.messages).find(|m| m.message == message).map(|m| m.len)
}

fn log(row: &mut BatchRow, removal: Removal) {
    if !row.removals.contains(&removal) {
        row.removals.push(removal);
    }
}

/// Takes the staged pieces of `source` that hold `message` (with none, every piece of the source) out of the batch;
/// their stored keys are owed to the purge.
fn unstage(row: &mut BatchRow, source: &[u8], message: Option<&[u8]>) {
    let touched = |p: &StagedPiece| p.source == source && message.is_none_or(|m| p.messages.iter().any(|s| s.message == m));
    let (gone, kept): (Vec<StagedPiece>, Vec<StagedPiece>) = std::mem::take(&mut row.pieces).into_iter().partition(touched);
    row.pieces = kept;
    row.purge_owed.extend(gone.into_iter().map(|p| p.piece));
}

/// Ends a batch in preview: skipped by an Admin, or retired (`share.on` went off, a purge). Every piece is owed to
/// the purge.
pub fn end(row: &mut BatchRow, to: BatchState) -> Result<(), Name> {
    in_preview(row)?;
    debug_assert!(matches!(to, BatchState::Skipped | BatchState::Retired));
    row.state = to;
    row.held_send = None;
    let pieces = std::mem::take(&mut row.pieces);
    row.purge_owed.extend(pieces.into_iter().map(|p| p.piece));
    Ok(())
}

/// `share.withdraw` before the send: with no source named the month is skipped; with sources, only those sources
/// leave the batch (each as [`take_out`] takes a whole source) and the month stays in preview.
pub fn withdraw_in_preview(row: &mut BatchRow, sources: &[Vec<u8>]) -> Result<(), Name> {
    if sources.is_empty() {
        return end(row, BatchState::Skipped);
    }
    in_preview(row)?;
    if sources.iter().any(|s| !row.sources.contains(s)) {
        return Err(words::NOT_IN_BATCH);
    }
    sources.iter().try_for_each(|s| take_out(row, s, None))
}

/// What a call of `share.withdraw` after the send asks of the intake: the codes to name (`Some`), or nothing (`None`)
/// where the ONE pending withdrawal already names every code asked and the call joins it. A failed one is asked again
/// under its own codes. A call naming a code the pending one does not hold waits for its outcome
/// (`share.wrong_state`): no code is dropped and no pending one is replaced. A batch that is withdrawn asks nothing.
pub fn withdrawal_to_ask(row: &BatchRow, codes: &[String]) -> Result<Option<Vec<String>>, Name> {
    match (row.state, &row.withdrawal) {
        (BatchState::Withdrawn, _) => Ok(None),
        (BatchState::Sent | BatchState::Uncertain, None) => Ok(Some(codes.to_vec())),
        (BatchState::Sent | BatchState::Uncertain, Some(p)) if p.failed => Ok(Some(p.codes.clone())),
        (BatchState::Sent | BatchState::Uncertain, Some(p)) if codes.iter().all(|c| p.codes.contains(c)) => Ok(None),
        _ => Err(words::WRONG_STATE),
    }
}

/// The request of a withdrawal was journalled under `act`: the pending withdrawal holds it. The state does not move.
pub fn withdrawal_asked(row: &mut BatchRow, codes: Vec<String>, act: Id) {
    row.withdrawal = Some(PendingWithdrawal { codes, act, failed: false });
}

/// The outcome of a withdrawal's request, told by the core: a failure leaves it pending (the next call asks again);
/// a success moves nothing: only the intake's answer with a CHECKED signature proves "removed" (need SHARE-SEAL).
/// Answers whether the row changed.
pub fn withdrawal_told(row: &mut BatchRow, act: Id, failed: bool) -> bool {
    match &mut row.withdrawal {
        Some(p) if p.act == act && failed && !p.failed => {
            p.failed = true;
            true
        }
        _ => false,
    }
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

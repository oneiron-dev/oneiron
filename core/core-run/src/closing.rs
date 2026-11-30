//! What is joined to the batch that closes a try. About twenty moves of the Run close a try, and
//! each answers with one batch; what only the Gate knows at that moment (what the try was asked to
//! read, how long it took) is joined to that batch here, by ONE joiner per fact, so that no closing
//! move grows a parameter: [`close_read`](crate::close_read) and [`close_timed`].

use crate::rows::{TryRow, try_draft, try_key};
use crate::{TryId, words};
use core_base::register::Refusal;
use core_rows::scope::Place;
use core_rows::store::{Batch, Want};
use core_rows::time::Measured;

/// The try as `closing` leaves it, where its put stands in the batch, and the place of its row.
/// The LAST change the batch makes to the try's row decides, as it does in the Store: it must be
/// a put of a try that is not open. Refused (`run.not_a_close`) for any other batch.
pub(crate) fn closed_by(closing: &Batch, try_id: TryId) -> Result<(usize, TryRow, Place), Refusal> {
    let key = try_key(try_id);
    let not_a_close = || Refusal::new(words::NOT_A_CLOSE, "the batch does not leave the try closed");
    let last = closing.wants.iter().enumerate().rev().find(|(_, want)| match want {
        Want::Put(draft) => draft.key == key,
        Want::Delete(deleted) => *deleted == key,
        Want::Owe { .. } => false,
    });
    let Some((at, Want::Put(draft))) = last else { return Err(not_a_close()) };
    let tr: TryRow = core_rows::form::decode(&draft.body).map_err(|_| not_a_close())?;
    if tr.state().is_open() {
        return Err(not_a_close());
    }
    Ok((at, tr, draft.place))
}

/// Joins how long the try took and how long it waited for its start to `closing`, a batch that
/// closes it. Both are values the Gate measured on one steady clock and hands in (the design's
/// chapter 9, "The measurement row": took, from admission to just before the commit; waited, from
/// admission to the start of the work), or "not measured" with its reason. Run works out neither:
/// a length is never two moments subtracted. They are kept on the try's row, which stays on the
/// machine that ran it. Refused for a batch that does not leave the try closed.
pub fn close_timed(try_id: TryId, took: Measured, waited: Measured, mut closing: Batch) -> Result<Batch, Refusal> {
    let (at, mut tr, place) = closed_by(&closing, try_id)?;
    tr.took = Some(took);
    tr.waited = Some(waited);
    closing.wants[at] = Want::Put(try_draft(place, &tr)?);
    Ok(closing)
}

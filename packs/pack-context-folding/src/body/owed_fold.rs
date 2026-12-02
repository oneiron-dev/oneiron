//! `fold.compact` and the owed work `fold.write`. The ask is a row of the run (its note joins an earlier ask's, as
//! the old ledger did); the work is keyed by the run, so ONE fold is in flight for a run (old
//! `compaction/driver/mod.rs` lines 609 to 615). The work's order carries each folded turn's version as read: a
//! turn gone or changed before the landing ends the work and nothing lands (the epoch's batch expects every source
//! at the version read).

use super::ledger_rows::run_rows;
use super::{Call, output, unreadable};
use crate::forms::{CompactArgs, CompactAsked, WriteOrder};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use core_pack_api::{Answer, NextMove, WorkTry};
use serde::{Deserialize, Serialize};

/// The agent's ask to fold at the next breakpoint, a row of `fold.pending` beside the marks. Its sources are the
/// turns of the log the ask was made on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct CompactAsk {
    pub run: Id,
    pub asked_note: Option<String>,
    pub asked_on: Vec<RowKey>,
}

/// The newest steps that stay raw (`fold.hot_steps`).
fn hot_steps(call: &Call<'_>) -> u64 {
    match call.cx.settings.get(&keys::HOT_STEPS) {
        Some(Value::Int(steps)) => u64::try_from(*steps).unwrap_or(0),
        _ => crate::declaration::HOT_STEPS as u64,
    }
}

/// `fold.compact`: records the ask and owes the work `fold.write` over the turns past the standing epoch and before
/// the hot tail. With nothing to fold, the ask stands and no work is owed.
pub(crate) fn compact(call: &Call<'_>, args: CompactArgs) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    let prefix = call.view.scan(&kinds::PENDING, &super::ledger_rows::prefix(args.run));
    let asks: Vec<(RowKey, CompactAsk)> = prefix
        .into_iter()
        .filter(|(_, row): &(Vec<u8>, Row)| row.place.is_inside(&call.cx.place) && row.kind == kinds::PENDING)
        .filter_map(|(key, row)| row.read_in_form::<CompactAsk>().ok().filter(|ask| ask.run == args.run).map(|ask| (RowKey::new(kinds::PENDING, key), ask)))
        .collect();
    // A second ask before the fold starts joins its note to the first (old `folds.rs`, `SelfFoldCall::Compact`).
    let earlier = asks.iter().filter_map(|(_, ask)| ask.asked_note.clone()).reduce(|a, b| format!("{a}\n{b}"));
    let note = match (earlier, args.note) {
        (Some(earlier), Some(note)) => Some(format!("{earlier}\n{note}")),
        (earlier, note) => note.or(earlier),
    };
    let mut batch = asks.iter().fold(Batch::new(), |batch, (key, _)| batch.delete(key.clone()));
    if args.turns.is_empty() {
        return Err(Refusal::new(words::OVERLAP, "an ask to fold names the log's turns; this one names none"));
    }
    let ask = CompactAsk { run: args.run, asked_note: note, asked_on: args.turns.clone() };
    let key = super::ledger_rows::new_key(kinds::PENDING, args.run, call.cx.act);
    let draft = Draft::in_form(key, kinds::PENDING, call.cx.place, &ask).map_err(|_| unreadable("the ask's row"))?;
    batch = batch.and(call.core.memory().put_table_row(call.view, call.kind(&kinds::PENDING), &call.writer(), draft, &args.turns)?);
    let folds = rows.marks.iter().map(|(_, row)| row.mark.fold).collect();
    let answer = Answer { output: output(&CompactAsked { folds }), batch, ..Answer::default() };
    let from = rows.prefix_end().map_or(0, |end| end.saturating_add(1));
    let last = (args.turns.len() as u64).saturating_sub(1).saturating_sub(hot_steps(call));
    if args.turns.len() as u64 <= hot_steps(call) || from > last {
        return Ok(answer);
    }
    let span = &args.turns[from as usize..=last as usize];
    let versions = span.iter().map(|turn| call.view.get(turn).map(|row| row.version()).ok_or_else(|| Refusal::new(words::SOURCE_GONE, "a turn of the span is not shown to this act"))).collect::<Result<Vec<_>, _>>()?;
    let order = WriteOrder { run: args.run, turns: args.turns, from, through: last, versions };
    Ok(answer.enqueuing(verbs::WRITE, &args.run.to_stored(), output(&order)))
}

/// One try of the work `fold.write`. Every source is read again at its version: a turn gone or changed ends the work
/// with nothing landed and the log whole. The writer's nested model call is NOT made from a try (NOTES.md: a held
/// call a try makes is not handed to the next try, H2D-AT-THE-TOP; a paid writer is MW-1): the work ends with
/// `fold.writer_unreachable` and the raw window stays.
pub(crate) fn write(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let tried = WorkTry::read(input)?;
    let order: WriteOrder = postcard::from_bytes(&tried.bytes).map_err(|_| unreadable("the order of the fold"))?;
    let span = order.turns.get(order.from as usize..=order.through as usize).filter(|span| span.len() == order.versions.len()).ok_or_else(|| unreadable("the order's span"))?;
    let give_up = |word| Ok(Answer::default().then(NextMove::GiveUp { word }));
    for (turn, version) in span.iter().zip(&order.versions) {
        match call.view.get(turn) {
            None => return give_up(words::SOURCE_GONE),
            Some(row) if &row.version() != version => return give_up(words::STALE_REQUEST),
            Some(_) => {}
        }
    }
    give_up(words::WRITER_UNREACHABLE)
}

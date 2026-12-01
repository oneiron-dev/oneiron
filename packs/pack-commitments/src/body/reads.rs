//! The reads (port of `commitment_ledger.rs` and the state read of `commitment/instance_state.rs`): the state is
//! read from the promise, its state row, its occurrences and their due rows; nothing is stored by a read.

use super::{CommitmentsBody, due_key, encode, occurrences_of, promise_of, read_promise};
use crate::forms::{Ledger, LedgerArgs, LedgerLine, OccurrenceRow, OccurrenceSeen, Occurrences, Phase, PromiseRef, PromiseSeen, Stated};
use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, TABLE_RECORD};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

impl CommitmentsBody {
    pub(crate) fn get(&self, cx: &ActContext, view: &dyn View, args: PromiseRef) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let seen = PromiseSeen { promise: held.id, value: held.promise, state: held.state.state, task: held.state.task, replaced_by: held.state.replaced_by, proposal: held.proposal };
        Ok(Answer { output: encode(&seen), ..Answer::default() })
    }

    pub(crate) fn occurrences(&self, cx: &ActContext, view: &dyn View, args: PromiseRef) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let released = held.state.state == Stated::Released;
        let occurrences = occurrences_of(view, held.id).into_iter().map(|(_, id, row)| seen(view, held.id, id, row, released)).collect();
        Ok(Answer { output: encode(&Occurrences { promise: held.id, occurrences }), ..Answer::default() })
    }

    /// For one counterpart, what is owed to them and by them: every occurrence not settled of every promise at
    /// the call's place that the view gives and that is still open, sorted by due time (none last).
    pub(crate) fn ledger(&self, cx: &ActContext, view: &dyn View, args: LedgerArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let filter = Filter { kinds: vec![kinds::PROMISE], inside: Some(cx.place), ..Filter::default() };
        let mut ledger = Ledger { owed_to: Vec::new(), owed_by: Vec::new() };
        for found in core.memory().read_rows(view, &TABLE_RECORD, &filter, 0) {
            let Some(id) = Id::from_stored(&found.key.key) else { continue };
            let Some((promise, _)) = promise_of(&found.row) else { continue };
            let Ok(held) = read_promise(cx, view, id) else { continue };
            if !matches!(held.state.state, Stated::Open | Stated::NotYetOpen) {
                continue;
            }
            let to = promise.counterpart == args.counterpart;
            let by = promise.obligor.entity == args.counterpart;
            for (_, occurrence, row) in occurrences_of(view, id).into_iter().filter(|(_, _, row)| row.settled.is_none()) {
                let line = LedgerLine { promise: id, text: promise.content.text.clone(), occurrence: seen(view, id, occurrence, row, false) };
                if to {
                    ledger.owed_to.push(line.clone());
                }
                if by {
                    ledger.owed_by.push(line);
                }
            }
        }
        let due = |line: &LedgerLine| (line.occurrence.due.map_or(u64::MAX, |d| d.0), line.promise, line.occurrence.occurrence);
        ledger.owed_to.sort_by_key(due);
        ledger.owed_by.sort_by_key(due);
        Ok(Answer { output: encode(&ledger), ..Answer::default() })
    }
}

/// One occurrence as a read shows it: its window and the phases committed for it.
fn seen(view: &dyn View, promise: Id, occurrence: Id, row: OccurrenceRow, released: bool) -> OccurrenceSeen {
    let phases = [Phase::ComingDue, Phase::Due, Phase::Lapsed].into_iter().filter(|phase| view.get(&due_key(promise, occurrence, *phase)).is_some()).collect();
    OccurrenceSeen { occurrence, ordinal: row.ordinal, from: row.from, to: row.to, due: row.due, phases, kept: row.settled.is_some(), released }
}

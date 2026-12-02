//! The reads (port of `commitment_ledger.rs` and the state read of `commitment/instance_state.rs`): the state is
//! read from the promise, its state row, its occurrences, the evidence that stands and the due rows; nothing is
//! stored by a read.

use super::{CommitmentsBody, encode, kept, occurrences_of, open_at, phases, read_promise};
use crate::forms::{DueRef, DueRow, Ledger, LedgerArgs, LedgerLine, OccurrenceRow, OccurrenceSeen, Occurrences, PartyKind, Phase, PromiseRef, PromiseSeen, Stated};
use crate::{kinds, schedule, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

impl CommitmentsBody {
    pub(crate) fn get(&self, cx: &ActContext, view: &dyn View, args: PromiseRef) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let seen = PromiseSeen { promise: held.id, value: held.promise, state: held.reads_as, task: held.state.task, replaced_by: held.state.replaced_by, proposal: held.proposal };
        Ok(Answer { output: encode(&seen), ..Answer::default() })
    }

    pub(crate) fn occurrences(&self, cx: &ActContext, view: &dyn View, args: PromiseRef) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let released = held.reads_as == Stated::Released;
        let occurrences = occurrences_of(view, held.id).into_iter().map(|(_, id, row)| seen(view, id, row, released)).collect();
        Ok(Answer { output: encode(&Occurrences { promise: held.id, occurrences }), ..Answer::default() })
    }

    /// For one counterpart, what is owed to them and by them: every OPEN occurrence (not kept, not lapsed) of
    /// every OPEN promise at the call's place that the view gives, sorted by due time (none last). As the old
    /// ledger: a promise not yet open is on no side, and only a third party owes on the owed-by side (what the
    /// Owner or an agent owes is ours to keep, even when its entity is the counterpart's).
    pub(crate) fn ledger(&self, cx: &ActContext, view: &dyn View, args: LedgerArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let filter = Filter { kinds: vec![kinds::PROMISE], inside: Some(cx.place), ..Filter::default() };
        let mut ledger = Ledger { owed_to: Vec::new(), owed_by: Vec::new() };
        for found in core.memory().read_rows(view, &TABLE_RECORD, &filter, 0) {
            let Some(held) = Id::from_stored(&found.key.key).and_then(|id| read_promise(cx, view, id).ok()).filter(|held| held.reads_as == Stated::Open) else { continue };
            let to = held.promise.counterpart == args.counterpart;
            let by = held.promise.obligor.kind == PartyKind::ThirdParty && held.promise.obligor.entity == args.counterpart;
            let lead = self.lead_ms(cx, &held.promise);
            for (_, occurrence, row) in occurrences_of(view, held.id) {
                if !open_at(view, &row, row.due.map(|due| schedule::phase_at(due, row.to, Phase::Lapsed, lead)), cx.at) {
                    continue;
                }
                let line = LedgerLine { promise: held.id, text: held.promise.content.text.clone(), occurrence: seen(view, occurrence, row, false) };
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

    /// One `commitments.due` record, for a pack that heard its key: the promise, the occurrence, the phase and the
    /// moment, as the act's view gives the record and inside the call's place.
    pub(crate) fn get_due(&self, cx: &ActContext, view: &dyn View, args: DueRef) -> Result<Answer, Refusal> {
        let row = view.get(&record_key(RecordId(args.due))).filter(|row| row.kind == kinds::DUE && row.place.is_inside(&cx.place));
        let due = row.and_then(|row| DueRow::of_record(&row)).ok_or_else(|| Refusal::new(words::NO_SUCH_PROMISE, "no due record with that id at the call's place"))?;
        Ok(Answer { output: encode(&due), ..Answer::default() })
    }
}

/// One occurrence as a read shows it: its window and the phases committed for it.
fn seen(view: &dyn View, occurrence: Id, row: OccurrenceRow, released: bool) -> OccurrenceSeen {
    OccurrenceSeen { occurrence, ordinal: row.ordinal, from: row.from, to: row.to, due: row.due, phases: phases(view, &row), kept: kept(view, &row), released }
}

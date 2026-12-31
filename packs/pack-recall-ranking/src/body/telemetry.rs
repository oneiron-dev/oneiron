//! Run history belongs to one machine and one exact place. Reading or annotating
//! it also requires an open run; cleanup deliberately does not.

use super::{encode, refused};
use crate::declaration::RUNS_KEEP_FOR;
use crate::forms::{
    ExplainArgs, ExplainReply, OutcomePutArgs, OutcomePutDone, OutcomeRow, PruneArgs, PruneDone,
    RunDropArgs, RunDropDone, RunExplained, RunRow,
};
use crate::kinds::{OUTCOME, TABLE_OUTCOME, TABLE_RUN};
use crate::{OUTCOME_PURPOSE, keys, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeSet;

const MAX_KEYS: usize = 128;

fn outcome_key(run: Id, outcome: Id) -> RowKey {
    RowKey::new(
        TABLE_OUTCOME,
        [run.to_stored(), outcome.to_stored()].concat(),
    )
}

fn open_run(view: &dyn View, place: Place, run: Id) -> Option<(RunRow, Row)> {
    let row = view
        .get(&RowKey::by_id(TABLE_RUN, run))
        .filter(|row| row.place == place)?;
    let data = row.read_in_form::<RunRow>().ok()?;
    (data.run == run && !data.sealed).then_some((data, row))
}

fn check_keys(args: &OutcomePutArgs) -> Result<(), Refusal> {
    if args.used.len() > MAX_KEYS || args.ignored.len() > MAX_KEYS {
        return Err(refused(
            words::INPUT_REFUSED,
            "at most 128 used and 128 ignored keys",
        ));
    }
    let mut seen = BTreeSet::new();
    if args
        .used
        .iter()
        .chain(&args.ignored)
        .any(|key| !seen.insert(key))
    {
        return Err(refused(
            words::INPUT_REFUSED,
            "each key may appear only once",
        ));
    }
    Ok(())
}

pub(super) fn outcome_put(
    cx: &ActContext,
    view: &dyn View,
    args: OutcomePutArgs,
) -> Result<Answer, Refusal> {
    let run = args.run;
    let (_, parent) = open_run(view, cx.place, run)
        .ok_or_else(|| refused(words::NO_SUCH_RUN, "no such run here"))?;
    check_keys(&args)?;
    if let Some(target) = args.target_outcome
        && view
            .get(&outcome_key(run, target))
            .is_none_or(|row| row.place != cx.place)
    {
        return Err(refused(words::INPUT_REFUSED, "no such outcome on this run"));
    }
    let outcome = Id::of(OUTCOME_PURPOSE, &[&cx.act.to_stored(), &run.to_stored()]);
    let kind = args.kind;
    let row = OutcomeRow {
        outcome,
        run,
        kind,
        used: args.used,
        ignored: args.ignored,
        target_outcome: args.target_outcome,
        at: cx.at,
    };
    let key = outcome_key(run, outcome);
    let draft = Draft::in_form(key, OUTCOME, cx.place, &row)
        .map_err(|e| refused(words::INPUT_REFUSED, format!("cannot encode outcome: {e}")))?;
    let batch = Batch::new()
        .expect(
            RowKey::by_id(TABLE_RUN, run),
            Expected::Version(parent.version()),
        )
        .put(draft);
    Ok(Answer {
        batch,
        output: encode(&OutcomePutDone { outcome, run, kind }, "the outcome id")?,
        ..Answer::default()
    })
}

/// `View::scan` returns keys in order: with a fixed run prefix this is outcome id order.
fn outcomes_here(
    view: &dyn View,
    place: Place,
    prefix: &[u8],
) -> impl Iterator<Item = (Vec<u8>, Row)> {
    view.scan(&TABLE_OUTCOME, prefix)
        .into_iter()
        .filter(move |(_, row)| row.place == place)
}

pub(super) fn explain(
    cx: &ActContext,
    view: &dyn View,
    args: ExplainArgs,
) -> Result<Answer, Refusal> {
    let shown = if let Some((run, _)) = open_run(view, cx.place, args.run) {
        let mut outcomes = Vec::new();
        for (_, row) in outcomes_here(view, cx.place, &run.run.to_stored()) {
            let outcome = row
                .read_in_form::<OutcomeRow>()
                .map_err(|e| refused(words::INPUT_REFUSED, format!("cannot read outcome: {e}")))?;
            outcomes.push(outcome);
        }
        Some(RunExplained {
            run: run.run,
            act: run.act,
            at: run.at,
            outcomes,
        })
    } else {
        None
    };
    Ok(Answer {
        output: encode(&ExplainReply { shown }, "the run explanation")?,
        ..Answer::default()
    })
}

pub(super) fn run_drop(
    cx: &ActContext,
    view: &dyn View,
    args: RunDropArgs,
) -> Result<Answer, Refusal> {
    let key = RowKey::by_id(TABLE_RUN, args.run);
    let mut batch = Batch::new();
    let mut done = RunDropDone::default();
    if view.get(&key).is_some_and(|row| row.place == cx.place) {
        batch = batch.delete(key);
        done.dropped = true;
        for (key, _) in outcomes_here(view, cx.place, &args.run.to_stored()) {
            batch = batch.delete(RowKey::new(TABLE_OUTCOME, key));
            done.outcomes_dropped = done.outcomes_dropped.saturating_add(1);
        }
    }
    Ok(Answer {
        batch,
        output: encode(&done, "the run drop counts")?,
        ..Answer::default()
    })
}

fn cutoff(cx: &ActContext, args: PruneArgs) -> Result<Moment, Refusal> {
    if let Some(value) = cx.settings.get(&keys::PRUNE_EVERY)
        && !matches!(value, Value::Int(1..))
    {
        return Err(refused(
            words::INPUT_REFUSED,
            "recall.prune.every must be at least one hour",
        ));
    }
    let days = match args.keep_for {
        Some(days) => u64::from(days),
        None => match cx.settings.get(&keys::RUNS_KEEP_FOR) {
            None => RUNS_KEEP_FOR as u64,
            Some(Value::Int(days)) if *days >= 0 => *days as u64,
            _ => {
                return Err(refused(
                    words::INPUT_REFUSED,
                    "recall.runs.keep_for must be nonnegative",
                ));
            }
        },
    };
    Ok(Moment(cx.at.0.saturating_sub(days.saturating_mul(DAY_MS))))
}

pub(super) fn prune(cx: &ActContext, view: &dyn View, args: PruneArgs) -> Result<Answer, Refusal> {
    let cutoff = cutoff(cx, args)?;
    let mut batch = Batch::new();
    let mut done = PruneDone::default();
    let mut kept = BTreeSet::new();
    for (key, row) in view.scan(&TABLE_RUN, &[]) {
        if row.place != cx.place {
            continue;
        }
        let run = row
            .read_in_form::<RunRow>()
            .map_err(|e| refused(words::INPUT_REFUSED, format!("cannot read run: {e}")))?;
        if run.at < cutoff {
            batch = batch.delete(RowKey::new(TABLE_RUN, key));
            done.runs_dropped = done.runs_dropped.saturating_add(1);
        } else {
            kept.insert(key);
        }
    }
    // One pass removes both expired runs' reports and older orphans, without
    // decoding any of their key lists. The prefix is one stored Id.
    let id_len = cx.act.to_stored().len();
    for (key, _) in outcomes_here(view, cx.place, &[]) {
        if let Some(parent) = key.get(..id_len)
            && !kept.contains(parent)
        {
            batch = batch.delete(RowKey::new(TABLE_OUTCOME, key));
            done.outcomes_dropped = done.outcomes_dropped.saturating_add(1);
        }
    }
    Ok(Answer {
        batch,
        output: encode(&done, "the prune counts")?,
        ..Answer::default()
    })
}

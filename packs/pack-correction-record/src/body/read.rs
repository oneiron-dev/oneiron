//! The reads: `read`, `list`, `tally`, `streak`, `pairs`. Each walks only what this act's view gives inside the call's
//! place: a record is read only by whoever may read its settlement and both versions (the kind's reader rule).

use super::write::{EndRead, read_end};
use super::{CorrectionBody, Stored, done, no_such_record, read_record, record_key, records_here, void_key};
use crate::forms::{LeftOut, ListArgs, Pair, Pairs, PairsArgs, ReadArgs, RecordSeen, Settled, StreakArgs, TallyArgs, READ_BOUND};
use crate::tally::{Run, streak_of, tally_of};
use crate::keys;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::{BTreeMap, BTreeSet};

/// The originals at the call's place, each with whether a later record voids it, newest first (by the recording
/// clock, then by key: the same rows give the same order).
fn originals(cx: &ActContext, view: &dyn View) -> Result<Vec<(Stored, bool)>, Refusal> {
    let all = records_here(cx, view)?;
    let voided: BTreeSet<Id> = all.iter().filter_map(|s| s.record.voids).collect();
    let mut originals: Vec<(Stored, bool)> = all
        .into_iter()
        .filter(|s| s.record.voids.is_none())
        .map(|s| {
            let id = super::record_id(&s.record);
            let is_voided = voided.contains(&id);
            (s, is_voided)
        })
        .collect();
    originals.sort_by(|(a, _), (b, _)| b.row.stamp.when.cmp(&a.row.stamp.when).then_with(|| b.key.cmp(&a.key)));
    Ok(originals)
}

fn seen(stored: Stored, voided: bool) -> RecordSeen {
    let r = stored.record;
    RecordSeen {
        record: super::record_id(&r),
        settlement: r.settlement,
        settled: r.settled,
        proposed: r.proposed,
        final_version: r.final_version,
        measured: r.measured,
        drafted_by: r.drafted_by,
        act_class: r.act_class,
        voided,
        settled_at: stored.row.stamp.when,
        settled_by: stored.row.stamp.who,
    }
}

/// `correction.read`: one record, as the view gives it.
pub(crate) fn one(cx: &ActContext, view: &dyn View, args: ReadArgs) -> Result<Answer, Refusal> {
    let stored = read_record(cx, view, &record_key(args.record)).filter(|s| s.record.voids.is_none()).ok_or_else(no_such_record)?;
    let voided = read_record(cx, view, &void_key(args.record)).is_some();
    Ok(done(&seen(stored, voided)))
}

/// `correction.list`: the newest records, narrowed by agent and type of task.
pub(crate) fn list(cx: &ActContext, view: &dyn View, args: ListArgs) -> Result<Answer, Refusal> {
    let count = args.count.map_or(READ_BOUND, |n| (n as usize).min(READ_BOUND));
    let out: Vec<RecordSeen> = originals(cx, view)?
        .into_iter()
        .filter(|(s, _)| args.agent.is_none_or(|a| s.record.drafted_by.agent == a))
        .filter(|(s, _)| args.task_type.as_ref().is_none_or(|t| &s.record.drafted_by.task_type == t))
        .take(count)
        .map(|(s, voided)| seen(s, voided))
        .collect();
    Ok(done(&out))
}

fn run_of(stored: &Stored) -> Run {
    Run {
        settled: stored.record.settled,
        model_pin: stored.record.drafted_by.model_pin.clone(),
        size_per_mille: stored.record.measured.map(|m| (m.measure_version, m.moved_per_mille, m.size_per_mille)),
        at: stored.row.stamp.when.0,
    }
}

/// `correction.tally`: three counts and the mean size of changed work under the measure in force; with a model
/// that has fewer own runs than the weight, the carried prior (old `routing/prior.rs`). No text.
pub(crate) fn tally(body: &CorrectionBody, cx: &ActContext, view: &dyn View, args: TallyArgs) -> Result<Answer, Refusal> {
    let moved = body.setting(cx, &keys::MEASURE_MOVED).and_then(|v| v.as_int()).unwrap_or(crate::declaration::MOVED_PER_MILLE);
    let moved = u32::try_from(moved.clamp(0, 1000)).unwrap_or(0);
    // The same type of task, class of act and agent: the model is the subject, the others are its peers.
    let runs: Vec<Run> = originals(cx, view)?
        .into_iter()
        .filter(|(_, voided)| !voided)
        .filter(|(s, _)| s.record.drafted_by.task_type == args.task_type)
        .filter(|(s, _)| args.act_class.as_ref().is_none_or(|c| &s.record.act_class == c))
        .filter(|(s, _)| args.agent.is_none_or(|a| s.record.drafted_by.agent == a))
        .map(|(s, _)| run_of(&s))
        .collect();
    Ok(done(&tally_of(&runs, args.model_pin.as_deref(), moved)))
}

/// `correction.streak`: untouched in a row for an agent and a class of act at the call's place. It writes nothing
/// and asks nothing: a clean record gives nothing.
pub(crate) fn streak(cx: &ActContext, view: &dyn View, args: StreakArgs) -> Result<Answer, Refusal> {
    let settled: Vec<Settled> = originals(cx, view)?
        .into_iter()
        .filter(|(_, voided)| !voided)
        .filter(|(s, _)| s.record.drafted_by.agent == args.agent && s.record.act_class == args.act_class)
        .map(|(s, _)| s.record.settled)
        .collect();
    Ok(done(&streak_of(&settled)))
}

/// `correction.pairs`: the proposed and the final bodies of changed work the caller may read. The records come from
/// this act's one view; each end is then read through `documents.read` with the caller's limits (the old single
/// check of every pair before a byte is read, FIX 9796 and FIX 10194, is not carried: see NOTES.md). A pair an end of
/// which this act cannot read is left out and counted under the word its read ended in, and the read goes on (old
/// `reservoir/eligibility.rs`: only storage, I/O and the owner's proof fail an export, and those are not this read's).
pub(crate) fn pairs(body: &CorrectionBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PairsArgs) -> Result<Answer, Refusal> {
    let count = args.count.map_or(READ_BOUND, |n| (n as usize).min(READ_BOUND));
    // On (it wins): a pair that cannot be read is left out and counted under its reason. Off: such a pair refuses the
    // read rather than letting it answer short. A pair the view withholds whole is never seen (need CORR-WITHHELD).
    let leave_out = body.setting(cx, &keys::PAIRS_LEAVE_OUT_WITHHELD).and_then(|v| v.as_bool()).unwrap_or(true);
    let mut out = Pairs::default();
    let mut left: BTreeMap<String, u32> = BTreeMap::new();
    let changed: Vec<Stored> = originals(cx, view)?
        .into_iter()
        .filter(|(s, voided)| !voided && s.record.settled == Settled::Changed)
        .filter(|(s, _)| args.agent.is_none_or(|a| s.record.drafted_by.agent == a))
        .filter(|(s, _)| args.task_type.as_ref().is_none_or(|t| &s.record.drafted_by.task_type == t))
        .map(|(s, _)| s)
        .take(count)
        .collect();
    for stored in changed {
        let Some(end) = stored.record.final_version.clone() else { continue };
        let mut texts = Vec::with_capacity(2);
        let mut reason = None;
        for at in [&stored.record.proposed, &end] {
            match read_end(cx, core, at) {
                Ok(EndRead::Text(text)) => texts.push(text),
                Ok(EndRead::Held(_)) => reason = Some(String::from("correction.end_held")),
                Ok(EndRead::NotReadable(word)) => reason = Some(word.as_str().to_owned()),
                Err(refusal) => reason = Some(refusal.word.as_str().to_owned()),
            }
            if reason.is_some() {
                break;
            }
        }
        match (reason, texts.pop(), texts.pop()) {
            (None, Some(final_text), Some(proposed)) => out.pairs.push(Pair { record: super::record_id(&stored.record), proposed, final_text }),
            (Some(reason), ..) if leave_out => *left.entry(reason).or_default() += 1,
            (Some(reason), ..) => return Err(Refusal::new(crate::words::END_NOT_READABLE, format!("a pair cannot be read ({reason}) and `correction.pairs.leave_out_withheld` is off"))),
            _ => {}
        }
    }
    out.left_out = left.into_iter().map(|(reason, count)| LeftOut { reason, count }).collect();
    Ok(done(&out))
}

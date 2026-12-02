//! The reads: `read`, `list`, `tally`, `streak`, `pairs`. Each walks only what this act's view gives inside the call's
//! place, one page of rows at a time: a record is read only by whoever may read its settlement and both versions
//! (the kind's reader rule).

use super::write::{EndRead, read_end};
use super::{CorrectionBody, Stored, done, id_of, is_voided, no_such_record, read_record, record_key, walk};
use crate::forms::{LIST_CEILING, LeftOut, ListArgs, PAIRS_ANSWER_BYTES, PAIRS_PAGE_CEILING, Pair, Pairs, PairsArgs, ReadArgs, RecordSeen, Settled, StreakArgs, TallyArgs};
use crate::tally::{Run, streak_of, tally_of};
use crate::{keys, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// The originals at the call's place that `keep` takes, each with whether a later record voids it, newest first (by
/// the moment of the settlement, then by key: the same rows give the same order).
fn originals(cx: &ActContext, view: &dyn View, keep: impl Fn(&Stored) -> bool) -> Vec<(Stored, bool)> {
    let mut originals = Vec::new();
    walk(&cx.place, view, b"", |stored| {
        if stored.record.voids.is_none() && keep(&stored) {
            let voided = is_voided(&cx.place, view, id_of(&stored.record));
            originals.push((stored, voided));
        }
        true
    });
    originals.sort_by(|(a, _), (b, _)| b.record.settled_at.cmp(&a.record.settled_at).then_with(|| b.key.cmp(&a.key)));
    originals
}

/// The standing originals (not voided) that `keep` takes, newest first.
fn standing(cx: &ActContext, view: &dyn View, keep: impl Fn(&Stored) -> bool) -> impl Iterator<Item = Stored> {
    originals(cx, view, keep).into_iter().filter(|(_, voided)| !voided).map(|(stored, _)| stored)
}

fn seen(stored: Stored, voided: bool) -> RecordSeen {
    let r = stored.record;
    RecordSeen {
        record: id_of(&r),
        settlement: r.settlement,
        settled: r.settled,
        proposed: r.proposed,
        final_version: r.final_version,
        measured: r.measured,
        drafted_by: r.drafted_by,
        act_class: r.act_class,
        voided,
        settled_at: r.settled_at,
        settled_by: r.settled_by,
    }
}

/// The page size in force (`correction.pairs.page`), inside the ceiling in code.
fn page(body: &CorrectionBody, cx: &ActContext) -> usize {
    let page = body.setting(cx, &keys::PAIRS_PAGE).and_then(|v| v.as_int()).unwrap_or(crate::declaration::PAIRS_PAGE);
    usize::try_from(page.clamp(1, PAIRS_PAGE_CEILING)).unwrap_or(1)
}

/// `correction.read`: one record, as the view gives it.
pub(crate) fn one(cx: &ActContext, view: &dyn View, args: ReadArgs) -> Result<Answer, Refusal> {
    let stored = read_record(&cx.place, view, &record_key(args.record)).filter(|s| s.record.voids.is_none()).ok_or_else(no_such_record)?;
    let voided = is_voided(&cx.place, view, args.record);
    Ok(done(&seen(stored, voided)))
}

/// `correction.list`: the newest records, narrowed by agent and type of task; one page when no count is given.
pub(crate) fn list(body: &CorrectionBody, cx: &ActContext, view: &dyn View, args: ListArgs) -> Result<Answer, Refusal> {
    let count = args.count.map_or(page(body, cx), |n| n as usize);
    if count > LIST_CEILING {
        return Err(Refusal::new(words::OVER_BOUND, format!("a list of {count} records; one list answers at most {LIST_CEILING}")));
    }
    let keep = |s: &Stored| args.agent.is_none_or(|a| s.record.drafted_by.agent == a) && args.task_type.as_ref().is_none_or(|t| &s.record.drafted_by.task_type == t);
    let out: Vec<RecordSeen> = originals(cx, view, keep).into_iter().take(count).map(|(s, voided)| seen(s, voided)).collect();
    Ok(done(&out))
}

fn run_of(stored: &Stored) -> Run {
    Run {
        settled: stored.record.settled,
        model_pin: stored.record.drafted_by.model_pin.clone(),
        size_per_mille: stored.record.measured.map(|m| (m.measure_version, m.moved_per_mille, m.size_per_mille)),
        at: stored.record.settled_at.0,
    }
}

/// `correction.tally`: three counts and the mean size of changed work under the measure in force; with a model
/// that has fewer own runs than the weight, the carried prior (old `routing/prior.rs`). No text.
pub(crate) fn tally(body: &CorrectionBody, cx: &ActContext, view: &dyn View, args: TallyArgs) -> Result<Answer, Refusal> {
    let moved = body.setting(cx, &keys::MEASURE_MOVED).and_then(|v| v.as_int()).unwrap_or(crate::declaration::MOVED_PER_MILLE);
    let moved = u32::try_from(moved.clamp(0, 1000)).unwrap_or(0);
    // The same type of task, class of act and agent: the model is the subject, the others are its peers.
    let keep = |s: &Stored| {
        s.record.drafted_by.task_type == args.task_type
            && args.act_class.as_ref().is_none_or(|c| &s.record.act_class == c)
            && args.agent.is_none_or(|a| s.record.drafted_by.agent == a)
    };
    let runs: Vec<Run> = standing(cx, view, keep).map(|s| run_of(&s)).collect();
    Ok(done(&tally_of(&runs, args.model_pin.as_deref(), moved)))
}

/// `correction.streak`: untouched in a row for an agent and a class of act at the call's place. It writes nothing
/// and asks nothing: a clean record gives nothing.
pub(crate) fn streak(cx: &ActContext, view: &dyn View, args: StreakArgs) -> Result<Answer, Refusal> {
    let keep = |s: &Stored| s.record.drafted_by.agent == args.agent && s.record.act_class == args.act_class;
    let settled: Vec<Settled> = standing(cx, view, keep).map(|s| s.record.settled).collect();
    Ok(done(&streak_of(&settled)))
}

/// `correction.pairs`: one page of the proposed and the final bodies of changed work the caller may read, in the
/// order of the records' ids, from the cursor. The records come from this act's view; each end is then read through
/// `documents.read` with the caller's limits (the old single check of every pair before a byte is read, FIX 9796 and
/// FIX 10194, is not carried: see NOTES.md). A pair an end of which this act cannot read is left out and counted
/// under the word its read ended in (a held read under `correction.end_held`), and the read goes on (old
/// `reservoir/eligibility.rs`: only storage, I/O and the owner's proof fail an export, and those are not this
/// read's). A pair the view withholds whole is never seen and not counted (need CORR-WITHHELD).
pub(crate) fn pairs(body: &CorrectionBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PairsArgs) -> Result<Answer, Refusal> {
    let page = page(body, cx);
    // Past the cursor's record and its void: every later id sorts after `<id> 0xff`.
    let from: Vec<u8> = args.after.map_or_else(Vec::new, |id| id.to_stored().iter().copied().chain([0xff]).collect());
    let mut out = Pairs::default();
    let mut left: BTreeMap<String, u32> = BTreeMap::new();
    let (mut taken, mut bytes, mut last) = (0usize, 0usize, None);
    walk(&cx.place, view, &from, |stored| {
        let r = &stored.record;
        let wanted = r.voids.is_none()
            && r.settled == Settled::Changed
            && args.agent.is_none_or(|a| r.drafted_by.agent == a)
            && args.task_type.as_ref().is_none_or(|t| &r.drafted_by.task_type == t);
        let (Some(end), true) = (&r.final_version, wanted) else { return true };
        let record = id_of(r);
        if is_voided(&cx.place, view, record) {
            return true;
        }
        if taken == page {
            out.next = last;
            return false;
        }
        match read_pair(cx, core, &[&r.proposed, end]) {
            Ok((proposed, final_text)) => {
                if !out.pairs.is_empty() && bytes + proposed.len() + final_text.len() > PAIRS_ANSWER_BYTES {
                    out.next = last;
                    return false;
                }
                bytes += proposed.len() + final_text.len();
                out.pairs.push(Pair { record, proposed, final_text });
            }
            Err(reason) => *left.entry(reason).or_default() += 1,
        }
        taken += 1;
        last = Some(record);
        true
    });
    out.left_out = left.into_iter().map(|(reason, count)| LeftOut { reason, count }).collect();
    Ok(done(&out))
}

/// Both ends of a pair, or the reason the pair is left out: the word the read of an end ended in.
fn read_pair(cx: &ActContext, core: &dyn CoreCalls, ends: &[&crate::forms::VersionRef; 2]) -> Result<(String, String), String> {
    let mut texts = Vec::with_capacity(2);
    for at in ends {
        match read_end(cx, core, at) {
            Ok(EndRead::Text(text)) => texts.push(text),
            Ok(EndRead::Held(_)) => return Err(String::from("correction.end_held")),
            Ok(EndRead::NotReadable(word)) => return Err(word.as_str().to_owned()),
            Err(refusal) => return Err(refusal.word.as_str().to_owned()),
        }
    }
    let final_text = texts.pop().unwrap_or_default();
    Ok((texts.pop().unwrap_or_default(), final_text))
}

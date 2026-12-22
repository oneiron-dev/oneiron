use super::*;

/// Line: when the judged money says a hold is needed, the hold is committed BEFORE the act's own
/// commit, by the line's issuer (Line's notes, C37). The answer says whether the hold was taken now (`true`) or
/// found, as an earlier run of the act left it (`false`; also when the act holds nothing).
// CHOICE[C37]: one hold per act, written before the act.
pub(super) fn hold_money(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
    judged: &mut Judged,
    times: Times,
) -> Result<Funding, Refusal> {
    let first = take_money(gate, read, f, judged, times)?;
    // A lost compare published neither the hold nor a refusal. Rejudge the frozen
    // input once, before any body or effect, never resubmit the old batch.
    if let Funding::Stopped(CallAnswer::Refused {
        refusal,
        receipt: None,
    }) = &first
        && refusal.word == crate::words::STALE
    {
        let fresh = gate.read_state(times);
        let next = judge_flight(gate, &fresh, f, !f.went_on_before())?;
        if next.wait != judged.wait || next.input != judged.input || next.power != judged.power {
            return Ok(first);
        }
        *judged = next;
        return take_money(gate, &fresh, f, judged, times);
    }
    Ok(first)
}

fn take_money(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
    judged: &Judged,
    times: Times,
) -> Result<Funding, Refusal> {
    use crate::budget::Draw;
    if let Some(effect) = gate.metered {
        f.hold = Some(crate::meter::attach(gate, &read.snapshot, effect, judged)?);
        return Ok(Funding::Ready(false));
    }
    let Money::Hold {
        line,
        amount,
        unit,
        person,
        ..
    } = &judged.money
    else {
        return Ok(Funding::Ready(false));
    };
    readable_draw(f, judged)?;
    let request = HoldRequest {
        line: line.line,
        amount: *amount,
        unit: Unit::new(line.unit.class, unit.clone()),
        held_for: HeldFor::Act(f.call.0),
    };
    let permission = judge::payer_permission(read, *person, &judged.power);
    let caller = judge::payer_caller(*person, &permission, &judged.power);
    let header = f.header(judged.input.place, judged.under());
    match crate::budget::draw(gate, &header, &caller, &request, None, times)? {
        Draw::Blocked(batch) => Ok(Funding::Stopped(over_cap(gate, f, judged, batch, times))),
        Draw::Exists(hold) => {
            f.hold = Some(hold);
            Ok(Funding::Ready(false))
        }
        Draw::Held(batch, hold) => {
            let plan = CommitPlan {
                header: f.header(judged.input.place, judged.under()),
                end: ReceiptEnd::Applied,
                word: None,
                batch,
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            };
            let active_cut = super::run_cut::cut_for(read, f).ok().flatten();
            let mut ctx = commit::run_measure::CallContext::for_request(f.request);
            ctx.is_money_hold = true;
            ctx.agent_id = active_cut.as_ref().map(|a| a.record.agent).or_else(|| {
                super::run_cut::agent_run_of(read, f, active_cut.as_ref()).map(|r| r.agent)
            });
            ctx.work_of_try = f
                .work_of_try()
                .or_else(|| active_cut.as_ref().map(|a| core_run::WorkId(a.record.work)));
            if let Err(r) =
                commit::commit_measured_at(gate, plan, times, None, commit::Said::default(), ctx)
            {
                return Ok(Funding::Stopped(unstored(r)));
            }
            f.hold = Some(hold);
            Ok(Funding::Ready(true))
        }
    }
}

/// A malformed frame is not a draw, even when its price alone looks valid.
pub(super) fn readable_draw(f: &Flight, judged: &Judged) -> Result<(), Refusal> {
    if let VerbBody::Pack(body) = &f.row.body
        && !body.reads_input(&judged.verb.name, &f.input)
    {
        return Err(Refusal::new(
            crate::words::INPUT_UNREADABLE,
            "the pack cannot read this draw",
        ));
    }
    Ok(())
}

pub(super) enum Funding {
    Ready(bool),
    Stopped(CallAnswer),
}

fn over_cap(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    batch: Batch,
    times: Times,
) -> CallAnswer {
    refuse_with(
        gate,
        f,
        Some(judged),
        crate::budget::refused(),
        Stage::Judging,
        times,
        batch,
    )
}

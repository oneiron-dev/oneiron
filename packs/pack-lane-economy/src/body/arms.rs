//! The arm: its admit, its one forecast for each rung, the lead's verdict in one write, the independent review, the
//! job that says a review is overdue, and the two reads over arms. The rules are `crate::arm`'s; this module reads
//! the rows they need and writes what they answer.

use super::{Lane, LaneBody, answer, arm_key, draft, expecting, read_row, rows, under, unreadable};
use crate::arm::{self, AdmitAsk, AdmitPlan, ArmRefused, ArmState, Decision, FamilyArm, ForecastAsk, ForecastFacts, ReviewVerdict, RungEnd, RungMove, RungState};
use crate::forecast_score::{ForecastSeen, forecast_scores, resolution_of};
use crate::forms::{AdmitArgs, ArmListArgs, ArmOutcome, ArmRow, ArmSeen, ClaimRow, ForecastArgs, NoticeAbout, NoticeRow, ReviewArgs, ReviewRow, RungRow, SeatRow, VerdictArgs};
use crate::{PACK, jobs, keys, kinds, purposes, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, armed_about};

fn review_key(lane: Id, arm: Id, rung: u8) -> RowKey {
    under(&kinds::REVIEW, lane, &[arm.to_stored().as_slice(), b"/", &[rung]].concat())
}

fn notice_key(lane: Id, about: NoticeAbout, arm: Id, rung: u8) -> RowKey {
    under(&kinds::NOTICE, lane, &[&[about as u8][..], b"/", arm.to_stored().as_slice(), b"/", &[rung]].concat())
}

fn open_rung() -> RungRow {
    RungRow { state: RungState::Open, holds: 0, forecast: None, scored: None, verdict_by: None, verdict_at: None, verdict_revision: 0 }
}

/// The word a refused rule of an arm ends in; the refusal says which rule.
fn refused(rule: ArmRefused) -> Refusal {
    use ArmRefused as R;
    let word = match rule {
        R::Title | R::ContractPath | R::ContractSha256 | R::RunnerModel | R::LedgerRows | R::CardDigest | R::PassPerMille | R::RungZero | R::VerdictShape | R::VerdictResult => words::ARM_SHAPE,
        R::FamilyIsLane | R::ContractConflict | R::SeatLapsed | R::SupersedesNotFound | R::SupersedesOtherFamily | R::SupersedesOpen | R::SupersedesTaken | R::ContractUsed => words::ADMIT_REFUSED,
        R::ForecastLate => words::FORECAST_LATE,
        R::ForecastSet => words::FORECAST_REFUSED,
        R::RungNotOpened | R::ArmClosed | R::RungState | R::ContractChanged | R::HoldUsed => words::RUNG_STATE,
    };
    Refusal::new(word, format!("the arm's rule {rule:?} refuses this write"))
}

fn outcome(arm: Id, row: &ArmRow) -> ArmOutcome {
    let rung = u8::try_from(row.rungs.len()).unwrap_or(u8::MAX);
    ArmOutcome { arm, rung, rung_state: row.rungs.last().map_or(RungState::Open, |r| r.state.clone()), arm_state: row.state.clone() }
}

impl LaneBody {
    /// An arm of this lane by its id, as the act read it.
    fn arm(&self, cx: &ActContext, view: &dyn View, lane: &Lane, arm: Id) -> Result<(RowKey, Row, ArmRow), Refusal> {
        let key = arm_key(lane.id, arm);
        let (row, form) = read_row::<ArmRow>(view, cx, &key).ok_or_else(|| Refusal::new(words::NO_SUCH_ARM, "no arm with that id on this lane"))?;
        Ok((key, row, form))
    }

    /// `lane.arm.admit`: the contract is fixed here, and the arm holds its first allowance from now (a re-run of
    /// a closed arm's contract holds none). The arm's id is the act's: the same act again answers the same arm.
    pub(super) fn admit(&self, cx: &ActContext, view: &dyn View, args: AdmitArgs) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at)?;
        let ask = AdmitAsk {
            lane: lane.id,
            family: args.family,
            title: &args.title,
            contract_path: &args.contract_path,
            contract_sha256: &args.contract_sha256,
            runner_model: &args.runner_model,
            ledger_rows: &args.ledger_rows,
            card_digest: args.card_digest.as_deref(),
            supersedes: args.supersedes,
        };
        arm::check_admit_shape(&ask).map_err(refused)?;
        let arms = rows::<ArmRow>(view, cx, &kinds::ARM, lane.id);
        let id_of = |key: &RowKey| key.key.last_chunk::<33>().and_then(|stored| Id::from_stored(stored));
        let known: Vec<(FamilyArm<'_>, Id)> = arms
            .iter()
            .filter_map(|(key, _, row)| {
                let id = id_of(key)?;
                Some((FamilyArm { id, lane: lane.id, family: row.family, open: row.state == ArmState::Open, contract_sha256: &row.contract_sha256, supersedes: row.supersedes, cohort: row.cohort }, row.admit_act))
            })
            .collect();
        let family_arms: Vec<FamilyArm<'_>> = known.iter().filter(|(arm, _)| arm.family == args.family).map(|(arm, _)| *arm).collect();
        let target = args.supersedes.and_then(|id| known.iter().find(|(arm, _)| arm.id == id).map(|(arm, _)| arm));
        // The seat in force: the family's seat is funded in the period that stands, or took a late floor in it.
        let seat_in_force = rows::<SeatRow>(view, cx, &kinds::SEAT, lane.id).iter().any(|(_, _, seat)| {
            seat.terms.family == args.family && (seat.terms.funded_in(now.index, lane.policy.new_idea_periods) || seat.terms.late_floor_in(now.index).is_some())
        });
        let same_ask = |id: &Id| known.iter().any(|(arm, act)| &arm.id == id && act == &cx.act);
        let (first_allowance, cohort) = match arm::admit_plan(&ask, &family_arms, seat_in_force, target, same_ask).map_err(refused)? {
            AdmitPlan::Answer(id) => {
                let (_, _, row) = self.arm(cx, view, &lane, id)?;
                return Ok(answer(&outcome(id, &row), now.mint));
            }
            AdmitPlan::Admit { first_allowance, cohort } => (first_allowance, cohort),
        };
        let id = Id::of(purposes::ARM, &[cx.act.as_bytes()]);
        let row = ArmRow {
            family: args.family,
            title: args.title,
            contract_path: args.contract_path,
            contract_sha256: args.contract_sha256,
            runner_model: args.runner_model,
            ledger_rows: args.ledger_rows,
            card_digest: args.card_digest,
            supersedes: args.supersedes,
            cohort,
            first_allowance,
            first_allowance_ended: None,
            admitted_by: cx.actor.id,
            admitted_at: cx.at,
            admit_act: cx.act,
            period: now.index,
            runner: args.runner.unwrap_or(cx.actor.id),
            state: ArmState::Open,
            rungs: vec![open_rung()],
        };
        let key = arm_key(lane.id, id);
        let batch = expecting(now.mint.put(draft(key.clone(), &kinds::ARM, cx, &row)), key, None);
        Ok(answer(&outcome(id, &row), batch))
    }

    /// `lane.arm.forecast`: the chance that the rung passes, by the arm's own runner, once, before the rung's
    /// first claim (#10437: late when a claim was EVER made at that arm and rung). It moves no allowance.
    pub(super) fn forecast(&self, cx: &ActContext, view: &dyn View, args: ForecastArgs) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at)?;
        let (key, stored, mut row) = self.arm(cx, view, &lane, args.arm)?;
        if cx.actor.id != row.runner {
            return Err(Refusal::new(words::FORECAST_REFUSED, "a rung's forecast is written by the arm's own runner"));
        }
        let rung = usize::from(args.rung).checked_sub(1).and_then(|at| row.rungs.get(at));
        let claimed_at_rung = rows::<ClaimRow>(view, cx, &kinds::CLAIM, lane.id).iter().any(|(_, _, claim)| claim.arm == args.arm && claim.rung == args.rung);
        let facts = ForecastFacts {
            arm_open: row.state == ArmState::Open,
            current_rung: u8::try_from(row.rungs.len()).unwrap_or(u8::MAX),
            contract_sha256: &row.contract_sha256,
            rung_state: rung.map(|r| &r.state),
            stored: rung.and_then(|r| r.forecast).map(|(chance, _)| (chance, row.contract_sha256.as_str())),
            claimed_at_rung,
        };
        let write = arm::check_forecast(&ForecastAsk { rung: args.rung, pass_per_mille: args.pass_per_mille, contract_sha256: &args.contract_sha256 }, &facts).map_err(refused)?;
        if !write {
            return Ok(answer(&outcome(args.arm, &row), now.mint));
        }
        row.rungs[usize::from(args.rung) - 1].forecast = Some((args.pass_per_mille, cx.at));
        let batch = expecting(now.mint.put(draft(key.clone(), &kinds::ARM, cx, &row)), key, Some(&stored));
        Ok(answer(&outcome(args.arm, &row), batch))
    }

    /// What a verdict or a review moved, written on the arm's row.
    fn moved(cx: &ActContext, lane: &Lane, row: &mut ArmRow, rung: u8, mv: &RungMove) {
        let at = usize::from(rung) - 1;
        row.rungs[at].state = mv.rung_state.clone();
        row.rungs[at].holds = mv.holds;
        if let Some(won) = mv.scored {
            row.rungs[at].scored = Some((won, cx.at));
        }
        row.state = mv.arm_state.clone();
        if mv.ends_first_allowance && row.first_allowance && row.first_allowance_ended.is_none() {
            row.first_allowance_ended = Some(cx.at);
        }
        if mv.opens_next_rung && row.rungs.len() < lane.policy.rung_caps_secs.len() {
            row.rungs.push(open_rung());
        }
    }

    /// `lane.arm.kill`, `.hold`, `.invalid`, `.promote`: the lead's verdict on the arm's current rung, in one write.
    /// A promote waits for its review, and the job that says the review is overdue is armed for the arm.
    pub(super) fn verdict(&self, cx: &ActContext, view: &dyn View, args: VerdictArgs, decision: Decision) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at)?;
        arm::check_verdict_shape(&decision, usize::try_from(args.numbers).unwrap_or(usize::MAX), &args.text, args.names_result).map_err(refused)?;
        let (key, stored, mut row) = self.arm(cx, view, &lane, args.arm)?;
        let Some(rung) = usize::from(args.rung).checked_sub(1).and_then(|at| row.rungs.get(at)).filter(|_| usize::from(args.rung) == row.rungs.len()) else {
            return Err(refused(ArmRefused::RungState));
        };
        let mv = arm::verdict_move(row.state == ArmState::Open, args.rung, &rung.state, rung.holds, &decision).map_err(refused)?;
        Self::moved(cx, &lane, &mut row, args.rung, &mv);
        let at = usize::from(args.rung) - 1;
        row.rungs[at].verdict_by = Some(cx.actor.id);
        row.rungs[at].verdict_at = Some(cx.at);
        row.rungs[at].verdict_revision = row.rungs[at].verdict_revision.saturating_add(1);
        let batch = expecting(now.mint.put(draft(key.clone(), &kinds::ARM, cx, &row)), key.clone(), Some(&stored));
        let answered = answer(&outcome(args.arm, &row), batch);
        Ok(if mv.rung_state == RungState::AwaitingReview {
            let after_ms = self.number(cx, &keys::REVIEW_OVERDUE_AFTER)?.saturating_mul(1_000);
            answered.arming(jobs::REVIEW_OVERDUE, key, Moment(cx.at.0.saturating_add(after_ms)))
        } else {
            answered
        })
    }

    /// `lane.review.settle`: an independent check of a rung that awaits review. Not by the arm's admitter, the
    /// verdict's author or the declared runner; a confirm opens the next rung (or the arm succeeds) and sends nothing.
    // NEED G76: "not by" is checked here on the proved actor's id. The declared runner under a second credential,
    // a lead of the lane (a Grant this body cannot read) and the reserver of a claim (no claim is built) are not checked.
    pub(super) fn review_settle(&self, cx: &ActContext, view: &dyn View, args: ReviewArgs) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at)?;
        if !arm::is_sha256_hex(&args.evidence_sha256) {
            return Err(refused(ArmRefused::VerdictShape));
        }
        let (key, stored, mut row) = self.arm(cx, view, &lane, args.arm)?;
        let Some(rung) = usize::from(args.rung).checked_sub(1).and_then(|at| row.rungs.get(at)) else { return Err(refused(ArmRefused::RungNotOpened)) };
        if [Some(row.admitted_by), rung.verdict_by, Some(row.runner)].contains(&Some(cx.actor.id)) {
            return Err(Refusal::new(words::REVIEWER_NOT_INDEPENDENT, "the arm's admitter, the verdict's author and the declared runner do not review the rung"));
        }
        // The review names the verdict it read: a verdict written since is another one.
        if args.verdict_revision != rung.verdict_revision {
            return Err(refused(ArmRefused::RungState));
        }
        let last_rung = u8::try_from(now.row.division.policy.rung_caps_secs.len()).unwrap_or(u8::MAX);
        let mv = arm::review_move(row.state == ArmState::Open, args.rung, last_rung, &rung.state, rung.holds, &args.verdict).map_err(refused)?;
        Self::moved(cx, &lane, &mut row, args.rung, &mv);
        let review = ReviewRow { arm: args.arm, rung: args.rung, verdict: args.verdict.clone(), verdict_revision: args.verdict_revision, evidence_sha256: args.evidence_sha256, by: cx.actor.id, at: cx.at };
        let batch = expecting(now.mint.put(draft(key.clone(), &kinds::ARM, cx, &row)), key.clone(), Some(&stored)).put(draft(review_key(lane.id, args.arm, args.rung), &kinds::REVIEW, cx, &review));
        let answered = answer(&outcome(args.arm, &row), batch);
        // An unresolved review leaves the rung waiting, and the overdue job armed.
        Ok(if args.verdict == ReviewVerdict::Unresolved { answered } else { answered.disarming(jobs::REVIEW_OVERDUE, key) })
    }

    /// The job `lane.review.overdue`, armed for one arm by a promote (#10468): if the arm's current rung still
    /// awaits its review once `lane.review.overdue_after` has passed since the verdict, one notice row says so.
    /// By hand it is cut to the call's place like any verb, and writes nothing before the time has passed.
    pub(super) fn review_overdue(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let key = armed_about(input)?;
        let lane_id = super::lane_id(cx);
        let Some((_, row)) = read_row::<ArmRow>(view, cx, &key).filter(|_| key.table == kinds::ARM && key.key.starts_with(&lane_id.to_stored())) else {
            // The pack's own firing for an arm that is gone ends quietly; a caller is told the arm is not there.
            return if cx.is_own_act_of(&PACK) { Ok(answer(&0u32, Batch::new())) } else { Err(Refusal::new(words::NO_SUCH_ARM, "no arm with that key on this lane")) };
        };
        let Some(arm) = key.key.last_chunk::<33>().and_then(|stored| Id::from_stored(stored)) else { return Err(unreadable("the armed row's key")) };
        let rung = u8::try_from(row.rungs.len()).unwrap_or(u8::MAX);
        let after_ms = self.number(cx, &keys::REVIEW_OVERDUE_AFTER)?.saturating_mul(1_000);
        let overdue = row.rungs.last().is_some_and(|r| r.state == RungState::AwaitingReview && r.verdict_at.is_some_and(|at| at.0.saturating_add(after_ms) <= cx.at.0));
        if !overdue {
            return Ok(answer(&0u32, Batch::new()));
        }
        // One notice for each arm and rung: a second run puts the same row.
        let notice = NoticeRow { about: NoticeAbout::ReviewOverdue, arm: Some(arm), rung: Some(rung), at: row.rungs.last().and_then(|r| r.verdict_at).unwrap_or(cx.at) };
        let batch = Batch::new().put(draft(notice_key(lane_id, NoticeAbout::ReviewOverdue, arm, rung), &kinds::NOTICE, cx, &notice));
        Ok(answer(&1u32, batch).ending_in(receipts::REVIEW_OVERDUE))
    }

    /// `lane.arm.list`: the arms of the lane, of one family or open only when asked, each with its reviews.
    pub(super) fn arm_list(&self, cx: &ActContext, view: &dyn View, args: ArmListArgs) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let reviews = rows::<ReviewRow>(view, cx, &kinds::REVIEW, lane.id);
        let seen: Vec<ArmSeen> = rows::<ArmRow>(view, cx, &kinds::ARM, lane.id)
            .into_iter()
            .filter(|(_, _, row)| args.family.is_none_or(|family| family == row.family) && (!args.open_only || row.state == ArmState::Open))
            .filter_map(|(key, _, row)| {
                let arm = key.key.last_chunk::<33>().and_then(|stored| Id::from_stored(stored))?;
                Some(ArmSeen { arm, row, reviews: reviews.iter().filter(|(_, _, review)| review.arm == arm).map(|(_, _, review)| review.clone()).collect() })
            })
            .collect();
        Ok(answer(&seen, Batch::new()))
    }

    /// `lane.forecast.score`: the Brier score and ten calibration bins of each runner model, over the lane's
    /// resolved forecasts; shown once `lane.forecast.score_after` forecasts of a model are resolved.
    pub(super) fn forecast_score(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let arms = rows::<ArmRow>(view, cx, &kinds::ARM, lane.id);
        let forecasts = arms.iter().flat_map(|(_, _, arm)| {
            arm.rungs.iter().filter_map(move |rung| {
                let (pass_per_mille, _) = rung.forecast?;
                let invalid = matches!(rung.state, RungState::Closed(RungEnd::Invalid(_)));
                Some(ForecastSeen { model: &arm.runner_model, pass_per_mille, resolution: resolution_of(rung.scored.map(|(won, _)| won), invalid, arm.state == ArmState::Open) })
            })
        });
        Ok(answer(&forecast_scores(forecasts, lane.policy.forecast_score_after), Batch::new()))
    }
}

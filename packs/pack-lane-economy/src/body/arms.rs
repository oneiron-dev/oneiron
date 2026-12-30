//! The arm: its admit, its one forecast for each rung, the lead's verdict in one write, the independent review, the
//! job that says a review is overdue, and the two reads over arms. The rules are `crate::arm`'s; this module reads
//! the rows they need and writes what they answer.

use super::{
    LaneBody, answer, arm_key, arm_sources, lane_source, lane_sources, live, read_row, rows,
    unreadable,
};
use crate::arm::{
    self, AdmitAsk, AdmitPlan, ArmRefused, ArmState, Decision, FamilyArm, ForecastAsk,
    ForecastFacts, HoldEndCause, ReviewVerdict, RungEnd, RungMove, RungState,
};
use crate::division::SeatTerms;
use crate::forecast_score::{ForecastSeen, forecast_scores, resolution_of};
use crate::forms::{
    AdmitArgs, ArmListArgs, ArmOutcome, ArmRow, ArmSeen, ClaimRow, ForecastArgs, NoticeAbout,
    NoticeRow, ReviewArgs, ReviewRow, RungRow, SeatRow, VerdictArgs,
};
use crate::room::{AllowanceHold, DrawAsk, DrawPurpose, PeriodRoom, SpendRow, plan_draws};
use crate::{PACK, jobs, keys, kinds, purposes, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, armed_about};

/// A review and a notice are keyed under their arm (`<arm>/<part>`): an erase of the arm takes them. One review
/// for each rung and reviewer: a reviewer's later review of the rung replaces their own, never another's.
fn review_key(arm: Id, rung: u8, by: Id) -> RowKey {
    RowKey::new(
        kinds::REVIEW,
        [
            arm.to_stored().as_slice(),
            b"/r",
            &[rung],
            by.to_stored().as_slice(),
        ]
        .concat(),
    )
}

fn notice_key(about: NoticeAbout, arm: Id, rung: u8) -> RowKey {
    RowKey::new(
        kinds::NOTICE,
        [arm.to_stored().as_slice(), b"/n", &[about as u8, rung]].concat(),
    )
}

fn open_rung() -> RungRow {
    RungRow {
        state: RungState::Open,
        holds: 0,
        forecast: None,
        forecast_written_by: None,
        scored: None,
        verdict_by: None,
        verdict_at: None,
        verdict_revision: 0,
        review_due: None,
        verdict: None,
    }
}

/// The word a refused rule of an arm ends in; the refusal says which rule.
fn refused(rule: ArmRefused) -> Refusal {
    use ArmRefused as R;
    let word = match rule {
        R::Title
        | R::ContractPath
        | R::ContractSha256
        | R::RunnerModel
        | R::LedgerRows
        | R::CardDigest
        | R::PassPerMille
        | R::RungZero
        | R::VerdictShape
        | R::VerdictResult => words::ARM_SHAPE,
        R::FamilyIsLane
        | R::ContractConflict
        | R::SeatLapsed
        | R::SupersedesNotFound
        | R::SupersedesOtherFamily
        | R::SupersedesOpen
        | R::SupersedesTaken
        | R::ContractUsed => words::ADMIT_REFUSED,
        R::ForecastLate => words::FORECAST_LATE,
        R::ForecastSet => words::FORECAST_REFUSED,
        R::RungNotOpened | R::ArmClosed | R::RungState | R::ContractChanged | R::HoldUsed => {
            words::RUNG_STATE
        }
    };
    Refusal::new(word, format!("the arm's rule {rule:?} refuses this write"))
}

fn outcome(arm: Id, row: &ArmRow) -> ArmOutcome {
    let rung = u8::try_from(row.rungs.len()).unwrap_or(u8::MAX);
    ArmOutcome {
        arm,
        rung,
        rung_state: row
            .rungs
            .last()
            .map_or(RungState::Open, |r| r.state.clone()),
        arm_state: row.state.clone(),
    }
}

impl LaneBody {
    /// An arm of this lane by its id, as the act read it.
    fn arm(
        &self,
        cx: &ActContext,
        view: &dyn View,
        arm: Id,
    ) -> Result<(RowKey, Row, ArmRow), Refusal> {
        let key = arm_key(arm);
        let (row, form) = read_row::<ArmRow>(view, cx, &key)?
            .ok_or_else(|| Refusal::new(words::NO_SUCH_ARM, "no arm with that id on this lane"))?;
        Ok((key, row, form))
    }

    /// `lane.arm.admit`: the contract is fixed here, and the arm holds its first allowance from now (a re-run of
    /// a closed arm's contract holds none). The same ask again, under any act, answers the arm already made.
    pub(super) fn admit(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: AdmitArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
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
        let arms = rows::<ArmRow>(view, cx, &kinds::ARM, lane.id)?;
        let id_of = |key: &RowKey| Id::from_stored(&key.key);
        let known: Vec<FamilyArm<'_>> = arms
            .iter()
            .filter_map(|(key, _, row)| {
                Some(FamilyArm {
                    id: id_of(key)?,
                    lane: lane.id,
                    family: row.family,
                    open: row.state == ArmState::Open,
                    contract_sha256: &row.contract_sha256,
                    supersedes: row.supersedes,
                    cohort: row.cohort,
                })
            })
            .collect();
        let family_arms: Vec<FamilyArm<'_>> = known
            .iter()
            .filter(|arm| arm.family == args.family)
            .copied()
            .collect();
        let target = args
            .supersedes
            .and_then(|id| known.iter().find(|arm| arm.id == id));
        // The live seat: one no write ended and, a new idea, not lapsed. A seat that counts from a later mint and
        // took no late floor has no room this period, which the draw plan below refuses.
        let (period, seats) = (
            &now.row.division,
            rows::<SeatRow>(view, cx, &kinds::SEAT, lane.id)?,
        );
        // Seat keys start with the family id, so the rows are already in family order.
        let seat_of = |family: Id| {
            seats
                .binary_search_by_key(&family, |(_, _, row)| row.terms.family)
                .ok()
                .map(|i| &seats[i].2.terms)
        };
        let seat = seat_of(args.family)
            .filter(|terms| live(terms, period.policy.new_idea_periods, now.index));
        // The same ask: every field of it as the open arm keeps it. It answers that arm under any act.
        let same_ask = |id: &Id| {
            arms.iter().any(|(key, _, row)| {
                id_of(key) == Some(*id)
                    && (
                        &row.title,
                        &row.contract_path,
                        &row.runner_model,
                        &row.ledger_rows,
                        &row.card_digest,
                        row.supersedes,
                    ) == (
                        &args.title,
                        &args.contract_path,
                        &args.runner_model,
                        &args.ledger_rows,
                        &args.card_digest,
                        args.supersedes,
                    )
                    && args.runner.is_none_or(|runner| runner == row.runner)
            })
        };
        let (holds_first, inherited_cohort) =
            match arm::admit_plan(&ask, &family_arms, seat.is_some(), target, same_ask)
                .map_err(refused)?
            {
                AdmitPlan::Answer(id) => {
                    let (_, _, row) = self.arm(cx, view, id)?;
                    return Ok(answer(&outcome(id, &row), now.mint));
                }
                AdmitPlan::Admit {
                    first_allowance,
                    cohort,
                } => (first_allowance, cohort),
            };
        // The arm's id is its logical key: the lane, the family, the contract it pins and the arm it supersedes. The
        // rules above leave one arm for each, so the same admit made on two machines before they meet is one row.
        let superseded = args.supersedes.map(|id| id.to_stored());
        let id = Id::of(
            purposes::ARM,
            &[
                lane.id.as_bytes(),
                args.family.as_bytes(),
                args.contract_sha256.as_bytes(),
                superseded
                    .as_ref()
                    .map_or(&[][..], |stored| stored.as_slice()),
            ],
        );
        // The first allowance: one rung-1 cap, held from now in the pools of the seat's draw order. No first
        // allowance that fits: the admit is refused with the short pool and the largest amount that fits.
        // CHOICE[LANE-Q1]: the room is counted from this pack's rows of this period; the one count across machines is the Line's hold (need G57).
        let first_allowance = match (holds_first, seat) {
            (true, Some(seat)) => {
                let claims = rows::<ClaimRow>(view, cx, &kinds::CLAIM, lane.id)?;
                let holds: Vec<SpendRow> = arms
                    .iter()
                    .filter_map(|(key, _, row)| {
                        let (arm, hold) = (id_of(key)?, row.first_allowance.clone()?);
                        let claimed = claims
                            .iter()
                            .any(|(_, _, claim)| claim.arm == arm && claim.rung == 1);
                        let ended = arm::hold_ended_at(
                            true,
                            row.first_allowance_ended,
                            row.admitted_at,
                            now.row.end,
                            period.policy.hold_ttl_secs,
                            claimed,
                            cx.at,
                        );
                        Some(SpendRow::Hold {
                            arm,
                            family: row.family,
                            hold,
                            arm_open: ended.is_none(),
                        })
                    })
                    .collect();
                let terms: Vec<SeatTerms> = seats
                    .iter()
                    .flat_map(|(_, _, seat)| seat.in_room())
                    .collect();
                let room = PeriodRoom::fold(period, &terms, &holds);
                let secs = period.policy.first_rung_secs();
                let draws = plan_draws(&room, &DrawAsk { arm: id, family: args.family, track: seat.track, purpose: DrawPurpose::FirstAllowanceHold, secs }).map_err(|no_room| {
                    Refusal::new(words::NO_ROOM, format!("no first allowance of {secs} seconds fits: the pool {:?} is short; the largest amount that fits is {} seconds", no_room.short, no_room.fits))
                })?;
                Some(AllowanceHold {
                    period: now.index,
                    secs,
                    draws,
                })
            }
            _ => None,
        };
        // Each fresh admit takes one position in its period and track, even if it later
        // closes. Re-runs keep the original cohort and take no new position.
        let cohort = match (holds_first, seat, now.row.cohort_seed.as_ref()) {
            (true, Some(seat), Some(seed)) => {
                let prior = arms
                    .iter()
                    .filter(|(_, _, arm)| arm.period == now.index && arm.first_allowance.is_some())
                    .filter(|(_, _, arm)| {
                        arm.admitted_track
                            .or_else(|| seat_of(arm.family).map(|terms| terms.track))
                            == Some(seat.track)
                    })
                    .count();
                let position = u32::try_from(prior).map_err(|_| {
                    Refusal::new(
                        words::ADMIT_REFUSED,
                        "no cohort position remains on this track",
                    )
                })?;
                crate::cohort::cohort_rule(&period.policy.rules, Some(seed), seat.track, position)
            }
            _ => inherited_cohort,
        };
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
            period: now.index,
            admitted_track: seat.map(|terms| terms.track),
            runner: args.runner.unwrap_or(cx.actor.id),
            state: ArmState::Open,
            rungs: vec![open_rung()],
        };
        let key = arm_key(id);
        let batch = now.mint.and(self.put(
            core,
            view,
            cx,
            key,
            &kinds::ARM,
            &row,
            &arm_sources(&lane, row.family),
        )?);
        Ok(answer(&outcome(id, &row), batch))
    }

    /// `lane.arm.forecast`: the chance that the rung passes, declared once by the arm's own runner (#10437: the runner
    /// declares the chance), read from proof: the act's proved actor must be the runner fixed at the admit, and a
    /// caller who holds the power but is not the runner is refused. Before the rung's first claim (late when a claim
    /// was EVER made at that arm and rung). It moves no allowance.
    pub(super) fn forecast(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ForecastArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
        let (key, _, mut row) = self.arm(cx, view, args.arm)?;
        if cx.actor.id != row.runner {
            return Err(Refusal::new(
                words::FORECAST_REFUSED,
                "the arm's declared runner declares its chance: another caller does not write it",
            ));
        }
        let rung = usize::from(args.rung)
            .checked_sub(1)
            .and_then(|at| row.rungs.get(at));
        let claimed_at_rung = rows::<ClaimRow>(view, cx, &kinds::CLAIM, lane.id)?
            .iter()
            .any(|(_, _, claim)| claim.arm == args.arm && claim.rung == args.rung);
        let facts = ForecastFacts {
            arm_open: row.state == ArmState::Open,
            current_rung: u8::try_from(row.rungs.len()).unwrap_or(u8::MAX),
            contract_sha256: &row.contract_sha256,
            rung_state: rung.map(|r| &r.state),
            stored: rung
                .and_then(|r| r.forecast)
                .map(|(chance, _)| (chance, row.contract_sha256.as_str())),
            claimed_at_rung,
        };
        let write = arm::check_forecast(
            &ForecastAsk {
                rung: args.rung,
                pass_per_mille: args.pass_per_mille,
                contract_sha256: &args.contract_sha256,
            },
            &facts,
        )
        .map_err(refused)?;
        if !write {
            return Ok(answer(&outcome(args.arm, &row), now.mint));
        }
        row.rungs[usize::from(args.rung) - 1].forecast = Some((args.pass_per_mille, cx.at));
        row.rungs[usize::from(args.rung) - 1].forecast_written_by = Some(cx.actor.id);
        let batch = now.mint.and(self.put(
            core,
            view,
            cx,
            key,
            &kinds::ARM,
            &row,
            &arm_sources(&lane, row.family),
        )?);
        Ok(answer(&outcome(args.arm, &row), batch))
    }

    /// What a verdict or a review moved, written on the arm's row.
    fn moved(cx: &ActContext, last_rung: u8, row: &mut ArmRow, rung: u8, mv: &RungMove) {
        let at = usize::from(rung) - 1;
        row.rungs[at].state = mv.rung_state.clone();
        row.rungs[at].holds = mv.holds;
        if let Some(won) = mv.scored {
            row.rungs[at].scored = Some((won, cx.at));
        }
        row.state = mv.arm_state.clone();
        if mv.ends_first_allowance {
            row.first_allowance_ended = arm::hold_end_by_write(
                row.first_allowance.is_some(),
                row.first_allowance_ended,
                cx.at,
                HoldEndCause::RungClosed,
            )
            .or(row.first_allowance_ended);
        }
        if mv.opens_next_rung && row.rungs.len() < usize::from(last_rung) {
            row.rungs.push(open_rung());
        }
    }

    /// `lane.arm.kill`, `.hold`, `.invalid`, `.promote`: the lead's verdict on the arm's current rung, in one write.
    /// A promote waits for its review, and the job that says the review is overdue is armed for the arm.
    pub(super) fn verdict(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: VerdictArgs,
        decision: Decision,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
        let (key, _, mut row) = self.arm(cx, view, args.arm)?;
        // The units a verdict cites are the claims of this arm and rung, each named by the stored id its key ends in
        // (`<arm>/<claim>`; none is written until G57).
        let claims_at_rung: Vec<Id> = rows::<ClaimRow>(view, cx, &kinds::CLAIM, lane.id)?
            .into_iter()
            .filter(|(_, _, claim)| claim.arm == args.arm && claim.rung == args.rung)
            .filter_map(|(key, _, _)| {
                key.key
                    .last_chunk::<33>()
                    .and_then(|stored| Id::from_stored(stored))
            })
            .collect();
        arm::check_verdict(&decision, &args, &row.contract_sha256, &claims_at_rung)
            .map_err(refused)?;
        let Some(rung) = usize::from(args.rung)
            .checked_sub(1)
            .and_then(|at| row.rungs.get(at))
            .filter(|_| usize::from(args.rung) == row.rungs.len())
        else {
            return Err(refused(ArmRefused::RungState));
        };
        let mv = arm::verdict_move(
            row.state == ArmState::Open,
            args.rung,
            &rung.state,
            rung.holds,
            &decision,
        )
        .map_err(refused)?;
        // The rungs an arm may climb are the minted period's.
        let last_rung =
            u8::try_from(now.row.division.policy.rung_caps_secs.len()).unwrap_or(u8::MAX);
        Self::moved(cx, last_rung, &mut row, args.rung, &mv);
        let at = usize::from(args.rung) - 1;
        row.rungs[at].verdict_by = Some(cx.actor.id);
        row.rungs[at].verdict_at = Some(cx.at);
        row.rungs[at].verdict_revision = row.rungs[at].verdict_revision.saturating_add(1);
        // The verdict's units, result, numbers, text and evidence are kept on the rung it closed or moved.
        row.rungs[at].verdict = Some(args.clone());
        // A promote waits for its review: the moment it counts as overdue is written on the rung and the job is armed for it.
        let due = if mv.rung_state == RungState::AwaitingReview {
            Some(Moment(
                cx.at.0.saturating_add(
                    self.number(cx, &keys::REVIEW_OVERDUE_AFTER)?
                        .saturating_mul(1_000),
                ),
            ))
        } else {
            None
        };
        row.rungs[at].review_due = due;
        let batch = now.mint.and(self.put(
            core,
            view,
            cx,
            key.clone(),
            &kinds::ARM,
            &row,
            &arm_sources(&lane, row.family),
        )?);
        let answered = answer(&outcome(args.arm, &row), batch);
        Ok(match due {
            Some(due) => answered.arming(jobs::REVIEW_OVERDUE, key, due),
            None => answered,
        })
    }

    /// `lane.review.settle`: an independent check of a rung that awaits review. Who reviews is not who leads, read
    /// from proof (the ruling): not the lane's lead (the project's own read of its seats), the arm's admitter, the
    /// verdict's author or the declared runner, each refused with what it is; a confirm opens the next rung (or the
    /// arm succeeds) and sends nothing.
    // NEED G76: "not by" is checked on the proved actor's id; the runner under a second credential is the core's.
    // The one who reserved a claim is added where claims exist (G57).
    pub(super) fn review_settle(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ReviewArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
        if !arm::is_sha256_hex(&args.evidence_sha256) {
            return Err(refused(ArmRefused::VerdictShape));
        }
        let (key, _, mut row) = self.arm(cx, view, args.arm)?;
        let Some(rung) = usize::from(args.rung)
            .checked_sub(1)
            .and_then(|at| row.rungs.get(at))
        else {
            return Err(refused(ArmRefused::RungNotOpened));
        };
        let lead = match lead_of_project(cx, core)? {
            LeadRead::Read(lead) => lead,
            LeadRead::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        let me = Some(cx.actor.id);
        let not_independent = [
            (lead, "the lane's lead"),
            (Some(row.admitted_by), "the arm's admitter"),
            (rung.verdict_by, "the verdict's author"),
            (Some(row.runner), "the declared runner"),
        ];
        if let Some((_, who)) = not_independent.iter().find(|(id, _)| *id == me) {
            return Err(Refusal::new(
                words::REVIEWER_NOT_INDEPENDENT,
                format!("{who} does not review the rung: an independent reviewer does"),
            ));
        }
        // The review names the verdict it read: a verdict written since is another one.
        if args.verdict_revision != rung.verdict_revision {
            return Err(refused(ArmRefused::RungState));
        }
        let last_rung =
            u8::try_from(now.row.division.policy.rung_caps_secs.len()).unwrap_or(u8::MAX);
        let mv = arm::review_move(
            row.state == ArmState::Open,
            args.rung,
            last_rung,
            &rung.state,
            rung.holds,
            &args.verdict,
        )
        .map_err(refused)?;
        Self::moved(cx, last_rung, &mut row, args.rung, &mv);
        let review = ReviewRow {
            arm: args.arm,
            rung: args.rung,
            verdict: args.verdict.clone(),
            verdict_revision: args.verdict_revision,
            evidence_sha256: args.evidence_sha256,
            by: cx.actor.id,
            at: cx.at,
        };
        let batch = now
            .mint
            .and(self.put(
                core,
                view,
                cx,
                key.clone(),
                &kinds::ARM,
                &row,
                &arm_sources(&lane, row.family),
            )?)
            .and(self.put(
                core,
                view,
                cx,
                review_key(args.arm, args.rung, cx.actor.id),
                &kinds::REVIEW,
                &review,
                &lane_sources(&lane),
            )?);
        let answered = answer(&outcome(args.arm, &row), batch);
        // An unresolved review leaves the rung waiting, and the overdue job armed.
        Ok(if args.verdict == ReviewVerdict::Unresolved {
            answered
        } else {
            answered.disarming(jobs::REVIEW_OVERDUE, key)
        })
    }

    /// The job `lane.review.overdue`, armed for one arm by a promote (#10468): if the arm's current rung still
    /// awaits its review at the moment the promote wrote on it (`RungRow::review_due`), one notice row says so.
    /// By hand it is cut to the call's place like any verb, and writes nothing before the time has passed.
    pub(super) fn review_overdue(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let key = armed_about(input)?;
        let Some((_, row)) =
            read_row::<ArmRow>(view, cx, &key)?.filter(|_| key.table == kinds::ARM)
        else {
            // The pack's own firing for an arm that is gone ends quietly; a caller is told the arm is not there.
            return if cx.is_own_act_of(&PACK) {
                Ok(answer(&0u32, Batch::new()))
            } else {
                Err(Refusal::new(
                    words::NO_SUCH_ARM,
                    "no arm with that key on this lane",
                ))
            };
        };
        let Some(arm) = key
            .key
            .last_chunk::<33>()
            .and_then(|stored| Id::from_stored(stored))
        else {
            return Err(unreadable("the armed row's key"));
        };
        let rung = u8::try_from(row.rungs.len()).unwrap_or(u8::MAX);
        let overdue = row.rungs.last().is_some_and(|r| {
            r.state == RungState::AwaitingReview && r.review_due.is_some_and(|due| due <= cx.at)
        });
        if !overdue {
            return Ok(answer(&0u32, Batch::new()));
        }
        // One notice for each arm and rung: a second run puts the same row.
        let notice = NoticeRow {
            about: NoticeAbout::ReviewOverdue,
            arm: Some(arm),
            rung: Some(rung),
            at: row.rungs.last().and_then(|r| r.verdict_at).unwrap_or(cx.at),
        };
        let lane = lane_source(cx).ok_or_else(|| unreadable("the armed row's place"))?;
        let batch = self.put(
            core,
            view,
            cx,
            notice_key(NoticeAbout::ReviewOverdue, arm, rung),
            &kinds::NOTICE,
            &notice,
            &[lane],
        )?;
        Ok(answer(&1u32, batch).ending_in(receipts::REVIEW_OVERDUE))
    }

    /// `lane.arm.list`: the arms of the lane, of one family or open only when asked, each with its reviews, newest
    /// admitted first (the old read's order). The reviews are grouped by arm once.
    pub(super) fn arm_list(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ArmListArgs,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let mut reviews: std::collections::BTreeMap<Id, Vec<ReviewRow>> =
            std::collections::BTreeMap::new();
        for (_, _, review) in rows::<ReviewRow>(view, cx, &kinds::REVIEW, lane.id)? {
            reviews.entry(review.arm).or_default().push(review);
        }
        let mut seen: Vec<ArmSeen> = rows::<ArmRow>(view, cx, &kinds::ARM, lane.id)?
            .into_iter()
            .filter(|(_, _, row)| {
                args.family.is_none_or(|family| family == row.family)
                    && (!args.open_only || row.state == ArmState::Open)
            })
            .filter_map(|(key, _, row)| {
                let arm = key
                    .key
                    .last_chunk::<33>()
                    .and_then(|stored| Id::from_stored(stored))?;
                Some(ArmSeen {
                    arm,
                    reviews: reviews.remove(&arm).unwrap_or_default(),
                    row,
                })
            })
            .collect();
        seen.sort_by(|a, b| {
            b.row
                .admitted_at
                .cmp(&a.row.admitted_at)
                .then(b.arm.cmp(&a.arm))
        });
        Ok(answer(&seen, Batch::new()))
    }

    /// `lane.forecast.score`: the Brier score and ten calibration bins of each runner model, over the lane's
    /// resolved forecasts; shown once `lane.forecast.score_after` forecasts of a model are resolved.
    pub(super) fn forecast_score(
        &self,
        cx: &ActContext,
        view: &dyn View,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let arms = rows::<ArmRow>(view, cx, &kinds::ARM, lane.id)?;
        let forecasts = arms.iter().flat_map(|(_, _, arm)| {
            arm.rungs.iter().filter_map(move |rung| {
                let (pass_per_mille, _) = rung.forecast?;
                let invalid = matches!(rung.state, RungState::Closed(RungEnd::Invalid(_)));
                Some(ForecastSeen {
                    model: &arm.runner_model,
                    pass_per_mille,
                    resolution: resolution_of(
                        rung.scored.map(|(won, _)| won),
                        invalid,
                        arm.state == ArmState::Open,
                    ),
                })
            })
        });
        Ok(answer(
            &forecast_scores(forecasts, lane.policy.forecast_score_after),
            Batch::new(),
        ))
    }
}

/// The lead of the act's project as the project's own read of its seats gives it, or the read that waits.
enum LeadRead {
    Read(Option<Id>),
    Held(core_pack_api::HeldAct),
}

/// The part of `project.read_seats`'s answer this pack reads: `Option<Seats { lead, board, members, parents }>`.
#[derive(serde::Deserialize)]
struct SeatsRead {
    lead: Option<Id>,
    _board: Vec<Id>,
    _members: Vec<Id>,
    _parents: Vec<Id>,
}

/// The lane's lead, read through `project.read_seats` at the lane's project. A read that is refused refuses the
/// review: who leads is not guessed.
fn lead_of_project(cx: &ActContext, core: &dyn CoreCalls) -> Result<LeadRead, Refusal> {
    let core_pack_api::rows::scope::Axis::One(project) = cx.place.project else {
        return Err(Refusal::new(
            words::SEATS_UNREADABLE,
            "the act is at no project, so no project's seats are read: the review is not settled",
        ));
    };
    let frame = core_pack_api::ActInput {
        args: postcard::to_allocvec(&project).expect("an id encodes"),
        ..Default::default()
    };
    match core.call_verb(&crate::PROJECT_READ_SEATS, &frame.encode()) {
        core_pack_api::InnerCall::Done(output) => {
            let seats: Option<SeatsRead> =
                postcard::from_bytes(&output).map_err(|_| unreadable("the project's seats"))?;
            // A project whose seats are not read is not taken as one with no lead.
            let seats = seats.ok_or_else(|| {
                Refusal::new(
                    words::SEATS_UNREADABLE,
                    "the seats of the lane's project could not be read: the review is not settled",
                )
            })?;
            Ok(LeadRead::Read(seats.lead))
        }
        core_pack_api::InnerCall::Held(held) => Ok(LeadRead::Held(held)),
        core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
        core_pack_api::InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
            words::SEATS_UNREADABLE,
            "the lane's lead could not be read: the review is not settled",
        )),
    }
}

/// The part of `project.read_parent_chain`'s answer this pack reads: `ParentChain { ancestors: Vec<(distance, Place)> }`.
#[derive(serde::Deserialize)]
struct ParentChainRead {
    ancestors: Vec<(u32, Place)>,
}

/// The chain includes the family itself at distance zero. A seat requires the lane's exact
/// project place somewhere in that chain. `Some(held)`: the read waits.
pub(crate) fn family_is_a_project(
    core: &dyn CoreCalls,
    lane: Place,
    family: Id,
) -> Result<Option<core_pack_api::HeldAct>, Refusal> {
    let not_under_lane = || {
        Refusal::new(
            words::FAMILY_NOT_UNDER_LANE,
            "the family's readable parent chain must include the lane's project",
        )
    };
    let frame = core_pack_api::ActInput {
        args: postcard::to_allocvec(&family).expect("an id encodes"),
        ..Default::default()
    };
    match core.call_verb(&crate::PROJECT_READ_PARENT_CHAIN, &frame.encode()) {
        core_pack_api::InnerCall::Done(output) => {
            let chain: ParentChainRead = postcard::from_bytes(&output)
                .map_err(|_| unreadable("the family's parent chain"))?;
            if !chain.ancestors.iter().any(|(_, place)| *place == lane) {
                return Err(not_under_lane());
            }
            Ok(None)
        }
        core_pack_api::InnerCall::Held(held) => Ok(Some(held)),
        core_pack_api::InnerCall::Refused(_) | core_pack_api::InnerCall::DoneNotAtHand(_) => {
            Err(not_under_lane())
        }
    }
}

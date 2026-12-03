// PORTED FROM crates/oneiron/src/experiment_arm/mod.rs @ fc850abbb26 (with the shape and admit rules of experiment_arm/admit.rs and the forecast rules of experiment_arm/forecast.rs)
//! An experiment arm as plain values: the bounds of what an admit and a verdict carry, the rules of an admit over
//! the family's arms, the state table of a rung (open, waiting for review, closed: promoted, killed, invalid; a
//! closed rung is never rewritten), the one forecast of a rung and when it is late, and when a first allowance
//! ends. The moment is always an argument; nothing here reads a row or decides who may.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

use crate::policy::RuleRef;

/// The longest arm title, in bytes.
pub const TITLE_MAX_BYTES: usize = 200;
/// The longest contract path or runner model, in bytes.
pub const TEXT_MAX_BYTES: usize = 512;
/// The most lab ledger handles one arm carries.
pub const LEDGER_ROWS_MAX: usize = 32;
/// The longest planner card digest, in bytes.
pub const CARD_DIGEST_MAX_BYTES: usize = 128;
/// The most numbers one verdict carries.
pub const VERDICT_NUMBERS_MAX: usize = 32;
/// The longest verdict text, in bytes.
pub const VERDICT_TEXT_MAX_BYTES: usize = 2_000;
/// The most outputs a verdict cites besides its result.
pub const VERDICT_EVIDENCE_MAX: usize = 32;
/// The most a forecast says, in thousandths: the rung passes for certain.
pub const PASS_PER_MILLE_MAX: u16 = 1_000;
/// The holds the lead may give one rung.
pub const HOLDS_PER_RUNG: u8 = 1;

/// Where a rung stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RungState {
    Open,
    /// A promote verdict waits for its independent review.
    AwaitingReview,
    Closed(RungEnd),
}

/// How a rung closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RungEnd {
    Promoted,
    Killed,
    Invalid(InvalidReason),
}

/// Where an arm stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArmState {
    #[default]
    Open,
    /// Its last rung was promoted.
    Succeeded,
    Killed,
    Invalid,
    Withdrawn,
}

/// The lead's decision on a rung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Promote,
    Hold,
    Kill,
    Invalid(InvalidReason),
}

/// Why a rung is invalid: never a loss, never a receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvalidReason {
    CouldNotMeasure,
    ContractChanged,
    TimedOut,
    Withdrawn,
    Other(String),
}

/// A review's verdict on a promote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewVerdict {
    Confirmed,
    /// What the review changed the promote to: a kill (`None`) or invalid.
    Changed(Option<InvalidReason>),
    Unresolved,
}

/// A lab ledger line, by handle: its id and the SHA-256 of its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerRowRef {
    pub id: String,
    pub sha256: String,
}

/// Why an arm's write was refused. The words a receipt carries are the declaration's (the spine's); the old
/// refusal text is in each comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmRefused {
    /// The title is blank or over 200 bytes.
    Title,
    /// The contract path is blank or over 512 bytes.
    ContractPath,
    /// A contract sha256 is not 64 lower hex characters.
    ContractSha256,
    /// The runner model is blank or over 512 bytes.
    RunnerModel,
    /// Over 32 ledger handles, or one with a blank id or a bad sha256.
    LedgerRows,
    /// The planner card digest is not 1 to 128 printable ASCII bytes.
    CardDigest,
    /// The family is the lane itself.
    FamilyIsLane,
    /// An open arm of this family pins this contract under another ask (`contract_conflict`).
    ContractConflict,
    /// The family holds no seat in force (`seat_lapsed`).
    SeatLapsed,
    /// The supersedes id names no arm.
    SupersedesNotFound,
    /// The supersedes target is of another family.
    SupersedesOtherFamily,
    /// The supersedes target is still open.
    SupersedesOpen,
    /// The supersedes target already has a successor.
    SupersedesTaken,
    /// A closed arm of this family pins this contract; a re-run names the experiment's last closed arm.
    ContractUsed,
    /// A forecast's chance is over 1,000 per mille.
    PassPerMille,
    /// Rungs count from 1.
    RungZero,
    /// The arm has not opened this rung.
    RungNotOpened,
    /// The rung already holds its one forecast, of another value (`forecast_set`).
    ForecastSet,
    /// The arm is closed.
    ArmClosed,
    /// The write is for a rung that is not the arm's current one, or the rung is not in the state the write needs.
    RungState,
    /// The contract sha256 is not the arm's pin (`contract_changed`).
    ContractChanged,
    /// A claim was ever made at this rung, released and ended ones included (`forecast_late`, #10437).
    ForecastLate,
    /// The rung was held once already.
    HoldUsed,
    /// Over 32 numbers, or a text over 2,000 bytes.
    VerdictShape,
    /// A promote or a kill names no result digest.
    VerdictResult,
}

/// Whether `text` is 64 lower hex characters.
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What an admit asks, as plain values.
#[derive(Debug, Clone, Copy)]
pub struct AdmitAsk<'a> {
    pub lane: Id,
    pub family: Id,
    pub title: &'a str,
    pub contract_path: &'a str,
    pub contract_sha256: &'a str,
    pub runner_model: &'a str,
    pub ledger_rows: &'a [LedgerRowRef],
    pub card_digest: Option<&'a str>,
    pub supersedes: Option<Id>,
}

/// The checks of an admit that read nothing, in the old order.
///
/// # Errors
/// The first bound it breaks.
pub fn check_admit_shape(ask: &AdmitAsk<'_>) -> Result<(), ArmRefused> {
    if ask.title.trim().is_empty() || ask.title.len() > TITLE_MAX_BYTES {
        return Err(ArmRefused::Title);
    }
    if ask.contract_path.trim().is_empty() || ask.contract_path.len() > TEXT_MAX_BYTES {
        return Err(ArmRefused::ContractPath);
    }
    if !is_sha256_hex(ask.contract_sha256) {
        return Err(ArmRefused::ContractSha256);
    }
    if ask.runner_model.trim().is_empty() || ask.runner_model.len() > TEXT_MAX_BYTES {
        return Err(ArmRefused::RunnerModel);
    }
    if ask.ledger_rows.len() > LEDGER_ROWS_MAX
        || ask.ledger_rows.iter().any(|row| row.id.trim().is_empty() || !is_sha256_hex(&row.sha256))
    {
        return Err(ArmRefused::LedgerRows);
    }
    let bad_digest = |digest: &str| {
        digest.is_empty() || digest.len() > CARD_DIGEST_MAX_BYTES || !digest.bytes().all(|b| b.is_ascii_graphic())
    };
    if ask.card_digest.is_some_and(bad_digest) {
        return Err(ArmRefused::CardDigest);
    }
    if ask.family == ask.lane {
        return Err(ArmRefused::FamilyIsLane);
    }
    Ok(())
}

/// One arm of the asking family on the lane, as the admit reads it.
#[derive(Debug, Clone, Copy)]
pub struct FamilyArm<'a> {
    pub id: Id,
    pub lane: Id,
    pub family: Id,
    pub open: bool,
    pub contract_sha256: &'a str,
    pub supersedes: Option<Id>,
    pub cohort: Option<RuleRef>,
}

/// What an admit that passed its rules does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmitPlan {
    /// An open arm of the family pins this contract under the same ask: answer it, write nothing.
    Answer(Id),
    /// A new arm. `first_allowance`: it holds one rung-1 cap from now (a re-run gets none). `cohort`: the cohort a
    /// re-run keeps from its predecessor.
    Admit { first_allowance: bool, cohort: Option<RuleRef> },
}

/// The rules of an admit over the family's arms, in the old order: the logical key (an open arm of the family
/// pinning the contract), the seat in force, the supersedes target, then a contract a closed arm pins.
/// `family_arms` are the family's arms on the lane; `target` is the arm `ask.supersedes` names, if one exists
/// (of any family); `same_ask` says whether a stored arm was admitted by this very ask.
///
/// # Errors
/// The first rule it breaks.
pub fn admit_plan(
    ask: &AdmitAsk<'_>,
    family_arms: &[FamilyArm<'_>],
    seat_in_force: bool,
    target: Option<&FamilyArm<'_>>,
    same_ask: impl Fn(&Id) -> bool,
) -> Result<AdmitPlan, ArmRefused> {
    if let Some(open) = family_arms.iter().find(|arm| arm.open && arm.contract_sha256 == ask.contract_sha256) {
        return if same_ask(&open.id) { Ok(AdmitPlan::Answer(open.id)) } else { Err(ArmRefused::ContractConflict) };
    }
    if !seat_in_force {
        return Err(ArmRefused::SeatLapsed);
    }
    let target = match ask.supersedes {
        None => None,
        Some(id) => {
            let target = target.filter(|target| target.id == id).ok_or(ArmRefused::SupersedesNotFound)?;
            if target.lane != ask.lane || target.family != ask.family {
                return Err(ArmRefused::SupersedesOtherFamily);
            }
            if target.open {
                return Err(ArmRefused::SupersedesOpen);
            }
            if family_arms.iter().any(|arm| arm.supersedes == Some(id)) {
                return Err(ArmRefused::SupersedesTaken);
            }
            Some(target)
        }
    };
    let rerun = target.is_some_and(|target| target.contract_sha256 == ask.contract_sha256);
    if !rerun && family_arms.iter().any(|arm| arm.contract_sha256 == ask.contract_sha256) {
        return Err(ArmRefused::ContractUsed);
    }
    Ok(match target {
        // A re-run gets no hold and keeps its predecessor's cohort.
        Some(target) if rerun => AdmitPlan::Admit { first_allowance: false, cohort: target.cohort },
        _ => AdmitPlan::Admit { first_allowance: true, cohort: None },
    })
}

/// What a forecast asks.
#[derive(Debug, Clone, Copy)]
pub struct ForecastAsk<'a> {
    pub rung: u8,
    pub pass_per_mille: u16,
    pub contract_sha256: &'a str,
}

/// What the forecast reads of the arm and its rung.
#[derive(Debug, Clone)]
pub struct ForecastFacts<'a> {
    pub arm_open: bool,
    pub current_rung: u8,
    pub contract_sha256: &'a str,
    /// The asked rung's state, `None` when the arm has not opened it.
    pub rung_state: Option<&'a RungState>,
    /// The rung's stored forecast: its chance and the contract it was written against.
    pub stored: Option<(u16, &'a str)>,
    /// Whether a claim was ever made at this arm and rung, over every attempt, released and ended ones included.
    pub claimed_at_rung: bool,
}

/// Whether a forecast is written (`true`), or the same forecast already stands and is answered (`false`). The order
/// of the old door: the shape, the rung opened, the one stored forecast (the logical key), the arm open, the current
/// rung open, the contract pin, then the late rule (#10437).
///
/// # Errors
/// The first rule it breaks.
pub fn check_forecast(ask: &ForecastAsk<'_>, facts: &ForecastFacts<'_>) -> Result<bool, ArmRefused> {
    if ask.pass_per_mille > PASS_PER_MILLE_MAX {
        return Err(ArmRefused::PassPerMille);
    }
    if ask.rung == 0 {
        return Err(ArmRefused::RungZero);
    }
    if !is_sha256_hex(ask.contract_sha256) {
        return Err(ArmRefused::ContractSha256);
    }
    let state = facts.rung_state.ok_or(ArmRefused::RungNotOpened)?;
    if let Some((pass_per_mille, contract)) = facts.stored {
        let same = pass_per_mille == ask.pass_per_mille && contract == ask.contract_sha256;
        return if same { Ok(false) } else { Err(ArmRefused::ForecastSet) };
    }
    if !facts.arm_open {
        return Err(ArmRefused::ArmClosed);
    }
    if ask.rung != facts.current_rung || *state != RungState::Open {
        return Err(ArmRefused::RungState);
    }
    if ask.contract_sha256 != facts.contract_sha256 {
        return Err(ArmRefused::ContractChanged);
    }
    if facts.claimed_at_rung {
        return Err(ArmRefused::ForecastLate);
    }
    Ok(true)
}

/// The bounds of a verdict: at most 32 numbers and 2,000 bytes of text; a promote and a kill name the result digest.
///
/// # Errors
/// The first bound it breaks.
pub fn check_verdict(decision: &Decision, verdict: &crate::forms::VerdictArgs, contract_sha256: &str, claims_at_rung: &[Id]) -> Result<(), ArmRefused> {
    let digest_ok = |d: &crate::forms::OutputDigest| !d.name.is_empty() && d.name.len() <= 256 && is_sha256_hex(&d.sha256);
    if verdict.numbers.len() > VERDICT_NUMBERS_MAX
        || verdict.text.len() > VERDICT_TEXT_MAX_BYTES
        || verdict.evidence.len() > VERDICT_EVIDENCE_MAX
        || !verdict.evidence.iter().chain(&verdict.result).all(digest_ok)
    {
        return Err(ArmRefused::VerdictShape);
    }
    // The verdict is bound to the arm's fixed contract.
    if verdict.contract_sha256 != contract_sha256 {
        return Err(ArmRefused::ContractChanged);
    }
    // Promote and kill name the result's digest; every unit it cites is a claim of this arm and rung.
    if matches!(decision, Decision::Promote | Decision::Kill) && verdict.result.is_none() {
        return Err(ArmRefused::VerdictResult);
    }
    if !verdict.units.iter().all(|unit| claims_at_rung.contains(unit)) {
        return Err(ArmRefused::VerdictResult);
    }
    Ok(())
}

/// What one move of the state table writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RungMove {
    pub rung_state: RungState,
    pub holds: u8,
    pub arm_state: ArmState,
    /// The scored outcome written with the move: `Some(true)` a win, `Some(false)` a loss, `None` no outcome.
    pub scored: Option<bool>,
    /// The next rung opens.
    pub opens_next_rung: bool,
    /// Rung 1 left `Open`: the first allowance ends by this write.
    pub ends_first_allowance: bool,
}

fn closed(rung: u8, end: RungEnd, holds: u8) -> RungMove {
    let (arm_state, scored) = match &end {
        RungEnd::Promoted => (ArmState::Succeeded, Some(true)),
        RungEnd::Killed => (ArmState::Killed, Some(false)),
        RungEnd::Invalid(_) => (ArmState::Invalid, None),
    };
    RungMove { rung_state: RungState::Closed(end), holds, arm_state, scored, opens_next_rung: false, ends_first_allowance: rung == 1 }
}

/// The lead's verdict on rung `rung` (the arm's current one) in one write: kill scores at once, hold keeps it open
/// once and gives it no more room, invalid closes it unscored, promote waits for a review.
///
/// # Errors
/// The arm is closed, the rung is not open, or it was held once already.
pub fn verdict_move(arm_open: bool, rung: u8, state: &RungState, holds: u8, decision: &Decision) -> Result<RungMove, ArmRefused> {
    if !arm_open {
        return Err(ArmRefused::ArmClosed);
    }
    if *state != RungState::Open {
        return Err(ArmRefused::RungState);
    }
    Ok(match decision {
        Decision::Kill => closed(rung, RungEnd::Killed, holds),
        Decision::Invalid(reason) => closed(rung, RungEnd::Invalid(reason.clone()), holds),
        Decision::Hold if holds >= HOLDS_PER_RUNG => return Err(ArmRefused::HoldUsed),
        Decision::Hold => RungMove {
            rung_state: RungState::Open,
            holds: holds + 1,
            arm_state: ArmState::Open,
            scored: None,
            opens_next_rung: false,
            ends_first_allowance: false,
        },
        Decision::Promote => RungMove {
            rung_state: RungState::AwaitingReview,
            holds,
            arm_state: ArmState::Open,
            scored: None,
            opens_next_rung: false,
            ends_first_allowance: rung == 1,
        },
    })
}

/// An independent review of the promote waiting on rung `rung`: a confirm closes it promoted and opens the next
/// rung, or succeeds the arm on its last rung; a change closes it killed or invalid; unresolved leaves it waiting.
/// A confirm publishes nothing. Who may review is not decided here.
///
/// # Errors
/// The arm is closed, or the rung waits for no review.
pub fn review_move(arm_open: bool, rung: u8, last_rung: u8, state: &RungState, holds: u8, verdict: &ReviewVerdict) -> Result<RungMove, ArmRefused> {
    if !arm_open {
        return Err(ArmRefused::ArmClosed);
    }
    if *state != RungState::AwaitingReview {
        return Err(ArmRefused::RungState);
    }
    Ok(match verdict {
        ReviewVerdict::Confirmed => {
            let mut promoted = closed(rung, RungEnd::Promoted, holds);
            promoted.ends_first_allowance = false;
            if rung < last_rung {
                promoted.arm_state = ArmState::Open;
                promoted.opens_next_rung = true;
            }
            promoted
        }
        ReviewVerdict::Changed(None) => RungMove { ends_first_allowance: false, ..closed(rung, RungEnd::Killed, holds) },
        ReviewVerdict::Changed(Some(reason)) => {
            RungMove { ends_first_allowance: false, ..closed(rung, RungEnd::Invalid(reason.clone()), holds) }
        }
        ReviewVerdict::Unresolved => RungMove {
            rung_state: RungState::AwaitingReview,
            holds,
            arm_state: ArmState::Open,
            scored: None,
            opens_next_rung: false,
            ends_first_allowance: false,
        },
    })
}

/// Why a first allowance ended. The first two are written; the last two are read from the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldEndCause {
    /// Rung 1 left `Open`.
    RungClosed,
    /// The arm was withdrawn.
    Withdrawn,
    /// The hold's period ended.
    PeriodEnded,
    /// `lane.hold_ttl` passed with no claim ever made (`lane.lapsed`).
    Dormant,
}

/// How and when a first allowance ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldEnd {
    pub at: Moment,
    pub cause: HoldEndCause,
}

/// When and why an arm's first allowance ended, as of `now`: the written end; else the end of the hold's period;
/// else, with no claim ever made on it, the moment `hold_ttl_secs` passed after the admission. `None` while the hold
/// lives or when the arm holds none.
pub fn hold_ended_at(
    has_hold: bool,
    written: Option<HoldEnd>,
    admitted_at: Moment,
    period_end: Moment,
    hold_ttl_secs: u64,
    claimed: bool,
    now: Moment,
) -> Option<HoldEnd> {
    if !has_hold {
        return None;
    }
    if written.is_some() {
        return written;
    }
    let dormant_at = (!claimed).then(|| admitted_at.0.saturating_add(hold_ttl_secs.saturating_mul(1_000)));
    let end = match dormant_at {
        Some(at) if at < period_end.0 => HoldEnd { at: Moment(at), cause: HoldEndCause::Dormant },
        _ => HoldEnd { at: period_end, cause: HoldEndCause::PeriodEnded },
    };
    (now >= end.at).then_some(end)
}

/// The end a write gives the first allowance (rung 1 left `Open`, or the arm was withdrawn); `None`, and nothing
/// changes, when the arm holds none or a write already ended it.
pub fn hold_end_by_write(has_hold: bool, written: Option<HoldEnd>, at: Moment, cause: HoldEndCause) -> Option<HoldEnd> {
    (has_hold && written.is_none()).then_some(HoldEnd { at, cause })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::division::tests::id;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OTHER: &str = "1123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn ask(contract: &str) -> AdmitAsk<'_> {
        AdmitAsk {
            lane: id(9),
            family: id(1),
            title: "an arm",
            contract_path: "contracts/one.md",
            contract_sha256: contract,
            runner_model: "runner-1",
            ledger_rows: &[],
            card_digest: None,
            supersedes: None,
        }
    }

    fn arm(n: u8, open: bool, contract: &str) -> FamilyArm<'_> {
        FamilyArm { id: id(n), lane: id(9), family: id(1), open, contract_sha256: contract, supersedes: None, cohort: None }
    }

    #[test]
    fn an_admit_keeps_every_bound_of_its_shape() {
        assert_eq!(check_admit_shape(&ask(SHA)), Ok(()));
        let long = "x".repeat(TITLE_MAX_BYTES + 1);
        assert_eq!(check_admit_shape(&AdmitAsk { title: &long, ..ask(SHA) }), Err(ArmRefused::Title));
        assert_eq!(check_admit_shape(&AdmitAsk { contract_path: " ", ..ask(SHA) }), Err(ArmRefused::ContractPath));
        assert_eq!(check_admit_shape(&ask(&SHA.to_uppercase())), Err(ArmRefused::ContractSha256));
        let model = "m".repeat(TEXT_MAX_BYTES + 1);
        assert_eq!(check_admit_shape(&AdmitAsk { runner_model: &model, ..ask(SHA) }), Err(ArmRefused::RunnerModel));
        let rows = vec![LedgerRowRef { id: "row".into(), sha256: SHA.into() }; LEDGER_ROWS_MAX + 1];
        assert_eq!(check_admit_shape(&AdmitAsk { ledger_rows: &rows, ..ask(SHA) }), Err(ArmRefused::LedgerRows));
        assert_eq!(check_admit_shape(&AdmitAsk { card_digest: Some("a b"), ..ask(SHA) }), Err(ArmRefused::CardDigest));
        assert_eq!(check_admit_shape(&AdmitAsk { family: id(9), ..ask(SHA) }), Err(ArmRefused::FamilyIsLane));
    }

    #[test]
    fn an_open_arm_with_the_contract_is_answered_or_conflicts() {
        let arms = [arm(1, true, SHA)];
        assert_eq!(admit_plan(&ask(SHA), &arms, true, None, |_| true), Ok(AdmitPlan::Answer(id(1))));
        assert_eq!(admit_plan(&ask(SHA), &arms, true, None, |_| false), Err(ArmRefused::ContractConflict));
        assert_eq!(admit_plan(&ask(OTHER), &arms, false, None, |_| false), Err(ArmRefused::SeatLapsed));
    }

    #[test]
    fn a_rerun_names_the_last_closed_arm_and_gets_no_hold() {
        let rule = RuleRef::current(crate::policy::ShareRule::Even);
        let closed = FamilyArm { cohort: Some(rule), ..arm(2, false, SHA) };
        let rerun = AdmitAsk { supersedes: Some(id(2)), ..ask(SHA) };
        let plan = admit_plan(&rerun, &[closed], true, Some(&closed), |_| false);
        assert_eq!(plan, Ok(AdmitPlan::Admit { first_allowance: false, cohort: Some(rule) }));
        assert_eq!(admit_plan(&ask(SHA), &[closed], true, None, |_| false), Err(ArmRefused::ContractUsed));
        let correction = AdmitAsk { supersedes: Some(id(2)), ..ask(OTHER) };
        let plan = admit_plan(&correction, &[closed], true, Some(&closed), |_| false);
        assert_eq!(plan, Ok(AdmitPlan::Admit { first_allowance: true, cohort: None }));
        let taken = [closed, FamilyArm { supersedes: Some(id(2)), ..arm(3, false, OTHER) }];
        assert_eq!(admit_plan(&correction, &taken, true, Some(&closed), |_| false), Err(ArmRefused::SupersedesTaken));
        let open = arm(2, true, OTHER);
        assert_eq!(admit_plan(&rerun, &[open], true, Some(&open), |_| false), Err(ArmRefused::SupersedesOpen));
        let foreign = FamilyArm { family: id(7), ..closed };
        assert_eq!(admit_plan(&rerun, &[], true, Some(&foreign), |_| false), Err(ArmRefused::SupersedesOtherFamily));
        assert_eq!(admit_plan(&rerun, &[], true, None, |_| false), Err(ArmRefused::SupersedesNotFound));
    }

    #[test]
    fn a_forecast_after_any_claim_at_the_rung_is_late() {
        let open = RungState::Open;
        let facts = ForecastFacts {
            arm_open: true,
            current_rung: 1,
            contract_sha256: SHA,
            rung_state: Some(&open),
            stored: None,
            claimed_at_rung: false,
        };
        let forecast = ForecastAsk { rung: 1, pass_per_mille: 700, contract_sha256: SHA };
        assert_eq!(check_forecast(&forecast, &facts), Ok(true));
        let late = ForecastFacts { claimed_at_rung: true, ..facts.clone() };
        assert_eq!(check_forecast(&forecast, &late), Err(ArmRefused::ForecastLate));
        let same = ForecastFacts { stored: Some((700, SHA)), claimed_at_rung: true, ..facts.clone() };
        assert_eq!(check_forecast(&forecast, &same), Ok(false), "the one stored forecast is answered, late or not");
        let other = ForecastFacts { stored: Some((600, SHA)), ..facts.clone() };
        assert_eq!(check_forecast(&forecast, &other), Err(ArmRefused::ForecastSet));
        let too_sure = ForecastAsk { pass_per_mille: 1_001, ..forecast };
        assert_eq!(check_forecast(&too_sure, &facts), Err(ArmRefused::PassPerMille));
        let changed = ForecastAsk { contract_sha256: OTHER, ..forecast };
        assert_eq!(check_forecast(&changed, &facts), Err(ArmRefused::ContractChanged));
        let waiting = RungState::AwaitingReview;
        let not_open = ForecastFacts { rung_state: Some(&waiting), ..facts.clone() };
        assert_eq!(check_forecast(&forecast, &not_open), Err(ArmRefused::RungState));
        let unopened = ForecastFacts { rung_state: None, ..facts };
        assert_eq!(check_forecast(&forecast, &unopened), Err(ArmRefused::RungNotOpened));
    }

    #[test]
    fn the_rung_state_table_moves_as_the_design_says() {
        let open = RungState::Open;
        let kill = verdict_move(true, 1, &open, 0, &Decision::Kill).unwrap();
        assert_eq!((kill.arm_state, kill.scored, kill.ends_first_allowance), (ArmState::Killed, Some(false), true));
        let held = verdict_move(true, 2, &open, 0, &Decision::Hold).unwrap();
        assert_eq!((held.rung_state.clone(), held.holds), (RungState::Open, 1));
        assert_eq!(verdict_move(true, 2, &open, 1, &Decision::Hold), Err(ArmRefused::HoldUsed));
        let invalid = verdict_move(true, 2, &open, 0, &Decision::Invalid(InvalidReason::TimedOut)).unwrap();
        assert_eq!((invalid.arm_state, invalid.scored), (ArmState::Invalid, None));
        let promote = verdict_move(true, 1, &open, 0, &Decision::Promote).unwrap();
        assert_eq!((promote.rung_state.clone(), promote.scored), (RungState::AwaitingReview, None));
        let waiting = RungState::AwaitingReview;
        let next = review_move(true, 1, 3, &waiting, 0, &ReviewVerdict::Confirmed).unwrap();
        assert_eq!((next.arm_state, next.scored, next.opens_next_rung), (ArmState::Open, Some(true), true));
        let last = review_move(true, 3, 3, &waiting, 0, &ReviewVerdict::Confirmed).unwrap();
        assert_eq!((last.arm_state, last.opens_next_rung), (ArmState::Succeeded, false));
        let changed = review_move(true, 2, 3, &waiting, 0, &ReviewVerdict::Changed(None)).unwrap();
        assert_eq!((changed.arm_state, changed.scored), (ArmState::Killed, Some(false)));
        let unresolved = review_move(true, 2, 3, &waiting, 0, &ReviewVerdict::Unresolved).unwrap();
        assert_eq!(unresolved.rung_state, RungState::AwaitingReview);
        let done = RungState::Closed(RungEnd::Killed);
        assert_eq!(verdict_move(true, 1, &done, 0, &Decision::Kill), Err(ArmRefused::RungState), "a closed rung is not rewritten");
        assert_eq!(review_move(false, 1, 3, &waiting, 0, &ReviewVerdict::Confirmed), Err(ArmRefused::ArmClosed));
        let contract = "ab".repeat(32);
        let result = crate::forms::OutputDigest { name: "result".into(), sha256: "cd".repeat(32), bytes: 10, rows: None };
        let verdict = crate::forms::VerdictArgs { arm: Id::of(crate::purposes::ARM, &[b"a"]), rung: 1, contract_sha256: contract.clone(), units: Vec::new(), result: Some(result), numbers: Vec::new(), text: String::new(), evidence: Vec::new() };
        assert_eq!(check_verdict(&Decision::Promote, &verdict, &contract, &[]), Ok(()));
        let no_result = crate::forms::VerdictArgs { result: None, ..verdict.clone() };
        assert_eq!(check_verdict(&Decision::Promote, &no_result, &contract, &[]), Err(ArmRefused::VerdictResult), "a promote names its result");
        assert_eq!(check_verdict(&Decision::Hold, &no_result, &contract, &[]), Ok(()));
        assert_eq!(check_verdict(&Decision::Kill, &verdict, &"ef".repeat(32), &[]), Err(ArmRefused::ContractChanged), "bound to the arm's contract");
        let unit = Id::of(crate::purposes::ARM, &[b"a claim of another arm"]);
        let foreign = crate::forms::VerdictArgs { units: vec![unit], ..verdict.clone() };
        assert_eq!(check_verdict(&Decision::Promote, &foreign, &contract, &[]), Err(ArmRefused::VerdictResult), "a unit that is no claim of the rung");
        assert_eq!(check_verdict(&Decision::Promote, &foreign, &contract, &[unit]), Ok(()));
        let many = crate::forms::VerdictArgs { numbers: vec![(String::new(), 0); VERDICT_NUMBERS_MAX + 1], ..verdict };
        assert_eq!(check_verdict(&Decision::Hold, &many, &contract, &[]), Err(ArmRefused::VerdictShape));
    }

    #[test]
    fn a_first_allowance_ends_by_write_at_the_period_end_or_when_dormant() {
        let (admitted, period_end) = (Moment(0), Moment(10_000_000));
        let dormant = hold_ended_at(true, None, admitted, period_end, 3_600, false, Moment(3_600_000)).unwrap();
        assert_eq!(dormant.cause, HoldEndCause::Dormant);
        assert_eq!(hold_ended_at(true, None, admitted, period_end, 3_600, true, Moment(3_600_000)), None);
        let ended = hold_ended_at(true, None, admitted, period_end, 3_600, true, period_end).unwrap();
        assert_eq!(ended.cause, HoldEndCause::PeriodEnded);
        assert_eq!(hold_ended_at(false, None, admitted, period_end, 1, false, period_end), None);
        let written = hold_end_by_write(true, None, Moment(5), HoldEndCause::Withdrawn);
        assert_eq!(hold_ended_at(true, written, admitted, period_end, 1, false, Moment(0)), written);
        assert_eq!(hold_end_by_write(true, written, Moment(6), HoldEndCause::RungClosed), None, "ended once");
    }
}

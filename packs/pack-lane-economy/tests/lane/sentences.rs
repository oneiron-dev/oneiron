//! The sentences of the pack's gate (the brief, section 6) that the core as it stands lets a door prove, each named
//! as the sentence or the part of it that it proves, and the four every pack owes.

use core_gate::core_body::part_a::setting::SlotValue;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_lane_economy::arm::{ArmState, InvalidReason, ReviewVerdict, RungEnd, RungState};
use pack_lane_economy::forms::{InvalidArgs, OutputDigest, PeriodRow, ProposeArgs, Proposed, AdmitArgs, ArmListArgs, ArmOutcome, ArmSeen, ForecastArgs, LaneSeen, Nothing, PeriodSeen, ReviewArgs, SeatArgs, SeatOutcome, VerdictArgs};
use pack_lane_economy::policy::{RuleRef, ShareRule, Track};
use pack_lane_economy::forecast_score::ForecastScoreRow;
use pack_lane_economy::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};

const SET: Name = Name::new("setting.set");
const DAY_MS: u64 = 86_400_000;
const CONTRACT: &str = "3f2a9c0d5e7b1a4c6d8e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e";
const EVIDENCE: &str = "aa2a9c0d5e7b1a4c6d8e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4daa";
/// Words found nowhere else: the arm's title, looked for in every stored row by the erase's test.
const TITLE: &str = "does a wider kelp lattice hold the quillfish";

fn world() -> Id {
    Id::of(Purpose::new("lane.test_world"), &[b"home"])
}

thread_local! {
    /// The families this test started as projects, by number (each test runs on a thread of its own).
    static FAMILIES: std::cell::RefCell<std::collections::BTreeMap<u8, Id>> = Default::default();
    /// The place of each family's project, by number: where the Owner's erase of that project is judged.
    static FAMILY_PLACES: std::cell::RefCell<std::collections::BTreeMap<u8, Place>> = Default::default();
}

/// Family `n`: the project started for it in this test, or a bare id that names no project (a family the test
/// only sees refused).
fn family(n: u8) -> Id {
    FAMILIES.with(|families| families.borrow().get(&n).copied()).unwrap_or_else(|| Id::of(Purpose::new("lane.test_family"), &[&[n]]))
}

/// The Owner starts family `n` as a project of its own: what the lane writes about the family names that project.
fn start_family(vault: &mut Vault, parent: Place, n: u8) -> Id {
    let place = vault.start_child_project(&format!("family {n}"), parent, world());
    let Axis::One(project) = place.project else { panic!("a family is a project") };
    FAMILIES.with(|families| families.borrow_mut().insert(n, project));
    FAMILY_PLACES.with(|places| places.borrow_mut().insert(n, place));
    project
}

/// The Owner sets a key at the lane's project with the core's own verb.
fn set_at(vault: &mut Vault, lane: Place, key: Name, value: Value) {
    let Axis::One(project) = lane.project else { panic!("a lane is a project") };
    // A project's slot is set in an act at that project.
    let answer = vault.owner_answer(SET, &SlotValue { key, place: SettingPlace::Project(project), value }, lane);
    vault.done_or_confirmed(answer, &SET);
}

fn ints(values: &[i64]) -> Value {
    Value::List(values.iter().map(|n| Value::Int(*n)).collect())
}

/// The Owner makes a project a lane: 100,000 seconds a day, two rungs, a floor of two first rungs, a quarter pinned.
fn make_it_a_lane(vault: &mut Vault, lane: Place) {
    for (key, value) in [
        (keys::PERIOD, Value::Int(86_400)),
        (keys::ALLOWANCE, Value::Int(100_000)),
        (keys::RUNGS, ints(&[1_000, 4_000])),
        (keys::PINNED, Value::Int(250)),
        (keys::FLOOR_ARMS, Value::Int(2)),
        (keys::SEAT_CAP, Value::Int(2)),
        (keys::RESERVE, Value::Int(1)),
    ] {
        set_at(vault, lane, key, value);
    }
}

/// A rooted vault with the pack installed by the core's verb and a tick, and one lane the Owner set up.
fn a_lane() -> (Vault, Place) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let lane = vault.start_project("the lane", world());
    make_it_a_lane(&mut vault, lane);
    for n in [1, 2] {
        start_family(&mut vault, lane, n);
    }
    (vault, lane)
}

/// A person the Owner lets in and gives the role of a member with these powers at the lane.
fn with_powers(vault: &mut Vault, label: &str, powers: &[Name], at: Place) -> LetIn {
    let person = vault.let_in(label, None);
    vault.give(Holder::person(person.person), Some(roles::MEMBER), powers, Reach::At(at));
    person
}

fn admit_args(runner: Option<Id>) -> AdmitArgs {
    AdmitArgs {
        family: family(1),
        title: TITLE.into(),
        contract_path: "contracts/kelp-lattice.md".into(),
        contract_sha256: CONTRACT.into(),
        runner_model: "runner-model-a".into(),
        ledger_rows: Vec::new(),
        card_digest: None,
        supersedes: None,
        runner,
    }
}

/// A verdict on the arm's contract that names its result's digest and rests on no claim (none is written until G57).
fn verdict(arm: Id, rung: u8) -> VerdictArgs {
    let result = OutputDigest { name: "result.json".into(), sha256: EVIDENCE.into(), bytes: 2_048, rows: Some(12) };
    VerdictArgs { arm, rung, contract_sha256: CONTRACT.into(), units: Vec::new(), result: Some(result), numbers: vec![("pass_rate_per_mille".into(), 812)], text: "the rung met its bar".into(), evidence: Vec::new() }
}

fn stored(vault: &mut Vault, table: &Name) -> Vec<RowKey> {
    let keys = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// The Owner seats family 1 and admits one arm whose declared runner is `runner`.
fn an_arm(vault: &mut Vault, lane: Place, runner: Option<Id>) -> Id {
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let admitted: ArmOutcome = vault.owner(verbs::ADMIT, &admit_args(runner), lane);
    assert_eq!((admitted.rung, admitted.rung_state, admitted.arm_state), (1, RungState::Open, ArmState::Open));
    admitted.arm
}

/// Sentence 6, as far as a body can check it (the whole sentence waits for need G76): the lead promotes a rung; the
/// arm's admitter and the verdict's author (here the Owner) and the declared runner cannot confirm it; a reviewer
/// who is none of them can; the confirm opens the next rung. Beside it, the forecast's own rules through the door:
/// written once, by the arm's own runner, before the verdict.
#[test]
fn the_arms_admitter_the_verdicts_author_and_the_declared_runner_cannot_confirm_a_promote_and_a_reviewer_who_is_none_of_them_can_and_the_confirm_opens_the_next_rung() {
    let (mut vault, lane) = a_lane();
    let runner = with_powers(&mut vault, "runner", &[verbs::FORECAST, verbs::REVIEW_SETTLE], lane);
    let reviewer = with_powers(&mut vault, "reviewer", &[verbs::REVIEW_SETTLE], lane);
    // Three proved actors apart: who admits, who writes the verdict, who runs; each also holds the review power.
    let admitter = with_powers(&mut vault, "admitter", &[verbs::ADMIT, verbs::REVIEW_SETTLE], lane);
    let judge = with_powers(&mut vault, "judge", &[verbs::PROMOTE, verbs::REVIEW_SETTLE], lane);
    set_at(&mut vault, lane, keys::FORECAST_SCORE_AFTER, Value::Int(1));
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let (bytes, _) = done(vault.call_as(&admitter.key, verbs::ADMIT, &admit_args(Some(Holder::person(runner.person).id)), lane), &verbs::ADMIT);
    let ArmOutcome { arm, .. } = proofs_host::decode(&bytes);

    // The forecast: declared by the arm's own runner, read from proof, once; the same again answers; another is
    // refused; one who holds no power, and the Owner who is not the runner, are refused.
    let forecast = ForecastArgs { arm, rung: 1, pass_per_mille: 700, contract_sha256: CONTRACT.into() };
    assert_eq!(refused(vault.call_as(&reviewer.key, verbs::FORECAST, &forecast, lane)).word, Name::new("grant.missing_power"));
    assert_eq!(refused(vault.owner_answer(verbs::FORECAST, &forecast, lane)).word, words::FORECAST_REFUSED, "the Owner is not the runner");
    done(vault.call_as(&runner.key, verbs::FORECAST, &forecast, lane), &verbs::FORECAST);
    done(vault.call_as(&runner.key, verbs::FORECAST, &forecast, lane), &verbs::FORECAST);
    let other = ForecastArgs { pass_per_mille: 100, ..forecast.clone() };
    assert_eq!(refused(vault.call_as(&runner.key, verbs::FORECAST, &other, lane)).word, words::FORECAST_REFUSED, "one forecast for a rung");
    let written: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    assert_eq!(written[0].row.rungs[0].forecast.map(|(chance, _)| chance), Some(700));
    let runner_id = Holder::person(runner.person).id;
    assert_eq!((written[0].row.runner, written[0].row.rungs[0].forecast_written_by), (runner_id, Some(runner_id)), "the author is the arm's proved runner");

    // The lead's verdict in one write: promote waits for its review.
    let (bytes, _) = done(vault.call_as(&judge.key, verbs::PROMOTE, &verdict(arm, 1), lane), &verbs::PROMOTE);
    let promoted: ArmOutcome = proofs_host::decode(&bytes);
    assert_eq!((promoted.rung, promoted.rung_state.clone()), (1, RungState::AwaitingReview));
    let confirm = ReviewArgs { arm, rung: 1, verdict: ReviewVerdict::Confirmed, verdict_revision: 1, evidence_sha256: EVIDENCE.into() };
    // Each of the three is refused, with what it is.
    for (who, what) in [(&admitter, "the arm's admitter"), (&judge, "the verdict's author"), (&runner, "the declared runner")] {
        let not = refused(vault.call_as(&who.key, verbs::REVIEW_SETTLE, &confirm, lane));
        assert_eq!(not.word, words::REVIEWER_NOT_INDEPENDENT);
        assert!(not.why.starts_with(what), "the refusal says why: {}", not.why);
    }
    // A review of another verdict than the one that stands is refused.
    let stale = ReviewArgs { verdict_revision: 0, ..confirm.clone() };
    assert_eq!(refused(vault.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &stale, lane)).word, words::RUNG_STATE);
    let (bytes, _) = done(vault.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &confirm, lane), &verbs::REVIEW_SETTLE);
    let confirmed: ArmOutcome = proofs_host::decode(&bytes);
    assert_eq!((confirmed.rung, confirmed.rung_state, confirmed.arm_state), (2, RungState::Open, ArmState::Open), "the confirm opens the next rung");
    let arms: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    assert_eq!(arms[0].row.rungs[0].state, RungState::Closed(RungEnd::Promoted));
    assert_eq!(arms[0].row.rungs[0].scored.map(|(won, _)| won), Some(true), "the scored outcome lands with the confirm");
    assert_eq!(arms[0].reviews.len(), 1);
    // #10437: the runner model's score over its one resolved forecast: (0.7 - 1)^2, in millionths.
    let scores: Vec<ForecastScoreRow> = vault.owner(verbs::FORECAST_SCORE, &Nothing {}, lane);
    assert_eq!((scores[0].model.as_str(), scores[0].resolved), ("runner-model-a", 1));
    assert_eq!(scores[0].score.as_ref().map(|score| score.brier_per_million), Some(90_000));
    // #10457: the next period's division reads the family's confirmed promote of this window.
    let next: PeriodSeen = vault.owner(verbs::PREVIEW, &Nothing {}, lane);
    assert!(next.row.division.inputs.iter().any(|input| input.family == family(1) && input.tally.wins == 1), "{:?}", next.row.division.inputs);
    // A confirm publishes nothing: the pack declares no port and no request that leaves the vault.
    let d = declaration();
    let share_used = &pack_lane_economy::ports::SHARE_USED;
    let offered = d.ports_offered.iter().map(|port| {
        let reaches: Vec<_> = port.operations.iter().map(|one| one.reach).collect();
        (&port.name, reaches)
    });
    assert!(
        offered.eq([(share_used, vec![core_pack_api::Reach::Inside])])
            && d.ports_filled.iter().eq([share_used])
            && d.requests == Default::default()
    );
    // A closed rung is not rewritten.
    assert_eq!(refused(vault.owner_answer(verbs::KILL, &verdict(arm, 1), lane)).word, words::RUNG_STATE);
}

/// Sentence 8, its first half: a member with no role on the lane reads no period and no arm of it: in the lane
/// without the power, and with the power in another place.
#[test]
fn a_member_with_no_role_on_the_lane_reads_no_period_and_no_arm_of_it() {
    let (mut vault, lane) = a_lane();
    let arm = an_arm(&mut vault, lane, None);
    let seen: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    assert_eq!(seen[0].arm, arm, "the arm is there for a reader who may read it");
    // A member of the lane's project with no power of the pack (it has no role preset).
    let member = vault.let_in("member", Some(lane));
    let no_power = Name::new("grant.missing_power");
    assert_eq!(refused(vault.call_as(&member.key, verbs::GET, &Nothing {}, lane)).word, no_power);
    assert_eq!(refused(vault.call_as(&member.key, verbs::ARM_LIST, &ArmListArgs::default(), lane)).word, no_power);
    assert_eq!(refused(vault.call_as(&member.key, verbs::PREVIEW, &Nothing {}, lane)).word, no_power);
    // A person with the reading powers in ANOTHER project: refused at the lane, and no lane's row where they stand.
    let elsewhere = vault.start_project("another project", world());
    let reader = with_powers(&mut vault, "reader", &[verbs::GET, verbs::ARM_LIST, verbs::PREVIEW], elsewhere);
    let out_of_reach = refused(vault.call_as(&reader.key, verbs::ARM_LIST, &ArmListArgs::default(), lane));
    assert!(out_of_reach.word.as_str().starts_with("grant."), "the Gate refuses a Grant that does not reach the lane: {out_of_reach:?}");
    assert_eq!(refused(vault.call_as(&reader.key, verbs::ARM_LIST, &ArmListArgs::default(), elsewhere)).word, words::NO_LANE, "no lane where no allowance is set");
    // The Owner himself, at the vault's level, reads no lane: a lane's verbs are called at its project.
    assert_eq!(refused(vault.owner_answer(verbs::ARM_LIST, &ArmListArgs::default(), Place::whole_world(world()))).word, words::NO_LANE);
    // Even with a lane of their own there, they read none of the first lane's arms.
    make_it_a_lane(&mut vault, elsewhere);
    let (bytes, _) = done(vault.call_as(&reader.key, verbs::ARM_LIST, &ArmListArgs::default(), elsewhere), &verbs::ARM_LIST);
    assert!(proofs_host::decode::<Vec<ArmSeen>>(&bytes).is_empty(), "another lane's arms are not shown");
}

/// Sentence 8, its second half, for the lane's project: the Owner's erase of the lane's project, with the pack's
/// body switched off, takes every row the lane wrote (its period, seat, proposal, arm, review and notice): a scan of
/// every stored row finds none and no word of the arm. The family's own erase is NOT PASSED (need LANE-N2, narrowed).
#[test]
fn an_erase_of_the_lanes_project_takes_every_row_of_the_lane_with_the_packs_body_switched_off() {
    let (mut vault, lane) = a_lane();
    let reviewer = with_powers(&mut vault, "reviewer", &[verbs::REVIEW_SETTLE], lane);
    let arm = an_arm(&mut vault, lane, None);
    let _: Proposed = vault.owner(verbs::PROPOSE, &ProposeArgs { ceilings: Vec::new() }, lane);
    let _: ArmOutcome = vault.owner(verbs::PROMOTE, &verdict(arm, 1), lane);
    vault.tick_after(8 * DAY_MS);
    vault.ticks(2);
    let unresolved = ReviewArgs { arm, rung: 1, verdict: ReviewVerdict::Unresolved, verdict_revision: 1, evidence_sha256: EVIDENCE.into() };
    done(vault.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &unresolved, lane), &verbs::REVIEW_SETTLE);
    let lane_tables = [kinds::PERIOD, kinds::SEAT, kinds::PROPOSAL, kinds::ARM, kinds::REVIEW, kinds::NOTICE];
    for table in &lane_tables {
        assert!(!stored(&mut vault, table).is_empty(), "a row of {table} stands before the erase");
    }

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_lane_economy::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    let Axis::One(project) = lane.project else { panic!("a lane is a project") };
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, project), lane);
    let left: Vec<String> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("lane.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    assert!(left.is_empty(), "no row of the lane stays after the erase of its project: {left:?}");
    let holding = vault.tables_holding(TITLE.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the arm's title: {holding:?}");
}

/// #10524 through the door: one standing proposal for a lane and period, a later one replaces it, and the mint of
/// that period divides the market pool by it under the rule `proposed`.
#[test]
fn the_planners_proposal_for_the_next_period_is_checked_at_its_mint_and_a_later_one_replaces_it() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::RULE, Value::List(vec![Value::Name(Name::new("proposed"))]));
    let planner = with_powers(&mut vault, "planner", &[verbs::PROPOSE], lane);
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(2), track: Track::Demand }, lane);
    let first = ProposeArgs { ceilings: vec![(family(1), 10_000), (family(2), 5_000)] };
    let (bytes, _) = done(vault.call_as(&planner.key, verbs::PROPOSE, &first, lane), &verbs::PROPOSE);
    let Proposed { period } = proofs_host::decode(&bytes);
    let later = ProposeArgs { ceilings: vec![(family(1), 7_000), (family(2), 3_000)] };
    done(vault.call_as(&planner.key, verbs::PROPOSE, &later, lane), &verbs::PROPOSE);
    assert_eq!(stored(&mut vault, &kinds::PROPOSAL).len(), 1, "one standing proposal for the lane and period");
    // The next period is made at the first write inside it.
    vault.tick_after(DAY_MS);
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let minted = seen.period.expect("the next period");
    assert_eq!(minted.index, period);
    let table = &minted.row.division.tables[0];
    assert_eq!((table.rule, table.proposal_refused), (RuleRef::current(ShareRule::Proposed), None));
    let ceiling = |n: u8| table.ceilings.iter().find(|(f, _)| *f == family(n)).map(|(_, secs)| *secs);
    assert_eq!((ceiling(1), ceiling(2)), (Some(7_000), Some(3_000)), "the later proposal's ceilings");
    assert!(minted.row.division.balances());
    assert_eq!(stored(&mut vault, &kinds::PERIOD).len(), 2);
}

/// #10446 through the door: the lead's verdict on a rung is one write. A hold keeps the rung open once; a kill
/// scores at once and closes the arm; an invalid closes it unscored; a closed arm takes no verdict.
#[test]
fn the_leads_verdict_is_one_write_a_hold_keeps_the_rung_open_once_a_kill_scores_at_once_and_an_invalid_closes_it_unscored() {
    let (mut vault, lane) = a_lane();
    let first = an_arm(&mut vault, lane, None);
    let held: ArmOutcome = vault.owner(verbs::HOLD, &verdict(first, 1), lane);
    assert_eq!((held.rung_state, held.arm_state), (RungState::Open, ArmState::Open));
    assert_eq!(refused(vault.owner_answer(verbs::HOLD, &verdict(first, 1), lane)).word, words::RUNG_STATE, "one hold for a rung");
    let killed: ArmOutcome = vault.owner(verbs::KILL, &verdict(first, 1), lane);
    assert_eq!((killed.rung_state, killed.arm_state), (RungState::Closed(RungEnd::Killed), ArmState::Killed));
    assert_eq!(refused(vault.owner_answer(verbs::PROMOTE, &verdict(first, 1), lane)).word, words::RUNG_STATE);
    // The same contract again for the family is refused while no arm supersedes the closed one; a second contract is admitted.
    assert_eq!(refused(vault.owner_answer(verbs::ADMIT, &admit_args(None), lane)).word, words::ADMIT_REFUSED);
    // A second arm on the contract needs `supersedes`, and a re-run gets no new first allowance.
    let rerun: ArmOutcome = vault.owner(verbs::ADMIT, &AdmitArgs { supersedes: Some(first), ..admit_args(None) }, lane);
    let second_contract = AdmitArgs { contract_sha256: EVIDENCE.into(), ..admit_args(None) };
    let second: ArmOutcome = vault.owner(verbs::ADMIT, &second_contract, lane);
    // A verdict is bound to the arm's own contract: one read against another contract is refused; a promote or a kill
    // that names no result is refused; a unit that is no claim of the rung is refused.
    let invalid_on = |verdict: VerdictArgs| InvalidArgs { verdict, reason: InvalidReason::CouldNotMeasure };
    assert_eq!(refused(vault.owner_answer(verbs::INVALID, &invalid_on(verdict(second.arm, 1)), lane)).word, words::RUNG_STATE);
    let on_second = VerdictArgs { contract_sha256: EVIDENCE.into(), ..verdict(second.arm, 1) };
    assert_eq!(refused(vault.owner_answer(verbs::KILL, &VerdictArgs { result: None, ..on_second.clone() }, lane)).word, words::ARM_SHAPE);
    assert_eq!(refused(vault.owner_answer(verbs::KILL, &VerdictArgs { units: vec![family(9)], ..on_second.clone() }, lane)).word, words::ARM_SHAPE);
    let invalid: ArmOutcome = vault.owner(verbs::INVALID, &invalid_on(on_second.clone()), lane);
    let listed: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    assert_eq!(listed.iter().map(|seen| seen.arm).collect::<Vec<_>>(), [second.arm, rerun.arm, first], "the newest admitted arm first");
    let kept = &listed[0];
    assert_eq!(kept.row.rungs[0].verdict.as_ref(), Some(&on_second), "the verdict's result, numbers, text and evidence are kept");
    assert_eq!((invalid.rung_state, invalid.arm_state), (RungState::Closed(RungEnd::Invalid(InvalidReason::CouldNotMeasure)), ArmState::Invalid));
    let arms: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    let scored = |arm: Id| arms.iter().find(|seen| seen.arm == arm).expect("the arm").row.rungs[0].scored.map(|(won, _)| won);
    assert_eq!((scored(first), scored(second.arm)), (Some(false), None), "a kill scores a loss at once; an invalid rung is unscored");
    let open: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs { family: None, open_only: true }, lane);
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].arm, open[0].row.supersedes, open[0].row.first_allowance.clone()), (rerun.arm, Some(first), None));
}

#[test]
fn lane_seat_put_rejects_sibling_or_unrelated_project_ancestors() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::SEAT_CAP, Value::Int(3));
    let sibling = vault.start_project("another lane", world());
    let unrelated = vault.start_child_project("other family", sibling, world());
    let child = FAMILY_PLACES.with(|places| places.borrow()[&1]);
    let grandchild = vault.start_child_project("subfamily", child, world());
    let seat = |place: Place| {
        let Axis::One(family) = place.project else {
            panic!("expected a project")
        };
        SeatArgs {
            family,
            track: Track::Demand,
        }
    };
    for outside in [sibling, unrelated] {
        let answer = vault.owner_answer(verbs::SEAT, &seat(outside), lane);
        assert_eq!(refused(answer).word, words::FAMILY_NOT_UNDER_LANE);
    }
    for inside in [lane, child, grandchild] {
        let _: SeatOutcome = vault.owner(verbs::SEAT, &seat(inside), lane);
    }
}

#[test]
fn lane_arm_admit_assigns_deterministic_cohort_in_two_rule_period() {
    use pack_lane_economy::cohort::{BLOCK_ARMS, cohort_rule};

    let (mut vault, lane) = a_lane();
    set_at(
        &mut vault,
        lane,
        keys::RULE,
        Value::List(vec![
            Value::Name(Name::new("payoff")),
            Value::Name(Name::new("even")),
        ]),
    );
    set_at(&mut vault, lane, keys::PINNED_SEAT_CAP, Value::Int(1));
    set_at(
        &mut vault,
        lane,
        keys::FLOOR_ARMS,
        Value::Int(i64::from(BLOCK_ARMS)),
    );
    let seats = [(family(1), Track::Demand), (family(2), Track::Interest)];
    for (family, track) in seats {
        let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family, track }, lane);
    }

    // Interleave the two tracks. Each must fill its own block in admission order.
    let mut admitted = Vec::new();
    for position in 0..BLOCK_ARMS {
        for (family, track) in seats {
            let args = AdmitArgs {
                family,
                contract_sha256: format!("{position:064x}"),
                ..admit_args(None)
            };
            let outcome: ArmOutcome = vault.owner(verbs::ADMIT, &args, lane);
            admitted.push((outcome.arm, track, position));
        }
    }
    let arms: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    vault.tick_after(DAY_MS);
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let period = seen.period.expect("the minted period").row;
    let seed = period.cohort_seed.expect("the ended period reveals its seed");
    for (id, track, position) in admitted {
        let arm = arms.iter().find(|a| a.arm == id).expect("the admitted arm");
        let expected = cohort_rule(&period.division.policy.rules, Some(&seed), track, position)
            .expect("each position in the block has a rule");
        assert_eq!(arm.row.cohort, Some(expected), "{track:?} at {position}");
    }
}

#[test]
fn lane_arm_admit_keeps_track_positions_after_family_changes_track_in_same_period() {
    use Track::{Demand, Interest};
    use pack_lane_economy::cohort::{BLOCK_ARMS, cohort_rule};
    use pack_lane_economy::forms::FamilyRef;

    let (mut vault, lane) = a_lane();
    set_at(
        &mut vault,
        lane,
        keys::RULE,
        Value::List(vec![
            Value::Name(Name::new("payoff")),
            Value::Name(Name::new("even")),
        ]),
    );
    set_at(&mut vault, lane, keys::PINNED_SEAT_CAP, Value::Int(1));
    let (a, b) = (family(1), family(2));
    for family in [a, b] {
        let seat = SeatArgs {
            family,
            track: Demand,
        };
        let _: SeatOutcome = vault.owner(verbs::SEAT, &seat, lane);
    }
    // Start with both seats funded at the mint. All admissions and the move are in this period.
    vault.tick_after(DAY_MS);
    let mut admitted = Vec::new();
    let mut admit = |vault: &mut Vault, family, track, position| {
        let args = AdmitArgs {
            family,
            contract_sha256: format!("{:064x}", admitted.len()),
            ..admit_args(None)
        };
        let outcome: ArmOutcome = vault.owner(verbs::ADMIT, &args, lane);
        admitted.push((outcome.arm, track, position));
    };
    for position in 0..3 {
        admit(&mut vault, a, Demand, position);
    }
    admit(&mut vault, b, Demand, 3);
    let _: SeatOutcome = vault.owner(verbs::UNSEAT, &FamilyRef { family: a }, lane);
    let moved = SeatArgs {
        family: a,
        track: Interest,
    };
    let _: SeatOutcome = vault.owner(verbs::SEAT, &moved, lane);

    // Demand continues at 4, Interest starts at 0. One rule can match by chance, but a
    // shift of three cannot match two whole blocks: a repeating triple cannot split both 2:2.
    for offset in 0..2 * BLOCK_ARMS {
        admit(&mut vault, b, Demand, 4 + offset);
        admit(&mut vault, a, Interest, offset);
    }
    let arms: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    vault.tick_after(DAY_MS);
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let period = seen.period.expect("the minted period");
    let seed = period
        .row
        .cohort_seed
        .expect("the ended period reveals its seed");
    for (id, track, position) in admitted {
        let arm = arms.iter().find(|a| a.arm == id).expect("the admitted arm");
        assert_eq!(arm.row.period, period.index);
        let expected = cohort_rule(&period.row.division.policy.rules, Some(&seed), track, position)
            .expect("a rule for each position");
        assert_eq!(arm.row.cohort, Some(expected), "{track:?} at {position}");
    }
}

/// The division's rule for two rules in force: the market pool is halved, and the period's seed is drawn at its
/// mint; its commit is stored, and the seed is hidden from a read until the period has ended.
#[test]
fn a_period_of_two_rules_stores_the_commit_of_its_seed_and_a_read_shows_the_seed_only_once_the_period_has_ended() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::RULE, Value::List(vec![Value::Name(Name::new("payoff")), Value::Name(Name::new("even"))]));
    let preview: PeriodSeen = vault.owner(verbs::PREVIEW, &Nothing {}, lane);
    assert_eq!((preview.row.cohort_seed_commit, preview.row.cohort_seed), (None, None), "a preview draws nothing");
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let during: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let period = during.period.expect("the minted period");
    let tables = &period.row.division.tables;
    assert_eq!(tables.len(), 2);
    assert_eq!(tables[0].pool_secs + tables[1].pool_secs + period.row.division.split_remainder, period.row.division.market_pool, "the market pool is halved between the two rules");
    let commit = period.row.cohort_seed_commit.expect("the commit of the seed is stored at the mint");
    assert_eq!(period.row.cohort_seed, None, "the seed is hidden while the period runs");
    // The stored row holds the seed the commit was made of.
    let stored_period: Vec<PeriodRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::PERIOD).map(|(_, row)| row.read_in_form::<PeriodRow>().expect("the stored form")).collect();
    vault.reopen();
    let seed = stored_period[0].cohort_seed.expect("the seed is kept in the period's row");
    assert_eq!(pack_lane_economy::cohort::cohort_seed_commit(&seed), commit);
    // Once the period has ended a read shows it, and it is the seed of the commit.
    vault.tick_after(DAY_MS);
    let after: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let ended = after.period.expect("the period, still the newest: a read mints none");
    assert_eq!((ended.index, ended.row.cohort_seed), (period.index, Some(seed)));
}

/// Intent #10515, for the rows this build has: a whole-vault archive carries a lane's rows, they come back on a new
/// machine as they stood, and the restored copy reopens no job: the review that was waiting when the archive was
/// taken goes overdue there and no notice is written.
#[test]
fn a_restored_copy_holds_the_lanes_rows_as_they_stood_and_reopens_no_job() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::REVIEW_OVERDUE_AFTER, Value::Int(86_400));
    let arm = an_arm(&mut vault, lane, None);
    let _: ArmOutcome = vault.owner(verbs::PROMOTE, &verdict(arm, 1), lane);
    let archive = vault.archive();
    let mut restored = vault.restore_on_a_new_machine(archive);
    // The restored copy holds the period, the seat and the arm, the arm still waiting for its review.
    let arms: Vec<pack_lane_economy::forms::ArmRow> = restored.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::ARM).map(|(_, row)| row.read_in_form().expect("the stored form")).collect();
    restored.reopen();
    assert_eq!(arms.len(), 1);
    assert_eq!((arms[0].title.as_str(), arms[0].rungs[0].state.clone()), (TITLE, RungState::AwaitingReview));
    assert_eq!((stored(&mut restored, &kinds::PERIOD).len(), stored(&mut restored, &kinds::SEAT).len()), (1, 1));
    // Past the due moment the restored copy fires nothing; the machine the archive was taken on does.
    restored.tick_after(2 * DAY_MS);
    restored.ticks(3);
    assert!(stored(&mut restored, &kinds::NOTICE).is_empty(), "a restored copy reopens no job");
    vault.tick_after(2 * DAY_MS);
    vault.ticks(3);
    assert_eq!(stored(&mut vault, &kinds::NOTICE).len(), 1, "the first machine's job still fires");
}

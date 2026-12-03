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
use pack_lane_economy::forms::{SeatRow, InvalidArgs, OutputDigest, PeriodRow, ProposeArgs, Proposed, AdmitArgs, ArmListArgs, ArmOutcome, ArmSeen, FamilyRef, ForecastArgs, LaneSeen, Nothing, NoticeAbout, PeriodSeen, ReviewArgs, SeatArgs, SeatOutcome, VerdictArgs};
use pack_lane_economy::policy::{RuleRef, ShareRule, Track};
use pack_lane_economy::room::{Draw, DrawSource};
use pack_lane_economy::forecast_score::ForecastScoreRow;
use pack_lane_economy::{body, declaration, keys, kinds, offer_of_machine, verbs, words};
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
fn start_family(vault: &mut Vault, n: u8) -> Id {
    let place = vault.start_project(&format!("family {n}"), world());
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

/// The Owner sets a key of the whole vault with the core's own verb, in an act at the vault's place.
fn set_at_the_vault(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.owner_answer(SET, &SlotValue { key, place: SettingPlace::Vault, value }, core_vault::log::log_place());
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
        start_family(&mut vault, n);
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

/// The rows of one table as they are stored (key and row, its stamp included), after a close.
fn stored_rows_of(vault: &mut Vault, table: &Name) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).collect();
    vault.reopen();
    rows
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

/// Sentence 7, its second clause, and the port's rule beside it: a read makes no period; a period is made once, at
/// the first write inside it, and stands after a close and a reopen.
#[test]
fn lane_preview_and_lane_get_make_no_period_and_a_period_is_made_once_at_the_first_write_inside_it() {
    let (mut vault, lane) = a_lane();
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert_eq!(seen.period, None, "no write yet: no period");
    let preview: PeriodSeen = vault.owner(verbs::PREVIEW, &Nothing {}, lane);
    assert!(!preview.minted && preview.row.division.balances(), "the preview divides the allowance whole");
    assert_eq!(preview.row.division.market_pool + preview.row.division.pinned_pool + 2 * 2_000, 100_000, "100,000 seconds less one reserved floor on each side");
    let again: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert_eq!(again.period, None, "the preview and the reads wrote nothing");
    assert!(stored(&mut vault, &kinds::PERIOD).is_empty(), "no row of lane.period is stored");

    // The first write mints the period that holds it; the seat asked after the mint takes the reserved floor.
    let seat: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let minted: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let period = minted.period.expect("the first write minted the period");
    assert_eq!((period.index, period.row.digest), (preview.index, preview.row.digest), "the period is the one the preview showed: the same rows give the same digest");
    assert_eq!(seat.from_period, period.index, "a late floor: the seat is funded from the period it was asked in");
    assert_eq!((period.row.cohort_seed_commit, period.row.cohort_seed), (None, None), "a period of one rule draws no seed");
    assert_eq!(minted.seats[0].terms.late_floor, Some((period.index, 2_000)));
    // The same ask again answers the seat; a second write in the period mints nothing more.
    let replay: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    assert_eq!(replay, seat);
    // The reserve held one floor: the second late seat waits for the next mint.
    let second: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(2), track: Track::Demand }, lane);
    assert_eq!(second.from_period, period.index + 1);
    // A policy edit never reaches a period that has begun: it applies from the next mint.
    set_at(&mut vault, lane, keys::ALLOWANCE, Value::Int(200_000));
    let edited: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert_eq!(edited.period.expect("the period").row.division.policy.allowance_secs, 100_000);
    let next: PeriodSeen = vault.owner(verbs::PREVIEW, &Nothing {}, lane);
    assert_eq!((next.index, next.row.division.policy.allowance_secs), (period.index + 1, 200_000));
    assert!(next.row.start >= period.row.end, "a period never starts before the one before it ended");
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(stored(&mut vault, &kinds::PERIOD).len(), 1, "one period row after two writes, a close, a reopen and two ticks");
    assert_eq!(stored(&mut vault, &kinds::SEAT).len(), 2);
    // A third family is past `lane.seat_cap`: the refusal names the key; the Owner seats beyond the cap he set.
    let unseated: SeatOutcome = vault.owner(verbs::UNSEAT, &FamilyRef { family: family(2) }, lane);
    assert_eq!(unseated.from_period, period.index + 1, "an unseat ends the seat from the next period");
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
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests == Default::default());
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

/// The job of #10468, as sentence 7 asks of a job: after a close and a reopen, one tick past
/// `lane.review.overdue_after` (the lane's own value of it) writes the notice of the overdue review, once; before
/// the time it writes none.
#[test]
fn after_a_close_and_a_reopen_one_tick_writes_the_notice_of_an_overdue_review_once() {
    let (mut vault, lane) = a_lane();
    // The lane's own value of the key, set at its project: two days in the place of the default's seven.
    set_at(&mut vault, lane, keys::REVIEW_OVERDUE_AFTER, Value::Int(2 * 86_400));
    let arm = an_arm(&mut vault, lane, None);
    let _: ArmOutcome = vault.owner(verbs::PROMOTE, &verdict(arm, 1), lane);
    let report = vault.tick_after(DAY_MS);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let early: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert!(early.notices.is_empty(), "one day after the promote no review is overdue");
    vault.close();
    vault.reopen();
    let report = vault.tick_after(DAY_MS + 1_000);
    assert!(report.refused.is_empty(), "the job's firing is not refused: {:?}", report.refused);
    // The due tick itself ran the job, with its receipt, and wrote the notice.
    let fired = |receipts: &[core_gate::types::Receipt]| receipts.iter().filter(|r| r.verb == pack_lane_economy::jobs::REVIEW_OVERDUE).count();
    let wrote = report.receipts.iter().filter(|r| r.verb == pack_lane_economy::jobs::REVIEW_OVERDUE && r.word == Some(Name::new("lane.review_overdue"))).count();
    assert_eq!(wrote, 1, "one firing at the due tick wrote the notice, with its receipt");
    // The firing is the one receipt of the job that changed a row of the pack: the notice. The job's other receipts
    // at that tick are the core's run of the job (the body is entered once) and change no row of the pack.
    let of_the_pack = |r: &&core_gate::types::Receipt| r.changed.iter().any(|key| key.table.as_str().starts_with("lane."));
    let firings: Vec<_> = report.receipts.iter().filter(|r| r.verb == pack_lane_economy::jobs::REVIEW_OVERDUE).filter(of_the_pack).collect();
    assert_eq!(firings.len(), 1, "one firing at the due tick: {firings:?}");
    assert!(firings[0].changed.iter().any(|key| key.table == kinds::NOTICE) && firings[0].word == Some(Name::new("lane.review_overdue")));
    let at_due: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert_eq!(at_due.notices.len(), 1, "the notice is there right after the due tick");
    let notice_row = stored_rows_of(&mut vault, &kinds::NOTICE);
    // Later ticks fire nothing again and write no new revision of the notice.
    let mut later = vault.ticks(3);
    later.extend(vault.tick_after(8 * DAY_MS).receipts);
    assert_eq!(fired(&later), 0, "the job does not fire again");
    assert!(later.iter().filter(|r| r.verb == pack_lane_economy::jobs::REVIEW_OVERDUE).all(|r| !of_the_pack(&r)), "no later receipt of the job changes a row of the pack");
    assert_eq!(stored_rows_of(&mut vault, &kinds::NOTICE), notice_row, "the notice is the same row, not written again");
    let late: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert_eq!(late.notices.len(), 1, "one notice, after more ticks too");
    assert_eq!((late.notices[0].about, late.notices[0].arm, late.notices[0].rung), (NoticeAbout::ReviewOverdue, Some(arm), Some(1)));
    assert_eq!(stored(&mut vault, &kinds::NOTICE).len(), 1);
}

/// What every pack owes: the Owner's erase of an arm reaches its row, its review and its notice with the pack's body
/// switched off, and the arm's words stand in no stored row afterwards.
#[test]
fn an_erase_of_an_arm_takes_its_row_its_review_and_its_notice_with_the_packs_body_switched_off() {
    let (mut vault, lane) = a_lane();
    let reviewer = with_powers(&mut vault, "reviewer", &[verbs::REVIEW_SETTLE], lane);
    let arm = an_arm(&mut vault, lane, None);
    let _: ArmOutcome = vault.owner(verbs::PROMOTE, &verdict(arm, 1), lane);
    vault.tick_after(8 * DAY_MS);
    vault.ticks(2);
    let unresolved = ReviewArgs { arm, rung: 1, verdict: ReviewVerdict::Unresolved, verdict_revision: 1, evidence_sha256: EVIDENCE.into() };
    done(vault.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &unresolved, lane), &verbs::REVIEW_SETTLE);
    // The scan sees them first: the title in the arm's row, one review, one notice.
    assert!(vault.tables_holding(TITLE.as_bytes()).iter().any(|table| table.starts_with("lane.arm")), "the title stands in the arm's row before the erase");
    vault.reopen();
    assert_eq!((stored(&mut vault, &kinds::REVIEW).len(), stored(&mut vault, &kinds::NOTICE).len()), (1, 1));

    let switch = |vault: &mut Vault, verb: Name| done(vault.owner_answer(verb.clone(), &pack_lane_economy::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    let arm_key = stored(&mut vault, &kinds::ARM).pop().expect("the arm's row");
    vault.erase(&arm_key, lane);
    let holding = vault.tables_holding(TITLE.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the arm's title after the erase: {holding:?}");
    for kind in [kinds::ARM, kinds::REVIEW, kinds::NOTICE] {
        assert!(stored(&mut vault, &kind).is_empty(), "no row of {kind} stays");
    }
    // A key an erase closed stays closed: the same admit again (the arm's id is its logical key) writes nothing.
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    assert_eq!(refused(vault.owner_answer(verbs::ADMIT, &admit_args(None), lane)).word, Name::new("memory.row_erased"));
    assert!(stored(&mut vault, &kinds::ARM).is_empty(), "the erased arm does not come back");
}

/// Sentence 8, its second half, for a FAMILY: the Owner's erase of a seated family's project, with the pack's body
/// switched off, takes the family's seat on the lane (its kind goes with the project's, keyed by the family): a scan
/// of every stored row finds no seat of the family. The seat of another family stays.
#[test]
fn an_erase_of_a_seated_familys_project_takes_its_seat_with_the_packs_body_switched_off() {
    let (mut vault, lane) = a_lane();
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(2), track: Track::Demand }, lane);
    let seated = |vault: &mut Vault| -> Vec<Id> { stored_rows_of(vault, &kinds::SEAT).iter().map(|(_, row)| row.read_in_form::<SeatRow>().expect("a seat's row").terms.family).collect() };
    let (mut before, mut both) = (seated(&mut vault), vec![family(1), family(2)]);
    (before.sort(), both.sort());
    assert_eq!(before, both, "one seat of each family stands before the erase");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_lane_economy::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    let place = FAMILY_PLACES.with(|places| places.borrow()[&1]);
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, family(1)), place);
    assert_eq!(seated(&mut vault), vec![family(2)], "a scan of every stored seat finds no seat of the erased family, and the other family's seat stays");
}

/// Sentence 8, its second half, for a FAMILY's arms: the Owner's erase of a seated family's project, with the pack's
/// body switched off, takes the family's arm (written from its seat), its review and its notice, and the arm's words:
/// a scan of every stored row finds no arm, review or notice and not the arm's title.
#[test]
fn an_erase_of_a_seated_familys_project_takes_its_arms_and_their_words_with_the_packs_body_switched_off() {
    let (mut vault, lane) = a_lane();
    let reviewer = with_powers(&mut vault, "reviewer", &[verbs::REVIEW_SETTLE], lane);
    let arm = an_arm(&mut vault, lane, None);
    let _: ArmOutcome = vault.owner(verbs::PROMOTE, &verdict(arm, 1), lane);
    vault.tick_after(8 * DAY_MS);
    vault.ticks(2);
    let unresolved = ReviewArgs { arm, rung: 1, verdict: ReviewVerdict::Unresolved, verdict_revision: 1, evidence_sha256: EVIDENCE.into() };
    done(vault.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &unresolved, lane), &verbs::REVIEW_SETTLE);
    assert!(vault.tables_holding(TITLE.as_bytes()).iter().any(|table| table.starts_with("lane.arm")), "the title stands in the arm's row before the erase");
    vault.reopen();
    assert_eq!((stored(&mut vault, &kinds::REVIEW).len(), stored(&mut vault, &kinds::NOTICE).len()), (1, 1), "one review and one notice stand before the erase");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_lane_economy::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    let place = FAMILY_PLACES.with(|places| places.borrow()[&1]);
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, family(1)), place);
    let holding = vault.tables_holding(TITLE.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the arm's title after the family's erase: {holding:?}");
    for kind in [kinds::ARM, kinds::REVIEW, kinds::NOTICE] {
        assert!(stored(&mut vault, &kind).is_empty(), "no row of {kind} of the erased family stays");
    }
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

/// The seat's rule of section 2: the lead seats a family inside the seat keys, the refusal names the key that
/// would let the seat through, and a seat beyond a cap (a pinned seat with `lane.pinned_seat_cap` at 0) is the Owner's.
/// A family is a project the seat's act can read through `project.read_parent_chain`: an id that names none is
/// refused with `lane.family_not_under_lane`, the Owner's ask too, and so is a sibling project for a lead whose Grant
/// reaches the lane alone. TODAY'S ANSWER for the rest (LANE-N3): proofs-host starts no child project, so the lead
/// below holds a Grant that reaches the vault, and a sibling project seats for it.
#[test]
fn the_lead_seats_a_family_inside_the_seat_keys_and_a_seat_beyond_them_is_the_owners() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::NEW_IDEA_SLOTS, Value::Int(1));
    let at_the_lane = with_powers(&mut vault, "lead at the lane", &[verbs::SEAT, verbs::UNSEAT], lane);
    let lead = vault.let_in("lead", None);
    vault.give(Holder::person(lead.person), Some(roles::MEMBER), &[verbs::SEAT, verbs::UNSEAT], Reach::Vault);
    for n in [3, 4, 5, 6] {
        start_family(&mut vault, n);
    }
    let seat = |n: u8, track: Track| SeatArgs { family: family(n), track };
    // Family 9 is a bare id: no project. Refused before any cap is read, for a lead and for the Owner.
    assert_eq!(refused(vault.call_as(&lead.key, verbs::SEAT, &seat(9, Track::Demand), lane)).word, words::FAMILY_NOT_UNDER_LANE);
    assert_eq!(refused(vault.owner_answer(verbs::SEAT, &seat(9, Track::Interest), lane)).word, words::FAMILY_NOT_UNDER_LANE);
    // Family 1 is a sibling project of the lane: outside the reach of a lead at the lane, it is refused.
    assert_eq!(refused(vault.call_as(&at_the_lane.key, verbs::SEAT, &seat(1, Track::Demand), lane)).word, words::FAMILY_NOT_UNDER_LANE);
    done(vault.call_as(&lead.key, verbs::SEAT, &seat(1, Track::Demand), lane), &verbs::SEAT);
    done(vault.call_as(&lead.key, verbs::SEAT, &seat(2, Track::Demand), lane), &verbs::SEAT);
    let third = refused(vault.call_as(&lead.key, verbs::SEAT, &seat(3, Track::Demand), lane));
    assert_eq!(third.word, words::NO_SEAT_FREE);
    assert!(third.why.contains("lane.seat_cap"), "the refusal names the key: {}", third.why);
    let pinned = refused(vault.call_as(&lead.key, verbs::SEAT, &seat(4, Track::Interest), lane));
    assert_eq!(pinned.word, words::PINNED_SEAT_IS_OWNERS);
    assert!(pinned.why.contains("lane.pinned_seat_cap"), "{}", pinned.why);
    // A lead seats a new idea into the period's free slot; with every slot taken the next is refused, for anyone.
    done(vault.call_as(&lead.key, verbs::SEAT, &seat(5, Track::NewIdea), lane), &verbs::SEAT);
    let full = refused(vault.owner_answer(verbs::SEAT, &seat(6, Track::NewIdea), lane));
    assert_eq!(full.word, words::NO_SEAT_FREE);
    assert!(full.why.contains("lane.new_idea.slots"), "{}", full.why);
    // A family that holds a seat is not seated on another track.
    assert_eq!(refused(vault.call_as(&lead.key, verbs::SEAT, &seat(1, Track::Interest), lane)).word, words::SEAT_STANDS);
    // The Owner seats the pinned family; nothing of the refused asks was written.
    let _: SeatOutcome = vault.owner(verbs::SEAT, &seat(4, Track::Interest), lane);
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let seated: Vec<Id> = seen.seats.iter().map(|row| row.terms.family).collect();
    assert_eq!(seated.len(), 4, "two demand seats, the new idea and the Owner's pinned seat");
    assert!(seated.contains(&family(4)) && !seated.contains(&family(3)) && !seated.contains(&family(6)));
    // An unseat by the lead and its undo: the seat's terms stand as they were.
    let before = seen.seats.iter().find(|row| row.terms.family == family(2)).expect("the seat").terms.clone();
    done(vault.call_as(&lead.key, verbs::UNSEAT, &FamilyRef { family: family(2) }, lane), &verbs::UNSEAT);
    done(vault.call_as(&lead.key, verbs::SEAT, &seat(2, Track::Demand), lane), &verbs::SEAT);
    let after: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    assert_eq!(after.seats.iter().find(|row| row.terms.family == family(2)).expect("the seat").terms, before);
}

/// The port's rule of the old door (a new seat `replaces` the last and the replaced one is kept): a family seated
/// late on demand takes the reserve's floor; unseated and seated again as a new idea in the same period, its row keeps
/// the replaced seat, so the room counts both and the reserve's floor is not given a second time.
#[test]
fn a_family_seated_again_on_another_track_inside_a_period_keeps_its_earlier_late_floor_and_nothing_is_given_twice() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::NEW_IDEA_SLOTS, Value::Int(1));
    let late_floor = |vault: &mut Vault, n: u8| {
        let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
        seen.seats.iter().find(|row| row.terms.family == family(n)).expect("the seat").terms.late_floor
    };
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    let first = late_floor(&mut vault, 1).expect("a late demand seat takes the reserve's floor");
    let _: SeatOutcome = vault.owner(verbs::UNSEAT, &FamilyRef { family: family(1) }, lane);
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::NewIdea }, lane);
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let row = seen.seats.iter().find(|row| row.terms.family == family(1)).expect("the seat");
    assert_eq!((row.terms.track, row.replaced.len()), (Track::NewIdea, 1), "the new seat keeps the one it replaced");
    assert_eq!(row.replaced[0].late_floor, Some(first), "the earlier floor stands by its original seat and source");
    // The reserve gave its one floor: another family seated late on demand gets none.
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(2), track: Track::Demand }, lane);
    assert_eq!(late_floor(&mut vault, 2), None, "the reserve's floor is not given twice");
}

/// The old store persisted each new idea's lapse: a seat lapses as the policy at its seat said, and a later raise
/// of `lane.new_idea.periods` does not revive it.
#[test]
fn a_new_ideas_lapse_is_fixed_at_its_seat_and_a_later_raise_of_its_periods_does_not_revive_it() {
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::NEW_IDEA_SLOTS, Value::Int(1));
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::NewIdea }, lane);
    let seen: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
    let terms = seen.seats[0].terms.clone();
    let lapse = terms.new_idea_lapse.expect("a new idea's lapse is written at its seat");
    assert_eq!(Some(lapse), terms.lapses_from(2), "two periods from its first funded one (the default)");
    set_at(&mut vault, lane, keys::NEW_IDEA_PERIODS, Value::Int(9));
    assert_eq!(terms.lapses_from(9), Some(lapse), "the raised Setting does not move it");
    // Past its lapse, the division of a period lists it no more.
    vault.tick_after(u64::from(lapse + 1) * DAY_MS);
    let later: PeriodSeen = vault.owner(verbs::PREVIEW, &Nothing {}, lane);
    assert!(later.index > lapse && !later.row.division.inputs.iter().any(|input| input.family == family(1)), "{:?}", later.row.division.inputs);
}

/// One sequential schedule after a change of `lane.period`, in both directions: the next period starts where the
/// minted one ends, lasts the length in force, takes the next index (no index skipped) and reads its window up to
/// its own start; the proposal made for the next period is the one its mint reads.
#[test]
fn after_a_change_of_the_periods_length_the_next_period_follows_the_minted_one_in_full_and_skips_no_index() {
    let (mut vault, lane) = a_lane();
    let day = 86_400_000;
    let _: SeatOutcome = vault.owner(verbs::SEAT, &SeatArgs { family: family(1), track: Track::Demand }, lane);
    for days in [2, 1] {
        // Longer, then (from the period the longer one made) shorter again.
        set_at(&mut vault, lane, keys::PERIOD, Value::Int(days * 86_400));
        let next: PeriodSeen = vault.owner(verbs::PREVIEW, &Nothing {}, lane);
        let current: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
        let current = current.period.expect("a minted period");
        assert_eq!(next.index, current.index + 1, "no index is skipped");
        assert_eq!((next.row.start, next.row.end.0 - next.row.start.0), (current.row.end, days as u64 * day), "it starts at the minted end and lasts the length in force");
        // Move into it and mint it with a proposal written for it in the period before.
        let proposed: Proposed = vault.owner(verbs::PROPOSE, &ProposeArgs { ceilings: vec![(family(1), 1_000)] }, lane);
        assert_eq!(proposed.period, next.index);
        vault.tick_after(current.row.end.0 - vault.now() + 1);
        let _: Proposed = vault.owner(verbs::PROPOSE, &ProposeArgs { ceilings: Vec::new() }, lane);
        let made: LaneSeen = vault.owner(verbs::GET, &Nothing {}, lane);
        let made = made.period.expect("the next period is minted");
        assert_eq!((made.index, made.row.start, made.row.end), (next.index, next.row.start, next.row.end));
    }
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

/// Sentence 3, its second half, and sentence 9's "the owner locked out": an order with no claim that could land on
/// an offer of the vault's one list `lane.managed_offers` is skipped with `lane.offer_managed`, naming that offer,
/// the Owner's own too and wherever it is placed (the ruling, fail closed vault-wide); the same order bound to an
/// offer no lane names runs; a lane's own list lies inside the vault's; the Owner takes the offer back by one
/// Setting, and his next order with no claim on it runs.
#[test]
fn an_order_with_no_claim_that_could_land_on_a_managed_offer_of_the_vault_is_skipped_at_any_place_and_one_bound_to_offers_no_lane_names_runs_whatever_it_wishes() {
    use pack_gpu_jobs::forms::{DeviceClaim, Limits, NETWORK_NONE, OrderClass, OrderOutcome, PlaceArgs, Request, Sharing, Wait, Wishes, WorkloadPin, WorkloadRef};
    use pack_gpu_jobs::verbs as gpu;
    let mut vault = Vault::open(Build::default().with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body()).with_pack(declaration(), body()));
    vault.install(&pack_gpu_jobs::declaration());
    vault.install(&declaration());
    let lane = vault.start_project("the lane", world());
    make_it_a_lane(&mut vault, lane);
    let machine = |n: u8| Id::of(Purpose::new("lane.test_machine"), &[&[n]]);
    let (managed, plain) = (machine(1), machine(2));
    let offers = |machines: &[Id]| Value::List(machines.iter().map(|m| Value::Text(offer_of_machine(m))).collect());
    set_at_the_vault(&mut vault, keys::MANAGED_OFFERS, offers(&[managed]));
    set_at(&mut vault, lane, keys::OFFERS, offers(&[managed]));
    let skipped_naming = |answer, offer: &Id| {
        let skipped = refused(answer);
        assert_eq!(skipped.word, Name::new("gate.skipped_by_hook"));
        assert!(skipped.why.starts_with(words::OFFER_MANAGED.as_str()) && skipped.why.contains(&offer_of_machine(offer)), "the hook's word and the offer: {}", skipped.why);
    };

    let device = DeviceClaim { kind: Name::new("gpu"), count: 1, memory_mib: 16_000, features: Vec::new(), sharing: Sharing::Exclusive };
    let request = Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, devices: vec![device], tools: Vec::new(), whole_machine: false };
    let pin = WorkloadPin { spec: b"the workload's own text".to_vec(), scope_form: Name::new("lane.test_scope"), args: Vec::new(), request, network: NETWORK_NONE, require: Vec::new(), outputs: Vec::new(), retry_safe: true, resumable: false };
    let WorkloadRef { workload } = vault.owner(gpu::WORKLOAD_PIN, &pin, lane);
    let order = |limit: Option<Id>, wish: Option<Id>| PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: Limits { machines: limit.into_iter().collect(), ..Limits::default() },
        wishes: Wishes { machine: wish, ..Wishes::default() },
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    };
    let orders = |vault: &mut Vault| stored(vault, &Name::new("gpu.order")).len();

    // The Owner's own order bound to the managed offer, and one that names nothing (it could land on the managed
    // offer: `gpu` chooses after the hook): both skipped; no order is stored.
    for asked in [order(Some(managed), None), order(None, None)] {
        skipped_naming(vault.owner_answer(gpu::ORDER_PLACE, &asked, lane), &managed);
    }
    // A wish binds nothing: an order that only wishes for a plain machine is judged by where it could land.
    skipped_naming(vault.owner_answer(gpu::ORDER_PLACE, &order(None, Some(plain)), lane), &managed);
    assert_eq!(orders(&mut vault), 0, "nothing was placed where a managed offer could take it");
    // An order bound to an offer no lane names runs, also when it wishes for the managed one.
    let placed: OrderOutcome = vault.owner(gpu::ORDER_PLACE, &order(Some(plain), Some(managed)), lane);
    assert_eq!(orders(&mut vault), 1);
    // A lane whose other keys are out of range still manages its offers (the hook fails closed).
    set_at(&mut vault, lane, keys::RULE, Value::List(vec![Value::Name(Name::new("no_such_rule"))]));
    skipped_naming(vault.owner_answer(gpu::ORDER_PLACE, &order(None, None), lane), &managed);
    set_at(&mut vault, lane, keys::RULE, Value::List(vec![Value::Name(Name::new("payoff"))]));
    // The offer's text is the machine's id as `gpu.offer` keys it.
    assert_eq!(offer_of_machine(&managed), core_pack_api::base::hex::encode(&RowKey::by_id(Name::new("gpu.offer"), managed).key));
    // The managed offers are the vault's: at a project where no lane stands, an order that binds no machine could
    // land on the managed offer and is skipped too; one bound to a plain machine runs there.
    let elsewhere = vault.start_project("no lane", world());
    let WorkloadRef { workload: there } = vault.owner(gpu::WORKLOAD_PIN, &pin, elsewhere);
    skipped_naming(vault.owner_answer(gpu::ORDER_PLACE, &PlaceArgs { workload: there, ..order(None, None) }, elsewhere), &managed);
    let _: OrderOutcome = vault.owner(gpu::ORDER_PLACE, &PlaceArgs { workload: there, ..order(Some(plain), None) }, elsewhere);
    assert_eq!(orders(&mut vault), 2);
    // A lane's list lies inside the vault's: an offer the lane names that the vault's list does not hold is managed
    // by no lane, and the lane's acts say so.
    set_at(&mut vault, lane, keys::OFFERS, offers(&[managed, plain]));
    let outside = refused(vault.owner_answer(verbs::GET, &Nothing {}, lane));
    assert_eq!(outside.word, words::OFFER_MANAGED_BY_NO_LANE);
    assert!(outside.why.contains(&offer_of_machine(&plain)), "the offer no lane manages is named: {}", outside.why);
    set_at(&mut vault, lane, keys::OFFERS, offers(&[managed]));
    // The Owner takes the offer back by one Setting; his next order with no claim on it runs, at the lane and elsewhere.
    set_at_the_vault(&mut vault, keys::MANAGED_OFFERS, Value::List(Vec::new()));
    let back: OrderOutcome = vault.owner(gpu::ORDER_PLACE, &order(Some(managed), None), lane);
    assert_ne!(back.order, placed.order);
    let _: OrderOutcome = vault.owner(gpu::ORDER_PLACE, &PlaceArgs { workload: there, ..order(None, None) }, elsewhere);
    assert_eq!(orders(&mut vault), 4);
}

/// The admit's rules of the old door: the arm holds one rung-1 cap from its admit, in its family's floor; the same
/// ask again answers the same arm and another ask for its contract is refused; an admit whose first allowance does
/// not fit is refused with the short pool and the largest amount that fits, and the arms that stand stay open; the
/// room of a closed arm's untouched hold is free again.
#[test]
fn an_arm_holds_its_first_allowance_from_its_admit_and_an_admit_that_does_not_fit_is_refused_with_the_short_pool_and_the_largest_amount_that_fits() {
    const THIRD: &str = "bb2a9c0d5e7b1a4c6d8e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4dbb";
    const FOURTH: &str = "cc2a9c0d5e7b1a4c6d8e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4dcc";
    let (mut vault, lane) = a_lane();
    set_at(&mut vault, lane, keys::HOLD_TTL, Value::Int(3_600));
    let first = an_arm(&mut vault, lane, None);
    let arms: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs::default(), lane);
    let hold = arms[0].row.first_allowance.clone().expect("the arm holds its first allowance");
    assert_eq!((hold.secs, hold.draws), (1_000, vec![Draw { source: DrawSource::Floor, secs: 1_000 }]), "one rung-1 cap, from the family's floor");
    // The same ask, a new act: the arm already made is answered and no second arm is written.
    let again: ArmOutcome = vault.owner(verbs::ADMIT, &admit_args(None), lane);
    assert_eq!(again.arm, first);
    // Another ask for the contract an open arm pins is a conflict.
    let other_ask = AdmitArgs { title: "another title for the same contract".into(), ..admit_args(None) };
    assert_eq!(refused(vault.owner_answer(verbs::ADMIT, &other_ask, lane)).word, words::ADMIT_REFUSED);
    // A family with no seat in force admits nothing.
    let unseated = AdmitArgs { family: family(7), contract_sha256: THIRD.into(), ..admit_args(None) };
    assert_eq!(refused(vault.owner_answer(verbs::ADMIT, &unseated, lane)).word, words::ADMIT_REFUSED);
    // The floor holds two first allowances (`lane.floor.arms` is 2): the second fits, the third does not.
    let second: ArmOutcome = vault.owner(verbs::ADMIT, &AdmitArgs { contract_sha256: EVIDENCE.into(), ..admit_args(None) }, lane);
    let third = AdmitArgs { contract_sha256: THIRD.into(), ..admit_args(None) };
    let no_room = refused(vault.owner_answer(verbs::ADMIT, &third, lane));
    assert_eq!(no_room.word, words::NO_ROOM);
    assert!(no_room.why.contains("Market") && no_room.why.contains("the largest amount that fits is 0 seconds"), "{}", no_room.why);
    let open: Vec<ArmSeen> = vault.owner(verbs::ARM_LIST, &ArmListArgs { family: None, open_only: true }, lane);
    assert_eq!(open.iter().map(|seen| seen.arm).collect::<std::collections::BTreeSet<Id>>(), [first, second.arm].into_iter().collect(), "the refused admit wrote nothing and the arms that stand stay open");
    // The first arm's rung closes with nothing drawn from its hold: its room is free again and the third fits.
    let _: ArmOutcome = vault.owner(verbs::KILL, &verdict(first, 1), lane);
    let fits: ArmOutcome = vault.owner(verbs::ADMIT, &third, lane);
    assert_eq!(fits.arm_state, ArmState::Open);
    assert_eq!(stored(&mut vault, &kinds::ARM).len(), 3);
    // A dormant hold lapses: with no claim ever made, the two open arms' holds end once `lane.hold_ttl` has passed,
    // and their room is free again, in the same period.
    let fourth = AdmitArgs { contract_sha256: FOURTH.into(), ..admit_args(None) };
    assert_eq!(refused(vault.owner_answer(verbs::ADMIT, &fourth, lane)).word, words::NO_ROOM, "the floor is held in full again");
    vault.tick_after(3_600_001);
    let after_the_lapse: ArmOutcome = vault.owner(verbs::ADMIT, &fourth, lane);
    assert_eq!(after_the_lapse.arm_state, ArmState::Open);
    assert_eq!(stored(&mut vault, &kinds::PERIOD).len(), 1, "still the period the holds were made in");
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

/// Need LANE-N4, met by the core: a lane the Owner started on the first machine is known on a paired machine that
/// holds a full copy. The project's revisions and its card reach that machine, it folds the state in force (the rows
/// of `project.in_force`, where the core reads a project's link) for itself, and a lane verb at the lane's place is
/// done there as on the first machine: a member's read. The rows of `grant.grant` (a view of the Grant fold that
/// stays on one machine) are the same count on both.
#[test]
fn a_lane_started_on_the_first_machine_is_known_on_a_paired_machine_with_a_full_copy_and_its_verbs_are_done_there() {
    let (mut vault, lane) = a_lane();
    let lead = with_powers(&mut vault, "lead", &[verbs::GET], lane);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    let rows_of = |vault: &mut Vault, table: &str| stored(vault, &Name::parse(table).expect("a table's name")).len();
    let (revisions, in_force) = (rows_of(&mut vault, "project.revision"), rows_of(&mut vault, "project.in_force"));
    assert!(revisions >= 2 && in_force >= 2, "the first machine holds the root's and the lane's project: {revisions} revisions, {in_force} in force");
    assert_eq!(rows_of(&mut second, "project.revision"), revisions, "every revision of the projects reached the second machine");
    assert_eq!(rows_of(&mut second, "project.card"), rows_of(&mut vault, "project.card"), "and the card");
    assert_eq!(rows_of(&mut second, "project.in_force"), in_force, "the second machine folded every project's state in force");
    assert!(rows_of(&mut second, "setting.value") > 0, "the lane's Settings arrived");
    let grants = rows_of(&mut vault, "grant.grant");
    assert_eq!(rows_of(&mut second, "grant.grant"), grants, "one row for each Grant the first machine holds");
    done(second.call_as(&lead.key, verbs::GET, &Nothing {}, lane), &verbs::GET);
    done(vault.call_as(&lead.key, verbs::GET, &Nothing {}, lane), &verbs::GET);
}

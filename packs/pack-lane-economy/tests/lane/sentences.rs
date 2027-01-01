use crate::setup::*;
use core_grant::Reach;
use core_pack_api::{
    base::{Id, register::Name},
    decls::{
        grant::{Holder, roles},
        setting::Value,
    },
    rows::{scope::Place, store::RowKey},
};
use pack_lane_economy::{
    arm::{ArmState, InvalidReason, ReviewVerdict, RungEnd, RungState},
    cohort::{BLOCK_ARMS, cohort_rule, cohort_seed_commit},
    declaration,
    forecast_score::ForecastScoreRow,
    forms::*,
    keys, kinds,
    policy::{
        RuleRef, ShareRule,
        Track::{self, Demand, Interest},
    },
    verbs, words,
};
use proofs_host::{LetIn, Vault, done, models::id, openings::plain, refused};

const DAY_MS: u64 = 86_400_000;
const CONTRACT: &str = "3f2a9c0d5e7b1a4c6d8e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e";
const EVIDENCE: &str = "aa2a9c0d5e7b1a4c6d8e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4daa";
const TITLE: &str = "does a wider kelp lattice hold the quillfish";

fn scene() -> (Vault, Place, Place) {
    let mut v = installed();
    let lane = v.start_project("lane", id("world"));
    configure(&mut v, lane, 100_000, 2, 1);
    let child = v.start_child_project("family", lane, lane.world);
    (v, lane, child)
}

fn member(v: &mut Vault, at: Place, label: &str, powers: &[Name]) -> LetIn {
    let guest = v.let_in(label, None);
    v.give(Holder::person(guest.person), Some(roles::MEMBER), powers, Reach::At(at));
    guest
}

fn admit(family: Id) -> AdmitArgs {
    AdmitArgs {
        family,
        title: TITLE.into(),
        contract_path: "contracts/kelp-lattice.md".into(),
        contract_sha256: CONTRACT.into(),
        runner_model: "runner-model-a".into(),
        ledger_rows: vec![],
        card_digest: None,
        supersedes: None,
        runner: None,
    }
}

fn verdict(arm: Id) -> VerdictArgs {
    let result = OutputDigest { name: "result.json".into(), sha256: EVIDENCE.into(), bytes: 2048, rows: Some(12) };
    VerdictArgs {
        arm,
        rung: 1,
        contract_sha256: CONTRACT.into(),
        units: vec![],
        result: Some(result),
        numbers: vec![("pass_rate_per_mille".into(), 812)],
        text: "the rung met its bar".into(),
        evidence: vec![],
    }
}

fn review(arm: Id, verdict: ReviewVerdict) -> ReviewArgs {
    ReviewArgs { arm, rung: 1, verdict, verdict_revision: 1, evidence_sha256: EVIDENCE.into() }
}

fn seat(v: &mut Vault, at: Place, family: Id, track: Track) {
    v.owner::<_, SeatOutcome>(verbs::SEAT, &SeatArgs { family, track }, at);
}

fn arm(v: &mut Vault, at: Place, child: Place) -> Id {
    let family = project(child);
    seat(v, at, family, Demand);
    let out: ArmOutcome = v.owner(verbs::ADMIT, &admit(family), at);
    assert_eq!((out.rung, out.rung_state, out.arm_state), (1, RungState::Open, ArmState::Open));
    out.arm
}

fn arms(v: &mut Vault, at: Place) -> Vec<ArmSeen> {
    v.owner(verbs::ARM_LIST, &ArmListArgs::default(), at)
}

fn count(v: &mut Vault, table: Name) -> usize {
    v.rows_and_reopen().iter().filter(|(k, _)| k.table == table).count()
}

#[test]
fn the_arms_admitter_the_verdicts_author_and_the_declared_runner_cannot_confirm_a_promote_and_a_reviewer_who_is_none_of_them_can_and_the_confirm_opens_the_next_rung()
 {
    let (mut v, at, child) = scene();
    let runner = member(&mut v, at, "runner", &[verbs::FORECAST, verbs::REVIEW_SETTLE]);
    let reviewer = member(&mut v, at, "reviewer", &[verbs::REVIEW_SETTLE]);
    let admitter = member(&mut v, at, "admitter", &[verbs::ADMIT, verbs::REVIEW_SETTLE]);
    let judge = member(&mut v, at, "judge", &[verbs::PROMOTE, verbs::REVIEW_SETTLE]);
    set(&mut v, at, keys::FORECAST_SCORE_AFTER, Value::Int(1));
    seat(&mut v, at, project(child), Demand);
    let runner_id = Holder::person(runner.person).id;
    let args = AdmitArgs { runner: Some(runner_id), ..admit(project(child)) };
    let ArmOutcome { arm, .. } = v.done_by(Some(admitter.key), verbs::ADMIT, &args, at);

    let forecast = ForecastArgs { arm, rung: 1, pass_per_mille: 700, contract_sha256: CONTRACT.into() };
    assert_eq!(
        refused(v.call_as(&reviewer.key, verbs::FORECAST, &forecast, at)).word.as_str(),
        "grant.missing_power"
    );
    assert_eq!(refused(v.owner_answer(verbs::FORECAST, &forecast, at)).word, words::FORECAST_REFUSED);
    for _ in 0..2 {
        done(v.call_as(&runner.key, verbs::FORECAST, &forecast, at), &verbs::FORECAST);
    }
    let other = ForecastArgs { pass_per_mille: 100, ..forecast };
    assert_eq!(refused(v.call_as(&runner.key, verbs::FORECAST, &other, at)).word, words::FORECAST_REFUSED);
    let row = &arms(&mut v, at)[0].row;
    assert_eq!(row.rungs[0].forecast.map(|(chance, _)| chance), Some(700));
    assert_eq!((row.runner, row.rungs[0].forecast_written_by), (runner_id, Some(runner_id)));

    let promoted: ArmOutcome = v.done_by(Some(judge.key), verbs::PROMOTE, &verdict(arm), at);
    assert_eq!((promoted.rung, promoted.rung_state), (1, RungState::AwaitingReview));
    let confirm = review(arm, ReviewVerdict::Confirmed);
    for (who, role) in
        [(admitter, "the arm's admitter"), (judge, "the verdict's author"), (runner, "the declared runner")]
    {
        let why = refused(v.call_as(&who.key, verbs::REVIEW_SETTLE, &confirm, at));
        assert_eq!(why.word, words::REVIEWER_NOT_INDEPENDENT);
        assert!(why.why.starts_with(role), "{why:?}");
    }
    let stale = ReviewArgs { verdict_revision: 0, ..confirm.clone() };
    assert_eq!(refused(v.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &stale, at)).word, words::RUNG_STATE);
    let next: ArmOutcome = v.done_by(Some(reviewer.key), verbs::REVIEW_SETTLE, &confirm, at);
    assert_eq!((next.rung, next.rung_state, next.arm_state), (2, RungState::Open, ArmState::Open));
    let seen = &arms(&mut v, at)[0];
    assert_eq!(seen.row.rungs[0].state, RungState::Closed(RungEnd::Promoted));
    assert_eq!(seen.row.rungs[0].scored.map(|(won, _)| won), Some(true));
    assert_eq!(seen.reviews.len(), 1);
    let scores: Vec<ForecastScoreRow> = v.owner(verbs::FORECAST_SCORE, &Nothing {}, at);
    assert_eq!((scores[0].model.as_str(), scores[0].resolved), ("runner-model-a", 1));
    assert_eq!(scores[0].score.as_ref().unwrap().brier_per_million, 90_000);
    let preview: PeriodSeen = v.owner(verbs::PREVIEW, &Nothing {}, at);
    assert!(preview.row.division.inputs.iter().any(|x| x.family == project(child) && x.tally.wins == 1));
    assert_eq!(refused(v.owner_answer(verbs::KILL, &verdict(arm), at)).word, words::RUNG_STATE);
}

#[test]
fn a_member_with_no_role_on_the_lane_reads_no_period_and_no_arm_of_it() {
    let (mut v, at, child) = scene();
    let admitted = arm(&mut v, at, child);
    assert_eq!(arms(&mut v, at)[0].arm, admitted);
    let guest = v.let_in("member", Some(at));
    let elsewhere = v.start_project("another project", at.world);
    let reader = member(&mut v, elsewhere, "reader", &[verbs::GET, verbs::ARM_LIST, verbs::PREVIEW]);
    let list = ArmListArgs::default();
    for (verb, frame) in
        [(verbs::GET, plain(&Nothing {})), (verbs::PREVIEW, plain(&Nothing {})), (verbs::ARM_LIST, plain(&list))]
    {
        let denied = refused(v.call(Some(guest.key), verb.clone(), frame.clone(), at));
        assert_eq!(denied.word.as_str(), "grant.missing_power");
        assert!(refused(v.call(Some(reader.key), verb, frame, at)).word.as_str().starts_with("grant."));
    }
    let world = Place::whole_world(at.world);
    for (who, place) in [(Some(reader.key), elsewhere), (None, world)] {
        assert_eq!(refused(v.call(who, verbs::ARM_LIST, plain(&list), place)).word, words::NO_LANE);
    }
    configure(&mut v, elsewhere, 100_000, 2, 1);
    let seen: Vec<ArmSeen> = v.done_by(Some(reader.key), verbs::ARM_LIST, &list, elsewhere);
    assert!(seen.is_empty());
}

#[test]
fn an_erase_of_the_lanes_project_takes_every_row_of_the_lane_with_the_packs_body_switched_off() {
    let (mut v, at, child) = scene();
    let reviewer = member(&mut v, at, "reviewer", &[verbs::REVIEW_SETTLE]);
    let arm = arm(&mut v, at, child);
    v.owner::<_, Proposed>(verbs::PROPOSE, &ProposeArgs { ceilings: vec![] }, at);
    v.owner::<_, ArmOutcome>(verbs::PROMOTE, &verdict(arm), at);
    v.tick_after(8 * DAY_MS);
    v.ticks(2);
    let unresolved = review(arm, ReviewVerdict::Unresolved);
    done(v.call_as(&reviewer.key, verbs::REVIEW_SETTLE, &unresolved, at), &verbs::REVIEW_SETTLE);
    let rows = v.rows_and_reopen();
    for table in [kinds::PERIOD, kinds::SEAT, kinds::PROPOSAL, kinds::ARM, kinds::REVIEW, kinds::NOTICE] {
        assert!(rows.iter().any(|(k, _)| k.table == table), "missing {table} before erase");
    }
    let off = core_pack::verbs::SWITCH_OFF;
    done(v.owner_answer(off.clone(), &pack_lane_economy::PACK, core_vault::log::log_place()), &off);
    v.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, project(at)), at);
    assert!(!v.stored_rows().iter().any(|(k, _)| k.table.as_str().starts_with("lane.")));
    assert!(v.tables_holding(TITLE.as_bytes()).is_empty());
}

#[test]
fn the_planners_proposal_for_the_next_period_is_checked_at_its_mint_and_a_later_one_replaces_it() {
    let (mut v, at, child) = scene();
    set(&mut v, at, keys::RULE, Value::List(vec![Value::Name(Name::new("proposed"))]));
    let planner = member(&mut v, at, "planner", &[verbs::PROPOSE]);
    let a = project(child);
    let b = project(v.start_child_project("second", at, at.world));
    for family in [a, b] {
        seat(&mut v, at, family, Demand);
    }
    let mut propose = |x, y| {
        v.done_by::<_, Proposed>(
            Some(planner.key),
            verbs::PROPOSE,
            &ProposeArgs { ceilings: vec![(a, x), (b, y)] },
            at,
        )
        .period
    };
    let period = propose(10_000, 5_000);
    assert_eq!(propose(7_000, 3_000), period);
    assert_eq!(count(&mut v, kinds::PROPOSAL), 1);
    v.tick_after(DAY_MS);
    seat(&mut v, at, a, Demand);
    let minted = v.owner::<_, LaneSeen>(verbs::GET, &Nothing {}, at).period.unwrap();
    assert_eq!(minted.index, period);
    let table = &minted.row.division.tables[0];
    assert_eq!((table.rule, table.proposal_refused), (RuleRef::current(ShareRule::Proposed), None));
    for row in [(a, 7_000), (b, 3_000)] {
        assert!(table.ceilings.contains(&row));
    }
    assert!(minted.row.division.balances());
    assert_eq!(count(&mut v, kinds::PERIOD), 2);
}

#[test]
fn the_leads_verdict_is_one_write_a_hold_keeps_the_rung_open_once_a_kill_scores_at_once_and_an_invalid_closes_it_unscored()
 {
    let (mut v, at, child) = scene();
    let first = arm(&mut v, at, child);
    let held: ArmOutcome = v.owner(verbs::HOLD, &verdict(first), at);
    assert_eq!((held.rung_state, held.arm_state), (RungState::Open, ArmState::Open));
    assert_eq!(refused(v.owner_answer(verbs::HOLD, &verdict(first), at)).word, words::RUNG_STATE);
    let killed: ArmOutcome = v.owner(verbs::KILL, &verdict(first), at);
    assert_eq!((killed.rung_state, killed.arm_state), (RungState::Closed(RungEnd::Killed), ArmState::Killed));
    assert_eq!(refused(v.owner_answer(verbs::PROMOTE, &verdict(first), at)).word, words::RUNG_STATE);
    let args = admit(project(child));
    assert_eq!(refused(v.owner_answer(verbs::ADMIT, &args, at)).word, words::ADMIT_REFUSED);
    let rerun: ArmOutcome = v.owner(verbs::ADMIT, &AdmitArgs { supersedes: Some(first), ..args.clone() }, at);
    let other = AdmitArgs { contract_sha256: EVIDENCE.into(), ..args };
    let second = v.owner::<_, ArmOutcome>(verbs::ADMIT, &other, at).arm;
    let invalid = |verdict| InvalidArgs { verdict, reason: InvalidReason::CouldNotMeasure };
    assert_eq!(refused(v.owner_answer(verbs::INVALID, &invalid(verdict(second)), at)).word, words::RUNG_STATE);
    let result = VerdictArgs { contract_sha256: EVIDENCE.into(), ..verdict(second) };
    for bad in [
        VerdictArgs { result: None, ..result.clone() },
        VerdictArgs { units: vec![id("no claim")], ..result.clone() },
    ] {
        assert_eq!(refused(v.owner_answer(verbs::KILL, &bad, at)).word, words::ARM_SHAPE);
    }
    let out: ArmOutcome = v.owner(verbs::INVALID, &invalid(result.clone()), at);
    assert_eq!(out.rung_state, RungState::Closed(RungEnd::Invalid(InvalidReason::CouldNotMeasure)));
    assert_eq!(out.arm_state, ArmState::Invalid);
    let listed = arms(&mut v, at);
    assert_eq!(listed.iter().map(|s| s.arm).collect::<Vec<_>>(), [second, rerun.arm, first]);
    assert_eq!(listed[0].row.rungs[0].verdict.as_ref(), Some(&result));
    assert!(listed[0].row.rungs[0].scored.is_none());
    assert_eq!(listed[2].row.rungs[0].scored.map(|(won, _)| won), Some(false));
    let filter = ArmListArgs { family: None, open_only: true };
    let open: Vec<ArmSeen> = v.owner(verbs::ARM_LIST, &filter, at);
    let [only] = open.as_slice() else { panic!("one rerun") };
    assert_eq!((only.arm, only.row.supersedes), (rerun.arm, Some(first)));
    assert!(only.row.first_allowance.is_none());
}

#[test]
fn lane_seat_put_rejects_sibling_or_unrelated_project_ancestors() {
    let (mut v, at, child) = scene();
    set(&mut v, at, keys::SEAT_CAP, Value::Int(3));
    let sibling = v.start_project("another lane", at.world);
    let unrelated = v.start_child_project("other family", sibling, at.world);
    let grandchild = v.start_child_project("subfamily", child, at.world);
    for outside in [sibling, unrelated] {
        let ask = SeatArgs { family: project(outside), track: Demand };
        assert_eq!(refused(v.owner_answer(verbs::SEAT, &ask, at)).word, words::FAMILY_NOT_UNDER_LANE);
    }
    for inside in [at, child, grandchild] {
        seat(&mut v, at, project(inside), Demand);
    }
}

#[test]
fn a_period_of_two_rules_stores_the_commit_of_its_seed_and_a_read_shows_the_seed_only_once_the_period_has_ended() {
    for change_track in [false, true] {
        let (mut v, at, child) = scene();
        let rules = ["payoff", "even"].map(|s| Value::Name(Name::new(s)));
        set(&mut v, at, keys::RULE, Value::List(rules.into()));
        set(&mut v, at, keys::PINNED_SEAT_CAP, Value::Int(1));
        if !change_track {
            set(&mut v, at, keys::FLOOR_ARMS, Value::Int(BLOCK_ARMS.into()));
        }
        let preview: PeriodSeen = v.owner(verbs::PREVIEW, &Nothing {}, at);
        assert_eq!((preview.row.cohort_seed_commit, preview.row.cohort_seed), (None, None));
        assert_eq!(count(&mut v, kinds::PERIOD), 0);
        let a = project(child);
        let b = project(v.start_child_project("second", at, at.world));
        seat(&mut v, at, a, Demand);
        seat(&mut v, at, b, if change_track { Demand } else { Interest });
        let mut admitted = vec![];
        let mut record = |v: &mut Vault, family, track, pos| {
            let args = AdmitArgs { contract_sha256: format!("{:064x}", admitted.len()), ..admit(family) };
            let out: ArmOutcome = v.owner(verbs::ADMIT, &args, at);
            admitted.push((out.arm, track, pos));
        };
        if change_track {
            v.tick_after(DAY_MS);
            for pos in 0..3 {
                record(&mut v, a, Demand, pos);
            }
            record(&mut v, b, Demand, 3);
            v.owner::<_, SeatOutcome>(verbs::UNSEAT, &FamilyRef { family: a }, at);
            seat(&mut v, at, a, Interest);
            // Three positions cannot shift two whole balanced blocks without detection.
            for n in 0..2 * BLOCK_ARMS {
                record(&mut v, b, Demand, 4 + n);
                record(&mut v, a, Interest, n);
            }
        } else {
            for pos in 0..BLOCK_ARMS {
                record(&mut v, a, Demand, pos);
                record(&mut v, b, Interest, pos);
            }
        }
        let listed = arms(&mut v, at);
        let period = v.owner::<_, LaneSeen>(verbs::GET, &Nothing {}, at).period.unwrap();
        let d = &period.row.division;
        assert_eq!(d.tables.len(), 2);
        assert_eq!(d.tables[0].pool_secs + d.tables[1].pool_secs + d.split_remainder, d.market_pool);
        assert_eq!(d.tables[0].pool_secs, d.tables[1].pool_secs);
        assert_eq!(period.row.cohort_seed, None);
        let rows = v.rows_and_reopen();
        let stored = rows
            .iter()
            .filter(|(k, _)| k.table == kinds::PERIOD)
            .map(|(_, r)| r.read_in_form::<PeriodRow>().unwrap());
        let seed = stored.into_iter().find(|r| r.digest == period.row.digest).unwrap().cohort_seed.unwrap();
        assert_eq!(period.row.cohort_seed_commit, Some(cohort_seed_commit(&seed)));
        v.tick_after(DAY_MS);
        let ended = v.owner::<_, LaneSeen>(verbs::GET, &Nothing {}, at).period.unwrap();
        assert_eq!((ended.index, ended.row.cohort_seed), (period.index, Some(seed)));
        for (arm, track, pos) in admitted {
            let row = &listed.iter().find(|a| a.arm == arm).unwrap().row;
            assert_eq!(row.period, period.index);
            let expected = cohort_rule(&d.policy.rules, Some(&seed), track, pos).unwrap();
            assert_eq!(row.cohort, Some(expected), "{track:?} {pos}");
        }
    }
}

#[test]
fn a_restored_copy_holds_the_lanes_rows_as_they_stood_and_reopens_no_job() {
    let (mut v, at, child) = scene();
    set(&mut v, at, keys::REVIEW_OVERDUE_AFTER, Value::Int(86_400));
    let arm = arm(&mut v, at, child);
    v.owner::<_, ArmOutcome>(verbs::PROMOTE, &verdict(arm), at);
    let archive = v.archive();
    let mut restored = v.restore_on_a_new_machine(archive);
    let rows = restored.rows_and_reopen();
    for table in [kinds::PERIOD, kinds::SEAT, kinds::ARM] {
        assert_eq!(rows.iter().filter(|(k, _)| k.table == table).count(), 1);
    }
    let row: ArmRow = rows.iter().find(|(k, _)| k.table == kinds::ARM).unwrap().1.read_in_form().unwrap();
    assert_eq!(row.title, TITLE);
    assert_eq!(row.rungs[0].state, RungState::AwaitingReview);
    for (vault, notices) in [(&mut restored, 0), (&mut v, 1)] {
        vault.tick_after(2 * DAY_MS);
        vault.ticks(3);
        assert_eq!(count(vault, kinds::NOTICE), notices);
    }
}

#[test]
fn the_shipped_preset_can_be_applied_and_minted() {
    let mut v = installed();
    let at = v.start_project("preset", id("world"));
    let text = include_str!("../../presets/fortnight-of-96-hours.json");
    let (_, values) = text.split_once("\"values\": {").unwrap();
    let d = declaration();
    let preset = core_pack_api::FileDecl::of("presets/fortnight-of-96-hours.json", text.as_bytes());
    assert!(d.files.contains(&preset));
    let quoted_name = |s: &str| Name::parse(s.strip_prefix('"').unwrap().strip_suffix('"').unwrap()).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for line in values.split_once('}').unwrap().0.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let (key, raw) = line.trim_end_matches(',').split_once(": ").unwrap();
        let name = quoted_name(key);
        assert!(seen.insert(name.clone()));
        let value = match &d.keys.iter().find(|k| k.name == name).unwrap().default {
            Value::Int(_) => Value::Int(raw.parse().unwrap()),
            Value::Bool(_) => Value::Bool(raw.parse().unwrap()),
            Value::Name(_) => Value::Name(quoted_name(raw)),
            Value::List(_) => {
                let items = raw.strip_prefix('[').unwrap().strip_suffix(']').unwrap();
                Value::List(items.split(',').map(|n| Value::Int(n.trim().parse().unwrap())).collect())
            }
            _ => panic!("unknown preset key {name}"),
        };
        set(&mut v, at, name, value);
    }
    assert_eq!(seen.len(), 13);
    let preview: PeriodSeen = v.owner(verbs::PREVIEW, &Nothing {}, at);
    let policy = preview.row.division.policy;
    let seats = pack_lane_economy::policy::SeatCounts {
        pinned: 2,
        unpinned: policy.seat_cap.into(),
        new_ideas: policy.new_idea_slots.into(),
    };
    assert_eq!(policy.check(core_pack_api::rows::scope::Moment(0), seats), Ok(()));
    seat(&mut v, at, project(at), Demand);
    let minted = v.owner::<_, LaneSeen>(verbs::GET, &Nothing {}, at).period.unwrap();
    assert!(minted.minted);
    assert_eq!(minted.row.division.policy, policy);
}

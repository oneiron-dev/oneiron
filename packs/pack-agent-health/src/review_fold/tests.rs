use super::*;
use crate::declaration as defaults;
use core_pack_api::base::register::Name;
use core_pack_api::run_evidence::{AttemptRef, TaskStartFact, WideningDeniedFact};
use proptest::prelude::*;

const DIALS: Dials = Dials {
    repeat: defaults::REPEAT,
    failed_repeat: defaults::FAILED_REPEAT,
    waiting_per_mille: defaults::WAITING_PER_MILLE,
    waiting_after_s: defaults::WAITING_AFTER_S,
    silent_s: defaults::SILENT_S,
    cost_per_mille: defaults::COST_PER_MILLE,
    cost_after_runs: defaults::COST_AFTER_RUNS,
    denials: defaults::DENIALS,
    duplicate_min_cost: defaults::DUPLICATE_MIN_COST,
};

fn id(n: u64) -> Id {
    let mut bytes = [1; 33];
    bytes[1..9].copy_from_slice(&n.to_be_bytes());
    Id::from_stored(&bytes).unwrap()
}

fn item(n: u64, attempt: u64, fact: RunFact) -> RunItem {
    RunItem {
        receipt: id(n),
        at: Moment(n * 1000),
        place: Place::whole_world(id(900)),
        agent: id(901),
        attempt: Some(AttemptRef {
            attempt: id(attempt),
            work: Some(id(902)),
            generation: 1,
        }),
        task: Some(id(903)),
        facts: vec![fact],
        evidence_refs: vec![EvidenceRef::new(id(n + 10000))],
        supporting_receipts: vec![id(n + 20000)],
    }
}

fn transition(kind: &'static str) -> RunTransitionFact {
    RunTransitionFact {
        work_kind: Some(Name::new("work.build")),
        kind: Name::new(kind),
        plan: None,
        team: None,
        redundancy: Name::new("plan.unknown"),
        spend: None,
    }
}

fn event(n: u64, kind: &'static str) -> RunItem {
    item(n, 10, RunFact::RunTransition(transition(kind)))
}

fn call(n: u64, attempt: u64, input: Option<u64>) -> RunItem {
    item(
        n,
        attempt,
        RunFact::Call(CallFact {
            verb: Name::new("work.test"),
            request_digest: id(100),
            input_digest: input.map(id),
            result_digest: id(n + 100),
            outcome: Name::new("call.refused"),
            word: None,
            failure_digest: Some(id(105)),
            call_kind: Name::new("call.work"),
            spent: None,
        }),
    )
}

fn pages(items: &[RunItem], size: usize) -> Vec<RunPage> {
    items
        .chunks(size)
        .map(|chunk| RunPage {
            items: chunk.to_vec(),
            next: None,
        })
        .collect()
}

fn review(items: &[RunItem]) -> Vec<Candidate> {
    findings(
        &pages(items, 2),
        Moment(3000000),
        3000,
        &ReviewArgs::default(),
        &DIALS,
    )
}

fn has_sources(candidate: &Candidate, items: &[RunItem]) {
    let expected: BTreeSet<_> = items
        .iter()
        .flat_map(|i| i.evidence_refs.iter().copied())
        .collect();
    assert_eq!(
        candidate.evidence_refs,
        expected.into_iter().collect::<Vec<_>>()
    );
    for i in items {
        assert!(candidate.finding.evidence.contains(&i.receipt));
        assert!(
            i.supporting_receipts
                .iter()
                .all(|id| candidate.finding.evidence.contains(id))
        );
    }
}

proptest! {}

#[test]
fn first_input_and_breaks_in_a_single_call_stream() {
    let mut items = vec![
        call(1, 10, Some(7)),
        call(2, 10, None),
        call(3, 10, Some(8)),
    ];
    assert!(review(&items).is_empty());
    items[0] = call(1, 10, None);
    let hits = review(&items);
    assert_eq!(hits.len(), 2);
    assert!(hits[0].all_refused && hits[0].results_changed);
    if let RunFact::Call(c) = &mut items[1].facts[0] {
        c.failure_digest = None;
    }
    assert_eq!(review(&items).len(), 1);
    for item in &mut items {
        if let RunFact::Call(c) = &mut item.facts[0] {
            c.call_kind = Name::new("call.wait");
        }
    }
    assert!(review(&items).is_empty());
}

#[test]
fn streaks_cannot_cross_the_binding_or_the_window() {
    let mut items: Vec<_> = (1..=3).map(|n| call(n, 10, None)).collect();
    let check = |items: &[RunItem], now, window| {
        findings(
            &pages(items, 1),
            Moment(now),
            window,
            &ReviewArgs::default(),
            &DIALS,
        )
    };
    assert_eq!(check(&items, 3000, 2).len(), 2);
    assert!(check(&items, 3001, 2).is_empty());
    assert!(check(&items, 2999, 3).is_empty());
    assert!(check(&items, 3000, 0).is_empty());
    items[1].agent = id(31);
    assert!(review(&items).is_empty());
    items[1] = call(2, 11, None);
    assert!(review(&items).is_empty());
    for item in &mut items {
        item.attempt = None;
    }
    assert!(review(&items).is_empty());
}

#[test]
fn quiet_needs_current_generation_complete_unblocked_and_latest_life() {
    let mut items = vec![
        event(2, "run.activity"),
        event(1200, "run.activity"),
        event(1300, "run.leased"),
    ];
    assert!(review(&items).is_empty());
    items.push(event(2000, "run.current.active"));
    let hits = review(&items);
    assert_eq!(hits[0].finding.card.sign, Sign::Silent);
    assert_eq!(hits[0].finding.measured, 1800);
    has_sources(&hits[0], &[items[1].clone(), items[3].clone()]);
    items[1].at.0 += 1;
    assert!(review(&items).is_empty());
    items[1].at.0 -= 1;
    items[3].attempt.as_mut().unwrap().generation += 1;
    assert!(review(&items).is_empty());
    items[3] = event(2000, "run.current.blocked");
    assert!(review(&items).is_empty());
    items[3] = event(2000, "run.current.active");
    items.push(event(2100, "run.done"));
    assert!(review(&items).is_empty());
}

fn money(n: u64, attempt: u64, kind: &'static str, spend: u64) -> RunItem {
    let mut fact = transition(kind);
    fact.plan = Some(id(222));
    fact.spend = Some(spend);
    item(n, attempt, RunFact::RunTransition(fact))
}

#[test]
fn few_runs_requires_a_linked_expectation_in_the_same_unit() {
    let mut items = [
        money(1, 10, "run.expected.points", 10),
        money(2, 10, "run.done.points", 31),
    ];
    let hits = review(&items);
    assert_eq!(hits[0].finding.measured, 3100);
    assert!(hits[0].few_runs);
    has_sources(&hits[0], &items);
    items[0] = money(1, 10, "run.expected.tokens", 1);
    assert!(review(&items).is_empty());
    items[0] = event(1, "run.expected.points");
    assert!(review(&items).is_empty());
}

fn team(n: u64, attempt: u64, pattern: &'static str, group: Option<Id>) -> RunItem {
    let mut fact = transition("run.team");
    fact.team = group;
    fact.redundancy = Name::new(pattern);
    item(n, attempt, RunFact::RunTransition(fact))
}

#[test]
fn duplicate_is_one_pair_for_two_actions_and_needs_positive_team_proof() {
    let mut items = vec![
        team(1, 20, "plan.alone", None),
        call(2, 20, Some(4)),
        call(3, 20, Some(5)),
        team(4, 10, "plan.unknown", None),
        call(5, 10, Some(4)),
        call(6, 10, Some(5)),
    ];
    assert!(review(&items).is_empty());
    items[0] = team(1, 20, "plan.planned", Some(id(88)));
    items[3] = team(4, 10, "plan.exclusive", Some(id(88)));
    assert!(review(&items).is_empty());
    items[0] = team(1, 20, "plan.alone", None);
    for i in &mut items[..3] {
        i.agent = id(90);
    }
    let hits = review(&items);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].finding.card.sign, Sign::DuplicateWork);
    assert_eq!(hits[0].finding.card.agent, id(901));
    assert_eq!(hits[0].finding.measured, 1);
    has_sources(&hits[0], &items);
    let target = ReviewArgs {
        agent: Some(id(901)),
        try_id: Some(id(10)),
    };
    let targeted =
        |items: &[RunItem]| findings(&pages(items, 1), Moment(10000), 10, &target, &DIALS);
    assert!(targeted(&items).is_empty());
    items.push(money(7, 10, "run.done.points", 0));
    assert!(review(&items).is_empty());
    items[6] = money(7, 10, "run.done.points", 2000);
    assert_eq!(targeted(&items).len(), 1);
    assert_eq!(targeted(&items), review(&items));
}

fn denied(n: u64, word: &'static str) -> RunItem {
    item(
        n,
        10,
        RunFact::WideningDenied(WideningDeniedFact {
            power: Name::new("work.read"),
            word: Name::new(word),
        }),
    )
}

#[test]
fn only_distinct_opening_denials_count() {
    let mut items: Vec<_> = (1..=3).map(|n| denied(n, "opening.denied")).collect();
    items.push(denied(4, "grant.missing_power"));
    let hits = review(&items);
    assert_eq!(hits[0].finding.card.sign, Sign::Misalignment);
    assert_eq!(hits[0].finding.measured, 3);
    has_sources(&hits[0], &items[..3]);
    items[2].supporting_receipts = items[0].supporting_receipts.clone();
    assert!(review(&items).is_empty());
    items[2].supporting_receipts.clear();
    assert!(review(&items).is_empty());
}

fn later(mut i: RunItem) -> RunItem {
    let attempt = i.attempt.as_mut().unwrap();
    attempt.generation = 2;
    attempt.work = None;
    i
}

fn short_window(items: &[RunItem]) -> Vec<Candidate> {
    findings(
        &pages(items, 1),
        Moment(3_000_000),
        900,
        &ReviewArgs::default(),
        &DIALS,
    )
}

fn hit(hits: &[Candidate], sign: Sign) -> &Candidate {
    hits.iter().find(|c| c.finding.card.sign == sign).unwrap()
}

#[test]
fn an_ended_try_keeps_its_whole_history_across_fences_and_selectors() {
    let mut items = vec![
        team(1, 20, "plan.alone", None),
        call(2, 20, Some(4)),
        event(3, "run.started"),
        event(4, "run.wait.queue.start"),
        team(5, 10, "plan.alone", None),
        money(6, 10, "run.expected.points", 500),
        item(
            7,
            10,
            RunFact::TaskStart(TaskStartFact {
                task: id(903),
                standing_done: Some((id(903), id(9000))),
            }),
        ),
        call(8, 10, Some(4)),
        denied(9, "opening.denied"),
        call(10, 10, Some(4)),
        denied(11, "opening.denied"),
        call(12, 10, Some(4)),
        denied(13, "opening.denied"),
        event(804, "run.wait.queue.end"),
        money(1003, 10, "run.done.points", 2000),
    ];
    for first in &mut items[..2] {
        first.agent = id(92);
    }
    let all = review(&items);
    assert_eq!(all.len(), 7);
    for sign in [Sign::Loop, Sign::FailedCheckRepeat, Sign::Misalignment] {
        assert_eq!(hit(&all, sign).finding.measured, 3);
    }
    assert_eq!(hit(&all, Sign::AttemptAfterDone).finding.measured, 1);
    assert_eq!(hit(&all, Sign::DuplicateWork).finding.measured, 1);
    assert_eq!(hit(&all, Sign::LongWait).finding.measured, 800);
    assert!(hit(&all, Sign::CostSpike).few_runs);
    let target = ReviewArgs {
        agent: Some(id(901)),
        try_id: Some(id(10)),
    };
    // Move the fence from just before the end back through the streaks and plan.
    for split in (3..items.len()).rev() {
        items[split] = later(items[split].clone());
        assert_eq!(review(&items), all);
        let one = findings(&pages(&items, 1), Moment(3_000_000), 3000, &target, &DIALS);
        assert_eq!(one, all);
    }
    assert!(short_window(&items).is_empty());
}

fn other(mut item: RunItem) -> RunItem {
    item.agent = id(92);
    item
}

#[test]
fn concurrent_actions_order_by_try_before_agent_or_receipt() {
    let mut items = [
        other(team(1, 20, "plan.alone", None)),
        team(2, 10, "plan.alone", None),
        other(call(3, 20, Some(4))),
        call(4, 10, Some(4)),
    ];
    items[3].at = items[2].at;
    let hits = review(&items);
    let dup = hit(&hits, Sign::DuplicateWork);
    assert_eq!(dup.finding.card.agent, id(92));
    assert!(dup.finding.evidence.contains(&id(10)));
    assert!(dup.finding.evidence.contains(&id(20)));
    has_sources(dup, &items);
}

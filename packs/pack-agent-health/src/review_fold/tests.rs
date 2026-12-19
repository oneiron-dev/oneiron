use super::*;
use crate::{cards, declaration as defaults, forms::CardState};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Axis;
use core_pack_api::run_evidence::{TaskStartFact, WideningDeniedFact};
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

proptest! {
    #[test]
    fn page_boundaries_never_change_the_hit_or_its_sources(
        first in 3..18u64, second in 3..18u64, size in 1..10usize,
    ) {
        // The newer hit has the smaller try id. Its counters must travel with its count.
        let mut items: Vec<_> = (1..=first).map(|n| call(n, 9, Some(4))).collect();
        for n in 1..=second {
            let mut next = call(n + first, 8, Some(4));
            if let RunFact::Call(c) = &mut next.facts[0] {
                c.outcome = Name::new("call.applied");
                c.result_digest = id(7);
            }
            items.push(next);
        }
        let hits = findings(
            &pages(&items, size), Moment(3000000), 3000, &ReviewArgs::default(), &DIALS,
        );
        prop_assert_eq!(&hits, &review(&items));
        prop_assert_eq!(hits.len(), 2);
        prop_assert_eq!(hits[0].finding.card.sign, Sign::Loop);
        prop_assert_eq!(hits[1].finding.card.sign, Sign::FailedCheckRepeat);
        for hit in &hits {
            prop_assert_eq!(hit.finding.measured, second as i64);
            prop_assert!(!hit.all_refused && !hit.results_changed);
            has_sources(hit, &items);
        }
    }
}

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
fn waits_are_paired_clipped_and_unioned_in_seconds() {
    let items = [
        event(1, "run.started"),
        event(5, "run.wait.queue.start"),
        event(110, "run.wait.queue.start"),
        event(280, "run.wait.queue.end"),
        event(300, "run.wait.queue.end"),
        event(350, "run.wait.other.start"),
        event(800, "run.done"),
        event(950, "run.wait.other.end"),
        event(960, "run.wait.person.start"),
        event(970, "run.wait.person.end"),
    ];
    let hits = findings(
        &pages(&items, 3),
        Moment(1000000),
        900,
        &ReviewArgs::default(),
        &DIALS,
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].finding.card.sign, Sign::LongWait);
    assert_eq!(hits[0].finding.measured, 650000 / 700);
    assert!(!hits[0].mostly_queue);
    has_sources(&hits[0], &items[..8]);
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
fn targeted_cost_uses_one_other_end_per_try_in_the_same_place_and_unit() {
    let mut items: Vec<_> = (1..=10)
        .map(|n| money(n, n, "run.done.points", n))
        .collect();
    let mut candidate = money(11, 11, "run.done.points", 36);
    candidate.agent = id(42);
    items.push(candidate);
    items.push(money(12, 10, "run.done.points", 10));
    items.push(money(13, 13, "run.done.tokens", 100));
    items.push(money(14, 14, "run.started", 100));
    let mut elsewhere = money(15, 15, "run.done.points", 100);
    elsewhere.place.project = Axis::One(id(20));
    items.push(elsewhere);
    let target = ReviewArgs {
        agent: Some(id(42)),
        try_id: Some(id(11)),
    };
    let hits = findings(&pages(&items, 4), Moment(15000), 20, &target, &DIALS);
    assert_eq!(hits, review(&items));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].finding.card.sign, Sign::CostSpike);
    assert_eq!(hits[0].finding.measured, 4000);
    assert!(!hits[0].few_runs);
    items.remove(9);
    has_sources(&hits[0], &items[..11]);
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

#[test]
fn only_distinct_opening_denials_count() {
    let denied = |n, word| {
        item(
            n,
            10,
            RunFact::WideningDenied(WideningDeniedFact {
                power: Name::new("work.read"),
                word: Name::new(word),
            }),
        )
    };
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

#[test]
fn only_an_actual_new_start_under_standing_done_reopens_the_card() {
    let start = |n, task| {
        let mut i = item(
            n,
            10,
            RunFact::TaskStart(TaskStartFact {
                task: id(903),
                standing_done: Some((id(task), id(9000))),
            }),
        );
        i.attempt = None;
        i
    };
    let mut items = vec![start(1, 903), start(2, 904)];
    let hits = review(&items);
    assert_eq!(hits.len(), 1);
    let finding = &hits[0].finding;
    assert_eq!(finding.card.sign, Sign::AttemptAfterDone);
    assert_eq!((finding.measured, finding.dial), (1, 0));
    assert!(finding.evidence.contains(&id(9000)));
    has_sources(&hits[0], &items[..1]);
    let (mut card, _) = cards::merge(None, finding, &[], false, &[], Moment(3000));
    cards::settle(&mut card, CardState::Confirmed, id(800), Moment(4000));
    let (card, how) = cards::merge(Some(card), finding, &[], false, &[], Moment(5000));
    assert_eq!(how, cards::Merged::Merged);
    assert_eq!(card.state, CardState::Confirmed);
    items.push(start(6, 903));
    let next = review(&items);
    let (_, how) = cards::merge(Some(card), &next[0].finding, &[], false, &[], Moment(7000));
    assert_eq!(how, cards::Merged::Reopened);
}

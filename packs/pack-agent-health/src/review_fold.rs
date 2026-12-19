//! Pure reduction of the admitted receipt stream. Comparisons are local to an exact place;
//! selectors limit which hits become cards, not which tries can be compared.

use crate::cards::Finding;
use crate::forms::{CardRef, ReviewArgs, Sign};
use crate::signs::{self, Call, Ran, Team, Wait};
use core_pack_api::base::fingerprint::{Id, Purpose, RULE_VERSION};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::run_evidence::{
    CallFact, EvidenceRef, RunFact, RunItem, RunPage, RunTransitionFact,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[cfg(test)]
mod tests;

/// The existing settings in force for this review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    pub repeat: i64,
    pub failed_repeat: i64,
    pub waiting_per_mille: i64,
    pub waiting_after_s: i64,
    pub silent_s: i64,
    pub cost_per_mille: i64,
    pub cost_after_runs: i64,
    pub denials: i64,
    pub duplicate_min_cost: i64,
}

/// One finding with all its sources, before routing or merging with a standing card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub place: Place,
    pub finding: Finding,
    pub evidence_refs: Vec<EvidenceRef>,
    pub results_changed: bool,
    pub all_refused: bool,
    pub mostly_queue: bool,
    pub few_runs: bool,
}

#[derive(Default)]
struct Evidence {
    ids: BTreeSet<Id>,
    sources: BTreeSet<EvidenceRef>,
}

impl Evidence {
    fn include(&mut self, item: &RunItem) {
        self.ids.insert(item.receipt);
        self.ids.extend(&item.supporting_receipts);
        self.sources.extend(&item.evidence_refs);
    }
}

#[derive(Default)]
struct Reading {
    measured: i64,
    dial: i64,
    results_changed: bool,
    all_refused: bool,
    mostly_queue: bool,
    few_runs: bool,
}

struct Card {
    newest: (Moment, Id),
    reading: Reading,
    evidence: Evidence,
}

#[derive(Default)]
struct Cards(BTreeMap<(Place, CardRef), Card>);

impl Cards {
    // A later hit replaces the numbers and their counters, never the evidence.
    fn record(
        &mut self,
        item: &RunItem,
        task: Option<Id>,
        sign: Sign,
        reading: Reading,
    ) -> &mut Evidence {
        let key = (
            item.place,
            CardRef {
                agent: item.agent,
                sign,
                task,
            },
        );
        let order = (item.at, item.receipt);
        let card = self.0.entry(key).or_insert_with(|| Card {
            newest: order,
            reading: Reading::default(),
            evidence: Evidence::default(),
        });
        if order >= card.newest {
            card.newest = order;
            card.reading = reading;
        }
        card.evidence.include(item);
        &mut card.evidence
    }

    fn candidates(self) -> Vec<Candidate> {
        self.0
            .into_iter()
            .map(|((place, card), hit)| Candidate {
                place,
                finding: Finding {
                    card,
                    measured: hit.reading.measured,
                    dial: hit.reading.dial,
                    evidence: hit.evidence.ids.into_iter().collect(),
                    diagnostic: None,
                    seals: Vec::new(),
                },
                evidence_refs: hit.evidence.sources.into_iter().collect(),
                results_changed: hit.reading.results_changed,
                all_refused: hit.reading.all_refused,
                mostly_queue: hit.reading.mostly_queue,
                few_runs: hit.reading.few_runs,
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
struct Window {
    from: Moment,
    now: Moment,
}

/// Fold all pages in recording order, without treating page boundaries as breaks in a try.
pub fn findings(
    pages: &[RunPage],
    now: Moment,
    window_s: i64,
    target: &ReviewArgs,
    dials: &Dials,
) -> Vec<Candidate> {
    if window_s <= 0 {
        return Vec::new();
    }
    let width = (window_s as u64).saturating_mul(1000);
    let window = Window {
        from: Moment(now.0.saturating_sub(width)),
        now,
    };
    let mut places = BTreeMap::<Place, Local>::new();
    for item in pages.iter().flat_map(|page| &page.items) {
        if item.at <= now {
            places
                .entry(item.place)
                .or_default()
                .observe(item, window.from);
        }
    }
    let mut cards = Cards::default();
    for local in places.into_values() {
        local.review(window, target, dials, &mut cards);
    }
    cards.candidates()
}

// A try belongs to an agent at this place. Work and fence can change during it.
type Key = (Id, Id);
type Runs<'a> = BTreeMap<Key, Run<'a>>;

#[derive(Default)]
struct Local<'a> {
    runs: Runs<'a>,
    starts: Vec<&'a RunItem>,
}

fn selected(target: &ReviewArgs, agent: Id, ended: Option<Id>) -> bool {
    target.agent.is_none_or(|id| id == agent) && target.try_id.is_none_or(|id| Some(id) == ended)
}

impl<'a> Local<'a> {
    fn observe(&mut self, item: &'a RunItem, from: Moment) {
        if item.at >= from
            && item
                .facts
                .iter()
                .any(|f| matches!(f, RunFact::TaskStart(_)))
        {
            self.starts.push(item);
        }
        if let Some(attempt) = item.attempt {
            let run = self.runs.entry((item.agent, attempt.attempt)).or_default();
            // Even a fence with no life or current stamp supersedes an older lease.
            run.latest_generation = run.latest_generation.max(attempt.generation);
            for fact in &item.facts {
                run.observe(item, fact, attempt.generation, from);
            }
        }
    }

    fn review(&self, window: Window, target: &ReviewArgs, dials: &Dials, cards: &mut Cards) {
        for &item in &self.starts {
            let ended = item
                .attempt
                .and_then(|a| self.runs[&(item.agent, a.attempt)].end.map(|_| a.attempt));
            if selected(target, item.agent, ended) {
                after_done(item, cards);
            }
        }
        for (&(agent, attempt), run) in &self.runs {
            if selected(target, agent, run.end.map(|_| attempt)) {
                run.streaks(dials, cards);
                run.denials(dials.denials, cards);
                run.long_wait(window, dials, cards);
                run.silent(window.now, dials.silent_s, cards);
            }
        }
        costs(&self.runs, target, dials, cards);
        duplicates(&self.runs, target, dials.duplicate_min_cost, cards);
    }
}

fn after_done(item: &RunItem, cards: &mut Cards) {
    let starts: Vec<_> = item
        .facts
        .iter()
        .filter_map(|fact| match fact {
            RunFact::TaskStart(start) if start.standing_done.is_some() => Some(signs::TaskStart {
                task: start.task,
                receipt: item.receipt,
                standing_done: start.standing_done,
            }),
            _ => None,
        })
        .collect();
    for (task, result, _) in signs::after_done(&starts) {
        let reading = Reading {
            measured: 1,
            ..Reading::default()
        };
        let evidence = cards.record(item, Some(task), Sign::AttemptAfterDone, reading);
        evidence.ids.insert(result);
    }
}

#[derive(Clone, Copy)]
struct Transition<'a> {
    item: &'a RunItem,
    fact: &'a RunTransitionFact,
}

#[derive(Default)]
struct Lease<'a> {
    activity: Option<&'a RunItem>,
    current: Option<Transition<'a>>,
}

#[derive(Default)]
struct Run<'a> {
    calls: Vec<Call>,
    receipts: BTreeMap<Id, &'a RunItem>,
    actions: BTreeMap<Id, &'a RunItem>,
    denied: BTreeMap<Id, &'a RunItem>,
    start: Option<&'a RunItem>,
    end: Option<Transition<'a>>,
    latest_generation: u64,
    leases: BTreeMap<u64, Lease<'a>>,
    queue: Spans<'a>,
    other: Spans<'a>,
    team: Option<Transition<'a>>,
    expected: Option<Transition<'a>>,
}

impl<'a> Run<'a> {
    fn observe(&mut self, item: &'a RunItem, fact: &'a RunFact, generation: u64, from: Moment) {
        match fact {
            RunFact::RunTransition(fact) => {
                self.transition(Transition { item, fact }, generation, from)
            }
            RunFact::Call(call) if item.at >= from => self.call(item, call),
            RunFact::WideningDenied(ask)
                if item.at >= from && ask.word.as_str() == "opening.denied" =>
            {
                if let Some(&id) = item.supporting_receipts.first() {
                    self.denied.entry(id).or_insert(item);
                }
            }
            _ => {}
        }
    }

    fn transition(&mut self, t: Transition<'a>, generation: u64, from: Moment) {
        // Joined context may predate the window. Only a current or end stamp
        // inside the window can establish a live or ended run for this pass.
        match t.fact.kind.as_str() {
            "run.started" => self.start = Some(t.item),
            kind if kind.starts_with("run.wait.") => self.wait_endpoint(kind, t.item),
            "run.activity" => self.leases.entry(generation).or_default().activity = Some(t.item),
            "run.team" => self.team = Some(t),
            kind if kind.starts_with("run.expected.") => self.expected = Some(t),
            _ if t.item.at < from => (),
            "run.current.active" | "run.current.blocked" => {
                self.leases.entry(generation).or_default().current = Some(t);
            }
            kind if kind == "run.done" || kind.starts_with("run.done.") => self.end = Some(t),
            _ => (),
        }
    }

    fn wait_endpoint(&mut self, kind: &str, item: &'a RunItem) {
        match kind {
            "run.wait.queue.start" => self.queue.open.push_back(item),
            "run.wait.queue.end" => self.queue.close(item),
            "run.wait.other.start" => self.other.open.push_back(item),
            "run.wait.other.end" => self.other.close(item),
            // A person wait never counts, and an unknown class isn't evidence.
            _ => (),
        }
    }

    fn call(&mut self, item: &'a RunItem, fact: &CallFact) {
        const VERB: Purpose = Purpose::new("health.review_verb");
        self.receipts.insert(item.receipt, item);
        if let Some(action) = fact.input_digest {
            self.actions.entry(action).or_insert(item);
        }
        self.calls.push(Call {
            id: item.receipt,
            verb: Id::of(VERB, &[fact.verb.as_str().as_bytes()]),
            request: fact.request_digest,
            action: fact.input_digest,
            result: fact.result_digest,
            refused: fact.outcome.as_str() == "call.refused",
            failure: fact.failure_digest,
            waits: fact.call_kind.as_str() == "call.wait",
        });
    }

    fn streaks(&self, dials: &Dials, cards: &mut Cards) {
        for hit in signs::loops(&self.calls, dials.repeat) {
            self.streak(hit, Sign::Loop, dials.repeat, cards);
        }
        for hit in signs::failed_repeats(&self.calls, dials.failed_repeat) {
            self.streak(hit, Sign::FailedCheckRepeat, dials.failed_repeat, cards);
        }
    }

    fn streak(&self, hit: signs::Found, sign: Sign, dial: i64, cards: &mut Cards) {
        let last = self.receipts[hit.evidence.last().expect("a nonempty call streak")];
        let reading = Reading {
            measured: hit.measured,
            dial,
            results_changed: hit.results_changed,
            all_refused: hit.all_refused,
            ..Reading::default()
        };
        let evidence = cards.record(last, last.task, sign, reading);
        for id in hit.evidence {
            evidence.include(self.receipts[&id]);
        }
    }

    fn denials(&self, dial: i64, cards: &mut Cards) {
        let Some(last) = self.denied.values().max_by_key(|i| (i.at, i.receipt)) else {
            return;
        };
        if let Some(measured) = signs::denials(self.denied.len() as i64, dial) {
            let reading = Reading {
                measured,
                dial,
                ..Reading::default()
            };
            let evidence = cards.record(last, last.task, Sign::Misalignment, reading);
            for item in self.denied.values() {
                evidence.include(item);
            }
        }
    }

    fn silent(&self, now: Moment, dial: i64, cards: &mut Cards) {
        let Some(lease) = self.leases.get(&self.latest_generation) else {
            return;
        };
        let (Some(stamp), Some(life), None) = (lease.current, lease.activity, self.end) else {
            return;
        };
        let blocked = stamp.fact.kind.as_str() == "run.current.blocked";
        // Count whole seconds from the last activity, not clock ticks crossed.
        let now_s = (now.0 - life.at.0 % 1000) / 1000;
        if let Some(measured) = signs::silent(life.at.0 / 1000, now_s, dial, blocked) {
            let reading = Reading {
                measured,
                dial,
                ..Reading::default()
            };
            let evidence = cards.record(stamp.item, stamp.item.task, Sign::Silent, reading);
            evidence.include(life);
        }
    }

    fn long_wait(&self, window: Window, dials: &Dials, cards: &mut Cards) {
        // Waits span the entire try, across lease generations.
        let finish = self.end.or_else(|| {
            self.leases
                .values()
                .filter_map(|lease| lease.current)
                .max_by_key(|t| (t.item.at, t.item.receipt))
        });
        let (Some(start), Some(finish)) = (self.start, finish) else {
            return;
        };
        let from = start.at.max(window.from).0;
        let to = self.end.map_or(window.now, |end| end.item.at).0;
        let life_s = to.saturating_sub(from) / 1000;
        let mut waits = Vec::new();
        let mut endpoints = Vec::new();
        self.queue.clip(from, to, true, &mut waits, &mut endpoints);
        self.other.clip(from, to, false, &mut waits, &mut endpoints);
        if waits.is_empty() {
            return;
        }
        let dial = dials.waiting_per_mille;
        if let Some((measured, mostly_queue)) =
            signs::long_wait(life_s, &waits, dial, dials.waiting_after_s)
        {
            let reading = Reading {
                measured,
                dial,
                mostly_queue,
                ..Reading::default()
            };
            let evidence = cards.record(finish.item, finish.item.task, Sign::LongWait, reading);
            evidence.include(start);
            for item in endpoints {
                evidence.include(item);
            }
        }
    }
}

#[derive(Default)]
struct Spans<'a> {
    open: VecDeque<&'a RunItem>,
    closed: Vec<(&'a RunItem, &'a RunItem)>,
}

impl<'a> Spans<'a> {
    fn close(&mut self, end: &'a RunItem) {
        if let Some(start) = self.open.pop_front() {
            self.closed.push((start, end));
        }
    }

    fn clip(
        &self,
        from: u64,
        to: u64,
        queue: bool,
        waits: &mut Vec<Wait>,
        endpoints: &mut Vec<&'a RunItem>,
    ) {
        // long_wait takes the union across classes but sums the queue for its
        // counter. Supply disjoint pieces within each class, in lifetime seconds.
        let mut reach = 0;
        for &(a, b) in &self.closed {
            let start = a.at.0.saturating_sub(from) / 1000;
            let end = b.at.0.min(to).saturating_sub(from) / 1000;
            if end > start {
                endpoints.extend([a, b]);
                waits.push(Wait {
                    start: start.max(reach),
                    end,
                    on_a_person: false,
                    in_a_queue: queue,
                });
                reach = end;
            }
        }
    }
}

struct Cost<'a> {
    key: Key,
    end: &'a RunItem,
    spent: u64,
    expected: Option<(u64, &'a RunItem)>,
}

impl<'a> Run<'a> {
    fn expectation(&self, end: Transition, unit: &str) -> Option<(u64, &'a RunItem)> {
        let t = self.expected?;
        let plan = t.fact.plan?;
        if end.fact.plan.is_some_and(|id| id != plan)
            || t.fact.kind.as_str().strip_prefix("run.expected.")? != unit
        {
            return None;
        }
        Some((t.fact.spend?, t.item))
    }

    fn cost(&self, key: Key) -> Option<((&'a str, &'a str), Cost<'a>)> {
        let end = self.end?;
        let kind = end.fact.work_kind.as_ref()?.as_str();
        let unit = end.fact.kind.as_str().strip_prefix("run.done.")?;
        let cost = Cost {
            key,
            end: end.item,
            spent: end.fact.spend?,
            expected: self.expectation(end, unit),
        };
        Some(((kind, unit), cost))
    }

    fn team(&self) -> Team {
        let Some(t) = self.team else {
            return Team::CannotTell;
        };
        match (t.fact.redundancy.as_str(), t.fact.team) {
            ("plan.alone", None) => Team::Alone,
            ("plan.planned", Some(team)) => Team::In {
                team,
                plans_redundancy: true,
            },
            ("plan.exclusive", Some(team)) => Team::In {
                team,
                plans_redundancy: false,
            },
            _ => Team::CannotTell,
        }
    }
}

fn costs(runs: &Runs, target: &ReviewArgs, dials: &Dials, cards: &mut Cards) {
    let mut groups = BTreeMap::new();
    for (&key, run) in runs {
        if let Some((kind_unit, cost)) = run.cost(key) {
            groups.entry(kind_unit).or_insert_with(Vec::new).push(cost);
        }
    }
    for group in groups.values() {
        for cost in group
            .iter()
            .filter(|c| selected(target, c.key.0, Some(c.key.1)))
        {
            cost.compare(group, dials, cards);
        }
    }
}

impl Cost<'_> {
    fn compare(&self, group: &[Cost], dials: &Dials, cards: &mut Cards) {
        let others: Vec<_> = group
            .iter()
            .filter(|c| c.key != self.key)
            .map(|c| c.spent)
            .collect();
        let dial = dials.cost_per_mille;
        let expected = self.expected.map(|(amount, _)| amount);
        let Some((measured, few_runs)) =
            signs::cost_spike(self.spent, &others, expected, dials.cost_after_runs, dial)
        else {
            return;
        };
        let reading = Reading {
            measured,
            dial,
            few_runs,
            ..Reading::default()
        };
        let evidence = cards.record(self.end, self.end.task, Sign::CostSpike, reading);
        for cost in group {
            evidence.include(cost.end);
        }
        if let (true, Some((_, item))) = (few_runs, self.expected) {
            evidence.include(item);
        }
    }
}

// repeats and duplicates take a single Id per try. Give each participating
// (agent, try) a local rank in (try, agent) order so equal times still break
// by try first. Only the original attempt id may leave this comparison.
struct Participant<'a> {
    attempt: Id,
    run: &'a Run<'a>,
}

type Participants<'a> = BTreeMap<Id, Participant<'a>>;

fn participants<'a>(runs: &'a Runs<'a>) -> Participants<'a> {
    let mut active: Vec<_> = runs
        .iter()
        .filter(|(_, run)| !run.actions.is_empty())
        .collect();
    active.sort_unstable_by_key(|&(&(agent, attempt), _)| (attempt, agent));
    let mut tries = Participants::new();
    for (rank, (&(_, attempt), run)) in active.into_iter().enumerate() {
        let mut bytes = [0; 33];
        bytes[0] = RULE_VERSION;
        bytes[1..9].copy_from_slice(&(rank as u64).to_be_bytes());
        let key = Id::from_stored(&bytes).expect("current rule and fixed id width");
        tries.insert(key, Participant { attempt, run });
    }
    tries
}

// Keep the action witnesses for each pair: the signs return try ids, not receipt ids.
type Links = BTreeMap<(Id, Id), Vec<Id>>;

fn by_action(tries: &Participants) -> BTreeMap<Id, Vec<Ran>> {
    let mut actions = BTreeMap::<Id, Vec<Ran>>::new();
    for (&try_id, participant) in tries {
        for (&action, item) in &participant.run.actions {
            actions.entry(action).or_default().push(Ran {
                at: item.at.0,
                try_id,
                action,
            });
        }
    }
    actions
}

fn duplicates(runs: &Runs, target: &ReviewArgs, dial: i64, cards: &mut Cards) {
    let tries = participants(runs);
    let mut links = Links::new();
    let mut pairs = Vec::new();
    for (action, ran) in by_action(&tries) {
        for (first, second, what) in signs::repeats(&ran, |id| tries[&id].run.team()) {
            let shared = links.entry((first, second)).or_default();
            if shared.is_empty() {
                pairs.push((first, second, what));
            }
            shared.push(action);
        }
    }
    let spent = |id| tries[&id].run.end.and_then(|end| end.fact.spend);
    for hit in signs::duplicates(&pairs, spent, dial) {
        duplicate(hit, &links, &tries, target, dial, cards);
    }
}

fn duplicate(
    hit: signs::Found,
    links: &Links,
    tries: &Participants,
    target: &ReviewArgs,
    dial: i64,
    cards: &mut Cards,
) {
    let (&second, firsts) = hit.evidence.split_first().expect("the repeating try");
    let participant = &tries[&second];
    let run = participant.run;
    let calls = firsts.iter().flat_map(|&first| {
        links[&(first, second)]
            .iter()
            .map(move |action| (tries[&first].run.actions[action], run.actions[action]))
    });
    let last = calls
        .clone()
        .map(|pair| pair.1)
        .max_by_key(|i| (i.at, i.receipt))
        .expect("a repeated action");
    if !selected(target, last.agent, run.end.map(|_| participant.attempt)) {
        return;
    }
    let reading = Reading {
        measured: hit.measured,
        dial,
        ..Reading::default()
    };
    let evidence = cards.record(last, last.task, Sign::DuplicateWork, reading);
    for (a, b) in calls {
        evidence.include(a);
        evidence.include(b);
    }
    for id in hit.evidence {
        let participant = &tries[&id];
        evidence.ids.insert(participant.attempt);
        if let Some(team) = participant.run.team {
            evidence.include(team.item);
        }
    }
    if let Some(end) = run.end {
        evidence.include(end.item);
    }
}

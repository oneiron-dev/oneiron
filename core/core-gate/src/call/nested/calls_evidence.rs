//! Typed run-evidence boundary for pack bodies (`CoreCalls::run_evidence` and
//! `CoreCalls::bind_run_source`), gated by the explicit `gate.read_run_evidence` power
//! (`core_decls::grant::powers::READ_RUN_EVIDENCE`), caller view/sight/narrowing, and Memory's
//! erase-only lineage bind (`ActMemory::bind_goes_with`).

use super::{CallSource, GateCalls};
use crate::commit::run_measure::{ProducerMeasure, RunMeasure, SourceWitness, TryBinding};
use crate::judge::{self, ProvedActor};
use crate::types::ReadState;
use crate::view::NarrowedView;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::run_evidence::{
    AttemptRef, CallFact, EvidenceRef, RunFact, RunItem, RunPage, RunTransitionFact, RunWindow,
    TaskStartFact, WideningDeniedFact,
};
use core_rows::scope::Place;
use core_rows::store::{Batch, RowKey, View};
use core_run::activity::Life;
use std::collections::{BTreeMap, BTreeSet};

const RUN_EVIDENCE_PAGE: usize = core_pack_api::MODELS_OF_ACTS_PAGE;
const PURPOSE_EVIDENCE_DEP: Purpose = Purpose::new("gate.run_measure.dep_key");

fn no_receipt_read() -> Refusal {
    Refusal::new(
        core_pack_api::words::NO_RECEIPT_READ,
        "this act lacks the gate.read_run_evidence power",
    )
}

fn evidence_ref_id(key: &RowKey) -> Id {
    Id::of(
        PURPOSE_EVIDENCE_DEP,
        &[key.table.as_str().as_bytes(), &key.key],
    )
}

fn life_name(life: Life) -> Name {
    match life {
        Life::Unknown => Name::new("run.unknown"),
        Life::Ready => Name::new("run.ready"),
        Life::Claimed => Name::new("run.claimed"),
        Life::Running => Name::new("run.running"),
        Life::PersonWait => Name::new("run.person_wait"),
        Life::OtherWait => Name::new("run.other_wait"),
        Life::Stopping => Name::new("run.stopping"),
        Life::Unconfirmed => Name::new("run.unconfirmed"),
        Life::GivenBack => Name::new("run.given_back"),
        Life::Done => Name::new("run.done"),
        Life::Failed => Name::new("run.failed"),
        Life::Lapsed => Name::new("run.lapsed"),
        Life::Revoked => Name::new("run.revoked"),
        Life::Cancelled => Name::new("run.cancelled"),
        Life::StoodDown => Name::new("run.stood_down"),
        Life::WrittenOff => Name::new("run.written_off"),
    }
}

fn carried_actor<G: CallSource>(calls: &GateCalls<'_, G>) -> ProvedActor {
    let mut chain = calls.chain.clone();
    if let Some(calling) = &calls.calling {
        let h = judge::pack_holder(calling);
        if !chain.contains(&h) {
            chain.push(h);
        }
    }
    let first = chain.first().copied().unwrap_or(calls.header.act.actor);
    ProvedActor::Carried {
        outer: calls.outer,
        first,
        chain,
        owner_grade: calls.of_first.owner_grade,
        sign_in_alone: calls.of_first.sign_in_alone,
    }
}

fn may_read_run_evidence_at<G: CallSource>(
    calls: &GateCalls<'_, G>,
    read: &ReadState,
    verb_decl: &core_pack_api::VerbDecl,
    actor: &ProvedActor,
    place: &Place,
) -> bool {
    if judge::judge_power_under(
        read,
        verb_decl,
        &core_decls::grant::powers::READ_RUN_EVIDENCE,
        core_decls::grant::Reach::At(*place),
        actor,
        None,
        place,
    )
    .is_err()
    {
        return false;
    }
    if let Some(cut_ref) = &calls.run_cut {
        let key =
            super::super::run_cut::record_key(core_run::WorkId(cut_ref.work), cut_ref.opening_act);
        let Some(record) = read
            .snapshot
            .get(&key)
            .and_then(|row| row.read::<super::super::run_cut::RunCutRecord>())
        else {
            return false;
        };
        if record.binding != cut_ref.binding {
            return false;
        }
        if let Some(powers) = &record.powers
            && !powers.contains(&core_decls::grant::powers::READ_RUN_EVIDENCE)
        {
            return false;
        }
        if let Some(places) = &record.cut.places
            && !places.iter().any(|allowed| place.is_inside(allowed))
        {
            return false;
        }
    }
    true
}

struct SightCtx<'a> {
    read: &'a ReadState,
    act_view: &'a NarrowedView,
    readers_cover_place: &'a dyn Fn(&Place) -> bool,
    pack: &'a Name,
}

fn key_visible_and_bindable(
    sight: &SightCtx<'_>,
    key: &RowKey,
    fallback_place: Place,
    required_live: bool,
    depth: u8,
) -> (bool, Option<RowKey>) {
    if depth > 2 {
        return (false, None);
    }
    if key.table == core_memory::TABLE_GOES_WITH {
        let Ok((named, rest)) = postcard::take_from_bytes::<RowKey>(&key.key) else {
            return (false, None);
        };
        let Ok(entity) = postcard::from_bytes::<RowKey>(rest) else {
            return (false, None);
        };
        let (v1, _) =
            key_visible_and_bindable(sight, &named, fallback_place, required_live, depth + 1);
        let (v2, _) =
            key_visible_and_bindable(sight, &entity, fallback_place, required_live, depth + 1);
        return (v1 && v2, None);
    }
    if let Some(target) = core_memory::row_of_side_key(key) {
        let (vis, _) =
            key_visible_and_bindable(sight, &target, fallback_place, required_live, depth + 1);
        return (vis, None);
    }
    let Some(stored) = sight.read.snapshot.get(key) else {
        if required_live {
            return (false, None);
        }
        return ((sight.readers_cover_place)(&fallback_place), None);
    };
    if !(sight.readers_cover_place)(&stored.place) {
        return (false, None);
    }
    if core_memory::shapes::is_content_table(&key.table) {
        if sight.act_view.get(key).is_some() {
            let bindable = (key.table != core_memory::shapes::TABLE_DOCUMENT).then(|| key.clone());
            (true, bindable)
        } else {
            (false, None)
        }
    } else if core_rows::store::core_only_table(&key.table).is_some() {
        (stored.readers.is_none(), None)
    } else {
        match sight.read.tables.kinds.owner_of(&stored.kind) {
            Some(owner) if owner == sight.pack => {
                if sight.act_view.get(key).is_some() {
                    (true, Some(key.clone()))
                } else {
                    (false, None)
                }
            }
            Some(owner) => {
                if sight
                    .act_view
                    .get_as_pack_if(owner, key, |_| true)
                    .is_some()
                {
                    let bindable = sight.act_view.get(key).is_some().then(|| key.clone());
                    (true, bindable)
                } else {
                    (false, None)
                }
            }
            None => (false, None),
        }
    }
}

fn measure_bindable_sources(sight: &SightCtx<'_>, deps: &[SourceWitness]) -> Option<Vec<RowKey>> {
    let mut bindable = Vec::new();
    let mut seen = BTreeSet::new();
    for dep in deps {
        let (visible, source) =
            key_visible_and_bindable(sight, &dep.key, dep.place, dep.required_live, 0);
        if !visible {
            return None;
        }
        if let Some(src) = source
            && seen.insert(src.clone())
        {
            bindable.push(src);
        }
    }
    Some(bindable)
}

fn project_run_item(measure: &RunMeasure, bindable_sources: &[RowKey]) -> RunItem {
    let task = measure
        .try_binding
        .as_ref()
        .and_then(|t| t.task)
        .or_else(|| {
            measure.producer_facts.iter().find_map(|pf| match pf {
                ProducerMeasure::Task { task, .. } => Some(*task),
                ProducerMeasure::Start { task, .. }
                | ProducerMeasure::Finish { task, .. }
                | ProducerMeasure::Plan { task, .. } => *task,
            })
        });
    let attempt: Option<AttemptRef> = measure
        .try_binding
        .as_ref()
        .map(TryBinding::attempt_ref)
        .or_else(|| {
            measure.producer_facts.iter().find_map(|pf| match pf {
                ProducerMeasure::Task { attempt, .. } => *attempt,
                ProducerMeasure::Start { attempt, .. }
                | ProducerMeasure::Finish { attempt, .. } => Some(*attempt),
                ProducerMeasure::Plan { .. } => None,
            })
        });
    let mut facts = Vec::new();
    if let Some(cm) = &measure.call_measure {
        facts.push(RunFact::Call(CallFact {
            verb: cm.verb.clone(),
            request_digest: cm.request_digest,
            input_digest: cm.input_digest,
            result_digest: cm.result_digest,
            outcome: cm.outcome.as_name(),
            word: cm.word.clone(),
            failure_digest: cm.failure_digest,
            call_kind: cm.call_kind.as_name(),
            spent: cm.spent,
        }));
    }
    let mut transition_plans = BTreeSet::new();
    for t in &measure.transitions {
        if let Some(plan) = t.plan {
            transition_plans.insert(plan);
        }
        facts.push(RunFact::RunTransition(RunTransitionFact {
            work_kind: t.work_kind.clone(),
            kind: life_name(t.life),
            plan: t.plan,
            team: t.team.team,
            redundancy: t.team.redundancy.as_name(),
            spend: t.expected_spend.as_ref().map(|e| e.amount),
        }));
    }
    if let Some(od) = &measure.opening_denial {
        facts.push(RunFact::WideningDenied(WideningDeniedFact {
            power: od.key.clone(),
            word: od.word.clone(),
        }));
    }
    for pf in &measure.producer_facts {
        match pf {
            ProducerMeasure::Start {
                task: Some(task),
                standing_done,
                ..
            } => {
                facts.push(RunFact::TaskStart(TaskStartFact {
                    task: *task,
                    standing_done: *standing_done,
                }));
            }
            ProducerMeasure::Plan {
                plan,
                team,
                expected_spend,
                ..
            } if !transition_plans.contains(plan) => {
                facts.push(RunFact::RunTransition(RunTransitionFact {
                    work_kind: None,
                    kind: Name::new("run.plan"),
                    plan: Some(*plan),
                    team: team.team,
                    redundancy: team.redundancy.as_name(),
                    spend: expected_spend.as_ref().map(|e| e.amount),
                }));
            }
            ProducerMeasure::Task { .. }
            | ProducerMeasure::Start { task: None, .. }
            | ProducerMeasure::Finish { .. }
            | ProducerMeasure::Plan { .. } => {}
        }
    }
    let evidence_refs = bindable_sources
        .iter()
        .map(|key| EvidenceRef::new(evidence_ref_id(key)))
        .collect();
    let supporting_receipts = measure.supporting_receipts.iter().map(|r| r.0).collect();
    RunItem {
        receipt: measure.receipt.0,
        at: measure.at,
        agent: measure.proof.agent,
        place: measure.place,
        task,
        attempt,
        facts,
        evidence_refs,
        supporting_receipts,
    }
}

pub(super) fn run_evidence<G: CallSource>(
    calls: &GateCalls<'_, G>,
    ask: &RunWindow,
) -> Result<RunPage, Refusal> {
    if let Some(refusal) = calls.stopped.borrow().clone() {
        return Err(refusal);
    }
    let read = {
        let gate = calls.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        gate.state(calls.times)
    };
    let Some(verb_decl) = read
        .verbs
        .get(&calls.header.act.verb)
        .map(|v| &v.entry.decl)
    else {
        return Err(no_receipt_read());
    };
    let actor = carried_actor(calls);
    if !may_read_run_evidence_at(calls, &read, verb_decl, &actor, &calls.place) {
        return Err(no_receipt_read());
    }
    if ask.from > ask.to {
        return Ok(RunPage::default());
    }
    let mut candidates: Vec<RunMeasure> = read
        .snapshot
        .scan(&crate::kinds::TABLE_RUN_MEASURE, b"")
        .into_iter()
        .filter_map(|(_, row)| row.read::<RunMeasure>())
        .filter(|m| {
            m.at >= ask.from
                && m.at <= ask.to
                && ask.after.is_none_or(|after| (m.at, m.receipt.0) > after)
                && (calls.header.readers_cover_place)(&m.place)
                && may_read_run_evidence_at(calls, &read, verb_decl, &actor, &m.place)
        })
        .collect();
    candidates.sort_by_key(|m| (m.at, m.receipt.0));

    let sight = SightCtx {
        read: &read,
        act_view: calls.header.memory.act_view(),
        readers_cover_place: &*calls.header.readers_cover_place,
        pack: &calls.pack,
    };
    let mut items = Vec::new();
    let mut next = None;
    for measure in &candidates {
        let Some(bindable) = measure_bindable_sources(&sight, &measure.dependencies) else {
            continue;
        };
        if items.len() == RUN_EVIDENCE_PAGE {
            next = items.last().map(|last: &RunItem| (last.at, last.receipt));
            break;
        }
        items.push(project_run_item(measure, &bindable));
    }
    Ok(RunPage { items, next })
}

pub(super) fn bind_run_source<G: CallSource>(
    calls: &GateCalls<'_, G>,
    anchor: &RowKey,
    refs: &[EvidenceRef],
) -> Result<Batch, Refusal> {
    if let Some(refusal) = calls.stopped.borrow().clone() {
        return Err(refusal);
    }
    let read = {
        let gate = calls.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        gate.state(calls.times)
    };
    let Some(verb_decl) = read
        .verbs
        .get(&calls.header.act.verb)
        .map(|v| &v.entry.decl)
    else {
        return Err(no_receipt_read());
    };
    let actor = carried_actor(calls);
    if !may_read_run_evidence_at(calls, &read, verb_decl, &actor, &calls.place) {
        return Err(no_receipt_read());
    }
    if refs.is_empty() {
        return calls.header.memory.bind_goes_with(anchor, &[]);
    }

    let wanted: BTreeSet<Id> = refs.iter().map(|r| r.id()).collect();
    let sight = SightCtx {
        read: &read,
        act_view: calls.header.memory.act_view(),
        readers_cover_place: &*calls.header.readers_cover_place,
        pack: &calls.pack,
    };
    let mut resolved: BTreeMap<Id, RowKey> = BTreeMap::new();
    for (_, row) in read.snapshot.scan(&crate::kinds::TABLE_RUN_MEASURE, b"") {
        let Some(measure) = row.read::<RunMeasure>() else {
            continue;
        };
        if !(calls.header.readers_cover_place)(&measure.place)
            || !may_read_run_evidence_at(calls, &read, verb_decl, &actor, &measure.place)
        {
            continue;
        }
        let mut matched_any = false;
        for dep in &measure.dependencies {
            if wanted.contains(&evidence_ref_id(&dep.key)) {
                matched_any = true;
                break;
            }
        }
        if !matched_any {
            continue;
        }
        let Some(bindable) = measure_bindable_sources(&sight, &measure.dependencies) else {
            continue;
        };
        for src in bindable {
            let id = evidence_ref_id(&src);
            if wanted.contains(&id) {
                resolved.entry(id).or_insert(src);
            }
        }
        if resolved.len() == wanted.len() {
            break;
        }
    }

    let mut rows = Vec::with_capacity(refs.len());
    let mut seen = BTreeSet::new();
    for r in refs {
        let Some(key) = resolved.get(&r.id()) else {
            return Err(Refusal::new(
                core_memory::words::NOT_SHOWN,
                "no backing evidence source stands for this reference",
            ));
        };
        if seen.insert(key.clone()) {
            rows.push(key.clone());
        }
    }
    calls.header.memory.bind_goes_with(anchor, &rows)
}

macro_rules! overrides {
    () => {
        fn run_evidence(
            &self,
            ask: &core_pack_api::run_evidence::RunWindow,
        ) -> Result<core_pack_api::run_evidence::RunPage, Refusal> {
            calls_evidence::run_evidence(self, ask)
        }

        fn bind_run_source(
            &self,
            anchor: &RowKey,
            refs: &[core_pack_api::run_evidence::EvidenceRef],
        ) -> Result<Batch, Refusal> {
            calls_evidence::bind_run_source(self, anchor, refs)
        }
    };
}
pub(super) use overrides;

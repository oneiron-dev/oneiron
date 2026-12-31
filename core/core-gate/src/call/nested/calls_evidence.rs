//! Typed run-evidence boundary for pack bodies (`CoreCalls::run_evidence` and
//! `CoreCalls::bind_run_source`), gated by the explicit `gate.read_run_evidence` power
//! (`core_decls::grant::powers::READ_RUN_EVIDENCE`), caller view/sight/narrowing, and Memory's
//! erase-only lineage bind (`ActMemory::bind_goes_with`).

use super::{CallSource, GateCalls};
use crate::commit::run_measure::{
    ProducerMeasure, RunMeasure, StoredRunMeasure, TryBinding, decode_stored_measure,
};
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
        calls.for_whom,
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
    may_read_evidence: &'a dyn Fn(&Place) -> bool,
    pack: &'a Name,
}

#[derive(Clone, Debug)]
enum RecordOp {
    Get(RowKey),
    GetAsPack { pack: Name, key: RowKey },
}

struct ProbedMeasure {
    bindable: Vec<RowKey>,
    records: Vec<RecordOp>,
}

fn probe_key_visible_and_bindable(
    sight: &SightCtx<'_>,
    key: &RowKey,
    fallback_place: Place,
    required_live: bool,
    depth: u8,
    records: &mut Vec<RecordOp>,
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
        let (v1, _) = probe_key_visible_and_bindable(
            sight,
            &named,
            fallback_place,
            required_live,
            depth + 1,
            records,
        );
        if !v1 {
            return (false, None);
        }
        let (v2, _) = probe_key_visible_and_bindable(
            sight,
            &entity,
            fallback_place,
            required_live,
            depth + 1,
            records,
        );
        return (v2, None);
    }
    if let Some(target) = core_memory::row_of_side_key(key) {
        let (vis, _) = probe_key_visible_and_bindable(
            sight,
            &target,
            fallback_place,
            required_live,
            depth + 1,
            records,
        );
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
        if sight.act_view.admits_key_without_recording(key) {
            records.push(RecordOp::Get(key.clone()));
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
                if sight.act_view.admits_key_without_recording(key) {
                    records.push(RecordOp::Get(key.clone()));
                    (true, Some(key.clone()))
                } else {
                    (false, None)
                }
            }
            Some(owner) => {
                if sight
                    .act_view
                    .admits_key_as_pack_without_recording(owner, key)
                {
                    records.push(RecordOp::GetAsPack {
                        pack: owner.clone(),
                        key: key.clone(),
                    });
                    let bindable = sight
                        .act_view
                        .admits_key_without_recording(key)
                        .then(|| key.clone());
                    if bindable.is_some() {
                        records.push(RecordOp::Get(key.clone()));
                    }
                    (true, bindable)
                } else {
                    (false, None)
                }
            }
            None => (false, None),
        }
    }
}

fn probe_measure_sources(sight: &SightCtx<'_>, stored: &StoredRunMeasure) -> Option<ProbedMeasure> {
    if let Some(ov) = &stored.overflow {
        if ov.has_restricted || ov.places.is_empty() {
            return None;
        }
        for place in &ov.places {
            if !(sight.readers_cover_place)(place)
                || !(sight.may_read_evidence)(place)
                || !sight
                    .act_view
                    .admits_plain_span(place, ov.min_when, ov.max_when)
            {
                return None;
            }
        }
    }
    let mut bindable = Vec::new();
    let mut seen = BTreeSet::new();
    let mut records = Vec::new();
    for dep in &stored.measure.dependencies {
        let (visible, source) = probe_key_visible_and_bindable(
            sight,
            &dep.key,
            dep.place,
            dep.required_live,
            0,
            &mut records,
        );
        if !visible {
            return None;
        }
        if let Some(src) = source
            && seen.insert(src.clone())
        {
            bindable.push(src);
        }
    }
    Some(ProbedMeasure { bindable, records })
}

fn record_probed_sources(sight: &SightCtx<'_>, records: &[RecordOp]) {
    for op in records {
        match op {
            RecordOp::Get(key) => {
                let _ = sight.act_view.get(key);
            }
            RecordOp::GetAsPack { pack, key } => {
                let _ = sight.act_view.get_as_pack_if(pack, key, |_| true);
            }
        }
    }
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
    let sight = SightCtx {
        read: &read,
        act_view: calls.header.memory.act_view(),
        readers_cover_place: &*calls.header.readers_cover_place,
        may_read_evidence: &|place| {
            may_read_run_evidence_at(calls, &read, verb_decl, &actor, place)
        },
        pack: &calls.pack,
    };
    let mut candidates: Vec<StoredRunMeasure> = read
        .snapshot
        .scan(&crate::kinds::TABLE_RUN_MEASURE, b"")
        .into_iter()
        .filter_map(|(_, row)| decode_stored_measure(&row))
        .filter(|stored| {
            let m = &stored.measure;
            m.at >= ask.from
                && m.at <= ask.to
                && ask.after.is_none_or(|after| (m.at, m.receipt.0) > after)
                && (sight.readers_cover_place)(&m.place)
                && (sight.may_read_evidence)(&m.place)
        })
        .collect();
    candidates.sort_by_key(|s| (s.measure.at, s.measure.receipt.0));

    let mut items = Vec::new();
    let mut next = None;
    for stored in &candidates {
        let Some(probed) = probe_measure_sources(&sight, stored) else {
            continue;
        };
        if items.len() == RUN_EVIDENCE_PAGE {
            next = items.last().map(|last: &RunItem| (last.at, last.receipt));
            break;
        }
        record_probed_sources(&sight, &probed.records);
        items.push(project_run_item(&stored.measure, &probed.bindable));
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
        may_read_evidence: &|place| {
            may_read_run_evidence_at(calls, &read, verb_decl, &actor, place)
        },
        pack: &calls.pack,
    };
    let mut resolved: BTreeMap<Id, RowKey> = BTreeMap::new();
    let mut accepted_records: Vec<RecordOp> = Vec::new();
    for (_, row) in read.snapshot.scan(&crate::kinds::TABLE_RUN_MEASURE, b"") {
        let Some(stored) = decode_stored_measure(&row) else {
            continue;
        };
        let measure = &stored.measure;
        if !(sight.readers_cover_place)(&measure.place)
            || !(sight.may_read_evidence)(&measure.place)
        {
            continue;
        }
        let mut matched_any = false;
        for dep in &measure.dependencies {
            let id = evidence_ref_id(&dep.key);
            if wanted.contains(&id) && !resolved.contains_key(&id) {
                matched_any = true;
                break;
            }
        }
        if !matched_any {
            continue;
        }
        let Some(probed) = probe_measure_sources(&sight, &stored) else {
            continue;
        };
        let mut contributed = false;
        for src in probed.bindable {
            let id = evidence_ref_id(&src);
            if wanted.contains(&id) && !resolved.contains_key(&id) {
                resolved.insert(id, src);
                contributed = true;
            }
        }
        if contributed {
            accepted_records.extend(probed.records);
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
    record_probed_sources(&sight, &accepted_records);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::tests::{
        NOTES_WRITE, ann, args_frame, at, bench_on, bob, done, encode, give, id, refused, req,
        world,
    };
    use crate::call::{Ran, admit, judge_flight, run_body};
    use crate::commit::run_measure::{DepRole, ProofBinding, SourceWitness, measure_key};
    use crate::judge::{FirstProof, pack_holder};
    use crate::kinds::KIND_RUN_MEASURE;
    use crate::tick::CoreCommit;
    use crate::types::{CallId, Origin, ReceiptEnd, ReceiptId};
    use crate::view::shown_id;
    use core_decls::grant::{Holder, Reach, powers};
    use core_grant::GrantKind;
    use core_grant::fold::{Give, TakeBack};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        Pin, Undo, VerbDecl, Version,
    };
    use core_people::person::{PersonRow, person_draft};
    use core_people::{PersonId, PersonKind, Standing};
    use core_rows::memory::{EntityBody, TABLE_ENTITY, entity_draft, entity_id};
    use core_rows::readers::Readers;
    use core_rows::scope::{Moment, level};
    use core_rows::store::{Draft, KindDecl, ReaderRule, Shape};
    use core_scope::reader::Sources;
    use core_store::Store;
    use serde::{Deserialize, Serialize};
    use std::sync::Arc;

    fn sample_measure(
        receipt: ReceiptId,
        at_moment: Moment,
        place: Place,
        dependencies: Vec<SourceWitness>,
    ) -> RunMeasure {
        RunMeasure {
            receipt,
            at: at_moment,
            call: CallId(receipt.0),
            verb: NOTES_WRITE,
            place,
            end: ReceiptEnd::Applied,
            word: None,
            proof: ProofBinding {
                actor: Holder::person(ann()),
                for_whom: Holder::person(ann()),
                agent: ann().0,
                machine: id("machine"),
                proved: None,
                under: Vec::new(),
                producer: None,
                outer: None,
                signed: false,
            },
            try_binding: None,
            settlement: None,
            call_measure: None,
            transitions: Vec::new(),
            producer_facts: Vec::new(),
            opening_denial: None,
            supporting_receipts: Vec::new(),
            dependencies,
        }
    }

    fn witness(key: RowKey, version: Id, place: Place, required_live: bool) -> SourceWitness {
        SourceWitness {
            key,
            version,
            place,
            role: DepRole::Served,
            required_live,
        }
    }

    fn decode_args<T: for<'de> Deserialize<'de>>(input: &[u8]) -> T {
        let frame: ActInput = postcard::from_bytes(input).expect("frame decodes");
        postcard::from_bytes(&frame.args).expect("args decode")
    }

    #[test]
    fn run_measure_bounded_restricted_overflow_fails_closed() {
        use crate::commit::run_measure::tests::measured_scan;
        use crate::view::{BodyOf, Reader};

        for held in [64, 65] {
            let (gate, row) = measured_scan(200, held, false);
            let stored = decode_stored_measure(&row).unwrap();
            let ov = stored.overflow.as_ref().unwrap();
            assert_eq!(ov.count, if held == 64 { 200 } else { 201 });
            assert_eq!(ov.has_restricted, held > 64);
            let read = gate.read_state(at(50));
            let deps = &stored.measure.dependencies;
            assert_eq!(deps.len(), 64);
            assert!(
                deps.iter()
                    .all(|d| d.role == DepRole::Served
                        && core_memory::is_held(&read.snapshot, &d.key))
            );
            let owner = Reader::Everything {
                reader: ann().0,
                at: Moment(50),
            };
            let view = NarrowedView::new(&read, BodyOf::Core, owner, vec![]);
            let sight = SightCtx {
                read: &read,
                act_view: &view,
                readers_cover_place: &|_| true,
                may_read_evidence: &|_| true,
                pack: &core_pack::CORE,
            };
            let probed = probe_measure_sources(&sight, &stored);
            if held == 64 {
                let probed = probed.expect("held sources are still probed individually");
                assert_eq!(probed.records.len(), 64);
                for (op, dep) in probed.records.iter().zip(deps) {
                    assert!(matches!(op, RecordOp::Get(k) if k == &dep.key));
                }
            } else {
                assert!(probed.is_none());
            }
        }
    }

    #[test]
    fn run_measure_bounded_time_window_and_place_sight_gate() {
        use crate::commit::run_measure::tests::measured_scan;
        use crate::view::{BodyOf, Reader};
        use core_rows::scope::{ScopeValue, Sight, Window};

        let (gate, row) = measured_scan(65, 0, false);
        let stored = decode_stored_measure(&row).unwrap();
        let ov = stored.overflow.as_ref().unwrap();
        let read = gate.read_state(at(50));
        let reader = |from, until, places: &[Place]| {
            Reader::Value(ScopeValue {
                reader: ann().0,
                at: Moment(50),
                sights: places
                    .iter()
                    .map(|&place| Sight {
                        place,
                        floor: level::PUBLIC,
                        window: Window {
                            from: Some(Moment(from)),
                            until: Some(Moment(until)),
                        },
                    })
                    .collect(),
            })
        };
        let probe = |caller, audience, cover: bool, power: bool| {
            let view = NarrowedView::new(&read, BodyOf::Core, caller, audience);
            let sight = SightCtx {
                read: &read,
                act_view: &view,
                readers_cover_place: &|p| cover || *p != ov.places[1],
                may_read_evidence: &|p| power || *p != ov.places[1],
                pack: &core_pack::CORE,
            };
            probe_measure_sources(&sight, &stored)
        };
        let all = reader(10, 21, &ov.places);
        assert!(probe(all.clone(), vec![], true, true).is_some());
        for narrow in [
            reader(11, 21, &ov.places),
            reader(10, 20, &ov.places),
            reader(10, 21, &ov.places[..1]),
        ] {
            assert!(probe(narrow.clone(), vec![], true, true).is_none());
            assert!(probe(all.clone(), vec![narrow], true, true).is_none());
        }
        assert!(probe(all.clone(), vec![], false, true).is_none());
        assert!(probe(all, vec![], true, false).is_none());
    }

    #[test]
    fn hold_b286501b_run_evidence_checks_for_whom_on_delegated_grant() {
        let pack = Name::new("observer");
        let card_kind = Name::new("observer.card");
        let scan_verb = Name::new("observer.scan");
        let bind_verb = Name::new("observer.bind");
        let bind_fx = Name::new("observer.bind_fx");

        let mut decl = Declaration::new(pack.clone(), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.kinds = vec![KindDecl::new(
            card_kind.clone(),
            TABLE_ENTITY,
            Shape::Entity { document: None },
        )];
        decl.effects = vec![EffectDecl {
            name: bind_fx.clone(),
            guarded: false,
        }];
        decl.verbs = vec![
            VerbDecl::read(
                scan_verb.clone(),
                Name::new("observer.window"),
                Name::new("observer.page"),
            ),
            VerbDecl::write(
                bind_verb.clone(),
                Name::new("observer.bind_args"),
                Name::new("observer.bound"),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: bind_verb.clone(),
                },
                &[bind_fx],
            ),
        ];
        decl.grant_asked
            .powers
            .extend([powers::READ_RUN_EVIDENCE, powers::READ, powers::WORK]);

        #[derive(Serialize, Deserialize)]
        struct BindArgs {
            anchor: RowKey,
            refs: Vec<EvidenceRef>,
        }

        struct ObserverBody {
            pin: Pin,
            scan_verb: Name,
            bind_verb: Name,
        }

        impl CompiledBody for ObserverBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _: &ActContext,
                _: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == self.scan_verb {
                    let ask: RunWindow = decode_args(input);
                    let page = core.run_evidence(&ask)?;
                    Ok(Answer {
                        output: encode(&page),
                        ..Answer::default()
                    })
                } else if *name == self.bind_verb {
                    let args: BindArgs = decode_args(input);
                    let batch = core.bind_run_source(&args.anchor, &args.refs)?;
                    Ok(Answer {
                        output: b"bound".to_vec(),
                        batch,
                        ..Answer::default()
                    })
                } else {
                    Ok(Answer::default())
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &core_pack_api::HookPoint,
            ) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let body = Arc::new(ObserverBody {
            pin: decl.pin(),
            scan_verb: scan_verb.clone(),
            bind_verb: bind_verb.clone(),
        });
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        give(
            &mut gate,
            "give-observer",
            pack_holder(&pack),
            &[
                powers::READ_RUN_EVIDENCE,
                powers::READ,
                powers::WORK,
                scan_verb.clone(),
                bind_verb.clone(),
            ],
        );

        // Admit a third person, carol, who holds scan/bind/read but NO gate.read_run_evidence.
        let carol = PersonId::of(&[b"carol"]);
        let carol_row = PersonRow {
            person: carol,
            kind: PersonKind::Human,
            standing: Standing::In,
            label: "carol".into(),
            first: false,
            face: None,
        };
        let add_carol = CoreCommit::new(&gate, Name::new("test.carol"), b"carol")
            .batch(Batch::new().put(person_draft(&carol_row, world())));
        crate::tick::land(&mut gate, add_carol, at(15)).expect("carol admitted");

        // Plant a public entity, an anchor card, and two RunMeasures: one at world(), one at other_place.
        let pub_eid = entity_id(&core_memory::KIND_CONTACT, b"for-whom-pub");
        let pub_key = RowKey::by_id(TABLE_ENTITY, pub_eid.0);
        let pub_draft = entity_draft(
            pub_eid,
            world(),
            &EntityBody::new(core_memory::KIND_CONTACT, "Public Contact"),
        );
        let anchor_eid = entity_id(&card_kind, b"for-whom-card");
        let anchor_key = RowKey::by_id(TABLE_ENTITY, anchor_eid.0);
        let anchor_draft = entity_draft(
            anchor_eid,
            world(),
            &EntityBody::new(card_kind, "Card Anchor"),
        );
        let other_place = Place::whole_world(id("other-world"));
        let r_world = ReceiptId(id("rec-world"));
        let r_other = ReceiptId(id("rec-other"));
        let setup_entities = Batch::new().put(pub_draft).put(anchor_draft);
        let entities_commit =
            CoreCommit::new(&gate, Name::new("test.entities"), b"for-whom-e").batch(setup_entities);
        crate::tick::land(&mut gate, entities_commit, at(16)).expect("entities planted");
        let pub_ver = gate.store.snapshot().get(&pub_key).unwrap().version();
        let m_world = sample_measure(
            r_world,
            Moment(50),
            world(),
            vec![witness(pub_key.clone(), pub_ver, world(), true)],
        );
        let m_other = sample_measure(r_other, Moment(60), other_place, Vec::new());
        let setup_measures = Batch::new()
            .put(Draft::of(
                measure_key(&r_world),
                KIND_RUN_MEASURE,
                world(),
                &m_world,
            ))
            .put(Draft::of(
                measure_key(&r_other),
                KIND_RUN_MEASURE,
                other_place,
                &m_other,
            ));
        let measures_commit =
            CoreCommit::new(&gate, Name::new("test.measures"), b"for-whom-m").batch(setup_measures);
        crate::tick::land(&mut gate, measures_commit, at(17)).expect("measures planted");

        // Give bob a delegated Grant scoped to world() including gate.read_run_evidence.
        let bob_grant_give = Give {
            holder: Holder::person(bob()),
            role: None,
            powers: [
                scan_verb.clone(),
                bind_verb.clone(),
                powers::READ,
                powers::READ_RUN_EVIDENCE,
            ]
            .into_iter()
            .collect(),
            reach: Reach::At(world()),
            kind: GrantKind::Delegate {
                ends: Moment(100_000),
            },
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        done(gate.call(
            req(
                "give-bob-delegated",
                Name::new("grant.give"),
                args_frame(&bob_grant_give),
                None,
            ),
            at(20),
        ));
        let bob_grant_id = gate
            .folded
            .grant
            .standing_of(&Holder::person(bob()))
            .last()
            .expect("bob grant stands")
            .id;

        // Give carol scan/bind/read ONLY (no gate.read_run_evidence).
        give(
            &mut gate,
            "give-carol-no-evidence",
            Holder::person(carol),
            &[scan_verb.clone(), bind_verb.clone(), powers::READ],
        );

        let window = RunWindow {
            from: Moment(40),
            to: Moment(1_000),
            after: None,
        };
        let pub_ref = EvidenceRef::new(evidence_ref_id(&pub_key));

        // 1. Delegated beneficiary bob succeeds for world() and filters out other_place.
        let (raw_page, _) = done(gate.call(
            req(
                "scan-for-bob",
                scan_verb.clone(),
                args_frame(&window),
                Some(Holder::person(bob())),
            ),
            at(100),
        ));
        let page: RunPage = postcard::from_bytes(&raw_page).expect("RunPage decodes");
        assert!(
            page.items.iter().any(|it| it.receipt == r_world.0),
            "delegated beneficiary bob must see world() evidence"
        );
        assert!(
            !page.items.iter().any(|it| it.receipt == r_other.0),
            "place-scoped beneficiary bob must not see other_place evidence"
        );
        done(gate.call(
            req(
                "bind-for-bob",
                bind_verb.clone(),
                args_frame(&BindArgs {
                    anchor: anchor_key.clone(),
                    refs: vec![pub_ref],
                }),
                Some(Holder::person(bob())),
            ),
            at(110),
        ));

        // 2. Self-only Grant (ann holds gate.read_run_evidence, carol does NOT):
        //    calling with for_whom: Some(carol) must be refused pack.no_receipt_read.
        let (err_scan_carol, _) = refused(gate.call(
            req(
                "scan-for-carol",
                scan_verb.clone(),
                args_frame(&window),
                Some(Holder::person(carol)),
            ),
            at(120),
        ));
        assert_eq!(
            err_scan_carol.word,
            core_pack_api::words::NO_RECEIPT_READ,
            "run_evidence must check calls.for_whom and refuse carol without gate.read_run_evidence"
        );
        let (err_bind_carol, _) = refused(gate.call(
            req(
                "bind-for-carol",
                bind_verb.clone(),
                args_frame(&BindArgs {
                    anchor: anchor_key.clone(),
                    refs: vec![pub_ref],
                }),
                Some(Holder::person(carol)),
            ),
            at(130),
        ));
        assert_eq!(
            err_bind_carol.word,
            core_pack_api::words::NO_RECEIPT_READ,
            "bind_run_source must check calls.for_whom and refuse carol without gate.read_run_evidence"
        );

        // 3. Revoking bob's delegated gate.read_run_evidence Grant (leaving only scan/read) makes
        //    for_whom: Some(bob) fail NO_RECEIPT_READ even though ann still holds it.
        done(gate.call(
            req(
                "revoke-bob-evidence",
                Name::new("grant.take_back"),
                args_frame(&TakeBack {
                    grant: bob_grant_id,
                }),
                None,
            ),
            at(140),
        ));
        give(
            &mut gate,
            "give-bob-scan-only",
            Holder::person(bob()),
            &[scan_verb.clone(), powers::READ],
        );
        let (err_scan_bob_revoked, _) = refused(gate.call(
            req(
                "scan-for-bob-after-revoke",
                scan_verb,
                args_frame(&window),
                Some(Holder::person(bob())),
            ),
            at(150),
        ));
        assert_eq!(
            err_scan_bob_revoked.word,
            core_pack_api::words::NO_RECEIPT_READ,
            "revoked beneficiary must no longer pass may_read_run_evidence_at"
        );
    }

    #[test]
    fn hold_b286501b_run_evidence_and_bind_do_not_pollute_served_on_skipped_or_lookahead() {
        let pack = Name::new("sight_obs");
        let card_kind = Name::new("sight_obs.card");
        let shared_kind = Name::new("sight_obs.shared");
        let scan_write_verb = Name::new("sight_obs.scan_and_write");
        let bind_verb = Name::new("sight_obs.bind");
        let write_fx = Name::new("sight_obs.write_fx");
        let bind_fx = Name::new("sight_obs.bind_fx");

        let mut decl = Declaration::new(pack.clone(), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.kinds = vec![
            KindDecl::new(
                card_kind.clone(),
                TABLE_ENTITY,
                Shape::Entity { document: None },
            ),
            KindDecl::new(shared_kind.clone(), shared_kind.clone(), Shape::Table)
                .read_by(ReaderRule::AnyoneInThePlace),
        ];
        decl.effects = vec![
            EffectDecl {
                name: write_fx.clone(),
                guarded: false,
            },
            EffectDecl {
                name: bind_fx.clone(),
                guarded: false,
            },
        ];
        decl.verbs = vec![
            VerbDecl::write(
                scan_write_verb.clone(),
                Name::new("sight_obs.scan_args"),
                Name::new("sight_obs.page"),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: scan_write_verb.clone(),
                },
                &[write_fx],
            ),
            VerbDecl::write(
                bind_verb.clone(),
                Name::new("sight_obs.bind_args"),
                Name::new("sight_obs.bound"),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: bind_verb.clone(),
                },
                &[bind_fx],
            ),
        ];
        decl.grant_asked
            .powers
            .extend([powers::READ_RUN_EVIDENCE, powers::READ, powers::WORK]);

        #[derive(Serialize, Deserialize)]
        struct ScanWriteArgs {
            window: RunWindow,
            standing_shared: RowKey,
            new_shared: RowKey,
        }

        #[derive(Serialize, Deserialize)]
        struct BindArgs {
            anchor: RowKey,
            refs: Vec<EvidenceRef>,
            swallow_not_shown: bool,
        }

        struct SightObsBody {
            pin: Pin,
            shared_kind: Name,
            scan_write_verb: Name,
            bind_verb: Name,
        }

        impl CompiledBody for SightObsBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == self.scan_write_verb {
                    let args: ScanWriteArgs = decode_args(input);
                    assert!(
                        view.get(&args.standing_shared).is_some(),
                        "standing shared row readable"
                    );
                    let page = core.run_evidence(&args.window)?;
                    let batch = Batch::new()
                        .put(Draft::of(
                            args.standing_shared,
                            self.shared_kind.clone(),
                            cx.place,
                            &"updated-shared".to_string(),
                        ))
                        .put(Draft::of(
                            args.new_shared,
                            self.shared_kind.clone(),
                            cx.place,
                            &"fresh-shared".to_string(),
                        ));
                    Ok(Answer {
                        output: encode(&page),
                        batch,
                        ..Answer::default()
                    })
                } else if *name == self.bind_verb {
                    let args: BindArgs = decode_args(input);
                    match core.bind_run_source(&args.anchor, &args.refs) {
                        Ok(batch) => Ok(Answer {
                            output: b"bound".to_vec(),
                            batch,
                            ..Answer::default()
                        }),
                        Err(r)
                            if args.swallow_not_shown
                                && r.word == core_memory::words::NOT_SHOWN =>
                        {
                            Ok(Answer {
                                output: b"not_shown".to_vec(),
                                ..Answer::default()
                            })
                        }
                        Err(r) => Err(r),
                    }
                } else {
                    Ok(Answer::default())
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &core_pack_api::HookPoint,
            ) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let body = Arc::new(SightObsBody {
            pin: decl.pin(),
            shared_kind: shared_kind.clone(),
            scan_write_verb: scan_write_verb.clone(),
            bind_verb: bind_verb.clone(),
        });
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        give(
            &mut gate,
            "give-sight-obs",
            pack_holder(&pack),
            &[
                powers::READ_RUN_EVIDENCE,
                powers::READ,
                powers::WORK,
                scan_write_verb.clone(),
                bind_verb.clone(),
            ],
        );

        // Plant a Private/Owner-held entity, a Public entity, an anchor card, and a shared row.
        let priv_eid = entity_id(&core_memory::KIND_CONTACT, b"sight-priv");
        let priv_key = RowKey::by_id(TABLE_ENTITY, priv_eid.0);
        let mut priv_body = EntityBody::new(core_memory::KIND_CONTACT, "Owner Private");
        priv_body.level = level::PRIVATE;
        let priv_draft = entity_draft(priv_eid, world(), &priv_body)
            .with_readers(Some(Readers::named([ann().0])));

        let pub_eid = entity_id(&core_memory::KIND_CONTACT, b"sight-pub");
        let pub_key = RowKey::by_id(TABLE_ENTITY, pub_eid.0);
        let pub_draft = entity_draft(
            pub_eid,
            world(),
            &EntityBody::new(core_memory::KIND_CONTACT, "Public Info"),
        );

        let anchor_eid = entity_id(&card_kind, b"sight-anchor");
        let anchor_key = RowKey::by_id(TABLE_ENTITY, anchor_eid.0);
        let anchor_draft = entity_draft(
            anchor_eid,
            world(),
            &EntityBody::new(card_kind, "Sight Anchor"),
        );

        let standing_shared = RowKey::new(shared_kind.clone(), b"standing".to_vec());
        let new_shared = RowKey::new(shared_kind.clone(), b"fresh".to_vec());

        let setup_rows = Batch::new()
            .put(priv_draft)
            .put(pub_draft)
            .put(anchor_draft)
            .put(Draft::of(
                standing_shared.clone(),
                shared_kind,
                world(),
                &"init-shared".to_string(),
            ));
        let rows_commit =
            CoreCommit::new(&gate, Name::new("test.sight_rows"), b"sight-rows").batch(setup_rows);
        crate::tick::land(&mut gate, rows_commit, at(25)).expect("setup rows planted");
        let snap0 = gate.store.snapshot();
        let priv_ver = snap0.get(&priv_key).unwrap().version();
        let pub_ver = snap0.get(&pub_key).unwrap().version();
        let missing_key = RowKey::by_id(TABLE_ENTITY, id("erased-required-live"));

        // Sort (RUN_EVIDENCE_PAGE + 2) deterministic Ids by stored bytes so the skipped measure
        // scans FIRST in TABLE_RUN_MEASURE (before the valid public measures) and the lookahead
        // measure is the (RUN_EVIDENCE_PAGE + 1)-th visible candidate.
        let mut receipt_ids: Vec<Id> = (0..(RUN_EVIDENCE_PAGE + 2))
            .map(|i| id(&format!("sight-measure-{i:04}")))
            .collect();
        receipt_ids.sort_by_key(|rid| rid.to_stored());

        let r_skipped = ReceiptId(receipt_ids[0]);
        let r_lookahead = ReceiptId(receipt_ids[RUN_EVIDENCE_PAGE + 1]);

        let mut measures_batch = Batch::new();
        // Skipped measure: earlier Private dep + pub_key + later erased required_live dep.
        let m_skipped = sample_measure(
            r_skipped,
            Moment(1_000),
            world(),
            vec![
                witness(priv_key.clone(), priv_ver, world(), true),
                witness(pub_key.clone(), pub_ver, world(), true),
                witness(missing_key, id("erased-v1"), world(), true),
            ],
        );
        measures_batch = measures_batch.put(Draft::of(
            measure_key(&r_skipped),
            KIND_RUN_MEASURE,
            world(),
            &m_skipped,
        ));

        // RUN_EVIDENCE_PAGE public measures.
        for (idx, rid) in receipt_ids[1..=RUN_EVIDENCE_PAGE].iter().enumerate() {
            let r = ReceiptId(*rid);
            let m = sample_measure(
                r,
                Moment(2_000 + idx as u64),
                world(),
                vec![witness(pub_key.clone(), pub_ver, world(), true)],
            );
            measures_batch =
                measures_batch.put(Draft::of(measure_key(&r), KIND_RUN_MEASURE, world(), &m));
        }

        // (RUN_EVIDENCE_PAGE + 1)-th visible lookahead measure with a Private dep.
        let m_lookahead = sample_measure(
            r_lookahead,
            Moment(10_000),
            world(),
            vec![witness(priv_key.clone(), priv_ver, world(), true)],
        );
        measures_batch = measures_batch.put(Draft::of(
            measure_key(&r_lookahead),
            KIND_RUN_MEASURE,
            world(),
            &m_lookahead,
        ));
        let measures_commit = CoreCommit::new(&gate, Name::new("test.sight_measures"), b"sight-m")
            .batch(measures_batch);
        crate::tick::land(&mut gate, measures_commit, at(26)).expect("measures planted");

        let window = RunWindow {
            from: Moment(500),
            to: Moment(20_000),
            after: None,
        };
        let priv_shown = shown_id(&priv_key);
        let pub_shown = shown_id(&pub_key);

        // 1. Direct run_body inspection on run_evidence: skipped measure AND (PAGE + 1)-th
        //    lookahead measure must leave served, shown, sources, and served_floor clean of
        //    priv_key, while returned public items still record pub_key.
        let scan_args = ScanWriteArgs {
            window: window.clone(),
            standing_shared: standing_shared.clone(),
            new_shared: new_shared.clone(),
        };
        let t1 = at(200);
        let flight_scan = admit(
            &gate,
            req(
                "probe-scan-body",
                scan_write_verb.clone(),
                args_frame(&scan_args),
                None,
            ),
            Origin::Host,
            FirstProof::default(),
            t1,
        )
        .unwrap_or_else(|a| panic!("admitted: {a:?}"));
        let read1 = gate.read_state(t1);
        let judged1 = judge_flight(&gate, &read1, &flight_scan, true).expect("judged");
        let Ran::Answered(out_scan) =
            run_body(&mut gate, &flight_scan, &judged1, t1).expect("run_body succeeded")
        else {
            panic!("expected immediate answer");
        };
        let page: RunPage = postcard::from_bytes(&out_scan.output).expect("RunPage decodes");
        assert_eq!(page.items.len(), RUN_EVIDENCE_PAGE);
        assert!(
            page.next.is_some(),
            "lookahead measure must still populate page.next"
        );
        assert!(
            !page.items.iter().any(|it| it.receipt == r_skipped.0),
            "skipped measure must not be returned"
        );
        assert!(
            out_scan.served.iter().any(|s| s.key == pub_key),
            "returned public items must still record their dependencies in served"
        );
        assert!(
            !out_scan.served.iter().any(|s| s.key == priv_key),
            "skipped and lookahead measures must not pollute act_view.served"
        );
        assert!(
            !out_scan.shown.iter().any(|s| s.row == priv_shown),
            "skipped and lookahead measures must not pollute act_view.shown"
        );
        match &out_scan.sources {
            Sources::Proved(srcs) => {
                assert!(srcs.iter().any(|s| s.shown.row == pub_shown));
                assert!(
                    !srcs.iter().any(|s| s.shown.row == priv_shown),
                    "skipped and lookahead measures must not pollute act_view.sources"
                );
            }
            Sources::Unproved => panic!("expected proved sources"),
        }
        assert!(
            out_scan.floor.is_none(),
            "skipped and lookahead measures must not pollute served_floor: {:?}",
            out_scan.floor
        );

        // 2. End-to-end gate.call of scan_and_write: commits cleanly without
        //    held_floor_narrows_shared_row / held_floor_not_carried and without silent
        //    Owner-only narrowing on new_shared.
        done(gate.call(
            req(
                "e2e-scan-write",
                scan_write_verb,
                args_frame(&scan_args),
                None,
            ),
            at(210),
        ));
        let snap_after_scan = gate.store.snapshot();
        assert_eq!(
            snap_after_scan.get(&new_shared).and_then(|r| r.readers),
            None,
            "new shared row must not be silently narrowed to Owner-only"
        );
        assert_eq!(
            snap_after_scan
                .get(&standing_shared)
                .and_then(|r| r.readers),
            None,
            "standing shared row must remain shared"
        );

        // 3. Direct run_body inspection on bind_run_source when skipped Measure 0 (scanning FIRST
        //    with [priv_key, pub_key, missing_key]) precedes valid Measure 1 ([pub_key]).
        let pub_ref = EvidenceRef::new(evidence_ref_id(&pub_key));
        let priv_ref = EvidenceRef::new(evidence_ref_id(&priv_key));
        let t2 = at(220);
        let flight_bind = admit(
            &gate,
            req(
                "probe-bind-pub",
                bind_verb.clone(),
                args_frame(&BindArgs {
                    anchor: anchor_key.clone(),
                    refs: vec![pub_ref],
                    swallow_not_shown: false,
                }),
                None,
            ),
            Origin::Host,
            FirstProof::default(),
            t2,
        )
        .unwrap_or_else(|a| panic!("admitted: {a:?}"));
        let read2 = gate.read_state(t2);
        let judged2 = judge_flight(&gate, &read2, &flight_bind, true).expect("judged");
        let Ran::Answered(out_bind) =
            run_body(&mut gate, &flight_bind, &judged2, t2).expect("bind run_body succeeded")
        else {
            panic!("expected immediate answer");
        };
        assert!(out_bind.served.iter().any(|s| s.key == pub_key));
        assert!(
            !out_bind.served.iter().any(|s| s.key == priv_key),
            "skipped measure in bind_run_source must not pollute served"
        );
        assert!(
            !out_bind.shown.iter().any(|s| s.row == priv_shown),
            "skipped measure in bind_run_source must not pollute shown"
        );
        match &out_bind.sources {
            Sources::Proved(srcs) => {
                assert!(
                    !srcs.iter().any(|s| s.shown.row == priv_shown),
                    "skipped measure in bind_run_source must not pollute sources"
                );
            }
            Sources::Unproved => panic!("expected proved sources"),
        }
        assert!(
            out_bind.floor.is_none(),
            "skipped measure in bind_run_source must not pollute served_floor"
        );

        // 4. Direct run_body inspection on bind_run_source failing with NOT_SHOWN (even when one
        //    ref matched a live Private measure): leaves act_view completely untouched.
        let t3 = at(230);
        let flight_fail = admit(
            &gate,
            req(
                "probe-bind-fail",
                bind_verb,
                args_frame(&BindArgs {
                    anchor: anchor_key,
                    refs: vec![priv_ref, EvidenceRef::new(id("nonexistent-ref"))],
                    swallow_not_shown: true,
                }),
                None,
            ),
            Origin::Host,
            FirstProof::default(),
            t3,
        )
        .unwrap_or_else(|a| panic!("admitted: {a:?}"));
        let read3 = gate.read_state(t3);
        let judged3 = judge_flight(&gate, &read3, &flight_fail, true).expect("judged");
        let Ran::Answered(out_fail) =
            run_body(&mut gate, &flight_fail, &judged3, t3).expect("swallowed NOT_SHOWN succeeded")
        else {
            panic!("expected immediate answer");
        };
        assert_eq!(out_fail.output, b"not_shown");
        assert!(
            out_fail.served.is_empty(),
            "failed bind must record nothing"
        );
        assert!(out_fail.shown.is_empty());
        assert_eq!(out_fail.sources, Sources::Proved(Vec::new()));
        assert!(out_fail.floor.is_none());
    }
}

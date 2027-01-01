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

fn with_evidence_sight<G: CallSource, T>(
    calls: &GateCalls<'_, G>,
    use_sight: impl FnOnce(&SightCtx<'_>) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    calls.ensure_running()?;
    let read = calls.try_gate()?.state(calls.times);
    let verb_decl = &read
        .verbs
        .get(&calls.header.act.verb)
        .ok_or_else(no_receipt_read)?
        .entry
        .decl;
    let actor = carried_actor(calls);
    if !may_read_run_evidence_at(calls, &read, verb_decl, &actor, &calls.place) {
        return Err(no_receipt_read());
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
    use_sight(&sight)
}

pub(super) fn run_evidence<G: CallSource>(
    calls: &GateCalls<'_, G>,
    ask: &RunWindow,
) -> Result<RunPage, Refusal> {
    with_evidence_sight(calls, |sight| {
        if ask.from > ask.to {
            return Ok(RunPage::default());
        }
        let mut candidates: Vec<StoredRunMeasure> = sight
            .read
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
            let Some(probed) = probe_measure_sources(sight, stored) else {
                continue;
            };
            if items.len() == RUN_EVIDENCE_PAGE {
                next = items.last().map(|last: &RunItem| (last.at, last.receipt));
                break;
            }
            record_probed_sources(sight, &probed.records);
            items.push(project_run_item(&stored.measure, &probed.bindable));
        }
        Ok(RunPage { items, next })
    })
}

pub(super) fn bind_run_source<G: CallSource>(
    calls: &GateCalls<'_, G>,
    anchor: &RowKey,
    refs: &[EvidenceRef],
) -> Result<Batch, Refusal> {
    with_evidence_sight(calls, |sight| {
        if refs.is_empty() {
            return calls.header.memory.bind_goes_with(anchor, &[]);
        }

        let wanted: BTreeSet<Id> = refs.iter().map(|r| r.id()).collect();
        let mut resolved: BTreeMap<Id, RowKey> = BTreeMap::new();
        let mut accepted_records: Vec<RecordOp> = Vec::new();
        for (_, row) in sight
            .read
            .snapshot
            .scan(&crate::kinds::TABLE_RUN_MEASURE, b"")
        {
            let Some(stored) = decode_stored_measure(&row) else {
                continue;
            };
            let measure = &stored.measure;
            if !(sight.readers_cover_place)(&measure.place)
                || !(sight.may_read_evidence)(&measure.place)
            {
                continue;
            }
            if !measure.dependencies.iter().any(|dep| {
                let id = evidence_ref_id(&dep.key);
                wanted.contains(&id) && !resolved.contains_key(&id)
            }) {
                continue;
            }
            let Some(probed) = probe_measure_sources(sight, &stored) else {
                continue;
            };
            let before = resolved.len();
            for src in probed.bindable {
                let id = evidence_ref_id(&src);
                if wanted.contains(&id) {
                    resolved.entry(id).or_insert(src);
                }
            }
            if resolved.len() != before {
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
        record_probed_sources(sight, &accepted_records);
        calls.header.memory.bind_goes_with(anchor, &rows)
    })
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
    use crate::call::nested::tests::admitted;
    use crate::call::tests::{
        NOTES_WRITE, ann, args_frame, at, bench_on, bob, done, encode, give, id, refused, req,
        world,
    };
    use crate::call::{BodyOut, Ran, judge_flight, run_body};
    use crate::commit::run_measure::{DepRole, ProofBinding, SourceWitness, measure_key};
    use crate::core_body::part_b::grant::{GIVE, TAKE_BACK};
    use crate::judge::pack_holder;
    use crate::kinds::KIND_RUN_MEASURE;
    use crate::tick::CoreCommit;
    use crate::types::{CallId, ReceiptEnd, ReceiptId};
    use crate::view::shown_id;
    use crate::walk::verbs::{Call, verbs};
    use core_decls::grant::{Holder, Reach, powers};
    use core_grant::GrantKind;
    use core_grant::fold::{Give, TakeBack};
    use core_pack_api::{
        ActInput, Answer, BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version,
    };
    use core_people::person::{PersonRow, person_draft};
    use core_people::{PersonId, PersonKind, Standing};
    use core_rows::memory::{EntityBody, TABLE_ENTITY, entity_draft, entity_id};
    use core_rows::readers::Readers;
    use core_rows::scope::{Moment, level};
    use core_rows::store::{Draft, KindDecl, ReaderRule, Shape};
    use core_scope::reader::Sources;
    use core_store::Store;
    use serde::Deserialize;
    use std::sync::Arc;

    fn measure(
        receipt: ReceiptId,
        when: u64,
        place: Place,
        dependencies: Vec<SourceWitness>,
    ) -> Draft {
        let measured = RunMeasure {
            receipt,
            at: Moment(when),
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
        };
        Draft::of(measure_key(&receipt), KIND_RUN_MEASURE, place, &measured)
    }

    fn witness(key: &RowKey, version: Id) -> SourceWitness {
        SourceWitness {
            key: key.clone(),
            version,
            place: world(),
            role: DepRole::Served,
            required_live: true,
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

    const PACK: Name = Name::new("observer");
    const CARD: Name = Name::new("observer.card");
    const SHARED: Name = Name::new("observer.shared");
    const SCAN: Name = Name::new("observer.scan");
    const WRITE: Name = Name::new("observer.scan_and_write");
    const BIND: Name = Name::new("observer.bind");
    const PAGE: Name = Name::new("observer.page");
    const WINDOW: Name = Name::new("observer.window");

    fn shared(which: &[u8]) -> RowKey {
        RowKey::new(SHARED, which.to_vec())
    }

    fn observer() -> crate::Gate {
        let mut decl = Declaration::new(PACK, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.kinds = vec![
            KindDecl::new(CARD, TABLE_ENTITY, Shape::Entity { document: None }),
            KindDecl::new(SHARED, SHARED, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
        ];
        decl.verbs.push(VerbDecl::read(SCAN, WINDOW, PAGE));
        for (verb, input, output, effect) in [
            (WRITE, WINDOW, PAGE, Name::new("observer.write_fx")),
            (
                BIND,
                Name::new("observer.bind_args"),
                Name::new("observer.bound"),
                Name::new("observer.bind_fx"),
            ),
        ] {
            decl.effects.push(EffectDecl {
                name: effect.clone(),
                guarded: false,
            });
            decl.verbs.push(VerbDecl::write(
                verb.clone(),
                input,
                output,
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb },
                &[effect],
            ));
        }
        decl.grant_asked
            .powers
            .extend([powers::READ_RUN_EVIDENCE, powers::READ, powers::WORK]);
        let body = verbs(
            decl.pin(),
            |Call {
                 verb,
                 context: cx,
                 view,
                 input,
                 core,
             }| {
                let mut answer = Answer::default();
                if *verb == BIND {
                    let (anchor, refs): (RowKey, Vec<EvidenceRef>) = decode_args(input);
                    match core.bind_run_source(&anchor, &refs) {
                        Ok(batch) => {
                            answer.batch = batch;
                            answer.output = b"bound".to_vec();
                        }
                        Err(error) if error.word == core_memory::words::NOT_SHOWN => {
                            answer.output = b"not_shown".to_vec()
                        }
                        Err(error) => return Err(error),
                    }
                } else {
                    if *verb == WRITE {
                        assert!(view.get(&shared(b"standing")).is_some());
                    }
                    let page = core.run_evidence(&decode_args(input))?;
                    answer.output = encode(&page);
                    if *verb == WRITE {
                        for (tag, text) in [
                            (b"standing".as_slice(), "updated-shared"),
                            (b"fresh".as_slice(), "fresh-shared"),
                        ] {
                            answer.batch = answer.batch.put(Draft::of(
                                shared(tag),
                                SHARED,
                                cx.place,
                                &text.to_string(),
                            ));
                        }
                    }
                }
                Ok(answer)
            },
        );
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, Arc::new(body))));
        give(
            &mut gate,
            "give-observer",
            pack_holder(&PACK),
            &[
                powers::READ_RUN_EVIDENCE,
                powers::READ,
                powers::WORK,
                SCAN,
                WRITE,
                BIND,
            ],
        );
        gate
    }

    fn plant(gate: &mut crate::Gate, tag: &'static str, when: u64, batch: Batch) {
        let commit = CoreCommit::new(gate, Name::new(tag), tag.as_bytes()).batch(batch);
        crate::tick::land(gate, commit, at(when)).unwrap();
    }

    fn entity(kind: Name, label: &str) -> Draft {
        let id = entity_id(&kind, label.as_bytes());
        entity_draft(id, world(), &EntityBody::new(kind, label))
    }

    #[test]
    fn hold_b286501b_run_evidence_checks_for_whom_on_delegated_grant() {
        let mut gate = observer();
        let carol = PersonId::of(&[b"carol"]);
        let person = PersonRow {
            person: carol,
            kind: PersonKind::Human,
            standing: Standing::In,
            label: "carol".into(),
            first: false,
            face: None,
        };
        plant(
            &mut gate,
            "test.carol",
            15,
            Batch::new().put(person_draft(&person, world())),
        );
        let public = entity(core_memory::KIND_CONTACT, "Public Contact");
        let anchor = entity(CARD, "Card Anchor");
        let public_key = public.key.clone();
        let anchor_key = anchor.key.clone();
        plant(
            &mut gate,
            "test.entities",
            16,
            Batch::new().put(public).put(anchor),
        );
        let public_version = gate.store.snapshot().get(&public_key).unwrap().version();
        let local = ReceiptId(id("rec-world"));
        let remote = ReceiptId(id("rec-other"));
        let measures = Batch::new()
            .put(measure(
                local,
                50,
                world(),
                vec![witness(&public_key, public_version)],
            ))
            .put(measure(
                remote,
                60,
                Place::whole_world(id("other-world")),
                vec![],
            ));
        plant(&mut gate, "test.measures", 17, measures);
        let grant = Give::new(
            Holder::person(bob()),
            None,
            BTreeSet::from([SCAN, BIND, powers::READ, powers::READ_RUN_EVIDENCE]),
            Reach::At(world()),
            GrantKind::Delegate {
                ends: Moment(100_000),
            },
        );
        done(gate.call(
            req("give-bob-delegated", GIVE, args_frame(&grant), None),
            at(20),
        ));
        let grant = gate
            .folded
            .grant
            .standing_of(&Holder::person(bob()))
            .into_iter()
            .find(|g| g.powers.contains(&powers::READ_RUN_EVIDENCE))
            .expect("Bob evidence grant")
            .id;
        give(
            &mut gate,
            "give-carol-no-evidence",
            Holder::person(carol),
            &[SCAN, BIND, powers::READ],
        );
        let scan = args_frame(&RunWindow {
            from: Moment(40),
            to: Moment(1000),
            after: None,
        });
        let as_bob = Some(Holder::person(bob()));
        let (bytes, _) = done(gate.call(req("scan-for-bob", SCAN, scan.clone(), as_bob), at(100)));
        let page: RunPage = postcard::from_bytes(&bytes).unwrap();
        let item = page
            .items
            .iter()
            .find(|item| item.receipt == local.0)
            .unwrap();
        assert!(!page.items.iter().any(|item| item.receipt == remote.0));
        assert_eq!(item.evidence_refs.len(), 1);
        let bind = args_frame(&(anchor_key, &item.evidence_refs));
        let (out, _) = done(gate.call(req("bind-for-bob", BIND, bind.clone(), as_bob), at(110)));
        assert_eq!(out, b"bound");
        for (ms, verb, input) in [(120, SCAN, scan.clone()), (130, BIND, bind.clone())] {
            let call = req(
                &format!("{verb}-carol"),
                verb,
                input,
                Some(Holder::person(carol)),
            );
            assert_eq!(
                refused(gate.call(call, at(ms))).0.word,
                core_pack_api::words::NO_RECEIPT_READ
            );
        }
        done(gate.call(
            req(
                "revoke-bob-evidence",
                TAKE_BACK,
                args_frame(&TakeBack { grant }),
                None,
            ),
            at(140),
        ));
        give(
            &mut gate,
            "give-bob-scan-only",
            Holder::person(bob()),
            &[SCAN, BIND, powers::READ],
        );
        for (ms, verb, input) in [(150, SCAN, scan), (160, BIND, bind)] {
            let call = req(&format!("{verb}-revoked"), verb, input, as_bob);
            assert_eq!(
                refused(gate.call(call, at(ms))).0.word,
                core_pack_api::words::NO_RECEIPT_READ
            );
        }
    }

    // The public answer omits the pre-commit served rows, floor and source ledger.
    fn run_probe(gate: &mut crate::Gate, ms: u64, verb: Name, input: Vec<u8>) -> BodyOut {
        let time = at(ms);
        let call = req(&format!("probe-{ms}"), verb, input, None);
        let flight = admitted(gate, call, time);
        let judged = judge_flight(gate, &gate.read_state(time), &flight, true).unwrap();
        let Ran::Answered(out) = run_body(gate, &flight, &judged, time).unwrap() else {
            panic!("probe held")
        };
        out
    }

    #[test]
    fn hold_b286501b_run_evidence_and_bind_do_not_pollute_served_on_skipped_or_lookahead() {
        let mut gate = observer();
        let mut private = EntityBody::new(core_memory::KIND_CONTACT, "Owner Private");
        private.level = level::PRIVATE;
        let private = entity_draft(
            entity_id(&core_memory::KIND_CONTACT, b"private"),
            world(),
            &private,
        )
        .with_readers(Some(Readers::named([ann().0])));
        let public = entity(core_memory::KIND_CONTACT, "Public Info");
        let anchor = entity(CARD, "Sight Anchor");
        let priv_key = private.key.clone();
        let pub_key = public.key.clone();
        let anchor_key = anchor.key.clone();
        let rows = Batch::new()
            .put(private)
            .put(public)
            .put(anchor)
            .put(Draft::of(
                shared(b"standing"),
                SHARED,
                world(),
                &"init-shared".to_string(),
            ));
        plant(&mut gate, "test.sight_rows", 25, rows);
        let snap = gate.store.snapshot();
        let dep = |key: &RowKey| witness(key, snap.get(key).unwrap().version());
        let missing = witness(
            &RowKey::by_id(TABLE_ENTITY, id("erased-required-live")),
            id("erased-v1"),
        );
        // Binding scans storage order. Place the invalid private witness before every eligible one.
        let mut ids: Vec<_> = (0..RUN_EVIDENCE_PAGE + 2)
            .map(|i| id(&format!("sight-measure-{i}")))
            .collect();
        ids.sort_by_key(|id| id.to_stored());
        let valid = &ids[1..=RUN_EVIDENCE_PAGE];
        let mut measures = Batch::new().put(measure(
            ReceiptId(ids[0]),
            1000,
            world(),
            vec![dep(&priv_key), dep(&pub_key), missing],
        ));
        for (index, id) in valid.iter().enumerate() {
            measures = measures.put(measure(
                ReceiptId(*id),
                2000 + index as u64,
                world(),
                vec![dep(&pub_key)],
            ));
        }
        let last = *ids.last().unwrap();
        measures = measures.put(measure(
            ReceiptId(last),
            10000,
            world(),
            vec![dep(&priv_key)],
        ));
        plant(&mut gate, "test.sight_measures", 26, measures);
        let window = RunWindow {
            from: Moment(500),
            to: Moment(20_000),
            after: None,
        };
        let check_public = |out: &BodyOut| {
            assert!(out.served.iter().any(|s| s.key == pub_key));
            assert!(!out.served.iter().any(|s| s.key == priv_key));
            assert!(!out.shown.iter().any(|s| s.row == shown_id(&priv_key)));
            let Sources::Proved(rows) = &out.sources else {
                panic!("unproved sources")
            };
            assert!(rows.iter().any(|row| row.shown.row == shown_id(&pub_key)));
            assert!(!rows.iter().any(|row| row.shown.row == shown_id(&priv_key)));
            assert!(out.floor.is_none());
        };
        let scan = run_probe(&mut gate, 200, WRITE, args_frame(&window));
        check_public(&scan);
        let page: RunPage = postcard::from_bytes(&scan.output).unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.receipt)
                .collect::<Vec<_>>(),
            valid
        );
        let tail = page.items.last().unwrap();
        assert_eq!(page.next, Some((tail.at, tail.receipt)));
        let public_ref = tail.evidence_refs[0];
        let next = RunWindow {
            after: page.next,
            ..window
        };
        let next = run_probe(&mut gate, 205, SCAN, args_frame(&next));
        let next: RunPage = postcard::from_bytes(&next.output).unwrap();
        assert_eq!(next.items.len(), 1);
        assert_eq!(next.items[0].receipt, last);
        assert_eq!(next.next, None);
        let private_ref = next.items[0].evidence_refs[0];

        done(gate.call(
            req("e2e-scan-write", WRITE, args_frame(&window), None),
            at(210),
        ));
        let committed = gate.store.snapshot();
        for (key, body) in [
            (shared(b"standing"), "updated-shared"),
            (shared(b"fresh"), "fresh-shared"),
        ] {
            let row = committed.get(&key).expect("shared row committed");
            assert_eq!(row.readers, None);
            assert_eq!(row.read::<String>().as_deref(), Some(body));
        }
        let bind = run_probe(
            &mut gate,
            220,
            BIND,
            args_frame(&(&anchor_key, vec![public_ref])),
        );
        assert_eq!(bind.output, b"bound");
        check_public(&bind);
        let unknown = EvidenceRef::new(id("nonexistent-ref"));
        let failed = run_probe(
            &mut gate,
            230,
            BIND,
            args_frame(&(anchor_key, vec![private_ref, unknown])),
        );
        assert_eq!(failed.output, b"not_shown");
        assert!(failed.served.is_empty() && failed.shown.is_empty());
        assert_eq!(failed.sources, Sources::Proved(Vec::new()));
        assert!(failed.floor.is_none());
    }
}

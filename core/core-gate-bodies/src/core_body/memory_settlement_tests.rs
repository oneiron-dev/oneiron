use super::*;
use crate::core_body::part_a::testing::{Bench, KIND_NOTE, core_declaration, output, world};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{Declaration, Version};
use core_people::PersonKind;
use core_rows::store::{KindDecl, SettlementBookkeeping, Shape};

const PACK: Name = Name::new("test_settlement");
const OPEN: Name = Name::new("test_settlement.open");
const RESOLVED: Name = Name::new("test_settlement.answer");

fn pin(view: &dyn View, key: RowKey) -> At {
    let version = view.get(&key).unwrap().version();
    At { key, version }
}

fn body(view: &dyn View, key: &RowKey) -> ClaimBody {
    view.get(key).unwrap().read().unwrap()
}

// The part A bench with a planner whose tables have names distinct from their kinds.
fn bench() -> Bench {
    let core = core_declaration();
    let mut pack = Declaration::new(PACK, Version::new(0, 1, 0));
    let settlement = SettlementDecl {
        round: Name::new("test_settlement.round"),
        conflict_open: OPEN,
        conflict_resolved: RESOLVED,
        strength: Name::new("test_settlement.strength"),
        restored: Name::new("test_settlement.restored"),
        access_restricting_predicates: Name::new("test_settlement.protected"),
        conflict_may_lift_restriction: Name::new("test_settlement.lift"),
        archive_quiet_ms: Name::new("test_settlement.quiet"),
    };
    let table = |name: &Name, table| KindDecl::new(name.clone(), Name::new(table), Shape::Table);
    let mut open = KindDecl::new(OPEN, TABLE_CLAIM, Shape::Claim);
    open.settlement_bookkeeping = Some(SettlementBookkeeping::ConflictOpen);
    let mut resolved = KindDecl::new(RESOLVED, TABLE_CLAIM, Shape::Claim);
    resolved.settlement_bookkeeping =
        Some(SettlementBookkeeping::ConflictResolved { open_kind: OPEN });
    pack.kinds.extend([
        table(&settlement.round, "test_settlement.rounds"),
        table(&settlement.strength, "test_settlement.strengths"),
        table(&settlement.restored, "test_settlement.restores"),
        open,
        resolved,
    ]);
    let key = |name: &Name, value: Value| {
        KeyDecl::new(
            name.clone(),
            value.clone(),
            value,
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
    };
    pack.keys.extend([
        key(
            &settlement.access_restricting_predicates,
            Value::Text(String::new()),
        ),
        key(
            &settlement.conflict_may_lift_restriction,
            Value::Bool(false),
        ),
        key(&settlement.archive_quiet_ms, Value::Int(1)),
    ]);
    pack.settlement = Some(settlement);
    let mut b = Bench::of(&core);
    b.tables = crate::core_body::part_a::testing::put_together(&core, &[pack]).unwrap();
    let defaults = core_setting::keys_new_in_build(&b.view(), &b.tables.keys).unwrap();
    b.apply(b.machine, defaults).unwrap();
    b
}

// Make a marker directly through Memory: the planner would not pin a proposal as a head.
fn conflict(origins: [u8; 2], propose: bool, check: impl FnOnce(Lane<'_, '_>, At, RowKey, RowKey)) {
    let mut b = bench();
    let owner = b.person("owner", PersonKind::Human);
    b.owner(owner);
    let entity = PutEntityInput {
        kind: KIND_NOTE,
        origin: b"subject".to_vec(),
        label: "Ana".into(),
        fields: BTreeMap::new(),
        level: 0,
        written_from: vec![],
    };
    let key: RowKey = output(&b.call(&PUT_ENTITY, owner, world(), &entity).unwrap());
    let subject = EntityId(Id::from_stored(&key.key).unwrap());
    let (_, cx) = b.framed(&derive_verb(), owner, world(), vec![]);
    let writer = write_context(&cx, &b.facts()).unwrap();
    let claim = |predicate, value: &str, origin, written_from| NewClaim {
        subject,
        predicate,
        value: value.into(),
        holds: Window::ALWAYS,
        place: world(),
        source: Source::Inferred,
        stake: Stake::Ordinary,
        level: 0,
        written_from,
        origin: vec![origin],
    };
    let predicate = Name::new("fact.drinks");
    let kind = b.tables.kinds.get(&KIND_CLAIM).unwrap().clone();
    let first = claim(predicate.clone(), "tea", origins[0], vec![key.clone()]);
    let (id, put) = core_memory::state_claim(&b.view(), &kind, &writer, first).unwrap();
    b.apply(owner.id, put).unwrap();
    let head = claim_key(subject, id);
    let second = claim(predicate, "coffee", origins[1], vec![key]);
    let (other, put) = if propose {
        moves::propose_claim(&b.view(), &kind, &writer, id, second)
    } else {
        core_memory::state_claim(&b.view(), &kind, &writer, second)
    }
    .unwrap();
    b.apply(owner.id, put).unwrap();
    let member = claim_key(subject, other);
    let marker = claim(OPEN, "", 3, vec![head.clone(), member.clone()]);
    let kind = b.tables.kinds.get(&OPEN).unwrap();
    let (id, put) = moves::state_settlement_bookkeeping(&b.view(), kind, &writer, marker).unwrap();
    b.apply(owner.id, put).unwrap();
    let view = b.view();
    let facts = CoreFacts {
        called_by: Some(&PACK),
        grant_basis: b.grant_basis(&owner),
        ..b.facts()
    };
    let lane = Lane::new(&cx, &view, &facts).unwrap();
    check(lane, pin(&view, claim_key(subject, id)), head, member);
}

#[test]
fn marker_refuses_unvetted_proposed_head() {
    conflict([1, 2], true, |lane, marker, _, proposal| {
        let try_head = |lane: &Lane<'_, '_>, key: RowKey| {
            let prior = body(lane.view, &key);
            let subject = pin(lane.view, entity_key(prior.subject));
            let fact = Fact {
                subject: subject.clone(),
                predicate: prior.predicate.to_string(),
                value: "water".into(),
                evidence: Source::Inferred,
                sources: vec![subject],
            };
            let item = Item::Marker(vec![pin(lane.view, key)], vec![fact]);
            let error = lane
                .step(lane.view, item, 0, &mut 0)
                .err()
                .expect("unvetted head");
            assert_eq!(error.word, CHANGED);
        };
        assert_eq!(body(lane.view, &proposal).approval, ApprovalState::Proposed);
        try_head(&lane, proposal.clone());
        try_head(&lane, marker.key);
        let (subject, id) = claim_of_key(&proposal).unwrap();
        let reject = core_memory::reject_claim(lane.view, subject, id).unwrap();
        let view = moves::claims_in_batch(lane.view, &reject, &lane.stamp);
        try_head(&Lane::new(lane.cx, &view, lane.facts).unwrap(), proposal);
    });
}

#[test]
fn resolve_keep_one_closes_losers_before_accepting_superseding_winner() {
    let mut proposal_first = false;
    let mut head_first = false;
    for origins in [[1, 2], [2, 1]] {
        conflict(origins, true, |lane, marker, head, proposal| {
            proposal_first |= proposal < head;
            head_first |= head < proposal;
            let pending = body(lane.view, &proposal);
            assert_eq!(pending.approval, ApprovalState::Proposed);
            assert_eq!(pending.supersedes, Some(claim_of_key(&head).unwrap().1));
            let step = lane
                .resolve(lane.view, marker, Some(proposal.clone()), "keep_one".into())
                .unwrap();
            let Landed::Resolved(_, _, losers, true) = step.landed else {
                panic!("a proposal was decided")
            };
            assert_eq!(losers, [head.clone()]);
            let after = moves::claims_in_batch(lane.view, &step.batch, &lane.stamp);
            assert_eq!(body(&after, &head).belief, BeliefState::Withdrawn);
            assert_eq!(body(&after, &proposal).approval, ApprovalState::Approved);
        });
    }
    assert!(proposal_first && head_first);
}

#[test]
fn undo_resolution_rejects_proposed_resolved_and_restores_marker_and_losers() {
    conflict([1, 2], false, |lane, marker, head, winner| {
        let step = lane
            .resolve(lane.view, marker, Some(winner), "keep_one".into())
            .unwrap();
        let Landed::Resolved(answer, open, losers, false) = step.landed else {
            panic!("a reversible settlement")
        };
        // Reproduce an old round with the withdrawals in place but the answer still held.
        let mut held = body(
            &moves::claims_in_batch(lane.view, &step.batch, &lane.stamp),
            &answer,
        );
        held.approval = ApprovalState::Proposed;
        let old = step
            .batch
            .put(Draft::of(answer.clone(), RESOLVED, world(), &held));
        let view = moves::claims_in_batch(lane.view, &old, &lane.stamp);
        let undo = Lane::new(lane.cx, &view, lane.facts).unwrap();
        assert_eq!(body(&view, &open).belief, BeliefState::Withdrawn);
        assert_eq!(body(&view, &head).belief, BeliefState::Withdrawn);
        let back = undo
            .undo_resolution(&view, lane.stamp.basis, &answer, &open, &losers)
            .unwrap();
        let after = moves::claims_in_batch(&view, &back, &undo.stamp);
        assert_eq!(body(&after, &answer).approval, ApprovalState::Rejected);
        assert_eq!(body(&after, &open).belief, BeliefState::Believed);
        assert_eq!(body(&after, &head).belief, BeliefState::Believed);
    });
}

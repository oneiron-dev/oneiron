use super::*;
use crate::core_body::part_a::testing::{Bench, core_declaration, id, world};
use core_decls::grant::Holder;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{Declaration, Version};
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
fn conflict(origins: [u8; 2], propose: bool) -> (Bench, Holder, At, RowKey, RowKey) {
    let (mut b, owner) = bench().with_owner();
    let subject = b.note(owner, b"subject", "Ana");
    let key = entity_key(subject);
    let writer = WriteContext {
        writer: core_rows::memory::Writer {
            id: owner.id,
            class: WriterClass::Human,
        },
        at: b.now(),
    };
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
    let marker = pin(&b.view(), claim_key(subject, id));
    b.called_by = Some(PACK);
    (b, owner, marker, head, member)
}

fn derive_one(b: &mut Bench, owner: Holder, item: Item) -> Result<Landed, (u32, Name)> {
    let request = Derive {
        round: id("round"),
        count: 1,
        items: vec![(vec![0], item)],
    };
    let round: Round = b.ask(&DERIVE_BATCH, owner, world(), &request);
    assert_eq!(round.items.len(), 1);
    round.items.into_iter().next().unwrap().1
}

#[test]
fn marker_refuses_unvetted_proposed_head() {
    let (mut b, owner, marker, _, proposal) = conflict([1, 2], true);
    let refuse = |b: &mut Bench, key: RowKey| {
        let view = b.view();
        let prior = body(&view, &key);
        let subject = pin(&view, entity_key(prior.subject));
        let fact = Fact {
            subject: subject.clone(),
            predicate: prior.predicate.to_string(),
            value: "water".into(),
            evidence: Source::Inferred,
            sources: vec![subject],
        };
        let item = Item::Marker(vec![pin(&view, key)], vec![fact]);
        assert_eq!(derive_one(b, owner, item).err(), Some((0, CHANGED)));
    };
    assert_eq!(body(&b.view(), &proposal).approval, ApprovalState::Proposed);
    refuse(&mut b, proposal.clone());
    refuse(&mut b, marker.key);
    let (subject, id) = claim_of_key(&proposal).unwrap();
    b.apply(
        owner.id,
        core_memory::reject_claim(&b.view(), subject, id).unwrap(),
    )
    .unwrap();
    refuse(&mut b, proposal);
}

#[test]
fn keep_one_decides_proposals_in_either_key_order_and_reverts_old_held_answers() {
    let mut orders = BTreeSet::new();
    for (origins, propose) in [([1, 2], true), ([2, 1], true), ([1, 2], false)] {
        let (mut b, owner, marker, head, winner) = conflict(origins, propose);
        if propose {
            orders.insert(winner.cmp(&head));
            let pending = body(&b.view(), &winner);
            assert_eq!(pending.approval, ApprovalState::Proposed);
            assert_eq!(pending.supersedes, Some(claim_of_key(&head).unwrap().1));
        }
        let item = Item::Resolve(marker.clone(), Some(winner.clone()), "keep_one".into());
        let Landed::Resolved(answer, open, losers, decided) =
            derive_one(&mut b, owner, item).unwrap()
        else {
            panic!("expected a resolution")
        };
        assert_eq!(decided, propose);
        assert_eq!(open, marker.key);
        assert_eq!(losers, [head.clone()]);
        let view = b.view();
        for key in [&open, &head] {
            assert_eq!(body(&view, key).belief, BeliefState::Withdrawn);
        }
        assert_eq!(body(&view, &winner).approval, ApprovalState::Approved);
        if propose {
            continue;
        }
        // Old rounds could leave the answer held under the stamp of the withdrawals.
        let mut held = body(&view, &answer);
        held.approval = ApprovalState::Proposed;
        let old = Draft::of(answer.clone(), RESOLVED, world(), &held);
        b.apply(owner.id, Batch::new().put(old)).unwrap();
        let round = RowKey::by_id(Name::new("test_settlement.rounds"), id("round"));
        let undo: Revert = (round, None);
        let (done, stayed): Reverted = b.ask(&REVERT_CLAIM, owner, world(), &undo);
        assert_eq!(done, [0]);
        assert!(stayed.is_empty());
        let after = b.view();
        assert_eq!(body(&after, &answer).approval, ApprovalState::Rejected);
        for key in [&open, &head] {
            assert_eq!(body(&after, key).belief, BeliefState::Believed);
        }
    }
    assert_eq!(orders.len(), 2);
}

use super::fixture::{Vault, fact_kind, sourced_claim, human, id, page};
use core_base::register::Name;
use core_memory::*;
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, Shape, View};

fn outside(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("a pack's sync job"), class: WriterClass::Outside }, at: Moment(at) }
}
fn approval(v: &Vault, subject: EntityId, id: ClaimId) -> ApprovalState {
    v.view().get(&claim_key(subject, id)).and_then(|row| row.read::<ClaimBody>()).expect("the claim reads").approval
}

#[test]
fn settlement_bookkeeping_approves_outside_tool_output_and_guards_shape() {
    use super::fixture::word;
    use core_memory::moves::state_settlement_bookkeeping;
    use core_rows::memory::TABLE_CLAIM;
    use core_rows::store::SettlementBookkeeping;

    let mut open = KindDecl::new(Name::new("test.open"), TABLE_CLAIM, Shape::Claim);
    open.settlement_bookkeeping = Some(SettlementBookkeeping::ConflictOpen);
    let mut resolved = KindDecl::new(Name::new("test.resolved"), TABLE_CLAIM, Shape::Claim);
    resolved.settlement_bookkeeping = Some(SettlementBookkeeping::ConflictResolved {
        open_kind: open.name.clone(),
    });
    let fact = fact_kind();
    let mut v = Vault::new();
    let subject = v.open_page(10, page("subject", None, vec![]));
    let entity = entity_key(subject);
    let new = |value: &str, source, origin: &str| NewClaim {
        written_from: vec![entity.clone()],
        ..sourced_claim(subject, "test.starts_at", value, source, Stake::Ordinary, origin)
    };
    let first = new("noon", Source::Inferred, "first");
    let (head, batch) = state_claim(&v.view(), &fact, &human(11), first).unwrap();
    v.apply(&human(11), batch);
    let other = new("dusk", Source::Imported, "second");
    let (pending, batch) =
        state_claim_holding_outside(&v.view(), &fact, &outside(12), other, true).unwrap();
    v.apply(&outside(12), batch);
    assert_eq!(approval(&v, subject, pending), ApprovalState::Proposed);
    let member = claim_key(subject, head);
    // A person's content claim with the same predicate cannot veto a settlement decision.
    let mut stated = new("noon", Source::UserStated, "statement");
    stated.predicate = resolved.name.clone();
    let (said, batch) = state_claim(&v.view(), &fact, &human(13), stated).unwrap();
    v.apply(&human(13), batch);

    let mut marker = new("", Source::ToolOutput, "marker");
    marker.predicate = open.name.clone();
    marker.written_from = vec![member.clone(), claim_key(subject, pending)];
    // Unlike an alternative in an open conflict, an answer's direct source must be approved.
    let mut held = marker.clone();
    held.origin = b"pending marker".to_vec();
    held.written_from = vec![member.clone(), claim_key(subject, said)];
    let (held_id, batch) =
        state_claim_holding_outside(&v.view(), &open, &outside(14), held, true).unwrap();
    v.apply(&outside(14), batch);
    let mut answer = new("keep_both", Source::ToolOutput, "answer");
    answer.predicate = resolved.name.clone();
    answer.written_from = vec![claim_key(subject, held_id)];
    let view = v.view();
    let result = state_settlement_bookkeeping(&view, &resolved, &outside(15), answer);
    assert_eq!(word(result), words::SOURCE_NOT_APPROVED);
    for (class, refusal) in [
        (WriterClass::Machine, words::STATES_NO_BELIEF),
        (WriterClass::Core, words::WRITES_NO_CONTENT),
    ] {
        let mut cx = outside(14);
        cx.writer.class = class;
        let result = state_settlement_bookkeeping(&view, &open, &cx, marker.clone());
        assert_eq!(word(result), refusal);
    }
    let write = |kind, new| state_settlement_bookkeeping(&view, kind, &outside(14), new);
    let mut bad = marker.clone();
    bad.predicate = fact.name.clone();
    assert_eq!(word(write(&fact, bad.clone())), words::NOT_SHOWN);
    assert_eq!(word(write(&open, bad)), words::NOT_SHOWN);
    let mut bad = marker.clone();
    bad.stake = Stake::Critical;
    assert_eq!(word(write(&open, bad)), words::NOT_SHOWN);
    let mut bad = marker.clone();
    bad.value = "answer".into();
    assert_eq!(word(write(&open, bad)), words::NOT_SHOWN);
    for from in [vec![member.clone()], vec![member.clone(), entity.clone()]] {
        let mut bad = marker.clone();
        bad.written_from = from;
        assert_eq!(word(write(&open, bad)), words::NOT_SHOWN);
    }

    for (class, source, wrong) in [
        (WriterClass::Outside, Source::ToolOutput, Source::Imported),
        (WriterClass::Human, Source::Inferred, Source::ToolOutput),
        (WriterClass::Agent, Source::Inferred, Source::Generated),
    ] {
        let name = format!("{class:?}");
        let cx = WriteContext {
            writer: Writer {
                id: id(&name),
                class,
            },
            at: Moment(15),
        };
        let view = v.view();
        marker.origin = name.into_bytes();
        marker.source = wrong;
        assert!(state_settlement_bookkeeping(&view, &open, &cx, marker.clone()).is_err());
        marker.source = source;
        let (id, batch) = state_settlement_bookkeeping(&view, &open, &cx, marker.clone()).unwrap();
        v.apply(&cx, batch);
        assert_eq!(approval(&v, subject, id), ApprovalState::Approved);
        let key = claim_key(subject, id);
        let view = v.view();
        let resolve = |new| state_settlement_bookkeeping(&view, &resolved, &cx, new);
        let mut answer = marker.clone();
        answer.predicate = resolved.name.clone();
        answer.written_from = vec![key.clone()];
        assert_eq!(word(resolve(answer.clone())), words::NOT_SHOWN);
        answer.value = "keep_both".into();
        answer.source = wrong;
        assert!(resolve(answer.clone()).is_err());
        answer.source = source;
        for from in [vec![], vec![key.clone(), key], vec![member.clone()]] {
            let mut bad = answer.clone();
            bad.written_from = from;
            assert_eq!(word(resolve(bad)), words::NOT_SHOWN);
        }
        let (id, batch) = resolve(answer).unwrap();
        v.apply(&cx, batch);
        assert_eq!(approval(&v, subject, id), ApprovalState::Approved);
    }
}

#[test]
fn only_admitted_ordinary_imports_bypass_an_outside_hold() {
    use ApprovalMove::{ApproveAtBirth, HoldForApproval};
    use Source::*;
    use Stake::{Critical, Ordinary};
    use WriterClass::*;
    for source in [
        UserStated, Observed, Inferred, Generated, PeerStated, Imported, ToolOutput,
    ] {
        for (writer, expected) in [
            (Human, [ApproveAtBirth, ApproveAtBirth]),
            (Agent, [ApproveAtBirth, HoldForApproval]),
            (Outside, [ApproveAtBirth, HoldForApproval]),
            (Machine, [HoldForApproval, HoldForApproval]),
            (Core, [HoldForApproval, HoldForApproval]),
        ] {
            let decisions = |admitted, hold| {
                [Ordinary, Critical]
                    .map(|stake| approval_at_birth_with(writer, source, stake, admitted, hold))
            };
            assert_eq!(
                [Ordinary, Critical].map(|s| approval_at_birth(writer, source, s)),
                expected
            );
            for admitted in [false, true] {
                let unheld = [Ordinary, Critical]
                    .map(|s| approval_at_birth_admitted(writer, source, s, admitted));
                assert_eq!(unheld, expected);
                assert_eq!(decisions(admitted, false), expected);
                let held = if writer == Outside && !(source == Imported && admitted) {
                    [HoldForApproval, HoldForApproval]
                } else {
                    expected
                };
                assert_eq!(decisions(admitted, true), held);
            }
        }
    }
}

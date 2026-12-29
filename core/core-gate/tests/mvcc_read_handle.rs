//! Gate reads: pinned snapshots and subscription invalidation across commits.

mod precision_sub_invalidation;

use core_gate::core_body::part_b::vault::{RECEIPTS, ReceiptsAsk};
use core_gate::{CallAnswer, CallReq, PinnedRead, PureReadOutcome, Times};
use core_people::Presented;
use core_rows::scope::Moment;
use proofs_host::calling_pack::CALL;
use proofs_host::read_pair::{HOOKED, LOGGED, ONE, PAIR, open, request};
use proofs_host::{decode, done, frame, log_place};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};

fn observation(pin: &PinnedRead, req: &CallReq, times: Times) -> usize {
    let result = pin.try_call_pure_read(req, times, None);
    let PureReadOutcome::Done { output, .. } = result else {
        panic!("a pair of pure reads must run without the writer: {result:?}");
    };
    let (outer, inner): ((u64, usize), (u64, usize)) = decode(&output);
    assert_eq!(outer, inner);
    assert_eq!(outer.0, pin.seq());
    outer.1
}

#[test]
fn mvcc_read_handle_matches_gate_call_and_isolates_snapshots_across_commits() {
    let mut vault = open();
    let handle = vault.host().gate().read_handle();
    let (req, times) = request(&mut vault, PAIR, ONE);
    let old = handle.pin();
    assert_eq!(observation(&old, &req, times), 0);
    done(vault.owner_answer(CALL, &(), log_place()), &CALL);
    let new = handle.pin();
    assert!(new.seq() > old.seq());
    assert_eq!(observation(&old, &req, times), 0);
    assert_eq!(observation(&new, &req, times), 1);
    assert_eq!(vault.host().gate().seq(), new.seq());

    let (mut receipts, times) = request(&mut vault, RECEIPTS, ONE);
    receipts.input = frame(
        postcard::to_allocvec(&ReceiptsAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
        })
        .unwrap(),
    );
    let trace = Arc::new(Mutex::new(core_store::ReadTrace::default()));
    let got = handle.try_call_pure_read(&receipts, times, Some(trace.clone()));
    let PureReadOutcome::Done {
        output,
        receipt,
        partial,
    } = got
    else {
        panic!("{got:?}")
    };
    {
        let trace = trace.lock().unwrap();
        let index = core_gate::kinds::RECEIPT_BY_TIME;
        assert_eq!(trace.index_tables.get(&index.name), Some(&index.table));
        assert!(
            trace
                .indexed_ranges
                .contains(&(index.name, 0u64.to_be_bytes().to_vec(), None))
        );
    }
    let (expected, applied) = done(vault.host().call(receipts.clone()), &RECEIPTS);
    assert_eq!(output, expected);
    assert_eq!(receipt.id, applied.id);
    assert_eq!(partial, applied.partial);
    receipts.presented = Presented::OneMachine;
    let PureReadOutcome::Refused(reason) = handle.try_call_pure_read(&receipts, times, None) else {
        panic!("unproved caller")
    };
    let CallAnswer::Refused { refusal, .. } = vault.host().call(receipts) else {
        panic!("unproved caller")
    };
    assert_eq!(reason, refusal);
}

#[test]
fn mvcc_read_handle_serves_16_concurrent_readers_while_writer_commits() {
    let mut vault = open();
    let (req, times) = request(&mut vault, PAIR, ONE);
    let mut denied = req.clone();
    denied.presented = Presented::OneMachine;
    let handle = vault.host().gate().read_handle();
    let start = Barrier::new(17);
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                let mut seq = handle.seq();
                start.wait();
                loop {
                    let last = finished.load(Ordering::Acquire);
                    let pin = handle.pin();
                    assert!(pin.seq() >= seq);
                    seq = pin.seq();
                    let rows = observation(&pin, &req, times);
                    assert!(matches!(
                        pin.try_call_pure_read(&denied, times, None),
                        PureReadOutcome::Refused(_)
                    ));
                    if last {
                        assert_eq!(rows, 50);
                        break;
                    }
                }
            });
        }
        start.wait();
        let writes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..50 {
                done(vault.owner_answer(CALL, &(), log_place()), &CALL);
                assert_eq!(handle.seq(), vault.host().gate().seq());
            }
        }));
        finished.store(true, Ordering::Release);
        writes.unwrap();
    });
}

#[test]
fn mvcc_read_handle_defers_writes_and_logged_reads_to_gate_thread() {
    let mut vault = open();
    let handle = vault.host().gate().read_handle();
    let before = handle.seq();
    for (verb, target) in [(CALL, ONE), (HOOKED, ONE), (LOGGED, ONE), (PAIR, CALL)] {
        let (req, times) = request(&mut vault, verb, target);
        assert!(matches!(
            handle.try_call_pure_read(&req, times, None),
            PureReadOutcome::NeedsGateThread
        ));
    }
    assert_eq!(vault.host().gate().seq(), before);
}

//! Deterministic queue pressure and cancellation at points no network client
//! can force precisely. Public link behavior runs against real peers in tests/mesh.rs.
use super::*;
use crate::identity::test_identity;
use std::future::pending;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

fn admitted<const N: usize>() -> (Mesh, [MachineId; N]) {
    let config = MeshConfig {
        listen: vec!["127.0.0.1:0".parse().unwrap()],
        ..MeshConfig::default()
    };
    let mesh = Mesh::start(&test_identity(), config, true).unwrap();
    let peers = std::array::from_fn(|_| {
        let peer = test_identity();
        mesh.shared.desk.offer(peer.binding(), true).unwrap();
        peer.machine()
    });
    mesh.follow(&mut |_, _| Judgement::Admitted(BTreeSet::from([alpn::REPLICA.to_vec()])));
    (mesh, peers)
}

#[test]
fn remote_close_reasons_are_sanitized_before_entering_receipts() {
    for word in [words::MACHINE_REVOKED, "machine.unknown_machine"] {
        assert_eq!(sanitize_close_reason(word.as_bytes()), word);
    }
    for word in [
        b"".as_slice(),
        b"bad\nreason",
        b"\x1b[31mspoof",
        &[b'a'; MAX_CLOSE_WORD + 1],
    ] {
        assert_eq!(sanitize_close_reason(word), words::CONNECTION_ENDED);
    }
}

#[test]
fn only_opposite_sides_compete_and_the_lower_machine_keeps_its_dial() {
    use Side::{Accepted, Dialed};
    let mut ids = [test_identity().machine(), test_identity().machine()];
    ids.sort_unstable();
    let [low, high] = ids;
    assert_ne!(low, high);
    for (me, peer, winning) in [(low, high, Dialed), (high, low, Accepted)] {
        for old in [Dialed, Accepted] {
            for new in [Dialed, Accepted] {
                assert_eq!(
                    incoming_loses_duplicate_tie(me, peer, old, new),
                    old == winning && new != winning
                );
            }
        }
    }
}

fn usage(q: &Outbound) -> (usize, usize, usize) {
    (
        q.bulk_queued.load(Ordering::Relaxed),
        q.bulk_bytes.load(Ordering::Relaxed),
        q.interactive_bytes.load(Ordering::Relaxed),
    )
}

#[test]
fn full_interactive_channel_rolls_back_both_lanes_and_close_releases_the_rest() {
    let (q, rx) = Outbound::new();
    let to = test_identity().machine();
    for _ in 0..INTERACTIVE_QUEUE_BATCHES {
        q.enqueue(to, vec![Vec::new()], 4, &[]).unwrap();
    }
    assert!(q.enqueue(to, vec![vec![1]], 5, &[vec![2]]).is_err());
    assert_eq!(usage(&q), (0, 0, 4 * INTERACTIVE_QUEUE_BATCHES));
    drop(rx);
    assert_eq!(usage(&q), (0, 0, 0));
}

#[test]
fn bulk_key_guard_releases_on_drop_and_backpressure_rollback() {
    let (queues, _rx) = Outbound::new();
    let to = test_identity().machine();
    let in_flight_bulk = Arc::default();
    let key = [3; 32];
    let enqueue = || queues.enqueue_keyed(to, &in_flight_bulk, key, &[vec![1]]);
    let (guard, pending) = enqueue().unwrap().unwrap();
    assert!(lock(&in_flight_bulk).contains(&key));
    drop(guard);
    assert!(lock(&in_flight_bulk).is_empty());
    drop(pending);

    let _full = PendingBulk::reserve(&queues, &vec![Vec::new(); MAX_BULK_QUEUED]).unwrap();
    let before = queues.bulk_room();
    assert_eq!(before.available_frames, 0);
    assert!(enqueue().is_err());
    assert!(lock(&in_flight_bulk).is_empty());
    assert_eq!(queues.bulk_room(), before);
}

#[test]
fn bulk_budget_returns_per_frame_and_opens_for_one_oversized_batch() {
    let small = 1 << 20;
    let to = test_identity().machine();
    for (a, b) in [
        (small, MAX_BULK_OUTBOUND_BYTES - small),
        (40 << 20, 40 << 20),
    ] {
        let (q, mut rx) = Outbound::new();
        let bulk = [vec![0; a], vec![0; b]];
        let total = a + b;
        assert!(total >= MAX_BULK_OUTBOUND_BYTES);
        let mut batch = q.enqueue(to, vec![vec![1]], 5, &bulk).unwrap().unwrap();
        assert_eq!(usage(&q), (2, total, 5));
        assert!(PendingBulk::reserve(&q, &[vec![1]]).is_none());
        assert!(
            q.enqueue(to, vec![vec![2]], 5, &[vec![3], vec![4]])
                .is_err()
        );
        assert_eq!(usage(&q), (2, total, 5));
        let first = batch.take_frame(a);
        let last = batch.take_frame(b);
        drop(batch);
        assert!(PendingBulk::reserve(&q, &[vec![1]]).is_none());
        drop(first);
        assert_eq!(usage(&q), (1, b, 5));
        assert!(PendingBulk::reserve(&q, &bulk).is_none());
        assert_eq!(
            PendingBulk::reserve(&q, &bulk[..1]).is_some(),
            total == MAX_BULK_OUTBOUND_BYTES
        );
        assert_eq!(usage(&q), (1, b, 5));
        drop(last);
        assert_eq!(usage(&q), (0, 0, 5));
        assert!(rx.try_recv().is_ok());
        assert_eq!(usage(&q), (0, 0, 0));

        let max = MAX_INTERACTIVE_OUTBOUND_BYTES;
        q.enqueue(to, vec![Vec::new()], max, &[]).unwrap();
        assert!(q.enqueue(to, vec![vec![1]], 5, &bulk).is_err());
        assert_eq!(usage(&q), (0, 0, max));
        drop(rx);
        assert_eq!(usage(&q), (0, 0, 0));
        let pending = PendingBulk::reserve(&q, &bulk).unwrap();
        assert_eq!(usage(&q), (2, total, 0));
        drop(pending);
        assert_eq!(usage(&q), (0, 0, 0));
    }
}

#[test]
fn partial_drains_keep_readers_asleep_until_the_watermark_clears() {
    let (mesh, [peer]) = admitted();
    let large = INBOUND_BACKPRESSURE_BYTES + (1 << 20);
    lock(&mesh.shared.inbound).push_batch(
        peer,
        vec![vec![1], vec![2], vec![], vec![0; large], vec![3]],
    );
    let mut cx = Context::from_waker(Waker::noop());
    let mut wait = pin!(mesh.shared.wait_inbound_room_until(pending()));
    let mut drained = pin!(mesh.shared.inbound_drained.notified());
    assert!(wait.as_mut().poll(&mut cx).is_pending());
    assert!(drained.as_mut().poll(&mut cx).is_pending());
    assert_eq!(
        mesh.take_up_to(2 * inbound_frame_cost(1)),
        vec![(peer, vec![1]), (peer, vec![2])]
    );
    assert_eq!(mesh.take_up_to(0), vec![(peer, vec![])]);
    assert_eq!(
        mesh.inbound_queued_bytes(),
        inbound_frame_cost(large) + inbound_frame_cost(1)
    );
    assert!(lock(&mesh.shared.inbound).is_backpressured());
    assert!(drained.as_mut().poll(&mut cx).is_pending());
    assert!(wait.as_mut().poll(&mut cx).is_pending());
    let taken = mesh.take_up_to(1);
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].1.len(), large);
    assert_eq!(mesh.inbound_queued_bytes(), inbound_frame_cost(1));
    assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(true));
    assert_eq!(mesh.take(), vec![(peer, vec![3])]);
    assert_eq!(mesh.inbound_queued_bytes(), 0);
}

#[test]
fn unfinished_batches_and_bulk_reads_share_room_until_cancellation() {
    let (mesh, []) = admitted();
    let shared = &mesh.shared;
    let mut cx = Context::from_waker(Waker::noop());
    let mut batch = InboundReservation::new(shared);
    let mut bulk = InboundReservation::new(shared);
    let half = INBOUND_BACKPRESSURE_BYTES / 2;
    let first = half - INBOUND_FRAME_OVERHEAD;
    assert_eq!(
        pin!(batch.reserve(pending::<()>(), first, true)).poll(&mut cx),
        Poll::Ready(true)
    );
    let mut other = InboundReservation::new(shared);
    // Do not let another unfinished batch take room the first may still need.
    assert!(
        pin!(other.reserve(pending::<()>(), 8, true))
            .poll(&mut cx)
            .is_pending()
    );
    let cost = inbound_frame_cost(half);
    assert_eq!(
        pin!(bulk.reserve(pending::<()>(), cost, false)).poll(&mut cx),
        Poll::Ready(true)
    );
    assert!(lock(&shared.inbound).is_backpressured());
    {
        let mut next = pin!(batch.reserve(pending::<()>(), half + 1, true));
        assert!(next.as_mut().poll(&mut cx).is_pending());
        drop(bulk);
        assert_eq!(next.as_mut().poll(&mut cx), Poll::Ready(true));
    }
    // The last block may cross an otherwise empty budget. A second stream must still wait.
    let last = INBOUND_FRAME_OVERHEAD;
    assert_eq!(
        pin!(batch.reserve(pending::<()>(), last, false)).poll(&mut cx),
        Poll::Ready(true)
    );
    assert_eq!(
        lock(&shared.inbound).in_flight_bytes,
        INBOUND_BACKPRESSURE_BYTES + 1
    );
    {
        let mut read = pin!(other.reserve(pending::<()>(), 8, true));
        assert!(read.as_mut().poll(&mut cx).is_pending());
        drop(batch);
        assert_eq!(read.as_mut().poll(&mut cx), Poll::Ready(true));
    }
    assert_eq!(lock(&shared.inbound).in_flight_bytes, 8);
    drop(other);
    assert_eq!(lock(&shared.inbound).in_flight_bytes, 0);
}

#[test]
fn empty_frames_use_capacity_until_taken_or_revoked() {
    let cost = inbound_frame_cost(0);
    assert!(cost > 0);
    assert_eq!(cost, INBOUND_FRAME_OVERHEAD);
    assert_eq!(inbound_frame_cost(128), 128 + cost);
    assert_eq!(inbound_frame_cost(usize::MAX), usize::MAX);
    let (mesh, [m1, m2]) = admitted();
    let shared = &mesh.shared;
    let check = |count, bytes, full| {
        let q = lock(&shared.inbound);
        assert_eq!(
            (q.frames.len(), q.bytes, q.is_backpressured()),
            (count, bytes, full)
        );
    };
    let limit = MAX_INBOUND_FRAMES;
    let fill = |n| assert!(InboundReservation::new(shared).deliver(m1, vec![Vec::new(); n]));
    struct Woken(AtomicBool);
    impl std::task::Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let flag = Arc::new(Woken(AtomicBool::new(false)));
    let waker = Waker::from(flag.clone());
    let mut cx = Context::from_waker(&waker);
    fill(10);
    check(10, 10 * cost, false);
    assert_eq!(
        pin!(shared.wait_inbound_room_until(pending())).poll(&mut cx),
        Poll::Ready(true)
    );
    fill(limit - 10);
    check(limit, limit * cost, true);
    for revoke in [false, true] {
        if revoke {
            fill(limit);
            let rest = vec![vec![], vec![], vec![], vec![0xAB; 100]];
            assert!(InboundReservation::new(shared).deliver(m2, rest));
            assert!(lock(&shared.inbound).is_backpressured());
        }
        let mut wait = pin!(shared.wait_inbound_room_until(pending()));
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        flag.0.store(false, Ordering::Relaxed);
        if revoke {
            shared.revoke(m1);
            check(4, 4 * cost + 100, false);
        } else {
            assert_eq!(mesh.take().len(), limit);
        }
        assert!(flag.0.load(Ordering::Relaxed));
        assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(true));
        if revoke {
            let survivors = mesh.take();
            assert_eq!(survivors.len(), 4);
            assert!(survivors.iter().all(|(id, _)| *id == m2));
        }
        check(0, 0, false);
    }
    let mut queue = InboundQueue {
        bytes: INBOUND_BACKPRESSURE_BYTES,
        ..InboundQueue::default()
    };
    assert!(!queue.is_backpressured());
    queue.push_batch(m2, vec![Vec::new()]);
    queue.bytes = INBOUND_BACKPRESSURE_BYTES;
    assert!(queue.is_backpressured());
    assert_eq!(queue.take_all().len(), 1);
    assert_eq!(queue.bytes, 0);
    assert!(!queue.is_backpressured());
}

#[test]
fn a_zero_byte_reservation_releases_exactly_once_even_if_a_successor_already_started() {
    let (mesh, [peer_id]) = admitted();
    let shared = &mesh.shared;
    let mut cx = Context::from_waker(Waker::noop());

    let mut zero = InboundReservation::new(shared);
    assert_eq!(
        pin!(zero.reserve(pending::<()>(), 0, true)).poll(&mut cx),
        Poll::Ready(true)
    );
    assert_eq!(zero.bytes, 0);
    assert!(zero.multi_block);
    assert!(lock(&shared.inbound).multi_block_active);

    let mut waiter = InboundReservation::new(shared);
    {
        let mut wait_fut = pin!(waiter.reserve(pending::<()>(), 8, true));
        assert!(wait_fut.as_mut().poll(&mut cx).is_pending());

        drop(zero);
        assert!(!lock(&shared.inbound).multi_block_active);
        assert_eq!(wait_fut.as_mut().poll(&mut cx), Poll::Ready(true));
    }
    assert!(lock(&shared.inbound).multi_block_active);
    assert_eq!(lock(&shared.inbound).in_flight_bytes, 8);

    // Pause the delivery inside its wake callback. A second reader can already
    // claim the batch, and the first reader's Drop must not release it again.
    let mut before = pin!(shared.inbound_drained.notified());
    assert!(before.as_mut().poll(&mut cx).is_pending());
    let (wake, woken) = std::sync::mpsc::channel();
    mesh.set_wake(Arc::new(move || {
        let (ready, wait) = std::sync::mpsc::channel();
        wake.send(ready).unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
    }));
    let state = || {
        let q = lock(&shared.inbound);
        (q.multi_block_active, q.in_flight_bytes)
    };
    std::thread::scope(|scope| {
        let sent = scope.spawn(move || waiter.deliver(peer_id, vec![vec![0xAB]]));
        let resume = woken.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(state(), (false, 0));
        assert_eq!(before.as_mut().poll(&mut cx), Poll::Ready(()));
        let mut next = InboundReservation::new(shared);
        assert_eq!(
            pin!(next.reserve(pending::<()>(), 4, true)).poll(&mut cx),
            Poll::Ready(true)
        );
        let mut after = pin!(shared.inbound_drained.notified());
        assert!(after.as_mut().poll(&mut cx).is_pending());
        resume.send(()).unwrap();
        assert!(sent.join().unwrap());
        assert!(after.as_mut().poll(&mut cx).is_pending());
        assert_eq!(state(), (true, 4));
    });
    *lock(&shared.wake) = None;
    assert_eq!(state(), (false, 0));
    assert_eq!(mesh.take(), vec![(peer_id, vec![0xAB])]);

    let mut rejected = InboundReservation::new(shared);
    assert_eq!(
        pin!(rejected.reserve(pending::<()>(), 0, true)).poll(&mut cx),
        Poll::Ready(true)
    );
    let mut after_reject = pin!(shared.inbound_drained.notified());
    assert!(after_reject.as_mut().poll(&mut cx).is_pending());
    assert!(!rejected.deliver(test_identity().machine(), vec![vec![0xCD]]));
    assert!(!lock(&shared.inbound).multi_block_active);
    assert_eq!(after_reject.as_mut().poll(&mut cx), Poll::Ready(()));
}

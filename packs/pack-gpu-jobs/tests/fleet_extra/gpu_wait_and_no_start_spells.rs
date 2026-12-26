//! The wait history of the home placing pass: an order that waits for its first start crosses the Owner's mark once a
//! spell, and so does the queue that starts nothing, though the orders in it come and go. Both are read on
//! `gpu.order.read` with the selector `wait`.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use laboratory::*;
use pack_gpu_jobs::forms::waits::{self, AFTER_MS};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{jobs, keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, holds, refused};

/// The mark of these tests: four passes of the loops cross it.
const MARK: u64 = 100_000;

fn mark(v: &mut Vault, ms: u64) {
    v.put_setting(AFTER_MS, Value::Int(ms as i64));
}

/// How many orders of the queue may run at once.
fn cap(v: &mut Vault, most: i64) {
    let caps = Value::Map([("queue".into(), Value::Int(most))].into());
    v.put_setting(keys::CAPS, caps);
}

/// An order of the queue, and when it opened.
fn queued(v: &mut Vault) -> (Id, core_pack_api::rows::scope::Moment) {
    let order = order(v, &pin("waits"), world(), |o| {
        o.limits.caps.push("queue".into())
    });
    (order, seen(v, order).row.placed_at)
}

fn ask(order: Id, tail: &[u8]) -> core_pack_api::ActInput {
    frame([&bytes(&OrderRef { order }), tail].concat())
}

/// The crossings of the order's own wait, and those of the queue it was in.
fn history(v: &mut Vault, order: Id) -> [Vec<WaitEvent>; 2] {
    let read = v.owner_frame(verbs::ORDER_READ, ask(order, waits::TAG), world());
    let read: WaitHistory = decode(&done(read, &verbs::ORDER_READ).0);
    assert!(read.events.is_sorted_by_key(|event| (event.at, event.id)));
    let (queue, own) = read.events.into_iter().partition(|event| event.queue);
    [own, queue]
}

fn members(event: &WaitEvent) -> Vec<Id> {
    event.members.iter().map(|member| member.order).collect()
}

/// The run of the order's attempt one ends well.
fn finish(v: &mut Vault, scope: &Scope, order: Id) {
    let key = key_of(&seen(v, order), 1);
    scope.end(v.this_machine().id, key, words::EXITED, Some(0), 1_000);
}

/// One crossing of the order and one of its queue, with why it waited; neither time, another mark nor a reopen adds
/// or takes back one. A start ends both, and an order that starts or is cancelled within the mark crosses nothing.
#[test]
fn waiting_order_has_one_crossing() {
    let (mut v, scope) = vault(false, None);
    mark(&mut v, MARK);
    let (first, opened) = queued(&mut v);
    passes(&mut v, 3);
    assert_eq!(history(&mut v, first), [vec![], vec![]]);
    passes(&mut v, 1);
    let crossed = history(&mut v, first);
    let [[own], [queue]] = [&crossed[0][..], &crossed[1][..]] else {
        panic!("{crossed:?}")
    };
    let waited = own.at.0 - opened.0;
    assert!(own.active && own.since == opened && (MARK..MARK + 31_000).contains(&waited));
    let OrderState::Open { blocked, .. } = seen(&mut v, first).state.state else {
        panic!()
    };
    assert_eq!(
        (members(own), &own.members[0].blocked),
        (vec![first], &blocked)
    );
    assert_eq!(
        (queue.since, queue.at, &queue.members),
        (own.since, own.at, &own.members)
    );
    assert_ne!(queue.id, own.id);
    passes(&mut v, 4);
    for other in [0, 10 * MARK, MARK] {
        mark(&mut v, other);
        passes(&mut v, 1);
    }
    v.reopen();
    assert_eq!(history(&mut v, first), crossed);

    for tail in [&b"wai"[..], b"waitt", b"WAIT", b"\0", b"wait\0"] {
        let refusal = refused(v.owner_frame(verbs::ORDER_READ, ask(first, tail), world()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{tail:?}");
    }
    let away = core_pack_api::rows::scope::Place::whole_world(id("elsewhere"));
    let hidden = refused(v.owner_frame(verbs::ORDER_READ, ask(first, waits::TAG), away));
    assert_eq!(hidden.word, words::NO_SUCH_ORDER);

    serving(&mut v);
    cap(&mut v, 1);
    passes(&mut v, 3);
    assert_eq!(seen(&mut v, first).state.state, OrderState::Placed { n: 1 });
    let ended = crossed.map(|mut events| {
        events.iter_mut().for_each(|event| event.active = false);
        events
    });
    assert_eq!(history(&mut v, first), ended);
    finish(&mut v, &scope, first);
    passes(&mut v, 2);
    let fast = queued(&mut v).0;
    passes(&mut v, 1);
    finish(&mut v, &scope, fast);
    passes(&mut v, 1);
    cap(&mut v, 0);
    let early = queued(&mut v).0;
    passes(&mut v, 1);
    cancel(&mut v, early);
    passes(&mut v, 5);
    for quick in [fast, early] {
        assert_eq!(history(&mut v, quick), [vec![], vec![]]);
    }
}

/// The queue's spell runs from the first order in it though that one goes, and ends when something starts or nothing
/// is left; each spell is one incident for all who are in it when it crosses, and for no other.
#[test]
fn quiet_queue_survives_turnover() {
    let (mut v, scope) = vault(false, None);
    serving(&mut v);
    mark(&mut v, MARK);
    cap(&mut v, 0);
    let (a, opened) = queued(&mut v);
    passes(&mut v, 2);
    let (b, _) = queued(&mut v);
    cancel(&mut v, a);
    passes(&mut v, 2);
    let [own, spell] = history(&mut v, b);
    assert_eq!(
        (own, spell[0].since, members(&spell[0])),
        (vec![], opened, vec![b])
    );
    assert_eq!(history(&mut v, a), [vec![], vec![]]);
    let (c, _) = queued(&mut v);
    cancel(&mut v, b);
    passes(&mut v, 2);
    assert_eq!(history(&mut v, c), [vec![], vec![]]);
    assert!(history(&mut v, b)[1][0].active);
    cap(&mut v, 1);
    passes(&mut v, 2);
    assert!(!history(&mut v, b)[1][0].active, "a start ends the spell");
    finish(&mut v, &scope, c);
    passes(&mut v, 2);

    cap(&mut v, 0);
    let (d, opened) = queued(&mut v);
    let (e, _) = queued(&mut v);
    passes(&mut v, 4);
    let [own, next] = history(&mut v, d);
    let mut both = vec![d, e];
    both.sort();
    assert_eq!(
        (next[0].since, members(&next[0]), own.len()),
        (opened, both, 1)
    );
    assert_ne!(next[0].id, spell[0].id);
    assert_eq!(history(&mut v, e)[1], next);
    // Both go and another comes between two passes: the queue was empty, so it begins again.
    cancel(&mut v, d);
    cancel(&mut v, e);
    let (f, opened) = queued(&mut v);
    passes(&mut v, 4);
    assert_eq!(history(&mut v, f)[1][0].since, opened);
    mark(&mut v, 0);
    let (g, _) = queued(&mut v);
    passes(&mut v, 1);
    let [own, spell] = history(&mut v, g);
    assert_eq!(
        (own.len(), spell.len()),
        (1, 0),
        "at zero at the first look"
    );
}

/// The two answers of the one verb read as the one form its declaration names.
#[test]
fn walked_order_forms_round_trip_both_gate_answers() {
    struct RoundTrip(Vec<(core_pack_api::base::register::Name, Vec<u8>)>, usize);
    impl core_pack_api::FormWalker for RoundTrip {
        fn bytes(&mut self, _: core_pack_api::base::register::Name) {}
        fn form<T: serde::Serialize + serde::de::DeserializeOwned + 'static>(
            &mut self,
            name: core_pack_api::base::register::Name,
        ) {
            for (_, told) in self.0.iter().filter(|(own, _)| *own == name) {
                assert_eq!(&bytes(&decode::<T>(told)), told);
                self.1 += 1;
            }
        }
    }
    let (mut v, _) = vault(false, None);
    mark(&mut v, 0);
    let (order, _) = queued(&mut v);
    passes(&mut v, 1);
    let mut told = Vec::new();
    for tail in [&b""[..], waits::TAG] {
        let ask = ask(order, tail);
        told.push((names::ORDER_QUERY, ask.args.clone()));
        let read = v.owner_frame(verbs::ORDER_READ, ask, world());
        told.push((names::ORDER_SEEN, done(read, &verbs::ORDER_READ).0));
    }
    let mut check = RoundTrip(told, 0);
    walk(&mut check);
    assert_eq!(check.1, 4);
}

/// An erased order is in no history row at once, and in no cursor after the next pass; who waited beside it keeps
/// the crossing.
#[test]
fn erased_member_leaves_no_stale_queue_crossing_reference() {
    let (mut v, _) = vault(false, None);
    mark(&mut v, MARK);
    cap(&mut v, 0);
    let [a, b] = [queued(&mut v).0, queued(&mut v).0];
    passes(&mut v, 4);
    let before = history(&mut v, b)[1][0].clone();
    assert_eq!(before.members.len(), 2);
    let kept = |v: &mut Vault, order: Id| {
        let rows = v.rows_and_reopen().into_iter();
        let own = |key: &RowKey| [waits::HISTORY, waits::CURSOR].contains(&key.table);
        let named = order.to_stored();
        let rows = rows
            .filter(|(key, row)| own(key) && (holds(&key.key, &named) || holds(&row.body, &named)));
        rows.map(|(key, _)| key.table).collect::<Vec<_>>()
    };
    v.erase(&RowKey::by_id(kinds::ORDER, a), world());
    assert!(!kept(&mut v, a).contains(&waits::HISTORY));
    let after = &history(&mut v, b)[1][0];
    assert_eq!(
        (after.id, after.since, members(after)),
        (before.id, before.since, vec![b])
    );
    v.erase(&RowKey::by_id(kinds::ORDER, b), world());
    let _: PassReport = v.owner(jobs::LOOP_PLACE, &(), world());
    for gone in [a, b] {
        assert!(kept(&mut v, gone).is_empty());
    }
}

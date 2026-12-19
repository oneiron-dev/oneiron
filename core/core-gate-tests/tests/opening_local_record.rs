//! Race real Store snapshots, including across a restart of the deciding copy.
use core_base::{Id, Purpose, register::Name};
use core_checkin::AskId;
use core_gate::kinds::opening::{Binding, approve, deny, erase, join, release, reserve};
use core_gate::{Clock, HeldId, ReceiptId, Times, kinds};
use core_grant::{GrantId, Reach};
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, Change, Draft, Indexed, OverLive, ReaderRule, Row, RowKey, Shape, Stamp, View, words,
};
use core_secret::FileKey;
use core_store::{Snapshot, Store, WriteHandle};
use std::sync::Arc;

fn id(n: u8) -> Id {
    Id::of(Purpose::new("test.gate.opening"), &[&[n]])
}

fn binding(n: u8) -> Binding {
    Binding {
        requester: PersonId(id(1)),
        key: Name::new("test.publish"),
        reach: Reach::Vault,
        ask: AskId::of(&[&[n]]),
        held: HeldId::of(&[&[n]]),
        request: id(n),
        attached: true,
    }
}

struct At(u64);

impl Clock for At {
    fn now(&self) -> Times {
        Times {
            authority: Moment(self.0),
            recording: Moment(7),
        }
    }
}

impl At {
    fn change(&self, batch: Batch) -> Change {
        let stamp = Stamp {
            who: id(2),
            when: self.now().recording,
            basis: id(3),
            machine: id(4),
        };
        Change::from_batch(batch, &stamp)
    }

    fn apply(&self, writer: &mut WriteHandle, batch: Batch) {
        writer.apply(self.change(batch)).unwrap();
    }
}

struct PointOnly<'a>(&'a Snapshot);

impl View for PointOnly<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }
    fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("opening point operations must never scan");
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

fn absent(view: &Snapshot, bytes: &[u8]) {
    for (key, row) in view.raw_rows() {
        assert!(!key.key.windows(bytes.len()).any(|w| w == bytes));
        assert!(!row.to_stored().windows(bytes.len()).any(|w| w == bytes));
    }
}

fn check_kind(view: &Snapshot, expected_rows: usize) {
    let rows: Vec<_> = view.raw_rows().collect();
    assert_eq!(rows.len(), expected_rows);
    let (key, row) = rows[0];
    let kind = kinds::kinds()
        .into_iter()
        .find(|k| k.name == row.kind)
        .unwrap();
    assert_eq!(kind.table, key.table);
    assert_eq!(kind.shape, Shape::Table);
    assert!(!kind.travels());
    assert_eq!(kind.over_live, OverLive::NotImaged);
    assert_eq!(kind.indexed, Indexed::default());
    assert_eq!(kind.readers, ReaderRule::Undeclared);
    for (key, row) in rows {
        assert_eq!(row.kind, kind.name);
        assert_eq!(key.table, kind.table);
        assert!(Id::from_stored(&key.key).is_some());
    }
}

fn refuses(view: &dyn View, wrong: &Binding) {
    let _ = join(view, wrong).unwrap_err();
    let _ = deny(view, wrong, Moment(10)).unwrap_err();
    let _ = approve(view, wrong, ReceiptId(id(5)), None).unwrap_err();
    let _ = release(view, wrong).unwrap_err();
}

const DENIAL: u64 = u64::MAX - 10;
const REASON: &str = "private explanation";

fn race_and_deny(store: &Store, writer: &mut WriteHandle, first: &Binding) -> Vec<Batch> {
    let other = binding(11);
    let clock = At(DENIAL);
    let place = Place::whole_world(id(6));
    let start = |b: &Binding| {
        reserve(
            &PointOnly(&store.snapshot()),
            b,
            place,
            Some(REASON),
            clock.now().authority,
            Some(10),
        )
        .unwrap()
    };
    let (winner, loser) = (start(first), start(&other));
    clock.apply(writer, winner);
    assert_eq!(
        writer.apply(clock.change(loser)).unwrap_err().word,
        words::STALE
    );
    let pending = store.snapshot();
    check_kind(&pending, 1);
    assert_eq!(
        join(&PointOnly(&pending), first).unwrap().reason.as_deref(),
        Some(REASON)
    );
    for wrong in [
        Binding {
            ask: other.ask,
            ..first.clone()
        },
        Binding {
            held: other.held,
            ..first.clone()
        },
        Binding {
            request: other.request,
            ..first.clone()
        },
        Binding {
            attached: false,
            ..first.clone()
        },
    ] {
        refuses(&PointOnly(&pending), &wrong);
    }
    let late = approve(&PointOnly(&pending), first, ReceiptId(id(5)), None).unwrap();
    clock.apply(
        writer,
        deny(&PointOnly(&pending), first, clock.now().authority).unwrap(),
    );
    let denied = store.snapshot();
    let joined = join(&PointOnly(&denied), first).unwrap();
    assert_eq!((joined.reason, joined.approval), (None, None));
    absent(&denied, REASON.as_bytes());
    assert!(approve(&PointOnly(&denied), first, ReceiptId(id(5)), None).is_err());
    assert!(
        reserve(
            &PointOnly(&denied),
            &other,
            place,
            None,
            Moment(u64::MAX),
            Some(0)
        )
        .is_err()
    );
    let drop = release(&PointOnly(&denied), first).unwrap();
    let erase_first = erase(&denied, first.requester).unwrap();
    clock.apply(writer, drop.clone());
    vec![late, drop, erase_first]
}

fn retry_after_reopen(store: &Store, writer: &mut WriteHandle, next: &Binding) {
    let place = Place::whole_world(id(7));
    let retry = |b: &Binding, at: u64, delay| {
        reserve(
            &PointOnly(&store.snapshot()),
            b,
            place,
            Some("changed"),
            At(at).now().authority,
            delay,
        )
    };
    for (at, delay) in [
        (DENIAL - 1, Some(0)),
        (DENIAL + 9, Some(10)),
        (u64::MAX, Some(11)),
        (u64::MAX, None),
        (u64::MAX, Some(-1)),
    ] {
        assert!(retry(next, at, delay).is_err());
    }
    for distinct in [
        Binding {
            requester: PersonId(id(9)),
            ..next.clone()
        },
        Binding {
            key: Name::new("test.other"),
            ..next.clone()
        },
        Binding {
            reach: Reach::At(place),
            ..next.clone()
        },
    ] {
        assert!(retry(&distinct, DENIAL, Some(10)).is_ok());
    }
    let at = DENIAL + 10;
    let winner = retry(next, at, Some(10)).unwrap();
    let loser = retry(&binding(13), at, Some(10)).unwrap();
    At(at).apply(writer, winner);
    assert_eq!(
        writer.apply(At(at).change(loser)).unwrap_err().word,
        words::STALE
    );
    assert!(
        join(&PointOnly(&store.snapshot()), next)
            .unwrap()
            .approval
            .is_none()
    );
}

fn approve_and_erase(store: &Store, writer: &mut WriteHandle, next: &Binding) {
    let clock = At(u64::MAX);
    let receipt = ReceiptId(id(14));
    let grant = Some(GrantId::of(&[b"one requester"]));
    clock.apply(
        writer,
        approve(&PointOnly(&store.snapshot()), next, receipt, grant).unwrap(),
    );
    let approved = store.snapshot();
    let joined = join(&PointOnly(&approved), next).unwrap();
    assert_eq!(joined.approval, Some((receipt, grant)));
    assert_eq!(joined.reason, None);
    absent(&approved, b"changed");
    assert!(deny(&PointOnly(&approved), next, clock.now().authority).is_err());
    let place = Place::whole_world(next.requester.0);
    let start = |snap: &Snapshot, b: &Binding| {
        reserve(
            &PointOnly(snap),
            b,
            place,
            Some(REASON),
            clock.now().authority,
            Some(0),
        )
    };
    assert!(start(&approved, &binding(15)).is_err());
    let pending = Binding {
        reach: Reach::At(place),
        ..binding(16)
    };
    let same_actor_other_key = Binding {
        key: Name::new("test.second"),
        attached: false,
        ..binding(19)
    };
    let other = Binding {
        requester: PersonId(id(18)),
        ..binding(17)
    };
    // Distinct slots for the same requester do not conflict on the same snapshot.
    let b_pending = start(&approved, &pending).unwrap();
    let b_other_key = start(&approved, &same_actor_other_key).unwrap();
    let b_other_actor = reserve(
        &PointOnly(&approved),
        &other,
        Place::whole_world(id(7)),
        None,
        clock.now().authority,
        Some(0),
    )
    .unwrap();
    clock.apply(writer, b_pending);
    clock.apply(writer, b_other_key);
    clock.apply(writer, b_other_actor);

    // ONE CUT: an unattached proposal cannot record ApproveOnce (grant: None).
    let with_proposal = store.snapshot();
    assert!(
        approve(
            &PointOnly(&with_proposal),
            &same_actor_other_key,
            receipt,
            None
        )
        .is_err()
    );
    clock.apply(
        writer,
        approve(
            &PointOnly(&with_proposal),
            &same_actor_other_key,
            receipt,
            grant,
        )
        .unwrap(),
    );

    let removal = erase(&store.snapshot(), next.requester).unwrap();
    writer.apply_erase(clock.change(removal)).unwrap();
    let erased = store.snapshot();
    refuses(&PointOnly(&erased), next);
    refuses(&PointOnly(&erased), &pending);
    refuses(&PointOnly(&erased), &same_actor_other_key);
    absent(&erased, REASON.as_bytes());
    absent(&erased, next.requester.0.as_bytes());
    assert!(
        reserve(
            &PointOnly(&erased),
            next,
            place,
            None,
            clock.now().authority,
            Some(11)
        )
        .is_err()
    );
    assert!(start(&erased, &pending).is_ok());
    assert!(join(&PointOnly(&erased), &other).is_ok());
    clock.apply(writer, release(&PointOnly(&erased), &other).unwrap());
}

#[test]
fn opening_local_record() {
    let folder = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let open = || Store::open(folder.path(), key.clone(), "opening").unwrap();
    let first = binding(10);
    let stale = {
        let (store, mut writer) = open();
        race_and_deny(&store, &mut writer, &first)
    };
    let (store, mut writer) = open();
    let next = binding(12);
    retry_after_reopen(&store, &mut writer, &next);
    for batch in stale {
        let failure = writer.apply(At(u64::MAX).change(batch)).unwrap_err();
        assert_eq!(failure.word, words::STALE);
    }
    refuses(&PointOnly(&store.snapshot()), &first);
    assert_eq!(
        join(&PointOnly(&store.snapshot()), &next)
            .unwrap()
            .reason
            .as_deref(),
        Some("changed")
    );
    approve_and_erase(&store, &mut writer, &next);

    // An unreadable companion or clock is refused everywhere.
    let view = store.snapshot();
    check_kind(&view, 1);
    let (key, row) = view.raw_rows().next().unwrap();
    let damaged = Draft::new(key.clone(), row.kind.clone(), row.place, vec![]);
    At(u64::MAX).apply(&mut writer, Batch::new().put(damaged));
    let corrupt = store.snapshot();
    assert!(
        reserve(
            &PointOnly(&corrupt),
            &next,
            row.place,
            None,
            Moment(u64::MAX),
            Some(0)
        )
        .is_err()
    );
    refuses(&PointOnly(&corrupt), &next);
    assert!(erase(&corrupt, next.requester).is_err());
}

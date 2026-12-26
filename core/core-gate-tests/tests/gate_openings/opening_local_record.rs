//! The one row this machine keeps for an ask of an opening: of two requests that race on one snapshot one is kept, the
//! next waits its time after a no, and a row that cannot be read lets nothing through.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::AskId;
use core_gate::kinds::opening::{Binding, approve, deny, erase, join, release, reserve};
use core_gate::{HeldId, ReceiptId};
use core_grant::Reach;
use core_people::PersonId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Draft, Stamp, words};
use core_store::{Store, WriteHandle};
use laboratory::*;

fn binding(ask: &str) -> Binding {
    Binding {
        requester: PersonId(id("requester")),
        key: Name::new("test.publish"),
        reach: Reach::Vault,
        ask: AskId(id(ask)),
        held: HeldId(id(ask)),
        request: id(ask),
        attached: true,
    }
}

fn apply(writer: &mut WriteHandle, batch: Batch) -> Result<(), Name> {
    let stamp = Stamp {
        who: id("requester"),
        when: Moment(1),
        basis: id("basis"),
        machine: id("machine"),
    };
    let applied = writer.apply(Change::from_batch(batch, &stamp));
    applied.map(|_| ()).map_err(|refusal| refusal.word)
}

#[test]
fn opening_local_record() {
    let (store, mut writer) = Store::open_in_memory();
    let ask = |binding: &Binding, at: u64, wait: Option<i64>| {
        let place = world("here");
        reserve(
            &store.snapshot(),
            binding,
            place,
            Some("why"),
            Moment(at),
            wait,
        )
    };
    let (first, second) = (binding("first"), binding("second"));
    let [winner, loser] = [&first, &second].map(|b| ask(b, 100, Some(50)).unwrap());
    apply(&mut writer, winner).unwrap();
    assert_eq!(apply(&mut writer, loser), Err(words::STALE));
    assert!(join(&store.snapshot(), &second).is_err());

    // A yes and a no from one snapshot: the one that is written first counts.
    let receipt = ReceiptId(id("receipt"));
    let yes = approve(&store.snapshot(), &first, receipt, None).unwrap();
    let no = deny(&store.snapshot(), &first, Moment(200)).unwrap();
    apply(&mut writer, no).unwrap();
    assert_eq!(apply(&mut writer, yes), Err(words::STALE));
    let kept = join(&store.snapshot(), &first).unwrap();
    assert_eq!((kept.reason, kept.approval), (None, None));
    assert!(approve(&store.snapshot(), &first, receipt, None).is_err());

    let gone = release(&store.snapshot(), &first).unwrap();
    apply(&mut writer, gone).unwrap();
    assert!(
        ask(&second, 249, Some(50)).is_err(),
        "too soon after the no"
    );
    assert!(ask(&second, 1_000, None).is_err(), "no wait could be read");
    assert!(ask(&second, 1_000, Some(-1)).is_err());
    let next = ask(&second, 250, Some(50)).unwrap();
    apply(&mut writer, next).unwrap();
    let yes = approve(&store.snapshot(), &second, receipt, None).unwrap();
    apply(&mut writer, yes).unwrap();
    let kept = join(&store.snapshot(), &second).unwrap();
    assert_eq!(kept.approval, Some((receipt, None)));
    assert!(deny(&store.snapshot(), &second, Moment(300)).is_err());
    let gone = release(&store.snapshot(), &second).unwrap();
    apply(&mut writer, gone).unwrap();

    let again = ask(&first, 1_000, Some(0)).unwrap();
    apply(&mut writer, again).unwrap();
    let rows = store.snapshot();
    let (key, row) = rows.raw_rows().next().unwrap();
    let damaged = Draft::new(key.clone(), row.kind.clone(), row.place, vec![]);
    apply(&mut writer, Batch::new().put(damaged)).unwrap();
    let damaged = store.snapshot();
    assert!(join(&damaged, &first).is_err() && release(&damaged, &first).is_err());
    assert!(approve(&damaged, &first, receipt, None).is_err());
    assert!(erase(&damaged, first.requester).is_err());
    assert!(ask(&second, 9_000, Some(0)).is_err());
}

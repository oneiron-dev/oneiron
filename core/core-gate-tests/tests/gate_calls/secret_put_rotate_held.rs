use crate::laboratory::*;
use core_checkin::{Reply, TABLE_ASK};
use core_gate::ReceiptEnd;
use core_gate::call::read_held;
use core_gate::core_body::part_b::secret::{
    PUT, PutArgs, ROTATE, RotateArgs, USE, custody_record_of,
};
use core_rows::store::{RowKey, View};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::TABLE_CUSTODY;

#[test]
fn held_secret_put_and_rotate_survive_tick_resume_and_drop_on_deny() {
    let mut lab = Lab::rooted();
    let agent = lab.let_in_agent("keeper", &[PUT, ROTATE]);
    lab.asks_first(agent.person, true);
    let binding = Binding {
        account: id("keeper-account"),
        destination: Destination {
            host: "api.example.com".into(),
            subdomains: false,
        },
        purpose: USE,
    };
    let values: [&[u8]; 3] = [
        b"sk-held-put-never-written-to-any-row-0001",
        b"sk-held-rotate-never-written-to-any-row-0002",
        b"sk-held-denied-put-never-written-to-any-row-0003",
    ];
    let no_leaks = |lab: &Lab| {
        for (_, row) in lab.rows().raw_rows() {
            for needle in values {
                assert!(
                    !row.body.windows(needle.len()).any(|w| w == needle),
                    "leak in {}",
                    row.kind
                );
            }
        }
    };
    let mut active = None;
    assert!(lab.gate.keystore.pending_deposits().is_empty());
    for ((verb, reply, end, version), bytes) in [
        (PUT, Reply::ApproveOnce, ReceiptEnd::Applied, 1),
        (ROTATE, Reply::ApproveOnce, ReceiptEnd::Applied, 2),
        (PUT, Reply::Deny, ReceiptEnd::Dropped, 0),
    ]
    .into_iter()
    .zip(values)
    {
        let value = bytes.to_vec();
        let request = if verb == ROTATE {
            lab.call(
                &agent,
                ROTATE,
                &RotateArgs {
                    secret: active.unwrap(),
                    value,
                },
            )
        } else {
            lab.call(
                &agent,
                PUT,
                &PutArgs {
                    bindings: vec![binding.clone()],
                    placement: Placement::BearerHeader,
                    paid: false,
                    value,
                },
            )
        };
        let (waiting, receipt) = held(request);
        let row = lab.pending(waiting);
        assert!(
            lab.rows()
                .get(&RowKey::by_id(TABLE_ASK, row.ask.0))
                .is_some()
        );
        no_leaks(&lab);
        let pending = lab.gate.keystore.pending_deposits();
        let [deposit] = pending.as_slice() else {
            panic!("expected one pending deposit")
        };
        let key = RowKey::by_id(TABLE_CUSTODY, deposit.secret.0);
        if verb == ROTATE {
            assert_eq!(Some(deposit.secret), active);
        } else {
            assert_ne!(Some(deposit.secret), active);
            assert!(lab.rows().get(&key).is_none());
        }
        lab.tick_ok();
        assert_eq!(lab.gate.keystore.pending_deposits(), pending);
        assert!(read_held(&lab.rows(), &waiting).is_some());
        done(lab.answer(OWNER, waiting, reply));
        let report = lab.tick_ok();
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == receipt.call && r.end == end)
        );
        assert!(read_held(&lab.rows(), &waiting).is_none());
        no_leaks(&lab);

        let wrap = if end == ReceiptEnd::Applied {
            let record = custody_record_of(&lab.rows().get(&key).unwrap()).unwrap();
            assert_eq!(record.id, deposit.secret);
            assert_eq!(record.version(), version);
            assert_eq!(record.versions.len(), version as usize);
            active = Some(record.id);
            record.versions.last().unwrap().wrap
        } else {
            assert!(lab.rows().get(&key).is_none());
            deposit.handle.0
        };
        lab.tick_ok();
        assert!(lab.gate.keystore.pending_deposits().is_empty());
        assert_eq!(lab.gate.keystore.holds_wrapping_key(&wrap), version != 0);
        assert_eq!(lab.rows().get(&key).is_some(), version != 0);
        no_leaks(&lab);
    }
}

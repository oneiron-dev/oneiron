//! Held `secret.put` and `secret.rotate` acts carry only pending deposit handles, never raw value
//! bytes; their deposits survive ticks while held, settle after approval and resume, and drop
//! cleanly when denied.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_checkin::{Reply, TABLE_ASK};
use core_gate::call::read_held;
use core_gate::core_body::part_b::secret::{
    PUT, PutArgs, ROTATE, RotateArgs, USE, custody_record_of,
};
use core_gate::{CallAnswer, ReceiptEnd};
use core_rows::store::{RowKey, View};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::TABLE_CUSTODY;
use laboratory::*;

fn assert_no_raw_bytes(lab: &Lab, needle: &[u8]) {
    for (_, row) in lab.rows().raw_rows() {
        assert!(
            !row.body.windows(needle.len()).any(|w| w == needle),
            "raw secret bytes leaked into row of kind {}",
            row.kind,
        );
    }
}

#[test]
fn held_secret_put_and_rotate_survive_tick_resume_and_drop_on_deny() {
    let mut lab = Lab::rooted();
    let agent = lab.let_in_agent("keeper", &[PUT, ROTATE]);
    lab.asks_first(agent.person, true);
    assert!(lab.gate.keystore.pending_deposits().is_empty());

    let binding = Binding {
        account: id("keeper-account"),
        destination: Destination {
            host: "api.example.com".into(),
            subdomains: false,
        },
        purpose: USE,
    };

    // 1. Held secret.put: no raw bytes in any row, survives tick while held, resumes on approval,
    //    and settles its pending deposit on the next tick.
    let put_value = b"sk-held-put-never-written-to-any-row-0001".to_vec();
    let CallAnswer::Held {
        held: put_held,
        receipt: put_receipt,
    } = lab.call(
        &agent,
        PUT,
        &PutArgs {
            bindings: vec![binding.clone()],
            placement: Placement::BearerHeader,
            paid: false,
            value: put_value.clone(),
        },
    )
    else {
        panic!("secret.put under AlwaysAsk must be held, not refused or applied immediately");
    };
    let (held_row, _) = read_held(&lab.rows(), &put_held).expect("held secret.put row exists");
    assert!(
        lab.rows()
            .get(&RowKey::by_id(TABLE_ASK, held_row.ask.0))
            .is_some(),
        "ask row exists while secret.put is held"
    );
    assert_no_raw_bytes(&lab, &put_value);

    let pending_put = lab.gate.keystore.pending_deposits();
    assert_eq!(pending_put.len(), 1);
    let secret_id = pending_put[0].secret;
    assert!(
        lab.rows()
            .get(&RowKey::by_id(TABLE_CUSTODY, secret_id.0))
            .is_none(),
        "custody record is not committed while held"
    );

    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(
        lab.gate.keystore.pending_deposits(),
        pending_put,
        "held secret.put pending deposit survives tick"
    );
    assert!(read_held(&lab.rows(), &put_held).is_some());

    done(lab.answer(OWNER, put_held, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.call == put_receipt.call && r.end == ReceiptEnd::Applied),
        "held secret.put resumed and applied"
    );
    assert!(read_held(&lab.rows(), &put_held).is_none());
    let record = lab
        .rows()
        .get(&RowKey::by_id(TABLE_CUSTODY, secret_id.0))
        .and_then(|r| custody_record_of(&r))
        .expect("custody record committed after put resume");
    assert_eq!(record.id, secret_id);
    assert_eq!(record.version(), 1);
    assert_eq!(record.versions.len(), 1);
    assert_no_raw_bytes(&lab, &put_value);

    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        lab.gate.keystore.pending_deposits().is_empty(),
        "put pending deposit settles after custody record commits"
    );
    assert!(
        lab.gate
            .keystore
            .holds_wrapping_key(&record.versions[0].wrap)
    );

    // 2. Held secret.rotate: survives tick while held, resumes on approval without raw bytes in
    //    any row, lands version 2, and settles cleanly.
    let rotate_value = b"sk-held-rotate-never-written-to-any-row-0002".to_vec();
    let CallAnswer::Held {
        held: rotate_held,
        receipt: rotate_receipt,
    } = lab.call(
        &agent,
        ROTATE,
        &RotateArgs {
            secret: secret_id,
            value: rotate_value.clone(),
        },
    )
    else {
        panic!("secret.rotate under AlwaysAsk must be held");
    };
    let (held_row, _) =
        read_held(&lab.rows(), &rotate_held).expect("held secret.rotate row exists");
    assert!(
        lab.rows()
            .get(&RowKey::by_id(TABLE_ASK, held_row.ask.0))
            .is_some(),
        "ask row exists while secret.rotate is held"
    );
    assert_no_raw_bytes(&lab, &rotate_value);
    assert_no_raw_bytes(&lab, &put_value);

    let pending_rotate = lab.gate.keystore.pending_deposits();
    assert_eq!(pending_rotate.len(), 1);
    assert_eq!(pending_rotate[0].secret, secret_id);

    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(
        lab.gate.keystore.pending_deposits(),
        pending_rotate,
        "held secret.rotate pending deposit survives tick"
    );
    assert!(read_held(&lab.rows(), &rotate_held).is_some());

    done(lab.answer(OWNER, rotate_held, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.call == rotate_receipt.call && r.end == ReceiptEnd::Applied),
        "held secret.rotate resumed and applied"
    );
    assert!(read_held(&lab.rows(), &rotate_held).is_none());
    let rotated = lab
        .rows()
        .get(&RowKey::by_id(TABLE_CUSTODY, secret_id.0))
        .and_then(|r| custody_record_of(&r))
        .expect("custody record updated after rotate resume");
    assert_eq!(rotated.id, secret_id);
    assert_eq!(rotated.version(), 2);
    assert_eq!(rotated.versions.len(), 2);
    assert_no_raw_bytes(&lab, &rotate_value);
    assert_no_raw_bytes(&lab, &put_value);

    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        lab.gate.keystore.pending_deposits().is_empty(),
        "rotate pending deposit settles after custody record updates"
    );
    assert!(
        lab.gate
            .keystore
            .holds_wrapping_key(&rotated.versions[1].wrap)
    );

    // 3. Second held secret.put, denied by Owner: no custody row commits and the denied deposit is
    //    swept and dropped cleanly.
    let denied_value = b"sk-held-denied-put-never-written-to-any-row-0003".to_vec();
    let CallAnswer::Held {
        held: denied_held,
        receipt: denied_receipt,
    } = lab.call(
        &agent,
        PUT,
        &PutArgs {
            bindings: vec![binding],
            placement: Placement::BearerHeader,
            paid: false,
            value: denied_value.clone(),
        },
    )
    else {
        panic!("second secret.put under AlwaysAsk must be held");
    };
    assert_no_raw_bytes(&lab, &denied_value);
    let pending_denied = lab.gate.keystore.pending_deposits();
    assert_eq!(pending_denied.len(), 1);
    let denied_secret = pending_denied[0].secret;
    let denied_wrap = pending_denied[0].handle.0;
    assert_ne!(denied_secret, secret_id);

    done(lab.answer(OWNER, denied_held, Reply::Deny));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.call == denied_receipt.call && r.end == ReceiptEnd::Dropped),
        "denied secret.put dropped on tick"
    );
    assert!(read_held(&lab.rows(), &denied_held).is_none());
    assert!(
        lab.rows()
            .get(&RowKey::by_id(TABLE_CUSTODY, denied_secret.0))
            .is_none(),
        "denied secret.put commits no custody row"
    );

    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        lab.gate.keystore.pending_deposits().is_empty(),
        "denied secret.put pending deposit is swept and dropped cleanly"
    );
    assert!(!lab.gate.keystore.holds_wrapping_key(&denied_wrap));
    assert!(
        lab.rows()
            .get(&RowKey::by_id(TABLE_CUSTODY, denied_secret.0))
            .is_none(),
        "denied secret.put still has no custody row"
    );
    assert_no_raw_bytes(&lab, &denied_value);
    assert_no_raw_bytes(&lab, &rotate_value);
    assert_no_raw_bytes(&lab, &put_value);
}
